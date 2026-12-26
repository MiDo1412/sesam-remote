//! Verbindungen als Datei ohne Geheimnisse (`sesam-connections-1`): exportieren, von Hand oder per Intune/MDM verteilen,
//! einlesen. Verteilte Dateien liegen in einem Ordner, den nur Administratoren beschreiben können (`sources`); Sesam
//! liest sie bei jedem Start und hält die Bibliothek gleich: neu dazu, geändert, entfernt. Welche Felder eine Datei
//! setzt, legt sie fest («managedKeys»); die übrigen (Benutzername, Zugangsdaten, Bild) bleiben dem Benutzer.
//! Aufbau und Beispiele: docs/verteilen.md.

use crate::library::{Connection, Group};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub const FORMAT: &str = "sesam-connections-1";

/// Felder, die nur auf dem Gerät gelten. Eine Datei setzt sie nie, ein Export schreibt sie nie.
const LOCAL: &[&str] = &[
    "id",
    "cloud",
    "cloudName",
    "credentialId",
    "rdpCredentialId",
    "vncCredentialId",
    "gatewayCredentialId",
    "hasPassword",
    "hasVncPassword",
    "hasRdpPassword",
    "hasGatewayPassword",
    "hasKey",
    "lastUsed",
    "updatedAt",
    "customThumb",
    "managed",
    "managedKeys",
];

/// Eine eingelesene Datei.
#[derive(Debug, Default)]
pub struct File {
    pub groups: Vec<Group>,
    /// Je Verbindung: ID und die Felder, die die Datei setzt (ohne `LOCAL`).
    pub connections: Vec<(String, Map<String, Value>)>,
}

/// Datei für `conns` schreiben: nur Felder, die vom Standard einer neuen Verbindung abweichen, ohne Gerätefelder;
/// `name`, `address` und die Ports immer, damit die Datei für sich verständlich ist.
pub fn export(conns: &[Connection], groups: &[Group]) -> Result<String, String> {
    let base = serde_json::to_value(Connection::default()).map_err(|e| e.to_string())?;
    let always = ["name", "address", "group", "vncPort", "sshPort", "rdpPort", "ftpPort"];
    let mut list = Vec::new();
    for c in conns {
        let Value::Object(v) = serde_json::to_value(c).map_err(|e| e.to_string())? else { unreachable!() };
        let mut out = Map::new();
        out.insert("id".into(), Value::String(c.id.clone()));
        for (k, x) in v {
            // Lokaler Ordner ist ein Pfad dieses Geräts; anderswo gibt es ihn nicht.
            if LOCAL.contains(&k.as_str()) || k == "sharedFolder" || (!always.contains(&k.as_str()) && base.get(&k) == Some(&x)) {
                continue;
            }
            if k == "group" && x == "" {
                continue;
            }
            out.insert(k, x);
        }
        list.push(Value::Object(out));
    }
    let used: Vec<&Group> = groups.iter().filter(|g| conns.iter().any(|c| c.group == g.name)).collect();
    serde_json::to_string_pretty(&serde_json::json!({ "format": FORMAT, "groups": used, "connections": list })).map_err(|e| e.to_string())
}

/// Erkennt die Datei am Feld `format` (andere JSON-Dateien: `Ok(None)`).
pub fn parse(text: &str, vars: &dyn Fn(&str) -> Option<String>) -> Result<Option<File>, String> {
    let Ok(Value::Object(mut root)) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else { return Ok(None) };
    match root.get("format").and_then(Value::as_str) {
        Some(FORMAT) => {}
        Some(f) if f.starts_with("sesam-connections-") => return Err(format!("Format «{f}» ist neuer als diese Version von Sesam; bitte aktualisieren")),
        _ => return Ok(None),
    }
    let groups: Vec<Group> = serde_json::from_value(root.remove("groups").unwrap_or(Value::Array(vec![]))).map_err(|e| format!("«groups»: {e}"))?;
    crate::library::validate_groups(&groups)?;
    let Some(Value::Array(items)) = root.remove("connections") else { return Err("«connections» fehlt".into()) };
    if items.len() > 5000 {
        return Err("Höchstens 5000 Verbindungen je Datei".into());
    }
    let mut connections = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        let Value::Object(mut m) = item else { return Err(format!("Eintrag {}: kein Objekt", i + 1)) };
        let name = m.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        // Ohne ID eine feste aus Name und Adresse: dieselbe Zeile ergibt bei jedem Start dieselbe Verbindung.
        let id = match m.get("id").and_then(Value::as_str) {
            Some(id) => id.to_string(),
            None => format!("m-{:016x}", fnv(&format!("{name}\n{}", m.get("address").and_then(Value::as_str).unwrap_or("")))),
        };
        m.retain(|k, _| !LOCAL.contains(&k.as_str()));
        // Nicht genannte Dienste sind aus (sonst kämen VNC 5900 und SSH 22 als Standard dazu).
        for k in ["vncPort", "sshPort", "rdpPort", "ftpPort"] {
            m.entry(k).or_insert(Value::Null);
        }
        if !m.contains_key("desktopProtocol") && m["vncPort"].is_null() && !m["rdpPort"].is_null() {
            m.insert("desktopProtocol".into(), "rdp".into());
        }
        for v in m.values_mut() {
            if let Value::String(s) = v {
                *s = expand(s, vars);
            }
        }
        if connections.iter().any(|(x, _)| *x == id) {
            return Err(format!("ID «{id}» doppelt"));
        }
        connections.push((id, m));
    }
    Ok(Some(File { groups, connections }))
}

/// `%USERNAME%`, `%USERDOMAIN%` und `%USERPRINCIPALNAME%` durch Werte dieses Benutzers ersetzen; unbekannte bleiben stehen.
pub fn expand(s: &str, vars: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        let Some(b) = rest[a + 1..].find('%') else { break };
        let key = &rest[a + 1..a + 1 + b];
        out.push_str(&rest[..a]);
        match ["USERNAME", "USERDOMAIN", "USERPRINCIPALNAME"].iter().find(|k| k.eq_ignore_ascii_case(key)).and_then(|k| vars(k)) {
            Some(v) => {
                out.push_str(&v);
                rest = &rest[a + 2 + b..];
            }
            // Kein Platzhalter: nur das «%» übernehmen, das nächste kann einen beginnen.
            None => {
                out.push('%');
                rest = &rest[a + 1..];
            }
        }
    }
    out + rest
}

/// Werte für `expand` auf diesem Gerät.
pub fn user_vars(key: &str) -> Option<String> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    match key {
        "USERNAME" => env("USERNAME").or_else(|| env("USER")),
        "USERDOMAIN" => env("USERDOMAIN"),
        "USERPRINCIPALNAME" => upn(),
        _ => None,
    }
}

/// Anmeldename als UPN (mike@firma.ch): Windows über `whoami /upn` (Entra/AD), iPad/iPhone aus der App-Konfiguration
/// (Intune: `userPrincipalName` = `{{userprincipalname}}`), sonst nicht bekannt.
fn upn() -> Option<String> {
    #[cfg(target_os = "ios")]
    return app_config_value("userPrincipalName").filter(|s| s.contains('@'));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let exe = Path::new(&std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join("whoami.exe");
        let out = std::process::Command::new(exe).arg("/upn").creation_flags(0x0800_0000).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return (out.status.success() && s.contains('@')).then_some(s);
    }
    #[allow(unreachable_code)]
    None
}

pub fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Was `apply` getan hat.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub added: usize,
    pub updated: usize,
    /// Entfernte IDs (ihre Geheimnisse im Schlüsselbund löschen).
    pub removed: Vec<String>,
    /// Einträge, die nicht passten, mit Grund.
    pub errors: Vec<String>,
}

/// Quellen auf die Bibliothek anwenden. `sources`: (Name, Inhalt oder Lesefehler). Eine Quelle mit Fehler lässt ihre
/// Verbindungen stehen, wie sie sind (lieber veraltet als weg); eine Quelle, die es nicht mehr gibt, nimmt ihre mit.
pub fn apply(items: &mut Vec<Connection>, groups: &mut Vec<Group>, sources: &[(String, Result<File, String>)]) -> Outcome {
    let mut o = Outcome::default();
    let mut wanted = std::collections::HashSet::new();
    for (src, file) in sources {
        let f = match file {
            Ok(f) => f,
            Err(e) => {
                o.errors.push(format!("{src}: {e}"));
                wanted.extend(items.iter().filter(|c| c.managed == *src).map(|c| c.id.clone()));
                continue;
            }
        };
        for g in &f.groups {
            if !groups.iter().any(|x| x.name == g.name) {
                groups.push(g.clone());
            }
        }
        for (id, fields) in &f.connections {
            if !wanted.insert(id.clone()) {
                o.errors.push(format!("{src}: ID «{id}» steht schon in einer anderen Quelle"));
                continue;
            }
            let old = items.iter().find(|c| c.id == *id);
            let mut v = serde_json::to_value(old.cloned().unwrap_or_default()).unwrap_or_default();
            // Felder, die die Quelle früher gesetzt hat und jetzt nicht mehr, gehen auf den Standard zurück.
            let base = serde_json::to_value(Connection::default()).unwrap_or_default();
            for k in old.map(|c| c.managed_keys.clone()).unwrap_or_default() {
                if !fields.contains_key(&k)
                    && let Some(b) = base.get(&k)
                {
                    v[&k] = b.clone();
                }
            }
            for (k, x) in fields {
                v[k] = x.clone();
            }
            v["id"] = Value::String(id.clone());
            v["managed"] = Value::String(src.clone());
            let mut keys: Vec<String> = fields.keys().cloned().collect();
            keys.sort();
            v["managedKeys"] = serde_json::json!(keys);
            let c = match serde_json::from_value::<Connection>(v).map_err(|e| e.to_string()).and_then(|c| c.validate().map(|_| c)) {
                Ok(c) => c,
                Err(e) => {
                    let name = fields.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or(id);
                    o.errors.push(format!("{src}: «{name}»: {e}"));
                    // Ungültig: eine schon vorhandene Fassung bleibt.
                    continue;
                }
            };
            match old {
                None => o.added += 1,
                Some(x) if *x != c => o.updated += 1,
                _ => {}
            }
            crate::library::upsert(items, c);
        }
    }
    let before: Vec<String> = items.iter().map(|c| c.id.clone()).collect();
    items.retain(|c| c.managed.is_empty() || wanted.contains(&c.id));
    o.removed = before.into_iter().filter(|id| !items.iter().any(|c| c.id == *id)).collect();
    // Sprungserver, die es nicht (mehr) gibt, lösen.
    let ids: std::collections::HashSet<String> = items.iter().map(|c| c.id.clone()).collect();
    for c in items.iter_mut().filter(|c| !c.managed.is_empty() && !c.jump_host.is_empty() && !ids.contains(&c.jump_host)) {
        c.jump_host.clear();
    }
    o
}

/// Für «Importieren …»: Vorschläge wie aus einer SSH-Konfiguration. Agent-Weiterleitung, KI-Befehle und lokaler Ordner kommen aus
/// einer fremden Datei nie mit (wie bei der Sicherung, security-review-2026-11-11 S-08); gespeichert wird in der Oberfläche.
pub fn suggestions(f: &File) -> Result<Vec<crate::import::Found>, String> {
    let mut out = Vec::new();
    for (id, fields) in &f.connections {
        let mut v = serde_json::to_value(Connection::default()).map_err(|e| e.to_string())?;
        for (k, x) in fields {
            v[k] = x.clone();
        }
        v["id"] = Value::String(id.clone());
        let mut c: Connection = serde_json::from_value(v).map_err(|e| format!("«{id}»: {e}"))?;
        c.validate().map_err(|e| format!("«{}»: {e}", c.name))?;
        c.agent_forward = false;
        c.shared_folder.clear();
        // Alle Laufwerke und Smartcards gibt eine fremde Datei nie frei (wie den lokalen Ordner).
        c.rdp_drives = false;
        c.rdp_smartcard = false;
        // KI-Befehle über MCP gibt nur der Benutzer selbst frei, nie eine fremde Datei.
        c.ai_commands = false;
        // Befehle, die Sesam beim Verbinden tippt, nur aus eigener Hand oder von der IT (verteilte Dateien), nie aus einem Import.
        c.startup_command.clear();
        let jump = f.connections.iter().find(|(i, _)| *i == c.jump_host).and_then(|(_, m)| m.get("name")?.as_str()).unwrap_or("").to_string();
        out.push(crate::import::Found { connection: c, jump, key_file: String::new() });
    }
    Ok(out)
}

/// Beim Speichern einer verwalteten Verbindung: Felder der Quelle bleiben, wie sie sind.
pub fn keep_locked(new: &mut Connection, old: &Connection) -> Result<(), String> {
    if old.managed.is_empty() {
        return Ok(());
    }
    let (mut n, o) = (serde_json::to_value(&*new).map_err(|e| e.to_string())?, serde_json::to_value(old).map_err(|e| e.to_string())?);
    for k in old.managed_keys.iter().map(String::as_str).chain(["managed", "managedKeys"]) {
        n[k] = o[k].clone();
    }
    *new = serde_json::from_value(n).map_err(|e| e.to_string())?;
    Ok(())
}

/// Ordner für verteilte Dateien: nur mit Administratorrechten beschreibbar.
pub fn default_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Sesam Remote").join("managed"))
    } else if cfg!(target_os = "macos") {
        Some(PathBuf::from("/Library/Application Support/Sesam Remote/managed"))
    } else if cfg!(target_os = "linux") {
        Some(PathBuf::from("/etc/sesam-remote/managed"))
    } else {
        None
    }
}

/// Windows: Pfad aus der Richtlinie `HKLM\Software\Policies\Sesam Remote` › `ManagedConnections` (REG_SZ, Datei oder
/// Ordner, auch `\\server\freigabe\…`). Ersetzt den Standardordner.
fn policy_path() -> Option<PathBuf> {
    policy_value("ManagedConnections").map(PathBuf::from)
}

/// Zeichenfolge aus `HKLM\Software\Policies\Sesam Remote` (nur Administratoren können sie setzen); sonst `None`.
pub fn policy_value(name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let reg = Path::new(&std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join("reg.exe");
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new(reg)
            .args(["query", r"HKLM\Software\Policies\Sesam Remote", "/v", name])
            .creation_flags(0x0800_0000)
            .output()
            .ok()?;
        return parse_reg_sz(&String::from_utf8_lossy(&out.stdout), name);
    }
    #[allow(unreachable_code)]
    {
        let _ = name;
        None
    }
}

/// Wert aus einer `reg query`-Ausgabe (REG_SZ oder REG_EXPAND_SZ, Umgebungsvariablen aufgelöst).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_reg_sz(out: &str, name: &str) -> Option<String> {
    let line = out.lines().find(|l| l.trim_start().to_ascii_lowercase().starts_with(&name.to_ascii_lowercase()))?;
    let i = line.find("REG_").map(|i| i + line[i..].find(char::is_whitespace).unwrap_or(0))?;
    let v = line[i..].trim();
    let v = v.split('%').enumerate().map(|(n, p)| if n % 2 == 1 { std::env::var(p).unwrap_or_else(|_| format!("%{p}%")) } else { p.to_string() }).collect::<String>();
    (!v.is_empty()).then_some(v)
}

/// iPad/iPhone: App-Konfiguration aus der Geräteverwaltung (Intune «App-Konfigurationsrichtlinie»). Apple legt sie
/// unter `com.apple.configuration.managed` in die NSUserDefaults der App; nur die Verwaltung kann sie setzen.
/// Schlüssel `connections`: Inhalt einer exportierten Datei als Zeichenfolge; `managerUrl` usw.: manager.rs.
#[cfg(target_os = "ios")]
pub fn app_config_value(key: &str) -> Option<String> {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::NSString;
    unsafe {
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let dict: Option<Retained<AnyObject>> = msg_send![defaults, dictionaryForKey: &*NSString::from_str("com.apple.configuration.managed")];
        let v: Option<Retained<AnyObject>> = msg_send![&*dict?, objectForKey: &*NSString::from_str(key)];
        let v = v?;
        let is_string: bool = msg_send![&*v, isKindOfClass: class!(NSString)];
        if !is_string {
            return None;
        }
        let s: *const NSString = (&*v as *const AnyObject).cast();
        Some((*s).to_string())
    }
}

/// Alle Quellen dieses Geräts: Datei/Ordner (`location`) bzw. auf iPad/iPhone die App-Konfiguration («Geräteverwaltung»).
pub fn device_sources() -> Vec<(String, Result<File, String>)> {
    #[cfg(target_os = "ios")]
    return app_config_value("connections")
        .map(|t| ("Geräteverwaltung".to_string(), parse(&t, &user_vars).and_then(|f| f.ok_or_else(|| format!("kein «format»: «{FORMAT}»")))))
        .into_iter()
        .collect();
    #[allow(unreachable_code)]
    location().as_deref().map(read_sources).unwrap_or_default()
}

/// Wo gesucht wird: Richtlinie oder Standardordner.
pub fn location() -> Option<PathBuf> {
    policy_path().or_else(default_dir)
}

/// Alle Quellen lesen: eine Datei oder jede `*.json` eines Ordners (alphabetisch). Gibt es den Ort nicht, keine.
pub fn read_sources(at: &Path) -> Vec<(String, Result<File, String>)> {
    let files: Vec<PathBuf> = if at.is_dir() {
        let mut v: Vec<PathBuf> = std::fs::read_dir(at)
            .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))).collect())
            .unwrap_or_default();
        v.sort();
        v
    } else if at.is_file() {
        vec![at.to_path_buf()]
    } else {
        return Vec::new();
    };
    files
        .into_iter()
        .map(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let r = std::fs::read(&p)
                .map_err(|e| e.to_string())
                .and_then(|b| if b.len() > 8 << 20 { Err("grösser als 8 MB".into()) } else { Ok(String::from_utf8_lossy(&b).into_owned()) })
                .and_then(|t| parse(&t, &user_vars)?.ok_or_else(|| format!("kein «format»: «{FORMAT}»")));
            (name, r)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(id: &str, name: &str) -> Connection {
        Connection { id: id.into(), name: name.into(), address: format!("{name}.example"), ..Default::default() }
    }
    fn file(json: &str) -> File {
        parse(json, &|k| (k == "USERNAME").then(|| "anna".to_string())).unwrap().unwrap()
    }

    #[test]
    fn export_und_wieder_einlesen() {
        let mut a = conn("a1", "Server");
        a.group = "Büro".into();
        a.credential_id = Some("geheim".into());
        a.has_password = true;
        a.shared_folder = "/Users/x".into();
        a.ssh_keepalive = 30;
        let text = export(&[a], &[Group { name: "Büro".into(), color: "blue".into() }, Group { name: "Leer".into(), color: "".into() }]).unwrap();
        assert!(!text.contains("credentialId") && !text.contains("hasPassword") && !text.contains("/Users/x"), "{text}");
        assert!(!text.contains("Leer"), "nur benutzte Gruppen");
        let f = file(&text);
        assert_eq!(f.groups.len(), 1);
        let (id, m) = &f.connections[0];
        assert_eq!(id, "a1");
        assert_eq!(m["sshKeepalive"], 30);
        assert!(!m.contains_key("playAudio"), "Standardwerte bleiben weg");
    }

    #[test]
    fn fremde_und_neuere_dateien() {
        assert!(parse("{\"a\":1}", &user_vars).unwrap().is_none());
        assert!(parse("Host x", &user_vars).unwrap().is_none());
        assert!(parse("{\"format\":\"sesam-connections-9\",\"connections\":[]}", &user_vars).is_err());
        assert!(parse("{\"format\":\"sesam-connections-1\",\"connections\":[{\"id\":\"a\"},{\"id\":\"a\"}]}", &user_vars).is_err(), "doppelte ID");
    }

    #[test]
    fn platzhalter() {
        let v = |k: &str| match k {
            "USERNAME" => Some("anna".to_string()),
            _ => None,
        };
        assert_eq!(expand("%username%@firma", &v), "anna@firma");
        assert_eq!(expand("100% %USERDOMAIN%\\%USERNAME%", &v), "100% %USERDOMAIN%\\anna");
        assert_eq!(expand("%", &v), "%");
    }

    #[test]
    fn verteilen_aendern_entfernen() {
        let json = r#"{"format":"sesam-connections-1","groups":[{"name":"IT","color":"green"}],"connections":[
            {"name":"Druckserver","address":"print.firma.local","group":"IT"},
            {"id":"rdp-1","name":"Terminalserver","address":"ts.firma.local","rdpPort":3389,"rdpUser":"%USERNAME%","credentialId":"x"}]}"#;
        let mut items = vec![conn("eigen", "Meins")];
        let mut groups = vec![];
        let o = apply(&mut items, &mut groups, &[("firma.json".into(), Ok(file(json)))]);
        assert_eq!((o.added, o.updated, o.errors.len()), (2, 0, 0), "{o:?}");
        assert_eq!(groups[0].name, "IT");
        let ts = items.iter().find(|c| c.id == "rdp-1").unwrap();
        assert_eq!(ts.rdp_user, "anna");
        assert_eq!(ts.credential_id, None, "Zuweisungen setzt nur der Benutzer");
        assert_eq!(ts.managed, "firma.json");
        assert!(ts.managed_keys.contains(&"rdpUser".to_string()) && !ts.managed_keys.contains(&"user".to_string()));
        let gen_id = items.iter().find(|c| c.name == "Druckserver").unwrap().id.clone();

        // Der Benutzer weist Zugangsdaten zu und setzt einen SSH-Benutzer: bleibt beim nächsten Start.
        let i = items.iter().position(|c| c.id == "rdp-1").unwrap();
        items[i].credential_id = Some("c1".into());
        items[i].user = "anna.admin".into();
        let o = apply(&mut items, &mut groups, &[("firma.json".into(), Ok(file(json)))]);
        assert_eq!((o.added, o.updated), (0, 0));
        assert_eq!(items[i].credential_id.as_deref(), Some("c1"));
        assert_eq!(items[i].user, "anna.admin");
        assert_eq!(items.iter().find(|c| c.name == "Druckserver").unwrap().id, gen_id, "feste ID ohne Angabe");

        // Datei kaputt: alles bleibt. Datei weg: verwaltete weg, eigene bleiben.
        let o = apply(&mut items, &mut groups, &[("firma.json".into(), Err("kaputt".into()))]);
        assert_eq!((items.len(), o.errors.len()), (3, 1));
        let o = apply(&mut items, &mut groups, &[]);
        assert_eq!(o.removed.len(), 2);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "eigen");
    }

    #[test]
    fn ungueltiges_bleibt_draussen_feld_zurueck_auf_standard() {
        let mut items = vec![];
        let mut groups = vec![];
        let a = r#"{"format":"sesam-connections-1","connections":[{"id":"s","name":"S","address":"s","sshKeepalive":30},{"id":"b","name":"","address":"x"}]}"#;
        let o = apply(&mut items, &mut groups, &[("a.json".into(), Ok(file(a)))]);
        assert_eq!((o.added, o.errors.len()), (1, 1), "ohne Name nicht übernommen");
        let b = r#"{"format":"sesam-connections-1","connections":[{"id":"s","name":"S","address":"s"}]}"#;
        let o = apply(&mut items, &mut groups, &[("a.json".into(), Ok(file(b)))]);
        assert_eq!(o.updated, 1);
        assert_eq!(items[0].ssh_keepalive, 0);
    }

    #[test]
    fn gesperrte_felder_beim_speichern() {
        let mut old = conn("x", "Alt");
        old.managed = "f.json".into();
        old.managed_keys = vec!["name".into()];
        let mut new = conn("x", "Neu");
        new.user = "ich".into();
        new.managed.clear();
        keep_locked(&mut new, &old).unwrap();
        assert_eq!((new.name.as_str(), new.user.as_str(), new.managed.as_str()), ("Alt", "ich", "f.json"));
    }

    #[test]
    fn registry_wert() {
        let out = "\r\nHKEY_LOCAL_MACHINE\\Software\\Policies\\Sesam Remote\r\n    ManagedConnections    REG_SZ    \\\\srv\\it\\sesam verbindungen.json\r\n";
        assert_eq!(parse_reg_sz(out, "ManagedConnections").as_deref(), Some("\\\\srv\\it\\sesam verbindungen.json"));
        assert_eq!(parse_reg_sz("FEHLER", "ManagedConnections"), None);
    }

    #[test]
    fn ordner_lesen() {
        let d = std::env::temp_dir().join(format!("sesam-managed-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("b.json"), r#"{"format":"sesam-connections-1","connections":[]}"#).unwrap();
        std::fs::write(d.join("a.json"), "{}").unwrap();
        std::fs::write(d.join("liesmich.txt"), "x").unwrap();
        let s = read_sources(&d);
        assert_eq!(s.iter().map(|(n, r)| (n.as_str(), r.is_ok())).collect::<Vec<_>>(), [("a.json", false), ("b.json", true)]);
        assert!(read_sources(&d.join("fehlt")).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
