//! Anmeldung mit Microsoft Entra ID an Entra-verbundenen Windows-PCs (RDS AAD Auth, PROTOCOL_RDSAAD).
//! Ablauf nach [MS-RDPBCGR] 5.4.5.4.1 und 4.11.4: eigener RSA-Schlüssel (Proof of Possession), Anmeldung im
//! Microsoft-Fenster (MFA, Passkey, Authenticator wie im Browser), RDP-Zugriffstoken für den Rechner, dann nach dem
//! TLS-Aufbau eine signierte RDP-Assertion mit der Nonce des Servers. Die Protokollnachrichten selbst schreibt ironrdp.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use rsa::RsaPrivateKey;
use rsa::sha2::{Digest, Sha256};
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use serde_json::{Value, json};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Client-ID aus den Beispielen der Spezifikation ([MS-RDPBCGR] 4.11.4), wie bei anderen freien RDP-Clients.
const CLIENT_ID: &str = "81ec77fa-8ec7-4901-bf69-f1130545991d";
pub const REDIRECT: &str = "https://login.microsoftonline.com/common/oauth2/nativeclient";

/// Weiterleitung nach der Anmeldung: `Some(code)` oder `Some(Fehler)`; `None` für jede andere Seite.
pub fn redirect_code(u: &url::Url) -> Option<Result<String, String>> {
    if !u.as_str().starts_with(REDIRECT) {
        return None;
    }
    let q: std::collections::HashMap<String, String> = u.query_pairs().into_owned().collect();
    Some(q.get("code").cloned().ok_or_else(|| match q.get("error_description") {
        Some(d) => format!("Anmeldung mit Entra ID: {}", d.lines().next().unwrap_or(d)),
        None => "Anmeldung abgebrochen.".into(),
    }))
}
const AUTHORITY: &str = "https://login.microsoftonline.com/organizations/oauth2";

/// Schlüssel und Token für einen Rechner; gilt bis kurz vor Ablauf des Tokens.
pub struct Ticket {
    key: RsaPrivateKey,
    jwk: Value,
    kid: String,
    token: String,
    resource: String,
    pub expires: Instant,
}

/// Neuer Schlüssel samt Fingerabdruck (RFC 7638) und `req_cnf` für die Token-Anfrage.
pub struct Pop {
    key: RsaPrivateKey,
    jwk: Value,
    kid: String,
}

impl Pop {
    pub fn new() -> Result<Self, String> {
        let mut rng = rsa::rand_core::UnwrapErr(getrandom04::SysRng);
        let key = RsaPrivateKey::new(&mut rng, 2048).map_err(|e| format!("Schlüssel: {e}"))?;
        let (n, e) = (B64.encode(key.n_bytes()), B64.encode(key.e_bytes()));
        // Fingerabdruck über die Pflichtfelder in fester Reihenfolge, ohne Leerzeichen (RFC 7638).
        let kid = B64.encode(Sha256::digest(format!(r#"{{"e":"{e}","kty":"RSA","n":"{n}"}}"#)));
        Ok(Self { key, jwk: json!({ "kty": "RSA", "n": n, "e": e }), kid })
    }

    fn req_cnf(&self) -> String {
        B64.encode(json!({ "kid": self.kid }).to_string())
    }
}

/// Der Rechner, wie Entra ihn kennt: Gerätename (nicht die IP-Adresse).
fn resource(host: &str) -> String {
    format!("ms-device-service://termsrv.wvd.microsoft.com/name/{}", host.trim())
}

/// PKCE (RFC 7636): Prüfwert und dessen Hash.
pub fn pkce() -> Result<(String, String), String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    let verifier = B64.encode(b);
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    Ok((verifier, challenge))
}

/// Anmeldeseite von Microsoft für diesen Rechner.
pub fn authorize_url(host: &str, challenge: &str) -> Result<url::Url, String> {
    if host.trim().parse::<std::net::IpAddr>().is_ok() {
        return Err("Für die Anmeldung mit Entra ID braucht die Verbindung den Gerätenamen des PCs (z. B. pc-buero oder pc-buero.firma.ch), keine IP-Adresse.".into());
    }
    url::Url::parse_with_params(
        &format!("{AUTHORITY}/v2.0/authorize"),
        [
            ("client_id", CLIENT_ID),
            ("response_type", "code"),
            ("redirect_uri", REDIRECT),
            ("scope", &format!("{}/user_impersonation", resource(host))),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ],
    )
    .map_err(|e| e.to_string())
}

fn form(pairs: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish()
}

/// Fehlertext aus einer Antwort von Entra (`error_description` ohne die langen Trace-Zeilen).
fn aad_error(body: &[u8]) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    let d = v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("unbekannter Fehler");
    d.lines().next().unwrap_or(d).to_string()
}

/// Code aus dem Anmeldefenster gegen das RDP-Zugriffstoken tauschen (Typ «pop», an den Schlüssel gebunden).
pub async fn redeem(host: &str, code: &str, verifier: &str, pop: Pop) -> Result<Ticket, String> {
    let scope = format!("{}/user_impersonation", resource(host));
    let body = form(&[
        ("client_id", CLIENT_ID),
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", REDIRECT),
        ("scope", &scope),
        ("code_verifier", verifier),
        ("req_cnf", &pop.req_cnf()),
    ]);
    let (status, reply) = crate::kdc::post_form(&format!("{AUTHORITY}/v2.0/token"), &body).await?;
    if status != 200 {
        return Err(format!("Entra ID: Kein Zugriff auf diesen PC: {}", aad_error(&reply)));
    }
    let v: Value = serde_json::from_slice(&reply).map_err(|_| "Entra ID: ungültige Antwort")?;
    let token = v["access_token"].as_str().ok_or("Entra ID: kein Zugriffstoken")?.to_string();
    let secs = v["expires_in"].as_u64().unwrap_or(3599);
    Ok(Ticket { key: pop.key, jwk: pop.jwk, kid: pop.kid, token, resource: resource(host), expires: Instant::now() + Duration::from_secs(secs.saturating_sub(60)) })
}

/// Signierte RDP-Assertion für die Nonce des Servers ([MS-RDPBCGR] 2.2.18.2.1); holt dazu frisch eine AAD-Nonce.
pub async fn assertion(t: &Ticket, server_nonce: &str) -> Result<String, String> {
    let (status, reply) = crate::kdc::post_form(&format!("{AUTHORITY}/token"), "grant_type=srv_challenge").await?;
    let aad_nonce = serde_json::from_slice::<Value>(&reply).ok().filter(|_| status == 200).and_then(|v| v["Nonce"].as_str().map(String::from)).ok_or_else(|| format!("Entra ID: keine Nonce ({})", aad_error(&reply)))?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    let header = json!({ "alg": "RS256", "kid": t.kid });
    let payload = json!({
        "ts": ts,
        "at": t.token,
        "u": t.resource,
        "nonce": server_nonce,
        "cnf": { "jwk": t.jwk },
        "client_claims": json!({ "aad_nonce": aad_nonce }).to_string(),
    });
    sign(&t.key, &header, &payload)
}

/// JWS Compact mit RS256 (RSASSA-PKCS1-v1_5, SHA-256).
fn sign(key: &RsaPrivateKey, header: &Value, payload: &Value) -> Result<String, String> {
    let input = format!("{}.{}", B64.encode(header.to_string()), B64.encode(payload.to_string()));
    let signer = rsa::pkcs1v15::SigningKey::<Sha256>::new(key.clone());
    let sig = signer.try_sign(input.as_bytes()).map_err(|e| format!("Signatur: {e}"))?;
    Ok(format!("{input}.{}", B64.encode(sig.to_bytes())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::signature::Verifier;

    #[test]
    fn weiterleitung_lesen() {
        let u = |s: &str| url::Url::parse(s).unwrap();
        assert!(super::redirect_code(&u("https://login.microsoftonline.com/common/oauth2/authorize?x=1")).is_none());
        assert_eq!(super::redirect_code(&u(&format!("{}?code=abc&state=s", super::REDIRECT))).unwrap().unwrap(), "abc");
        assert!(super::redirect_code(&u(&format!("{}?error=access_denied&error_description=Nein%0Amehr", super::REDIRECT))).unwrap().unwrap_err().ends_with("Nein"));
    }

    #[test]
    fn assertion_signatur_und_fingerabdruck() {
        let pop = Pop::new().unwrap();
        assert_eq!(pop.kid.len(), 43);
        let cnf: Value = serde_json::from_slice(&B64.decode(pop.req_cnf()).unwrap()).unwrap();
        assert_eq!(cnf["kid"], pop.kid);
        let jws = sign(&pop.key, &json!({ "alg": "RS256", "kid": pop.kid }), &json!({ "nonce": "n" })).unwrap();
        let parts: Vec<&str> = jws.split('.').collect();
        let sig = rsa::pkcs1v15::Signature::try_from(B64.decode(parts[2]).unwrap().as_slice()).unwrap();
        let vk = rsa::pkcs1v15::VerifyingKey::<Sha256>::new(pop.key.to_public_key());
        vk.verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig).unwrap();
        assert!(authorize_url("10.0.0.5", "x").is_err());
        assert!(authorize_url("pc-buero", "x").unwrap().as_str().contains("name%2Fpc-buero%2Fuser_impersonation"));
    }
}
