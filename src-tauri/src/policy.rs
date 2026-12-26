//! Einstellungen von der IT (docs/einstellungen.md): Datei `settings.json` neben dem Ordner der verteilten Verbindungen,
//! auf iPad/iPhone die App-Konfiguration `settings`, dazu die Sesam-Verwaltung. `settings` = fest (in Sesam gesperrt),
//! `defaults` = Vorgabe, die die Person ändern kann. Sesam prüft jeden Wert gegen `KEYS`; Unbekanntes wird gemeldet.
use serde::Serialize;
use serde_json::{Map, Value};
use std::sync::Mutex;

pub const FORMAT: &str = "sesam-settings-1";

#[derive(Clone, Copy)]
pub enum Kind {
    Bool,
    Num(f64, f64),
    Choice(&'static [&'static str]),
    Text,
    /// Leer oder http(s)://…
    Url,
    /// Liste von Objekten (z. B. Terminal-Profile), unverändert weitergereicht.
    List,
    /// Liste von Zeichenfolgen (z. B. Verbindungs-IDs).
    Ids,
    /// Objekt mit Zeichenfolgen als Werten (z. B. Profil-ID → Design).
    Map,
}

/// Schlüssel, Art und wo die Oberfläche sie speichert (`sesam.app#appearance` = Feld im JSON unter `sesam.app`,
/// `sesam.trashDays` = Zeichenfolge, `app:` = in Rust).
pub const KEYS: &[(&str, Kind, &str)] = &[
    ("appearance", Kind::Choice(&["auto", "light", "dark"]), "sesam.app#appearance"),
    ("language", Kind::Choice(&["auto", "de", "en"]), "sesam.lang"),
    ("systemKeys", Kind::Choice(&["remote", "fullscreen", "local"]), "sesam.app#systemKeys"),
    ("onlineProbe", Kind::Bool, "sesam.app#onlineProbe"),
    ("confirmDisconnect", Kind::Bool, "sesam.app#confirmDisconnect"),
    ("editor", Kind::Choice(&["sesam", "system", "custom"]), "sesam.app#editor"),
    ("editorPath", Kind::Text, "sesam.app#editorPath"),
    ("trashDays", Kind::Choice(&["1", "3", "7", "14", "30"]), "sesam.trashDays"),
    ("trashMaxMb", Kind::Choice(&["100", "500", "2000", "10000"]), "sesam.trashMaxMb"),
    ("files.archiveFormat", Kind::Choice(&["zip", "tar.gz", "tar.xz", "tar.bz2", "tar.zst", "tar", "7z"]), "sesam.files#archiveFormat"),
    ("files.archiveLevel", Kind::Choice(&["fast", "normal", "best"]), "sesam.files#archiveLevel"),
    ("files.extract", Kind::Choice(&["auto", "folder", "here"]), "sesam.files#extract"),
    ("files.showFree", Kind::Bool, "sesam.files#showFree"),
    ("terminal.theme", Kind::Text, "sesam.terminal#theme"),
    ("terminal.fontSize", Kind::Num(8.0, 32.0), "sesam.terminal#fontSize"),
    ("terminal.fontFamily", Kind::Text, "sesam.terminal#fontFamily"),
    ("terminal.rightClickCopy", Kind::Bool, "sesam.terminal#rightClickCopy"),
    ("terminal.memory", Kind::Bool, "sesam.terminal#memory"),
    ("terminal.memoryDays", Kind::Choice(&["7", "30", "90", "365"]), "sesam.terminal#memoryDays"),
    ("terminal.notify", Kind::Bool, "sesam.terminal#notify"),
    ("terminal.highlight", Kind::Bool, "sesam.terminal#highlight"),
    ("terminal.highlightRules", Kind::List, "sesam.terminal#highlightRules"),
    ("terminal.snippets", Kind::List, "sesam.snippets"),
    ("terminal.record", Kind::Bool, "sesam.terminal#record"),
    ("terminal.recordDays", Kind::Choice(&["7", "30", "90", "365"]), "sesam.terminal#recordDays"),
    ("terminal.profiles", Kind::List, "sesam.terminalProfiles"),
    ("terminal.defaultProfile", Kind::Text, "sesam.terminalDefault"),
    ("terminal.profileThemes", Kind::Map, "sesam.terminalThemes"),
    ("terminal.themes", Kind::List, "sesam.itThemes"),
    ("terminal.memoryExclude", Kind::Ids, "sesam.terminal#memoryExclude"),
    ("ai.model", Kind::Text, "sesam.terminal#aiModel"),
    ("ai.url", Kind::Url, "sesam.terminal#aiUrl"),
    ("security.lockMinutes", Kind::Choice(&["0", "5", "10", "15", "30", "60"]), "sesam.app#lockMinutes"),
    ("pulse.minutes", Kind::Num(0.0, 10080.0), "sesam.features#pulseMinutes"),
    ("pulse.diskLimit", Kind::Num(50.0, 99.0), "sesam.features#pulseDisk"),
    ("pulse.notify", Kind::Bool, "sesam.features#pulseNotify"),
    ("tasks.run", Kind::Bool, "sesam.features#tasks"),
    ("tasks.list", Kind::List, "sesam.tasks"),
    ("features.containers", Kind::Bool, "sesam.features#containers"),
    ("features.ports", Kind::Bool, "sesam.features#ports"),
    ("features.assistant", Kind::Bool, "sesam.features#assistant"),
    ("assistant.read", Kind::Ids, "sesam.features#assistantRead"),
    ("features.kubernetes", Kind::Bool, "sesam.features#kubernetes"),
    ("features.telnet", Kind::Bool, "sesam.features#telnet"),
    ("features.mosh", Kind::Bool, "sesam.features#mosh"),
    ("features.serial", Kind::Bool, "sesam.features#serial"),
    ("features.share", Kind::Bool, "sesam.features#share"),
    ("features.cloud", Kind::Bool, "sesam.features#cloud"),
    ("cloud.minutes", Kind::Num(0.0, 10080.0), "sesam.features#cloudMinutes"),
    ("cloud.sources", Kind::List, "sesam.cloudSources"),
    ("updates.auto", Kind::Bool, "app:updates"),
];

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
pub struct Policy {
    /// Fest vorgegeben (gesperrt).
    pub settings: Map<String, Value>,
    /// Vorgabe, solange die Person nichts anderes gewählt hat.
    pub defaults: Map<String, Value>,
    /// Schlüssel → Speicherort für die Oberfläche (nur für gesetzte Schlüssel).
    pub stores: Map<String, Value>,
    pub sources: Vec<String>,
    pub errors: Vec<String>,
}

/// (fest, Vorgabe) aus einer Quelle; `None`: keine Einstellungen darin.
pub type Parsed = Option<(Map<String, Value>, Map<String, Value>)>;

pub static CURRENT: Mutex<Option<Policy>> = Mutex::new(None);

fn check(key: &str, v: &Value) -> Result<Value, String> {
    let (_, kind, _) = KEYS.iter().find(|(k, _, _)| *k == key).ok_or_else(|| format!("«{key}» gibt es nicht"))?;
    let bad = || format!("«{key}»: Wert {v} passt nicht");
    match kind {
        Kind::Bool => v.as_bool().map(Value::Bool).ok_or_else(bad),
        Kind::Num(lo, hi) => v.as_f64().filter(|n| n >= lo && n <= hi).map(|_| v.clone()).ok_or_else(bad),
        Kind::Choice(ok) => {
            // Zahlen wie 7 und "7" gelten gleich (Auswahllisten speichern Zeichenfolgen).
            let s = v.as_str().map(String::from).or_else(|| v.as_i64().map(|n| n.to_string())).ok_or_else(bad)?;
            ok.contains(&s.as_str()).then_some(Value::String(s)).ok_or_else(bad)
        }
        Kind::Text => v.as_str().filter(|s| s.len() <= 500).map(|_| v.clone()).ok_or_else(bad),
        Kind::Url => v.as_str().filter(|s| s.is_empty() || s.starts_with("http://") || s.starts_with("https://")).map(|_| v.clone()).ok_or_else(bad),
        Kind::List => v.as_array().filter(|a| a.iter().all(Value::is_object)).map(|_| v.clone()).ok_or_else(bad),
        Kind::Ids => v.as_array().filter(|a| a.iter().all(Value::is_string)).map(|_| v.clone()).ok_or_else(bad),
        Kind::Map => v.as_object().filter(|o| o.values().all(Value::is_string)).map(|_| v.clone()).ok_or_else(bad),
    }
}

/// `settings`/`defaults` aus einem Text: einer Einstellungsdatei oder (ohne `format`-Prüfung) der Antwort der
/// Verwaltung. `Ok(None)`: enthält keine Einstellungen.
pub fn parse(text: &str, need_format: bool) -> Result<Parsed, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("kein gültiges JSON ({e})"))?;
    if need_format {
        match v.get("format").and_then(Value::as_str) {
            Some(FORMAT) => {}
            Some(f) if f.starts_with("sesam-settings-") => return Err(format!("«{f}» ist neuer als diese Sesam-Version")),
            _ => return Err(format!("kein «format»: «{FORMAT}»")),
        }
    }
    let obj = |k: &str| v.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
    let (s, d) = (obj("settings"), obj("defaults"));
    Ok((!s.is_empty() || !d.is_empty()).then_some((s, d)))
}

/// Quellen zusammenführen: die erste nennt den Wert, spätere ergänzen nur. Ungültiges landet in `errors`.
pub fn merge(sources: Vec<(String, Result<Parsed, String>)>) -> Policy {
    let mut p = Policy::default();
    for (name, r) in sources {
        match r {
            Err(e) => p.errors.push(format!("{name}: {e}")),
            Ok(None) => {}
            Ok(Some((s, d))) => {
                p.sources.push(name.clone());
                for (fixed, map) in [(true, s), (false, d)] {
                    for (k, v) in map {
                        match check(&k, &v) {
                            Err(e) => p.errors.push(format!("{name}: {e}")),
                            Ok(v) if fixed => {
                                p.defaults.remove(&k);
                                p.settings.entry(k).or_insert(v);
                            }
                            Ok(v) if !p.settings.contains_key(&k) => {
                                p.defaults.entry(k).or_insert(v);
                            }
                            Ok(_) => {}
                        }
                    }
                }
            }
        }
    }
    for k in p.settings.keys().chain(p.defaults.keys()) {
        if let Some((_, _, store)) = KEYS.iter().find(|(key, _, _)| key == k) {
            p.stores.insert(k.clone(), Value::String(store.to_string()));
        }
    }
    p
}

/// Datei dieses Geräts: `settings.json` neben `managed/` bzw. App-Konfiguration `settings` (iPad/iPhone).
pub fn device_source() -> Option<(String, Result<Parsed, String>)> {
    #[cfg(target_os = "ios")]
    return crate::managed::app_config_value("settings").map(|t| ("Geräteverwaltung".to_string(), parse(&t, true)));
    #[allow(unreachable_code)]
    {
        let f = crate::managed::default_dir()?.parent()?.join("settings.json");
        let text = std::fs::read_to_string(&f).ok()?;
        Some((f.to_string_lossy().into_owned(), parse(&text, true)))
    }
}

/// Fester Wert der IT, sonst `None`.
pub fn fixed(key: &str) -> Option<Value> {
    CURRENT.lock().unwrap().as_ref()?.settings.get(key).cloned()
}

/// Vorgabe der IT (nur wenn nicht fest).
pub fn default(key: &str) -> Option<Value> {
    CURRENT.lock().unwrap().as_ref()?.defaults.get(key).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pruefen_und_zusammenfuehren() {
        let a = r#"{"format":"sesam-settings-1","settings":{"appearance":"dark","trashDays":3},"defaults":{"terminal.fontSize":15,"appearance":"light"}}"#;
        let b = r#"{"settings":{"appearance":"light","updates.auto":false,"gibts":1,"terminal.fontSize":99},"defaults":{"terminal.fontSize":12}}"#;
        let p = merge(vec![("Datei".into(), parse(a, true)), ("Verwaltung".into(), parse(b, false))]);
        assert_eq!(p.settings["appearance"], "dark"); // erste Quelle gewinnt
        assert_eq!(p.settings["trashDays"], "3"); // Zahl → Auswahl als Zeichenfolge
        assert_eq!(p.settings["updates.auto"], false);
        assert!(!p.defaults.contains_key("appearance")); // fest schlägt Vorgabe
        assert_eq!(p.defaults["terminal.fontSize"], 15);
        assert_eq!(p.stores["appearance"], "sesam.app#appearance");
        assert_eq!(p.errors.len(), 2, "{:?}", p.errors); // unbekannter Schlüssel, Schriftgrösse 99
        assert_eq!(p.sources, ["Datei", "Verwaltung"]);
    }

    #[test]
    fn fremde_dateien() {
        assert!(parse(r#"{"format":"sesam-connections-1"}"#, true).is_err());
        assert!(parse(r#"{"format":"sesam-settings-2","settings":{}}"#, true).unwrap_err().contains("neuer"));
        assert_eq!(parse(r#"{"format":"sesam-connections-1","connections":[]}"#, false).unwrap(), None);
        assert!(check("ai.url", &Value::from("ftp://x")).is_err());
        assert!(check("terminal.profiles", &serde_json::json!([{"id": "x"}])).is_ok());
        assert!(check("terminal.memoryExclude", &serde_json::json!(["a", "b"])).is_ok());
        assert!(check("terminal.memoryExclude", &serde_json::json!([1])).is_err());
        assert!(check("terminal.profileThemes", &serde_json::json!({"pwsh": "powershell"})).is_ok());
        assert!(check("terminal.profileThemes", &serde_json::json!({"pwsh": 1})).is_err());
        assert!(check("terminal.snippets", &serde_json::json!([{"name": "Logs", "text": "journalctl -f"}])).is_ok());
        assert!(check("terminal.snippets", &serde_json::json!(["nur Text"])).is_err());
        assert_eq!(check("security.lockMinutes", &serde_json::json!(15)).unwrap(), "15");
        assert!(check("security.lockMinutes", &serde_json::json!(7)).is_err());
    }

    /// Jeder Speicherort ist eindeutig (sonst überschreiben sich zwei Einstellungen).
    #[test]
    fn speicherorte_eindeutig() {
        let mut s: Vec<_> = KEYS.iter().map(|(_, _, st)| *st).collect();
        s.sort();
        s.dedup();
        assert_eq!(s.len(), KEYS.len());
    }
}
