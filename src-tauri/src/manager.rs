//! Sesam-Verwaltung (manager/): Verbindungen von einem selbst gehosteten Dienst holen. Die Antwort ist eine
//! `sesam-connections-1`-Datei, signiert mit Ed25519; der öffentliche Schlüssel kommt aus der Richtlinie, nie vom
//! Server. Ohne gültige Signatur wird nichts übernommen. Der letzte gültige Stand liegt im App-Ordner und gilt, wenn
//! der Dienst nicht erreichbar ist. Anleitung: docs/verwaltung.md.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Name der Quelle in der Bibliothek («Verwaltet von …»).
pub const SOURCE: &str = "Sesam-Verwaltung";

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Config {
    /// Basisadresse, nur https (z. B. https://sesam.firma.ch).
    pub url: String,
    /// Öffentlicher Ed25519-Schlüssel des Dienstes, Base64 (32 Byte).
    pub key: String,
    /// Anmeldetoken der Firma (Bearer), damit nur eigene Geräte Verbindungen abrufen.
    #[serde(default)]
    pub token: String,
}

/// Antwort des Dienstes.
#[derive(Serialize, Deserialize)]
pub struct Signed {
    /// Base64 der Datei.
    pub payload: String,
    /// Base64 der Ed25519-Signatur über die rohen Bytes der Datei.
    pub signature: String,
}

/// Prüft die Signatur und gibt den Text der Datei zurück.
pub fn verify(s: &Signed, key_b64: &str) -> Result<String, String> {
    let key = B64.decode(key_b64.trim()).map_err(|_| "Schlüssel der Verwaltung ungültig".to_string())?;
    if key.len() != 32 {
        return Err("Schlüssel der Verwaltung ungültig".into());
    }
    let payload = B64.decode(&s.payload).map_err(|_| "Antwort der Verwaltung beschädigt".to_string())?;
    let sig = B64.decode(&s.signature).map_err(|_| "Antwort der Verwaltung beschädigt".to_string())?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &key)
        .verify(&payload, &sig)
        .map_err(|_| "Signatur der Verwaltung stimmt nicht (falscher Schlüssel oder veränderte Antwort)".to_string())?;
    String::from_utf8(payload).map_err(|_| "Antwort der Verwaltung beschädigt".into())
}

impl Config {
    fn check(self) -> Result<Self, String> {
        let u = url::Url::parse(self.url.trim()).map_err(|_| "Adresse der Verwaltung ungültig".to_string())?;
        if u.scheme() != "https" {
            return Err("Adresse der Verwaltung muss mit https:// beginnen".into());
        }
        Ok(self)
    }
}

/// Einstellungen der IT: Windows `HKLM\Software\Policies\Sesam Remote` › `ManagerUrl`, `ManagerKey`, `ManagerToken`;
/// macOS/Linux `manager.json` neben dem Ordner für verteilte Dateien; iPad/iPhone App-Konfiguration
/// `managerUrl`, `managerKey`, `managerToken`. `None`: keine Verwaltung eingerichtet.
pub fn config() -> Option<Result<Config, String>> {
    #[cfg(windows)]
    {
        let url = crate::managed::policy_value("ManagerUrl")?;
        let c = Config { url, key: crate::managed::policy_value("ManagerKey").unwrap_or_default(), token: crate::managed::policy_value("ManagerToken").unwrap_or_default() };
        return Some(c.check());
    }
    #[cfg(target_os = "ios")]
    {
        let url = crate::managed::app_config_value("managerUrl")?;
        let c = Config { url, key: crate::managed::app_config_value("managerKey").unwrap_or_default(), token: crate::managed::app_config_value("managerToken").unwrap_or_default() };
        return Some(c.check());
    }
    #[allow(unreachable_code)]
    {
        let f = crate::managed::default_dir()?.parent()?.join("manager.json");
        let text = std::fs::read_to_string(&f).ok()?;
        Some(serde_json::from_str::<Config>(&text).map_err(|e| format!("{}: {e}", f.display())).and_then(Config::check))
    }
}

/// Wer fragt: bleibt pro Gerät gleich (zufällig beim ersten Mal), Benutzer als UPN wo bekannt.
#[derive(Serialize)]
pub struct Hello<'a> {
    pub device: &'a str,
    pub user: String,
    pub host: String,
    pub os: &'a str,
    pub version: &'a str,
    /// Fehler der letzten Abfrage (Signatur, ungültige Einträge, Einstellungen), damit die IT sie sieht.
    pub errors: &'a [String],
}

/// Geräte-ID aus `dir/device-id`, beim ersten Mal erzeugt.
pub fn device_id(dir: &Path) -> String {
    let f = dir.join("device-id");
    if let Ok(s) = std::fs::read_to_string(&f)
        && s.trim().len() == 32
    {
        return s.trim().to_string();
    }
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    let id: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let _ = std::fs::write(&f, &id);
    id
}

/// Datei holen (oder den letzten gültigen Stand aus `dir/manager-cache.json`).
pub fn fetch(c: &Config, dir: &Path, errors: &[String]) -> Result<String, String> {
    let cache = dir.join("manager-cache.json");
    let user = crate::managed::user_vars("USERPRINCIPALNAME").or_else(|| crate::managed::user_vars("USERNAME")).unwrap_or_default();
    // HOSTNAME exportieren Shells meist nicht; «hostname» gibt es auf Windows, macOS und Linux.
    let host = std::env::var("COMPUTERNAME").ok().or_else(|| {
        let o = std::process::Command::new("hostname").output().ok()?;
        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
    }).unwrap_or_default();
    let device = device_id(dir);
    let hello = serde_json::to_vec(&Hello { device: &device, user, host, os: std::env::consts::OS, version: env!("CARGO_PKG_VERSION"), errors }).map_err(|e| e.to_string())?;
    let url = format!("{}/api/v1/config", c.url.trim().trim_end_matches('/'));
    let auth = if c.token.is_empty() { String::new() } else { format!("Authorization: Bearer {}\r\n", c.token.trim()) };
    // shortcut: Antworten bis 1 MB (kdc::post), reicht für rund 2000 Verbindungen; bei grösseren Firmen streamen.
    let got = tauri::async_runtime::block_on(crate::kdc::post(&url, "application/json", &auth, &hello, std::time::Duration::from_secs(20)));
    let fresh = match got {
        Ok((200, body)) => serde_json::from_slice::<Signed>(&body).map_err(|_| "Antwort der Verwaltung nicht lesbar".to_string()),
        Ok((401 | 403, _)) => Err("Verwaltung: Token falsch oder fehlt (Richtlinie ManagerToken)".into()),
        Ok((code, _)) => Err(format!("Verwaltung antwortet mit {code}")),
        Err(e) => Err(format!("Verwaltung nicht erreichbar: {e}")),
    };
    match fresh.and_then(|s| verify(&s, &c.key).map(|t| (s, t))) {
        Ok((s, text)) => {
            let _ = std::fs::write(&cache, serde_json::to_vec(&s).unwrap_or_default());
            Ok(text)
        }
        // Nicht erreichbar oder ungültig: letzter geprüfter Stand, sonst der Fehler (dann bleibt alles, wie es ist).
        Err(e) => std::fs::read(&cache)
            .ok()
            .and_then(|b| serde_json::from_slice::<Signed>(&b).ok())
            .and_then(|s| verify(&s, &c.key).ok())
            .ok_or(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    #[test]
    fn signatur_pruefen() {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let key = B64.encode(kp.public_key().as_ref());
        let text = r#"{"format":"sesam-connections-1","connections":[]}"#;
        let s = Signed { payload: B64.encode(text), signature: B64.encode(kp.sign(text.as_bytes()).as_ref()) };
        assert_eq!(verify(&s, &key).unwrap(), text);
        let bad = Signed { payload: B64.encode(r#"{"format":"sesam-connections-1","connections":[{}]}"#), signature: s.signature.clone() };
        assert!(verify(&bad, &key).is_err(), "veränderte Datei");
        let other = ring::signature::Ed25519KeyPair::from_pkcs8(ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap().as_ref()).unwrap();
        assert!(verify(&s, &B64.encode(other.public_key().as_ref())).is_err(), "fremder Schlüssel");
        assert!(verify(&s, "kurz").is_err());
    }

    #[test]
    fn nur_https() {
        assert!(Config { url: "http://x".into(), ..Default::default() }.check().is_err());
        assert!(Config { url: "https://sesam.firma.ch".into(), ..Default::default() }.check().is_ok());
    }

    #[test]
    fn geraete_id_bleibt() {
        let d = std::env::temp_dir().join(format!("sesam-dev-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = device_id(&d);
        assert_eq!(a.len(), 32);
        assert_eq!(device_id(&d), a);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
