//! Shell-Gedächtnis: Ausgaben der Shells lokal, verschlüsselt (AES-256-GCM, Schlüssel im Schlüsselbund), eine
//! Datei je Tag, jede Zeile ein Eintrag. Durchsuchen entschlüsselt alles (für Tage bis Wochen an Text reicht das).

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// Unix-Zeit in Millisekunden
    pub t: i64,
    /// Verbindungs-ID und Name zum Zeitpunkt der Aufnahme
    pub c: String,
    pub n: String,
    pub x: String,
}

fn cipher(key: &[u8; 32]) -> Aes256Gcm {
    Aes256Gcm::new_from_slice(key).expect("32 Bytes")
}

pub fn append(dir: &Path, key: &[u8; 32], e: &Entry) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let day = chrono::DateTime::from_timestamp_millis(e.t).unwrap_or_default().with_timezone(&chrono::Local).format("%Y-%m-%d");
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let plain = serde_json::to_vec(e).map_err(|e| e.to_string())?;
    let ct = cipher(key).encrypt(Nonce::from_slice(&nonce), plain.as_slice()).map_err(|_| "Verschlüsseln fehlgeschlagen")?;
    let mut line = nonce.to_vec();
    line.extend(ct);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(format!("{day}.log"))).map_err(|e| e.to_string())?;
    writeln!(f, "{}", B64.encode(line)).map_err(|e| e.to_string())
}

/// Treffer, neueste zuerst: alle Wörter von `query` kommen vor (Gross/Klein egal); leere Suche = die neuesten.
pub fn search(dir: &Path, key: &[u8; 32], query: &str, limit: usize) -> Result<Vec<Entry>, String> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    let mut files: Vec<_> = match std::fs::read_dir(dir) {
        Ok(r) => r.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "log")).collect(),
        Err(_) => return Ok(Vec::new()),
    };
    files.sort();
    let c = cipher(key);
    let mut out = Vec::new();
    for f in files.iter().rev() {
        let text = std::fs::read_to_string(f).map_err(|e| e.to_string())?;
        let mut day: Vec<Entry> = text
            .lines()
            .filter_map(|l| B64.decode(l.trim()).ok())
            .filter(|b| b.len() > 12)
            .filter_map(|b| c.decrypt(Nonce::from_slice(&b[..12]), &b[12..]).ok())
            .filter_map(|p| serde_json::from_slice::<Entry>(&p).ok())
            .filter(|e| {
                let hay = format!("{} {}", e.n, e.x).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .collect();
        day.reverse();
        out.extend(day);
        if out.len() >= limit {
            out.truncate(limit);
            break;
        }
    }
    Ok(out)
}

/// Tage älter als `days` löschen.
pub fn prune(dir: &Path, days: i64) {
    let cut = (chrono::Local::now() - chrono::Duration::days(days)).format("%Y-%m-%d.log").to_string();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(".log") && name.len() == cut.len() && name < cut {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Steuersequenzen (Farben, Cursor, Titel) entfernen und Wagenrücklauf-Überschreibungen auflösen.
pub fn plain(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut it = raw.chars().peekable();
    while let Some(ch) = it.next() {
        match ch {
            '\x1b' => match it.next() {
                Some('[') => {
                    while let Some(c) = it.next() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') | Some('P') | Some('_') | Some('^') => {
                    // OSC/DCS bis BEL oder ESC \
                    while let Some(c) = it.next() {
                        if c == '\x07' || (c == '\x1b' && it.peek() == Some(&'\\')) {
                            if c == '\x1b' {
                                it.next();
                            }
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' if it.peek() == Some(&'\n') => {}
            '\r' => {
                // Zeile wird überschrieben (Fortschrittsbalken): bisherige Zeile verwerfen
                let start = out.rfind('\n').map_or(0, |i| i + 1);
                out.truncate(start);
            }
            '\x08' => {
                out.pop();
            }
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steuerzeichen_weg() {
        assert_eq!(plain("\x1b[1;32mok\x1b[0m\r\n\x1b]0;titel\x07a 10%\rb 100%\r\nx\x08y"), "ok\nb 100%\ny");
    }

    #[test]
    fn hin_und_zurueck() {
        let dir = std::env::temp_dir().join(format!("sesam-mem-{}", std::process::id()));
        let key = [7u8; 32];
        let now = chrono::Utc::now().timestamp_millis();
        append(&dir, &key, &Entry { t: now - 1000, c: "a".into(), n: "AZ-03".into(), x: "docker ps\nkomodo-core".into() }).unwrap();
        append(&dir, &key, &Entry { t: now, c: "b".into(), n: "NAS".into(), x: "df -h".into() }).unwrap();
        let hits = search(&dir, &key, "az-03 KOMODO", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(search(&dir, &key, "", 10).unwrap()[0].n, "NAS");
        assert!(search(&dir, &[8u8; 32], "", 10).unwrap().is_empty(), "falscher Schlüssel liest nichts");
        // Datei enthält keinen Klartext
        let raw: String = std::fs::read_dir(&dir).unwrap().flatten().map(|e| std::fs::read_to_string(e.path()).unwrap()).collect();
        assert!(!raw.contains("komodo"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
