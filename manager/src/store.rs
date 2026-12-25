//! Ablage in SQLite: Pakete (eine Verbindungsdatei plus Zuweisungen) und Geräte, die sich gemeldet haben.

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
    /// Die Datei, wie Sesam sie exportiert.
    pub content: serde_json::Value,
    /// `all`, `group:<Entra-Objekt-ID>` oder `user:<UPN>`.
    pub targets: Vec<String>,
    #[serde(default)]
    pub updated: i64,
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
             CREATE TABLE IF NOT EXISTS devices (id TEXT PRIMARY KEY, user TEXT NOT NULL, host TEXT NOT NULL, os TEXT NOT NULL, version TEXT NOT NULL, last_seen INTEGER NOT NULL, packages TEXT NOT NULL, connections INTEGER NOT NULL);",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self(Mutex::new(c)))
    }

    pub fn packages(&self) -> Result<Vec<Package>, String> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT id, name, content, targets, updated FROM packages ORDER BY name COLLATE NOCASE").map_err(|e| e.to_string())?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?)))
            .map_err(|e| e.to_string())?;
        rows.map(|r| {
            let (id, name, content, targets, updated) = r.map_err(|e| e.to_string())?;
            Ok(Package { id, name, content: serde_json::from_str(&content).map_err(|e| e.to_string())?, targets: serde_json::from_str(&targets).map_err(|e| e.to_string())?, updated })
        })
        .collect()
    }

    /// Anlegen (`id` 0) oder ändern. Gibt die ID zurück.
    pub fn save_package(&self, p: &Package) -> Result<i64, String> {
        let c = self.0.lock().unwrap();
        let (content, targets) = (p.content.to_string(), serde_json::to_string(&p.targets).map_err(|e| e.to_string())?);
        let r = if p.id == 0 {
            c.execute("INSERT INTO packages (name, content, targets, updated) VALUES (?1, ?2, ?3, ?4)", params![p.name, content, targets, now()]).map(|_| c.last_insert_rowid())
        } else {
            c.execute("UPDATE packages SET name=?1, content=?2, targets=?3, updated=?4 WHERE id=?5", params![p.name, content, targets, now(), p.id]).map(|_| p.id)
        };
        r.map_err(|e| if e.to_string().contains("UNIQUE") { format!("Ein Paket «{}» gibt es schon", p.name) } else { e.to_string() })
    }

    pub fn delete_package(&self, id: i64) -> Result<(), String> {
        self.0.lock().unwrap().execute("DELETE FROM packages WHERE id=?1", params![id]).map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn seen(&self, d: &Device) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO devices (id, user, host, os, version, last_seen, packages, connections) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET user=?2, host=?3, os=?4, version=?5, last_seen=?6, packages=?7, connections=?8",
                params![d.id, d.user, d.host, d.os, d.version, d.last_seen, serde_json::to_string(&d.packages).unwrap_or_default(), d.connections],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn devices(&self) -> Result<Vec<Device>, String> {
        let c = self.0.lock().unwrap();
        let mut st = c.prepare("SELECT id, user, host, os, version, last_seen, packages, connections FROM devices ORDER BY last_seen DESC").map_err(|e| e.to_string())?;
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
        let mut p = Package { id: 0, name: "Server".into(), content: serde_json::json!({"format":"sesam-connections-1","connections":[]}), targets: vec!["all".into()], updated: 0 };
        p.id = s.save_package(&p).unwrap();
        assert!(s.save_package(&Package { id: 0, ..p.clone() }).is_err(), "Name doppelt");
        p.targets = vec!["group:abc".into()];
        s.save_package(&p).unwrap();
        assert_eq!(s.packages().unwrap()[0].targets, ["group:abc"]);
        let d = Device { id: "d1".into(), user: "a@b".into(), host: "PC".into(), os: "windows".into(), version: "26.12.2".into(), last_seen: 5, packages: vec!["Server".into()], connections: 3 };
        s.seen(&d).unwrap();
        s.seen(&Device { last_seen: 9, ..d.clone() }).unwrap();
        assert_eq!(s.devices().unwrap(), [Device { last_seen: 9, ..d }]);
        s.delete_package(p.id).unwrap();
        assert!(s.packages().unwrap().is_empty());
    }
}
