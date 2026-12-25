//! Was ein Gerät bekommt: alle Pakete, die auf «alle», seinen Benutzer oder eine seiner Gruppen zeigen,
//! zu einer Datei zusammengeführt und mit dem Schlüssel des Dienstes signiert (Sesam prüft das in src-tauri/src/manager.rs).

use crate::store::Package;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};

pub const FORMAT: &str = "sesam-connections-1";

/// Inhalt eines Pakets prüfen, bevor er gespeichert wird: Format, Liste, IDs nicht doppelt.
pub fn check_content(v: &Value) -> Result<(), String> {
    if v.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(format!("Kein «format»: «{FORMAT}» (in Sesam: Ablage › Exportieren …)"));
    }
    let list = v.get("connections").and_then(Value::as_array).ok_or("«connections» fehlt")?;
    let mut ids = std::collections::HashSet::new();
    for (i, c) in list.iter().enumerate() {
        let o = c.as_object().ok_or(format!("Eintrag {}: kein Objekt", i + 1))?;
        if o.get("name").and_then(Value::as_str).is_none_or(|n| n.trim().is_empty()) {
            return Err(format!("Eintrag {}: Name fehlt", i + 1));
        }
        if let Some(id) = o.get("id").and_then(Value::as_str)
            && !ids.insert(id)
        {
            return Err(format!("ID «{id}» doppelt"));
        }
    }
    Ok(())
}

/// Trifft ein Ziel diesen Benutzer?
pub fn matches(target: &str, user: &str, groups: &[String]) -> bool {
    match target.split_once(':') {
        _ if target == "all" => true,
        Some(("user", u)) => !user.is_empty() && u.eq_ignore_ascii_case(user),
        Some(("group", g)) => groups.iter().any(|x| x.eq_ignore_ascii_case(g)),
        _ => false,
    }
}

/// Pakete für diesen Benutzer zu einer Datei zusammenführen. Doppelte IDs: das erste Paket (nach Name) gewinnt.
/// Gibt die Datei und die Namen der verwendeten Pakete zurück.
pub fn merge(packages: &[Package], user: &str, groups: &[String]) -> (Value, Vec<String>) {
    let (mut conns, mut grps, mut used) = (Vec::<Value>::new(), Vec::<Value>::new(), Vec::new());
    for p in packages.iter().filter(|p| p.targets.iter().any(|t| matches(t, user, groups))) {
        used.push(p.name.clone());
        for c in p.content.get("connections").and_then(Value::as_array).into_iter().flatten() {
            let id = c.get("id").and_then(Value::as_str);
            if id.is_none() || !conns.iter().any(|x| x.get("id").and_then(Value::as_str) == id) {
                conns.push(c.clone());
            }
        }
        for g in p.content.get("groups").and_then(Value::as_array).into_iter().flatten() {
            if !grps.iter().any(|x| x.get("name") == g.get("name")) {
                grps.push(g.clone());
            }
        }
    }
    (json!({ "format": FORMAT, "groups": grps, "connections": conns }), used)
}

/// Signierschlüssel aus `path` laden oder beim ersten Start erzeugen (PKCS#8, nur für den Dienst lesbar).
/// Datei nur für den Dienst lesbar (Unix 0600).
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn load_key(path: &std::path::Path) -> Result<Ed25519KeyPair, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let pk = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).map_err(|_| "Schlüssel erzeugen fehlgeschlagen")?;
            write_private(path, pk.as_ref()).map_err(|e| format!("{}: {e}", path.display()))?;
            pk.as_ref().to_vec()
        }
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| format!("{}: kein gültiger Schlüssel", path.display()))
}

pub fn public_key(k: &Ed25519KeyPair) -> String {
    B64.encode(k.public_key().as_ref())
}

/// Antwort für Sesam: `{payload, signature}` (Base64), Signatur über die Bytes von `payload`.
pub fn sign(k: &Ed25519KeyPair, file: &Value) -> Value {
    let bytes = file.to_string().into_bytes();
    json!({ "payload": B64.encode(&bytes), "signature": B64.encode(k.sign(&bytes).as_ref()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(name: &str, targets: &[&str], conns: Value) -> Package {
        Package { id: 0, name: name.into(), content: json!({"format": FORMAT, "groups": [{"name":"G","color":""}], "connections": conns}), targets: targets.iter().map(|s| s.to_string()).collect(), updated: 0 }
    }

    #[test]
    fn ziele() {
        assert!(matches("all", "", &[]));
        assert!(matches("user:Anna@Firma.ch", "anna@firma.ch", &[]));
        assert!(!matches("user:anna@firma.ch", "", &[]));
        assert!(matches("group:AB-1", "x", &["ab-1".into()]));
        assert!(!matches("group:ab-1", "x", &[]));
        assert!(!matches("irgendwas", "x", &[]));
    }

    #[test]
    fn zusammenfuehren() {
        let ps = [
            pkg("A", &["all"], json!([{"id":"s1","name":"Eins"}])),
            pkg("B", &["group:g1"], json!([{"id":"s1","name":"Doppelt"},{"id":"s2","name":"Zwei"}])),
            pkg("C", &["user:bob@x"], json!([{"id":"s3","name":"Drei"}])),
        ];
        let (f, used) = merge(&ps, "anna@x", &["g1".into()]);
        assert_eq!(used, ["A", "B"]);
        let names: Vec<_> = f["connections"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Eins", "Zwei"]);
        assert_eq!(f["groups"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn inhalt_pruefen() {
        assert!(check_content(&json!({"format": FORMAT, "connections": [{"id":"a","name":"A"}]})).is_ok());
        assert!(check_content(&json!({"connections": []})).is_err());
        assert!(check_content(&json!({"format": FORMAT, "connections": [{"id":"a","name":"A"},{"id":"a","name":"B"}]})).is_err());
        assert!(check_content(&json!({"format": FORMAT, "connections": [{"name":""}]})).is_err());
    }

    #[test]
    fn signieren_und_pruefen() {
        let dir = std::env::temp_dir().join(format!("sesam-mgr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let k = load_key(&dir.join("signing.key")).unwrap();
        assert_eq!(public_key(&load_key(&dir.join("signing.key")).unwrap()), public_key(&k), "bleibt beim zweiten Start");
        let s = sign(&k, &json!({"format": FORMAT, "connections": []}));
        let payload = B64.decode(s["payload"].as_str().unwrap()).unwrap();
        let sig = B64.decode(s["signature"].as_str().unwrap()).unwrap();
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, B64.decode(public_key(&k)).unwrap()).verify(&payload, &sig).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
