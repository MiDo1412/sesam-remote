//! Tresor: Geheimnisse im Schlüsselbund des Betriebssystems
//! (Windows-Anmeldeinformationsverwaltung, macOS- bzw. iPadOS-Schlüsselbund, Secret Service unter Linux).
//! Notlösung, wo es keinen gibt (Linux ohne Secret Service) oder im portablen Betrieb: die Datei `tresor.sesam`
//! im Datenordner (siehe `file`), mit Passwort verschlüsselt wie eine Sicherung.

#[cfg(not(target_os = "ios"))]
use keyring::{Entry, Error};
// iPadOS: keyring 4 lehnt iOS in seiner einfachen API ab; dort direkt keyring-core mit dem «protected»-Speicher
// von apple-native-keyring-store (Schlüsselbund der App, gleiche Dienst- und Kontonamen wie auf dem Mac).
#[cfg(target_os = "ios")]
use keyring_core::{Entry, Error};

#[cfg(target_os = "ios")]
fn ensure_store() -> Result<(), String> {
    static STORE: std::sync::LazyLock<Result<(), String>> = std::sync::LazyLock::new(|| {
        let store = apple_native_keyring_store::protected::Store::new().map_err(|e| e.to_string())?;
        keyring_core::set_default_store(store);
        Ok(())
    });
    STORE.clone()
}

/// Debug-Build mit eigenem Dienstnamen: läuft neben der installierten App, ohne deren Geheimnisse zu berühren.
const SERVICE: &str = if cfg!(debug_assertions) { "ch.sesam.remote.dev" } else { "ch.sesam.remote" };

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Login-Passwort (SSH/VNC) bzw. Passphrase des Schlüssels.
    Password,
    /// Eigenes VNC-Passwort (falls anders als das Kontopasswort).
    VncPassword,
    /// Eigenes RDP-Passwort (falls anders als das Kontopasswort).
    RdpPassword,
    /// Passwort für das RD-Gateway (falls eigener Gateway-Benutzer).
    GatewayPassword,
    /// Privater SSH-Schlüssel (OpenSSH, PEM oder PuTTY .ppk); lange Schlüssel (RSA) in Teilen, siehe `PART`.
    SshKey,
}

/// Windows erlaubt höchstens 2560 Byte (1280 UTF-16-Zeichen) pro Eintrag. Längere Geheimnisse (RSA-Schlüssel)
/// liegen in Teilen: der Haupteintrag hält nur `PARTS` und die Anzahl, die Teile heissen `…#1`, `…#2` usw.
const PART: usize = 1200;
const PARTS: &str = "sesam-parts:";

fn entry(id: &str, kind: Kind) -> Result<Entry, String> {
    entry_part(id, kind, 0)
}

fn entry_part(id: &str, kind: Kind, part: usize) -> Result<Entry, String> {
    let k = kind_name(kind);
    #[cfg(target_os = "ios")]
    ensure_store().map_err(|e| format!("Tresor nicht verfügbar: {e}"))?;
    let user = if part == 0 { format!("{id}:{k}") } else { format!("{id}:{k}#{part}") };
    Entry::new(SERVICE, &user).map_err(|e| format!("Tresor nicht verfügbar: {e}"))
}

/// Erst alles Neue schreiben, dann den Haupteintrag umstellen, zuletzt überzählige alte Teile löschen: scheitert
/// ein Schreiben mittendrin, bleibt das alte Geheimnis lesbar (ausser dort überschriebene Teile).
pub fn set(id: &str, kind: Kind, secret: &str) -> Result<(), String> {
    if let Some(r) = file::with(|m| {
        m.insert(file::key(id, kind), secret.to_string());
        true
    }) {
        return r.map(|_| ());
    }
    let old = part_count(id, kind)?;
    let new = if secret.encode_utf16().count() <= PART {
        entry(id, kind)?.set_password(secret).map_err(|e| e.to_string())?;
        0
    } else {
        // Halbe Länge in Zeichen: auch Zeichen aus zwei UTF-16-Einheiten passen sicher.
        let chars: Vec<char> = secret.chars().collect();
        let parts: Vec<String> = chars.chunks(PART / 2).map(|c| c.iter().collect()).collect();
        for (i, p) in parts.iter().enumerate() {
            entry_part(id, kind, i + 1)?.set_password(p).map_err(|e| e.to_string())?;
        }
        entry(id, kind)?.set_password(&format!("{PARTS}{}", parts.len())).map_err(|e| e.to_string())?;
        parts.len()
    };
    delete_part_range(id, kind, new + 1, old)
}

fn get_raw(e: Entry) -> Result<Option<String>, String> {
    match e.get_password() {
        Ok(s) => Ok(Some(s)),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Anzahl Teile, wenn der Haupteintrag auf Teile verweist.
fn part_count(id: &str, kind: Kind) -> Result<usize, String> {
    Ok(get_raw(entry(id, kind)?)?.and_then(|s| s.strip_prefix(PARTS)?.parse().ok()).unwrap_or(0))
}

fn delete_parts(id: &str, kind: Kind) -> Result<(), String> {
    delete_part_range(id, kind, 1, part_count(id, kind)?)
}

fn delete_part_range(id: &str, kind: Kind, from: usize, to: usize) -> Result<(), String> {
    for i in from..=to {
        match entry_part(id, kind, i)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

/// Passwörter schneller Verbindungen: nur im Arbeitsspeicher, nie im Schlüsselbund.
/// Auch der Schlüssel einer gewählten Schlüsseldatei (nur Passwort und SSH-Schlüssel).
static EPHEMERAL: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<(String, u8), String>>> = std::sync::LazyLock::new(Default::default);

/// Geheimnis im Speicher mit Nullen überschreiben, bevor es freigegeben wird (Nullbytes sind gültiges UTF-8).
fn wipe(mut s: String) {
    zeroize::Zeroize::zeroize(&mut s);
}

pub fn set_ephemeral(id: &str, kind: Kind, secret: &str) {
    if let Some(old) = EPHEMERAL.lock().unwrap().insert((id.to_string(), kind as u8), secret.to_string()) {
        wipe(old);
    }
}

pub fn get(id: &str, kind: Kind) -> Result<Option<String>, String> {
    if id.starts_with("quick-") {
        return Ok(EPHEMERAL.lock().unwrap().get(&(id.to_string(), kind as u8)).cloned());
    }
    if let Some(r) = file::with(|m| m.get(&file::key(id, kind)).cloned()) {
        return r;
    }
    let Some(s) = get_raw(entry(id, kind)?)? else { return Ok(None) };
    let Some(n) = s.strip_prefix(PARTS).and_then(|n| n.parse::<usize>().ok()) else { return Ok(Some(s)) };
    let mut all = String::new();
    for i in 1..=n {
        all += &get_raw(entry_part(id, kind, i)?)?.ok_or("Tresor: Teil eines Schlüssels fehlt")?;
    }
    Ok(Some(all))
}

pub fn delete(id: &str, kind: Kind) -> Result<(), String> {
    if id.starts_with("quick-") {
        if let Some(old) = EPHEMERAL.lock().unwrap().remove(&(id.to_string(), kind as u8)) {
            wipe(old);
        }
        return Ok(());
    }
    if let Some(r) = file::with(|m| m.remove(&file::key(id, kind)).map(wipe).is_some()) {
        return r.map(|_| ());
    }
    delete_parts(id, kind)?;
    match entry(id, kind)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Password => "password",
        Kind::VncPassword => "vnc-password",
        Kind::RdpPassword => "rdp-password",
        Kind::GatewayPassword => "gateway-password",
        Kind::SshKey => "ssh-key",
    }
}

/// Funktioniert der Schlüsselbund des Systems? Unter Linux fehlt der Secret Service oft (ohne Desktop, schlanke
/// Fenstermanager, Raspberry Pi OS Lite); dann bietet Sesam die Datei an.
pub fn system_available() -> bool {
    match entry("sesam-probe", Kind::Password).and_then(get_raw) {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!("Schlüsselbund des Systems nicht verfügbar: {e}");
            false
        }
    }
}

/// Verschlüsselte Datei statt Schlüsselbund. Aktiv, sobald `tresor.sesam` im Datenordner liegt; vor dem ersten Zugriff
/// entsperrt mit dem Passwort der Datei (Argon2id + AES-256-GCM wie `backup.rs`). Jede Änderung schreibt die Datei neu.
pub mod file {
    use super::Kind;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use zeroize::Zeroizing;

    pub const NAME: &str = "tresor.sesam";

    struct Open {
        password: Zeroizing<String>,
        map: HashMap<String, String>,
    }

    impl Drop for Open {
        fn drop(&mut self) {
            self.map.values_mut().for_each(zeroize::Zeroize::zeroize);
        }
    }

    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    static OPEN: Mutex<Option<Open>> = Mutex::new(None);

    /// Beim Start: Datenordner (neben library.json).
    pub fn init(dir: PathBuf) {
        let _ = DIR.set(dir);
    }

    fn path() -> Option<PathBuf> {
        DIR.get().map(|d| d.join(NAME))
    }

    pub fn active() -> bool {
        path().is_some_and(|p| p.exists())
    }

    pub fn unlocked() -> bool {
        OPEN.lock().unwrap().is_some()
    }

    pub fn key(id: &str, kind: Kind) -> String {
        format!("{id}:{}", super::kind_name(kind))
    }

    fn write(o: &Open) -> Result<(), String> {
        let p = path().ok_or("Datenordner unbekannt")?;
        let mut c = crate::backup::Contents::default();
        c.secrets = o.map.iter().map(|(k, v)| (k.clone(), String::new(), v.clone())).collect();
        let tmp = p.with_extension("sesam.tmp");
        std::fs::write(&tmp, crate::backup::encrypt(&c, &o.password)?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }

    /// `None`: Datei nicht aktiv, also Schlüsselbund. Sonst Zugriff auf die entsperrten Einträge; `true` von `f` = geändert, speichern.
    pub fn with<T: WriteFlag>(f: impl FnOnce(&mut HashMap<String, String>) -> T) -> Option<Result<T, String>> {
        if !active() {
            return None;
        }
        let mut g = OPEN.lock().unwrap();
        let Some(o) = g.as_mut() else { return Some(Err("Der Tresor ist gesperrt. Sesam fragt beim Start nach seinem Passwort (Einstellungen › Zugangsdaten).".into())) };
        let out = f(&mut o.map);
        Some(if out.changed() { write(o).map(|_| out) } else { Ok(out) })
    }

    /// Was nach einem Zugriff gespeichert werden muss.
    pub trait WriteFlag {
        fn changed(&self) -> bool;
    }
    impl WriteFlag for bool {
        fn changed(&self) -> bool {
            *self
        }
    }
    impl WriteFlag for Option<String> {
        fn changed(&self) -> bool {
            false
        }
    }

    pub fn unlock(password: &str) -> Result<(), String> {
        let p = path().ok_or("Datenordner unbekannt")?;
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{NAME}: {e}"))?;
        let c = crate::backup::decrypt(&text, password)?;
        let map = c.secrets.iter().map(|(k, _, v)| (k.clone(), v.clone())).collect();
        *OPEN.lock().unwrap() = Some(Open { password: Zeroizing::new(password.to_string()), map });
        Ok(())
    }

    /// Datei anlegen mit den übergebenen Einträgen (Schlüssel wie `key`), danach ist sie aktiv und entsperrt.
    pub fn create(password: &str, entries: HashMap<String, String>) -> Result<(), String> {
        let o = Open { password: Zeroizing::new(password.to_string()), map: entries };
        write(&o)?;
        *OPEN.lock().unwrap() = Some(o);
        Ok(())
    }

    /// Kopie aller Einträge (zum Zurückschreiben in den Schlüsselbund), mit Art.
    pub fn entries() -> Result<Vec<(String, Kind, Zeroizing<String>)>, String> {
        let g = OPEN.lock().unwrap();
        let o = g.as_ref().ok_or("Der Tresor ist gesperrt")?;
        let kinds = [Kind::Password, Kind::VncPassword, Kind::RdpPassword, Kind::GatewayPassword, Kind::SshKey];
        Ok(o.map
            .iter()
            .filter_map(|(k, v)| kinds.iter().find_map(|kind| Some((k.strip_suffix(&format!(":{}", super::kind_name(*kind)))?.to_string(), *kind, Zeroizing::new(v.clone())))))
            .collect())
    }

    pub fn password() -> Result<Zeroizing<String>, String> {
        Ok(OPEN.lock().unwrap().as_ref().ok_or("Der Tresor ist gesperrt")?.password.clone())
    }

    /// Datei löschen (danach gilt wieder der Schlüsselbund). Vorher `entries` dorthin schreiben.
    pub fn remove() -> Result<(), String> {
        let mut g = OPEN.lock().unwrap();
        std::fs::remove_file(path().ok_or("Datenordner unbekannt")?).map_err(|e| e.to_string())?;
        *g = None;
        Ok(())
    }

    #[cfg(test)]
    pub fn test_dir(dir: PathBuf) {
        init(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Einziger Test, der die Datei einschaltet (DIR ist pro Prozess einmal gesetzt; danach gehen alle Zugriffe dorthin).
    #[test]
    fn datei_statt_schluesselbund() {
        let dir = std::env::temp_dir().join(format!("sesam-tresor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        file::test_dir(dir.clone());
        assert!(!file::active());
        file::create("lang genug!", [(file::key("a", Kind::Password), "alt".to_string())].into()).unwrap();
        assert_eq!(get("a", Kind::Password).unwrap().as_deref(), Some("alt"));
        set("a", Kind::SshKey, "schluessel").unwrap();
        delete("a", Kind::Password).unwrap();
        // Neu entsperren liest die Datei: Änderungen sind gespeichert.
        assert!(file::unlock("falsch!!").is_err());
        file::unlock("lang genug!").unwrap();
        assert_eq!(get("a", Kind::Password).unwrap(), None);
        assert_eq!(get("a", Kind::SshKey).unwrap().as_deref(), Some("schluessel"));
        assert!(!std::fs::read_to_string(dir.join(file::NAME)).unwrap().contains("schluessel"));
        let e = file::entries().unwrap();
        assert_eq!((e[0].0.as_str(), e[0].1 == Kind::SshKey, e[0].2.as_str()), ("a", true, "schluessel"));
        file::remove().unwrap();
        assert!(!file::active());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn schnelle_geheimnisse_ersetzen_und_loeschen() {
        set_ephemeral("quick-t1", Kind::Password, "alt");
        set_ephemeral("quick-t1", Kind::Password, "neu");
        set_ephemeral("quick-t1", Kind::SshKey, "schluessel");
        assert_eq!(get("quick-t1", Kind::Password).unwrap().as_deref(), Some("neu"), "Ersetzen statt anhängen");
        delete("quick-t1", Kind::Password).unwrap();
        assert_eq!(get("quick-t1", Kind::Password).unwrap(), None);
        assert_eq!(get("quick-t1", Kind::SshKey).unwrap().as_deref(), Some("schluessel"));
        delete("quick-t1", Kind::SshKey).unwrap();
    }

    /// Schreibt in den echten Schlüsselbund: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn roundtrip_os_keychain() {
        let id = format!("selftest-{}", std::process::id());
        assert_eq!(get(&id, Kind::Password).unwrap(), None);
        set(&id, Kind::Password, "geheim äöü").unwrap();
        assert_eq!(get(&id, Kind::Password).unwrap().as_deref(), Some("geheim äöü"));
        delete(&id, Kind::Password).unwrap();
        delete(&id, Kind::Password).unwrap(); // zweimal löschen ist ok
        assert_eq!(get(&id, Kind::Password).unwrap(), None);
        // Langer Schlüssel in Teilen, danach kurzer: alte Teile verschwinden.
        let long = include_str!("testdata/keys/rsa-pkcs1-crlf.pem");
        set(&id, Kind::SshKey, long).unwrap();
        assert_eq!(get(&id, Kind::SshKey).unwrap().as_deref(), Some(long));
        set(&id, Kind::SshKey, "kurz").unwrap();
        assert_eq!(part_count(&id, Kind::SshKey).unwrap(), 0);
        assert!(get_raw(entry_part(&id, Kind::SshKey, 1).unwrap()).unwrap().is_none());
        set(&id, Kind::SshKey, long).unwrap();
        delete(&id, Kind::SshKey).unwrap();
        assert_eq!(get(&id, Kind::SshKey).unwrap(), None);
        assert!(get_raw(entry_part(&id, Kind::SshKey, 1).unwrap()).unwrap().is_none());
    }
}
