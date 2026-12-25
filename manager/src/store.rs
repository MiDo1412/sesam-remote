//! Ablage in SQLite: Pakete (Verbindungen und Einstellungen plus Zuweisungen) mit Verlauf, Geräte, die sich gemeldet
//! haben, und das Protokoll aller Änderungen.

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

pub struct Store(Mutex<Connection>);

/// Ein Paket: Inhalt im Format `sesam-connections-1`, verteilt an die Ziele in `targets`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Package {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Die Datei, wie Sesam sie exportiert, optional mit `settings`/`defaults` (docs/einstellungen.md).
    pub content: serde_json::Value,
    /// `all`, `group:<Entra-Objekt-ID>` oder `user:<UPN>`.
    pub targets: Vec<String>,
    #[serde(default)]
    pub updated: i64,
    #[serde(default)]
    pub updated_by: String,
}

/// Frühere Fassung eines Pakets.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Version {
    pub id: i64,
    pub name: String,
    pub content: serde_json::Value,
    pub targets: Vec<String>,
    pub saved: i64,
    pub saved_by: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Event {
    pub at: i64,
    pub who: String,
    pub action: String,
    pub detail: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub user: String,
    pub host: String,
    pub os: String,
    pub version: String,
    pub last_seen: i64,
    /// Namen der Pakete, die das Gerät zuletzt bekam.
    pub packages: Vec<String>,
    pub connections: i64,
    /// Fehler, die Sesam bei der letzten Abfrage meldete (falscher Schlüssel, ungültige Einträge …).
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub first_seen: i64,
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Store {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        let c = Connection::open(path).map_err(|e| e.to_string())?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS packages (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, content TEXT NOT NULL, targets TEXT NOT NULL, updated INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS devices (id TEXT PRIMARY KEY, user TEXT NOT NULL, host TEXT NOT NULL, os TEXT NOT NULL, version TEXT NOT NULL, last_seen INTEGER NOT NULL, packages TEXT NOT NULL, connections INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS versions (id INTEGER PRIMARY KEY, package INTEGER NOT NULL, name TEXT NOT NULL, content TEXT NOT NULL, targets TEXT NOT NULL, saved INTEGER NOT NULL, saved_by TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS events (id INTEGER PRIMARY KEY, at INTEGER NOT NULL, who TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL);",
        )
        .map_err(|e| e.to_string())?;
        // Spalten späterer Versionen; gibt es sie schon, meldet SQLite «duplicate column», das ist hier gewollt.
        for sql in [
            "ALTER TABLE packages ADD COLUMN description TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE packages ADD COLUMN updated_by TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE devices ADD COLUMN errors TEXT NOT NULL DEFAULT '[]'",
            "ALTER TABLE devices ADD COLUMN first_seen INTEGER NOT NULL DEFAULT 0",
        ] {
            if let Err(e) = c.execute(sql, [])
                && !e.to_string().contains("duplicate column")
            {
                return Err(e.to_string());
            }
        }
        Ok(Self(Mutex::new(c)))
    }

    pub fn packages(&self) -> Result<Vec<Package>, String> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT id, name, content, targets, updated, description, updated_by FROM packages ORDER BY name COLLATE NOCASE").map_err(|e| e.to_string())?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?)))
            .map_err(|e| e.to_string())?;
        rows.map(|r| {
            let (id, name, content, targets, updated, description, updated_by) = r.map_err(|e| e.to_string())?;
            Ok(Package { id, name, description, content: serde_json::from_str(&content).map_err(|e| e.to_string())?, targets: serde_json::from_str(&targets).map_err(|e| e.to_string())?, updated, updated_by })
        })
        .collect()
    }

    /// Anlegen (`id` 0) oder ändern; die bisherige Fassung kommt in den Verlauf. Gibt die ID zurück.
    pub fn save_package(&self, p: &Package, who: &str) -> Result<i64, String> {
        let mut c = self.0.lock().unwrap();
        let tx = c.transaction().map_err(|e| e.to_string())?;
        let (content, targets) = (p.content.to_string(), serde_json::to_string(&p.targets).map_err(|e| e.to_string())?);
        let r = if p.id == 0 {
            tx.execute("INSERT INTO packages (name, content, targets, updated, description, updated_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![p.name, content, targets, now(), p.description, who])
                .map(|_| tx.last_insert_rowid())
        } else {
            tx.execute(
                "INSERT INTO versions (package, name, content, targets, saved, saved_by) SELECT id, name, content, targets, updated, updated_by FROM packages WHERE id=?1",
                params![p.id],
            )
            .and_then(|_| tx.execute("UPDATE packages SET name=?1, content=?2, targets=?3, updated=?4, description=?5, updated_by=?6 WHERE id=?7", params![p.name, content, targets, now(), p.description, who, p.id]))
            .and_then(|n| if n == 0 { Err(rusqlite::Error::QueryReturnedNoRows) } else { Ok(p.id) })
        };
        let id = r.map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "Paket gibt es nicht mehr".to_string(),
            e if e.to_string().contains("UNIQUE") => format!("Ein Paket «{}» gibt es schon", p.name),
            e => e.to_string(),
        })?;
        // Verlauf begrenzen: 50 Fassungen je Paket.
        tx.execute("DELETE FROM versions WHERE package=?1 AND id NOT IN (SELECT id FROM versions WHERE package=?1 ORDER BY id DESC LIMIT 50)", params![id]).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn versions(&self, package: i64) -> Result<Vec<Version>, String> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT id, name, content, targets, saved, saved_by FROM versions WHERE package=?1 ORDER BY id DESC").map_err(|e| e.to_string())?;
        let rows = st
            .query_map(params![package], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?)))
            .map_err(|e| e.to_string())?;
        rows.map(|r| {
            let (id, name, content, targets, saved, saved_by) = r.map_err(|e| e.to_string())?;
            Ok(Version { id, name, content: serde_json::from_str(&content).map_err(|e| e.to_string())?, targets: serde_json::from_str(&targets).unwrap_or_default(), saved, saved_by })
        })
        .collect()
    }

    pub fn log(&self, who: &str, action: &str, detail: &str) {
        let r = self.0.lock().unwrap().execute("INSERT INTO events (at, who, action, detail) VALUES (?1, ?2, ?3, ?4)", params![now(), who, action, detail]);
        if let Err(e) = r {
            eprintln!("Protokoll: {e}");
        }
    }

    /// Die letzten `n` Einträge des Protokolls, neueste zuerst.
    pub fn events(&self, n: i64) -> Result<Vec<Event>, String> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT at, who, action, detail FROM events ORDER BY id DESC LIMIT ?1").map_err(|e| e.to_string())?;
        let rows = st.query_map(params![n], |r| Ok(Event { at: r.get(0)?, who: r.get(1)?, action: r.get(2)?, detail: r.get(3)? })).map_err(|e| e.to_string())?;
        rows.map(|r| r.map_err(|e| e.to_string())).collect()
    }

    pub fn delete_package(&self, id: i64) -> Result<(), String> {
        self.0.lock().unwrap().execute("DELETE FROM packages WHERE id=?1", params![id]).map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn seen(&self, d: &Device) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO devices (id, user, host, os, version, last_seen, packages, connections, errors, first_seen) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?6)
                 ON CONFLICT(id) DO UPDATE SET user=?2, host=?3, os=?4, version=?5, last_seen=?6, packages=?7, connections=?8, errors=?9",
                params![
                    d.id,
                    d.user,
                    d.host,
                    d.os,
                    d.version,
                    d.last_seen,
                    serde_json::to_string(&d.packages).unwrap_or_default(),
                    d.connections,
                    serde_json::to_string(&d.errors).unwrap_or_default()
                ],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn devices(&self) -> Result<Vec<Device>, String> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT id, user, host, os, version, last_seen, packages, connections, errors, first_seen FROM devices ORDER BY last_seen DESC").map_err(|e| e.to_string())?;
        let rows = st
            .query_map([], |r| {
                Ok(Device {
                    id: r.get(0)?,
                    user: r.get(1)?,
                    host: r.get(2)?,
                    os: r.get(3)?,
                    version: r.get(4)?,
                    last_seen: r.get(5)?,
                    packages: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                    connections: r.get(7)?,
                    errors: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
                    first_seen: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.map(|r| r.map_err(|e| e.to_string())).collect()
    }

    pub fn delete_device(&self, id: &str) -> Result<(), String> {
        self.0.lock().unwrap().execute("DELETE FROM devices WHERE id=?1", params![id]).map(|_| ()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pakete_und_geraete() {
        let s = Store::open(std::path::Path::new(":memory:")).unwrap();
        let mut p = Package {
            id: 0,
            name: "Server".into(),
            description: "Zürich".into(),
            content: serde_json::json!({"format":"sesam-connections-1","connections":[]}),
            targets: vec!["all".into()],
            updated: 0,
            updated_by: String::new(),
        };
        p.id = s.save_package(&p, "anna").unwrap();
        assert!(s.save_package(&Package { id: 0, ..p.clone() }, "anna").is_err(), "Name doppelt");
        p.targets = vec!["group:abc".into()];
        s.save_package(&p, "ben").unwrap();
        let got = &s.packages().unwrap()[0];
        assert_eq!((got.targets.as_slice(), got.description.as_str(), got.updated_by.as_str()), (&["group:abc".to_string()][..], "Zürich", "ben"));
        let v = s.versions(p.id).unwrap();
        assert_eq!((v.len(), v[0].targets.as_slice(), v[0].saved_by.as_str()), (1, &["all".to_string()][..], "anna"));
        assert!(s.save_package(&Package { id: 99, ..p.clone() }, "x").is_err(), "unbekanntes Paket");
        let d = Device { id: "d1".into(), user: "a@b".into(), host: "PC".into(), os: "windows".into(), version: "26.12.2".into(), last_seen: 5, packages: vec!["Server".into()], connections: 3, errors: vec![], first_seen: 5 };
        s.seen(&d).unwrap();
        s.seen(&Device { last_seen: 9, errors: vec!["x".into()], ..d.clone() }).unwrap();
        assert_eq!(s.devices().unwrap(), [Device { last_seen: 9, errors: vec!["x".into()], ..d }], "first_seen bleibt");
        s.log("anna", "Paket gesichert", "Server");
        assert_eq!(s.events(10).unwrap()[0].who, "anna");
        s.delete_package(p.id).unwrap();
        assert!(s.packages().unwrap().is_empty());
    }
}
