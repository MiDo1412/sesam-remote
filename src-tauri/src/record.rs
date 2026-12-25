//! Shell-Aufzeichnung im asciicast-Format v2 (wie asciinema): eine Datei je Sitzung im Ordner `recordings` neben der
//! Bibliothek. Die Oberfläche schickt Kopf und Ereignisse als fertige JSON-Zeilen; hier nur Dateiname, Grösse und
//! Aufbewahrung. Abspielen in Sesam (src/player.ts) oder mit jedem asciinema-Player.
use std::path::{Path, PathBuf};

/// Höchstens so gross wird eine Aufzeichnung; danach schreibt Sesam nichts mehr dazu (eine Shell mit `yes` füllt sonst die Platte).
pub const MAX_BYTES: u64 = 200 * 1024 * 1024;

pub fn dir(library: &Path) -> PathBuf {
    library.with_file_name("recordings")
}

/// Nur eigene Namen: `<Zeit>-<Verbindung>.cast`, keine Pfade.
pub fn valid_name(n: &str) -> bool {
    n.ends_with(".cast") && n.len() <= 160 && !n.starts_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

pub fn append(dir: &Path, name: &str, lines: &str) -> Result<bool, String> {
    use std::io::Write;
    if !valid_name(name) {
        return Err("Ungültiger Name der Aufzeichnung".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let f = dir.join(name);
    if f.metadata().map(|m| m.len()).unwrap_or(0) + lines.len() as u64 > MAX_BYTES {
        return Ok(false);
    }
    let mut o = std::fs::OpenOptions::new().create(true).append(true).open(&f).map_err(|e| e.to_string())?;
    o.write_all(lines.as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

#[derive(serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub size: u64,
    /// Millisekunden seit 1970
    pub modified: i64,
    /// Titel aus dem Kopf der Datei (Name der Verbindung)
    pub title: String,
}

pub fn list(dir: &Path) -> Vec<Entry> {
    let mut v: Vec<Entry> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let m = e.metadata().ok()?;
            if !valid_name(&name) || !m.is_file() {
                return None;
            }
            let modified = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
            Some(Entry { title: title(&e.path()), name, size: m.len(), modified })
        })
        .collect();
    v.sort_by(|a, b| b.modified.cmp(&a.modified));
    v
}

fn title(f: &Path) -> String {
    use std::io::{BufRead, Read};
    let Ok(file) = std::fs::File::open(f) else { return String::new() };
    let mut head = String::new();
    // Nur die erste Zeile, höchstens 64 KB: eine kaputte Datei soll nicht ganz eingelesen werden.
    let _ = std::io::BufReader::new(file.take(64 * 1024)).read_line(&mut head);
    serde_json::from_str::<serde_json::Value>(&head).ok().and_then(|v| v["title"].as_str().map(String::from)).unwrap_or_default()
}

pub fn read(dir: &Path, name: &str) -> Result<String, String> {
    if !valid_name(name) {
        return Err("Ungültiger Name der Aufzeichnung".into());
    }
    std::fs::read_to_string(dir.join(name)).map_err(|e| e.to_string())
}

pub fn delete(dir: &Path, name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("Ungültiger Name der Aufzeichnung".into());
    }
    std::fs::remove_file(dir.join(name)).map_err(|e| e.to_string())
}

/// Aufzeichnungen löschen, die älter als `days` Tage sind.
pub fn prune(dir: &Path, days: u64) {
    let limit = std::time::SystemTime::now() - std::time::Duration::from_secs(days.max(1) * 86_400);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < limit);
        if old && valid_name(&e.file_name().to_string_lossy()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schreiben_lesen_loeschen() {
        let d = std::env::temp_dir().join(format!("sesam-rec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let n = "20261226-1200-web.cast";
        assert!(append(&d, n, "{\"version\":2,\"width\":80,\"height\":24,\"title\":\"Web\"}\n").unwrap());
        assert!(append(&d, n, "[0.5,\"o\",\"hallo\"]\n").unwrap());
        let l = list(&d);
        assert_eq!((l.len(), l[0].title.as_str()), (1, "Web"));
        assert!(read(&d, n).unwrap().ends_with("\"hallo\"]\n"));
        assert!(append(&d, "../x.cast", "").is_err());
        assert!(read(&d, "a/b.cast").is_err());
        assert!(!valid_name(".cast") && !valid_name("x.txt"));
        prune(&d, 1);
        assert_eq!(list(&d).len(), 1, "frisch bleibt");
        delete(&d, n).unwrap();
        assert!(list(&d).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
