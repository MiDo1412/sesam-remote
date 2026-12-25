//! Keeper Secrets Manager (KSM): Zugangsdaten bleiben in Keeper, Sesam holt sie beim Verbinden.
//! Die IT legt in Keeper eine Application mit geteilten Ordnern an und gibt pro Gerät ein Einmal-Token aus
//! (oder eine Base64-Konfiguration). Sesam löst es ein und legt nur die Gerätekonfiguration in den Schlüsselbund
//! (`keeper:config`); Passwörter und Schlüssel bleiben im Arbeitsspeicher und nur kurz (siehe `CACHE`).

use crate::vault::{self, Kind};
use keeper_secrets_manager_core::storage::{InMemoryKeyValueStorage, KeyValueStorage};
use keeper_secrets_manager_core::{ClientOptions, KvStoreType, Record, SecretsManager};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const VAULT_ID: &str = "keeper";

/// Ein Eintrag für die Auswahl (ohne Geheimnisse).
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub uid: String,
    pub title: String,
    pub user: String,
    pub has_password: bool,
    pub has_key: bool,
}

/// Anmeldung aus einem Keeper-Eintrag.
#[derive(Clone, Default)]
pub struct Login {
    pub title: String,
    pub user: String,
    pub password: Option<String>,
    /// Privater SSH-Schlüssel (Feld «keyPair» des Eintragstyps «SSH-Schlüssel»).
    pub key: Option<String>,
    /// otpauth-URL (Feld «oneTimeCode»): Sesam beantwortet damit die Frage nach dem Einmalcode (SSH-2FA).
    pub totp: Option<String>,
}

impl Drop for Login {
    fn drop(&mut self) {
        for s in [&mut self.password, &mut self.key, &mut self.totp].into_iter().flatten() {
            zeroize::Zeroize::zeroize(s);
        }
    }
}

/// Erster Wert eines Standardfelds (`fields[].type`).
fn field<'a>(dict: &'a HashMap<String, Value>, kind: &str) -> Option<&'a Value> {
    dict.get("fields")?.as_array()?.iter().find(|f| f["type"] == kind)?.get("value")?.as_array()?.first()
}

fn text(dict: &HashMap<String, Value>, kind: &str) -> Option<String> {
    field(dict, kind).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

pub fn login_of(dict: &HashMap<String, Value>) -> Login {
    Login {
        title: String::new(),
        user: text(dict, "login").unwrap_or_default(),
        password: text(dict, "password"),
        totp: text(dict, "oneTimeCode"),
        key: field(dict, "keyPair").and_then(|k| k["privateKey"].as_str()).filter(|s| !s.trim().is_empty()).map(|s| s.trim_end().to_string() + "\n"),
    }
}

fn item(r: &Record) -> Item {
    let l = login_of(&r.record_dict);
    Item { uid: r.uid.clone(), title: r.title.clone(), user: l.user.clone(), has_password: l.password.is_some(), has_key: l.key.is_some() }
}

pub fn connected() -> Result<bool, String> {
    Ok(vault::get(VAULT_ID, Kind::Password)?.is_some())
}

/// Ein Aufruf an Keeper: Konfiguration aus dem Schlüsselbund (oder `init` beim Einrichten), danach die womöglich
/// geänderte Konfiguration zurückschreiben.
fn call<T: Send + 'static>(init: Option<String>, f: impl FnOnce(&mut SecretsManager) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    // Das SDK nutzt reqwest::blocking; das darf nicht in einem tokio-Thread laufen, darum ein eigener Thread.
    std::thread::spawn(move || {
        let (storage, token) = match init {
            Some(t) if is_token(&t) => (InMemoryKeyValueStorage::new(None), t),
            Some(cfg) => (InMemoryKeyValueStorage::new(Some(cfg)), String::new()),
            None => (InMemoryKeyValueStorage::new(Some(vault::get(VAULT_ID, Kind::Password)?.ok_or("Keeper ist nicht verbunden (Einstellungen › Zugangsdaten)")?)), String::new()),
        };
        let storage = storage.map_err(|e| format!("Keeper-Konfiguration ungültig: {e}"))?;
        let mut opts = ClientOptions::new_client_options(KvStoreType::InMemory(storage));
        opts.token = token.trim().to_string();
        let mut sm = SecretsManager::new(opts).map_err(|e| format!("Keeper: {e}"))?;
        let out = f(&mut sm)?;
        if let KvStoreType::InMemory(s) = &sm.config {
            let cfg = Zeroizing::new(serde_json::to_string(&s.read_storage().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?);
            if vault::get(VAULT_ID, Kind::Password)?.as_deref() != Some(cfg.as_str()) {
                vault::set(VAULT_ID, Kind::Password, &cfg)?;
            }
        }
        Ok(out)
    })
    .join()
    .map_err(|_| "Keeper: interner Fehler".to_string())?
}

/// Einmal-Token haben die Form «REGION:…» (US:, EU:, …); alles andere ist eine Konfiguration (Base64 oder JSON).
fn is_token(s: &str) -> bool {
    s.contains(':') && !s.trim_start().starts_with('{')
}

fn all(sm: &mut SecretsManager) -> Result<Vec<Record>, String> {
    sm.get_secrets(Vec::new()).map_err(|e| format!("Keeper: {e}"))
}

/// Einmal-Token oder Konfiguration einlösen; liefert die Anzahl sichtbarer Einträge.
pub fn connect(token: String) -> Result<usize, String> {
    let t = token.trim().to_string();
    if t.is_empty() {
        return Err("Einmal-Token oder Konfiguration fehlt".into());
    }
    call(Some(t), |sm| Ok(all(sm)?.len()))
}

pub fn disconnect() -> Result<(), String> {
    CACHE.lock().unwrap().clear();
    vault::delete(VAULT_ID, Kind::Password)
}

/// Einträge mit Benutzer, Passwort oder Schlüssel, nach Titel sortiert.
pub fn items() -> Result<Vec<Item>, String> {
    let mut v: Vec<Item> = call(None, |sm| Ok(all(sm)?.iter().map(item).collect()))?;
    v.retain(|i| !i.user.is_empty() || i.has_password || i.has_key);
    v.sort_by_key(|i| i.title.to_lowercase());
    Ok(v)
}

/// Kurz gemerkte Anmeldungen: Benutzer, Passwort und Schlüssel einer Verbindung kommen so aus einem Abruf.
static CACHE: std::sync::LazyLock<Mutex<HashMap<String, (Instant, Login)>>> = std::sync::LazyLock::new(Default::default);
const KEEP: Duration = Duration::from_secs(20);

pub fn login(uid: &str) -> Result<Login, String> {
    let mut cache = CACHE.lock().unwrap();
    cache.retain(|_, (t, _)| t.elapsed() < KEEP);
    if let Some((_, l)) = cache.get(uid) {
        return Ok(l.clone());
    }
    drop(cache);
    let u = uid.to_string();
    let l = call(None, move |sm| {
        let r = sm.get_secrets(vec![u.clone()]).map_err(|e| format!("Keeper: {e}"))?;
        r.first()
            .map(|r| {
                let mut l = login_of(&r.record_dict);
                l.title = r.title.clone();
                l
            })
            .ok_or_else(|| format!("Keeper-Eintrag {u} nicht gefunden oder nicht mehr freigegeben"))
    })?;
    for s in [&l.password, &l.key].into_iter().flatten() {
        crate::diag::add_secret(s);
    }
    CACHE.lock().unwrap().insert(uid.to_string(), (Instant::now(), l.clone()));
    Ok(l)
}

/// Aktueller Einmalcode zu einer otpauth-URL.
pub fn totp_code(url: &str) -> Result<String, String> {
    keeper_secrets_manager_core::utils::get_totp_code(url).map(|c| c.get_code().to_string()).map_err(|e| format!("Einmalcode: {e}"))
}

/// Geheimnis wie aus dem Tresor (Passwort oder SSH-Schlüssel).
pub fn secret(uid: &str, kind: Kind) -> Result<Option<String>, String> {
    let l = login(uid)?;
    Ok(match kind {
        Kind::SshKey => l.key.clone(),
        _ => l.password.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn felder_aus_eintraegen() {
        let d: HashMap<String, Value> = serde_json::from_value(serde_json::json!({
            "title": "Server", "type": "sshKeys",
            "fields": [
                {"type": "login", "value": ["mike"]},
                {"type": "password", "value": ["passphrase"]},
                {"type": "keyPair", "value": [{"publicKey": "ssh-ed25519 AAA", "privateKey": "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----"}]},
                {"type": "oneTimeCode", "value": ["otpauth://totp/Sesam:mike?secret=JBSWY3DPEHPK3PXP&issuer=Sesam"]}
            ]
        }))
        .unwrap();
        let l = login_of(&d);
        assert_eq!((l.user.as_str(), l.password.as_deref()), ("mike", Some("passphrase")));
        assert!(l.key.as_deref().unwrap().ends_with("KEY-----\n"));
        let code = totp_code(l.totp.as_deref().unwrap()).unwrap();
        assert!(code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()), "{code}");
        let leer: HashMap<String, Value> = serde_json::from_value(serde_json::json!({"fields": [{"type": "password", "value": [""]}, {"type": "keyPair", "value": [{"privateKey": ""}]}]})).unwrap();
        let l = login_of(&leer);
        assert!(l.user.is_empty() && l.password.is_none() && l.key.is_none());
        assert!(login_of(&HashMap::new()).password.is_none());
        assert!(is_token("EU:abc123") && !is_token("eyJjbGllbnRJZCI6IngifQ==") && !is_token("{\"clientId\": \"x\"}"));
    }

    /// Gegen eine echte Keeper-Application (nur auf Wunsch): SESAM_TEST_KEEPER = Einmal-Token oder Base64-Konfiguration.
    #[test]
    #[ignore]
    fn echte_application() {
        let t = std::env::var("SESAM_TEST_KEEPER").expect("SESAM_TEST_KEEPER");
        println!("{} Einträge", connect(t).unwrap());
        let items = items().unwrap();
        println!("{items:?}");
        if let Some(i) = items.first() {
            assert_eq!(login(&i.uid).unwrap().user, i.user);
        }
        disconnect().unwrap();
    }
}
