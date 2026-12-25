//! Microsoft Entra ID: Anmeldung der Admins (OpenID Connect, Code-Fluss) und Gruppen eines Benutzers über Graph.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Entra {
    pub tenant: String,
    pub client_id: String,
    secret: String,
    /// App-Rolle, die Admins brauchen (Unternehmensanwendung › Benutzer und Gruppen).
    pub admin_role: String,
    http: reqwest::Client,
    graph_token: Mutex<Option<(String, Instant)>>,
    groups: Mutex<HashMap<String, (Vec<String>, Instant)>>,
    /// Gruppen-ID → Anzeigename (für die Oberfläche).
    names: Mutex<HashMap<String, String>>,
}

const LOGIN: &str = "https://login.microsoftonline.com";
const GROUP_CACHE: Duration = Duration::from_secs(15 * 60);

impl Entra {
    pub fn new(tenant: String, client_id: String, secret: String, admin_role: String) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(20)).build().expect("HTTP-Client");
        Self { tenant, client_id, secret, admin_role, http, graph_token: Mutex::new(None), groups: Mutex::new(HashMap::new()), names: Mutex::new(HashMap::new()) }
    }

    pub fn authorize_url(&self, redirect: &str, state: &str, nonce: &str) -> String {
        let mut u = url::Url::parse(&format!("{LOGIN}/{}/oauth2/v2.0/authorize", self.tenant)).expect("feste Adresse");
        u.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", redirect)
            .append_pair("response_mode", "query")
            .append_pair("scope", "openid profile email")
            .append_pair("state", state)
            .append_pair("nonce", nonce);
        u.into()
    }

    async fn token(&self, form: &[(&str, &str)]) -> Result<Value, String> {
        let r = self.http.post(format!("{LOGIN}/{}/oauth2/v2.0/token", self.tenant)).form(form).send().await.map_err(|e| format!("Entra: {e}"))?;
        let v: Value = r.json().await.map_err(|e| format!("Entra: {e}"))?;
        if let Some(e) = v.get("error_description").or(v.get("error")).and_then(Value::as_str) {
            return Err(format!("Entra: {e}"));
        }
        Ok(v)
    }

    /// Code gegen ID-Token tauschen und prüfen. Gibt (Anzeigename, UPN) eines Admins zurück.
    pub async fn sign_in(&self, code: &str, redirect: &str, nonce: &str) -> Result<(String, String), String> {
        let v = self
            .token(&[("client_id", &self.client_id), ("client_secret", &self.secret), ("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect), ("scope", "openid profile email")])
            .await?;
        let id = v.get("id_token").and_then(Value::as_str).ok_or("Entra: kein ID-Token")?;
        // Das Token kommt direkt vom Token-Endpunkt über TLS; dann darf die Signaturprüfung entfallen (OIDC Core 3.1.3.7, 6.).
        let claims = claims(id)?;
        check_claims(&claims, &self.client_id, &self.tenant, nonce, crate::store::now())?;
        let roles: Vec<&str> = claims.get("roles").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        let upn = claims.get("preferred_username").and_then(Value::as_str).unwrap_or("").to_string();
        if !roles.contains(&self.admin_role.as_str()) {
            return Err(format!("{upn} hat die App-Rolle «{}» nicht", self.admin_role));
        }
        Ok((claims.get("name").and_then(Value::as_str).unwrap_or(&upn).to_string(), upn))
    }

    async fn graph(&self) -> Result<String, String> {
        if let Some((t, until)) = self.graph_token.lock().unwrap().clone()
            && until > Instant::now()
        {
            return Ok(t);
        }
        let v = self.token(&[("client_id", &self.client_id), ("client_secret", &self.secret), ("grant_type", "client_credentials"), ("scope", "https://graph.microsoft.com/.default")]).await?;
        let t = v.get("access_token").and_then(Value::as_str).ok_or("Entra: kein Zugriffstoken")?.to_string();
        let secs = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).saturating_sub(120);
        *self.graph_token.lock().unwrap() = Some((t.clone(), Instant::now() + Duration::from_secs(secs)));
        Ok(t)
    }

    /// Objekt-IDs aller Gruppen des Benutzers (auch verschachtelt), 15 Minuten zwischengespeichert.
    /// Braucht die Anwendungsberechtigung GroupMember.Read.All (oder Directory.Read.All).
    pub async fn groups_of(&self, upn: &str) -> Result<Vec<String>, String> {
        if upn.is_empty() {
            return Ok(Vec::new());
        }
        let key = upn.to_ascii_lowercase();
        if let Some((g, at)) = self.groups.lock().unwrap().get(&key)
            && at.elapsed() < GROUP_CACHE
        {
            return Ok(g.clone());
        }
        let token = self.graph().await?;
        let mut u = url::Url::parse("https://graph.microsoft.com/v1.0/users/").expect("feste Adresse");
        u.path_segments_mut().expect("Basis").pop_if_empty().push(upn).push("transitiveMemberOf").push("microsoft.graph.group");
        u.query_pairs_mut().append_pair("$select", "id").append_pair("$top", "999");
        let (mut next, mut out) = (Some(u.to_string()), Vec::new());
        while let Some(url) = next.take() {
            let r = self.http.get(&url).bearer_auth(&token).send().await.map_err(|e| format!("Graph: {e}"))?;
            if r.status() == reqwest::StatusCode::NOT_FOUND {
                break; // Unbekannter Benutzer (lokales Konto): keine Gruppen.
            }
            let v: Value = r.json().await.map_err(|e| format!("Graph: {e}"))?;
            if let Some(e) = v.pointer("/error/message").and_then(Value::as_str) {
                return Err(format!("Graph: {e}"));
            }
            out.extend(v.get("value").and_then(Value::as_array).into_iter().flatten().filter_map(|g| g.get("id")?.as_str().map(String::from)));
            next = v.get("@odata.nextLink").and_then(Value::as_str).map(String::from);
        }
        self.groups.lock().unwrap().insert(key, (out.clone(), Instant::now()));
        Ok(out)
    }
}

impl Entra {
    async fn graph_get(&self, url: &str, eventual: bool) -> Result<Value, String> {
        let token = self.graph().await?;
        let mut r = self.http.get(url).bearer_auth(&token);
        if eventual {
            r = r.header("ConsistencyLevel", "eventual");
        }
        let v: Value = r.send().await.map_err(|e| format!("Graph: {e}"))?.json().await.map_err(|e| format!("Graph: {e}"))?;
        match v.pointer("/error/message").and_then(Value::as_str) {
            Some(e) => Err(format!("Graph: {e}")),
            None => Ok(v),
        }
    }

    /// Gruppen nach Namen suchen (höchstens 20): (Objekt-ID, Anzeigename).
    pub async fn search_groups(&self, q: &str) -> Result<Vec<(String, String)>, String> {
        let q = q.replace(['"', '\\'], "");
        let mut u = url::Url::parse("https://graph.microsoft.com/v1.0/groups").expect("feste Adresse");
        u.query_pairs_mut().append_pair("$search", &format!("\"displayName:{q}\"")).append_pair("$select", "id,displayName").append_pair("$top", "20").append_pair("$orderby", "displayName");
        let v = self.graph_get(u.as_str(), true).await?;
        let out: Vec<(String, String)> = v
            .get("value")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|g| Some((g.get("id")?.as_str()?.to_string(), g.get("displayName")?.as_str()?.to_string())))
            .collect();
        self.names.lock().unwrap().extend(out.iter().cloned());
        Ok(out)
    }

    /// Anzeigenamen zu Gruppen-IDs (zwischengespeichert); unbekannte IDs fehlen in der Antwort.
    pub async fn group_names(&self, ids: &[String]) -> Result<HashMap<String, String>, String> {
        let missing: Vec<&String> = ids.iter().filter(|i| !self.names.lock().unwrap().contains_key(*i)).collect();
        for id in missing.into_iter().take(50) {
            let mut u = url::Url::parse("https://graph.microsoft.com/v1.0/groups/").expect("feste Adresse");
            u.path_segments_mut().expect("Basis").pop_if_empty().push(id);
            u.query_pairs_mut().append_pair("$select", "id,displayName");
            if let Ok(v) = self.graph_get(u.as_str(), false).await
                && let Some(n) = v.get("displayName").and_then(Value::as_str)
            {
                self.names.lock().unwrap().insert(id.clone(), n.to_string());
            }
        }
        let names = self.names.lock().unwrap();
        Ok(ids.iter().filter_map(|i| Some((i.clone(), names.get(i)?.clone()))).collect())
    }
}

/// Nutzlast eines JWT (ohne Signaturprüfung, siehe `sign_in`).
fn claims(jwt: &str) -> Result<Value, String> {
    let part = jwt.split('.').nth(1).ok_or("Entra: ID-Token ungültig")?;
    serde_json::from_slice(&B64URL.decode(part.trim_end_matches('=')).map_err(|_| "Entra: ID-Token ungültig")?).map_err(|_| "Entra: ID-Token ungültig".into())
}

fn check_claims(c: &Value, client_id: &str, tenant: &str, nonce: &str, now: i64) -> Result<(), String> {
    let s = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("");
    if s("aud") != client_id {
        return Err("Entra: Token für eine andere Anwendung".into());
    }
    if s("nonce") != nonce {
        return Err("Entra: Anmeldung passt nicht zu dieser Sitzung".into());
    }
    if c.get("exp").and_then(Value::as_i64).unwrap_or(0) < now {
        return Err("Entra: Token abgelaufen".into());
    }
    let tid = s("tid");
    if s("iss") != format!("{LOGIN}/{tid}/v2.0") || (tenant.contains('-') && !tid.eq_ignore_ascii_case(tenant)) {
        return Err("Entra: Token aus einem anderen Mandanten".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn token_pruefen() {
        let t = "11111111-2222-3333-4444-555555555555";
        let ok = json!({"aud":"app","nonce":"n","exp":200,"tid":t,"iss":format!("{LOGIN}/{t}/v2.0")});
        assert!(check_claims(&ok, "app", t, "n", 100).is_ok());
        assert!(check_claims(&ok, "andere", t, "n", 100).is_err());
        assert!(check_claims(&ok, "app", t, "x", 100).is_err());
        assert!(check_claims(&ok, "app", t, "n", 300).is_err(), "abgelaufen");
        assert!(check_claims(&ok, "app", "99999999-2222-3333-4444-555555555555", "n", 100).is_err(), "fremder Mandant");
        let jwt = format!("x.{}.y", B64URL.encode(ok.to_string()));
        assert_eq!(claims(&jwt).unwrap()["aud"], "app");
    }

    #[test]
    fn anmeldeadresse() {
        let e = Entra::new("firma.ch".into(), "app".into(), "s".into(), "Sesam.Admin".into());
        let u = e.authorize_url("https://sesam.firma.ch/auth/callback", "st", "no");
        assert!(u.starts_with("https://login.microsoftonline.com/firma.ch/oauth2/v2.0/authorize?client_id=app&"));
        assert!(u.contains("redirect_uri=https%3A%2F%2Fsesam.firma.ch%2Fauth%2Fcallback"));
    }
}
