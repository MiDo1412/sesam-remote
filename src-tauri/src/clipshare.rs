//! Gemeinsame Zwischenablage für Dateien und Bilder: über SFTP, wenn die Verbindung SSH hat.
//! Lokal → Server: Dateien/Bilder nach `~/Sesam-Ablage`, Server-Zwischenablage bekommt die Pfade.
//! Server → lokal: besteht der Text nur aus `file://`-Adressen, werden die Dateien nach
//! `Downloads/Sesam-Ablage` geladen und als Dateien in die lokale Zwischenablage gelegt.

use crate::library::Connection;
use crate::sftp::{self, Sftp, rjoin};
use crate::ssh;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Was zuletzt abgeglichen wurde, damit nichts im Kreis läuft oder doppelt hochgeladen wird.
#[derive(PartialEq, Debug, Default)]
pub enum Last {
    #[default]
    Nothing,
    Text(String),
    Files(Vec<PathBuf>),
    Image(u64),
}

pub enum Local {
    Files(Vec<PathBuf>),
    Text(String),
    Image { width: usize, height: usize, rgba: Vec<u8> },
    Nothing,
}

/// Zwischenablage des Systems, immer nur von einem Thread zugleich: NSPasteboard ist auf dem Mac nicht
/// threadsicher (gleichzeitige Zugriffe aus VNC-Abgleich und RDP-Zwischenablage brachten Sesam zum Absturz).
/// Ein langlebiges `Clipboard`: unter Linux (X11/Wayland) hält Sesam kopierten Text selbst bereit und verliert ihn,
/// sobald das letzte `Clipboard` wegfällt (vorher: neu je Aufruf, darum war Kopiertes oft gleich wieder weg).
/// Windows: hält gerade ein anderes Programm die Zwischenablage offen, kurz nochmals versuchen statt zu scheitern.
#[cfg(desktop)]
static CLIP: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

#[cfg(desktop)]
fn clipboard<T>(mut f: impl FnMut(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> Result<T, arboard::Error> {
    let mut g = CLIP.lock().unwrap_or_else(|e| e.into_inner());
    for attempt in 0.. {
        let cb = match g.as_mut() {
            Some(cb) => cb,
            None => g.insert(arboard::Clipboard::new()?),
        };
        match f(cb) {
            Err(arboard::Error::ClipboardOccupied) if attempt < 20 => std::thread::sleep(std::time::Duration::from_millis(15)),
            Err(e @ (arboard::Error::ClipboardNotSupported | arboard::Error::Unknown { .. })) => {
                *g = None; // z. B. X-Verbindung weg: beim nächsten Mal neu verbinden
                return Err(e);
            }
            r => return r,
        }
    }
    unreachable!()
}

/// Beim Beenden freigeben: unter Linux übernimmt dann ein Zwischenablage-Manager den zuletzt kopierten Inhalt.
#[cfg(desktop)]
pub fn release() {
    CLIP.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// Text der Zwischenablage ("" wenn keiner da ist).
#[cfg(desktop)]
pub fn get_text() -> Result<String, String> {
    clipboard(|c| c.get_text()).or_else(|e| match e {
        arboard::Error::ContentNotAvailable => Ok(String::new()),
        e => Err(e.to_string()),
    })
}

#[cfg(desktop)]
pub fn set_text(t: &str) -> Result<(), String> {
    clipboard(|c| c.set_text(t)).map_err(|e| e.to_string())
}

/// Bild der Zwischenablage als (Breite, Höhe, RGBA), sonst `None`.
#[cfg(desktop)]
pub fn get_image() -> Option<(usize, usize, Vec<u8>)> {
    clipboard(|c| c.get_image()).ok().map(|i| (i.width, i.height, i.bytes.into_owned()))
}

#[cfg(desktop)]
pub fn set_image(width: usize, height: usize, rgba: Vec<u8>) -> Result<(), String> {
    clipboard(|c| c.set_image(arboard::ImageData { width, height, bytes: rgba.as_slice().into() })).map_err(|e| e.to_string())
}

/// Reihenfolge: Dateien, Text, Bild (z. B. kopiert Word Text *und* ein Bild davon).
#[cfg(desktop)]
pub fn read_local() -> Local {
    clipboard(|cb| Ok(read_local_from(cb))).unwrap_or(Local::Nothing)
}

#[cfg(desktop)]
fn read_local_from(cb: &mut arboard::Clipboard) -> Local {
    if let Ok(files) = cb.get().file_list()
        && !files.is_empty() {
            return Local::Files(files);
        }
    if let Ok(t) = cb.get_text()
        && !t.is_empty() {
            return Local::Text(t);
        }
    if let Ok(img) = cb.get_image() {
        return Local::Image { width: img.width, height: img.height, rgba: img.bytes.into_owned() };
    }
    Local::Nothing
}

#[cfg(desktop)]
fn write_local_files(files: &[PathBuf]) -> Result<(), String> {
    clipboard(|cb| cb.set().file_list(files)).map_err(|e| e.to_string())
}

// iPadOS: Text über UIPasteboard (ohne Dateien und Bilder). Android hat noch keine Anbindung.
#[cfg(target_os = "ios")]
fn pasteboard<T>(f: impl FnOnce(&objc2::runtime::AnyObject) -> T) -> Result<T, String> {
    use objc2::{class, msg_send, runtime::AnyObject};
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pb: *mut AnyObject = unsafe { msg_send![class!(UIPasteboard), generalPasteboard] };
    unsafe { pb.as_ref() }.map(f).ok_or_else(|| "Zwischenablage nicht verfügbar".to_string())
}

#[cfg(target_os = "ios")]
pub fn get_text() -> Result<String, String> {
    use objc2::{msg_send, rc::Retained};
    use objc2_foundation::NSString;
    pasteboard(|pb| {
        let s: Option<Retained<NSString>> = unsafe { msg_send![pb, string] };
        s.map(|s| s.to_string()).unwrap_or_default()
    })
}

#[cfg(target_os = "ios")]
pub fn set_text(t: &str) -> Result<(), String> {
    use objc2::msg_send;
    use objc2_foundation::NSString;
    let s = NSString::from_str(t);
    pasteboard(|pb| unsafe { msg_send![pb, setString: &*s] })
}

#[cfg(all(mobile, not(target_os = "ios")))]
const NO_CLIP: &str = "Die Zwischenablage dieses Geräts ist in Sesam noch nicht angebunden.";
#[cfg(all(mobile, not(target_os = "ios")))]
pub fn get_text() -> Result<String, String> {
    Err(NO_CLIP.into())
}
#[cfg(all(mobile, not(target_os = "ios")))]
pub fn set_text(_t: &str) -> Result<(), String> {
    Err(NO_CLIP.into())
}
/// iPad: nur Text (Dateien und Bilder aus der Zwischenablage später).
#[cfg(mobile)]
pub fn read_local() -> Local {
    match get_text() {
        Ok(t) if !t.is_empty() => Local::Text(t),
        _ => Local::Nothing,
    }
}
#[cfg(mobile)]
fn write_local_files(_files: &[PathBuf]) -> Result<(), String> {
    Err("Dateien in der Zwischenablage gehen auf diesem Gerät nicht".into())
}

pub fn write_local_text(t: &str) {
    let _ = set_text(t);
}

pub fn hash(b: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

pub fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width as u32, height as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(rgba).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// `file:///home/mike/a%20b.txt` → `/home/mike/a b.txt`. `None`, wenn nicht jede Zeile so eine Adresse ist.
pub fn file_uris(text: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() || lines.len() > 1000 {
        return None;
    }
    lines.into_iter().map(|l| l.strip_prefix("file://").and_then(|p| p.starts_with('/').then(|| percent_decode(p))?)).collect()
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Grenzen für Dateien, die ein Server über die Zwischenablage schickt.
const CLIP_FILES: usize = 100;
const CLIP_BYTES: u64 = 512 * 1024 * 1024;

pub struct ClipShare {
    pub enabled: bool,
    conn: Connection,
    download_dir: PathBuf,
    sftp: tokio::sync::Mutex<Option<Arc<Sftp>>>,
    pub last: Mutex<Last>,
}

impl ClipShare {
    pub fn new(conn: Connection, download_dir: PathBuf) -> Self {
        Self { enabled: conn.shared_clipboard, conn, download_dir, sftp: Default::default(), last: Default::default() }
    }

    pub fn has_ssh(&self) -> bool {
        self.conn.ssh_port.is_some()
    }

    /// SFTP-Sitzung bei Bedarf öffnen. Der Server-Schlüssel muss schon bestätigt sein (Shell oder Dateien).
    async fn sftp(&self) -> Result<Arc<Sftp>, String> {
        let mut slot = self.sftp.lock().await;
        // Nach Ruhezustand oder Server-Neustart ist die alte Sitzung tot: dann neu aufbauen.
        if let Some(s) = slot.as_ref()
            && !s.closed()
        {
            return Ok(s.clone());
        }
        let target = crate::ssh_target(&self.conn, None)?;
        let s = Arc::new(sftp::open(target).await.map_err(|e| {
            if e.starts_with(ssh::HOSTKEY_UNKNOWN) {
                "Dateien über die Zwischenablage: den Server bitte zuerst einmal über «Shell» oder «Dateien» bestätigen.".to_string()
            } else {
                format!("Dateien über die Zwischenablage: {e}")
            }
        })?);
        *slot = Some(s.clone());
        Ok(s)
    }

    async fn ablage(s: &Sftp) -> Result<String, String> {
        let home = s.s.canonicalize(".").await.map_err(|e| e.to_string())?;
        let dir = rjoin(&home, "Sesam-Ablage");
        if !s.s.try_exists(&dir).await.map_err(|e| e.to_string())? {
            s.s.create_dir(&dir).await.map_err(|e| e.to_string())?;
        }
        Ok(dir)
    }

    /// Wohin aufs Remote-Bild gezogene Dateien kommen: Downloads, sonst Schreibtisch, sonst ~/Sesam-Ablage.
    async fn drop_dir(s: &Sftp) -> Result<String, String> {
        let home = s.s.canonicalize(".").await.map_err(|e| e.to_string())?;
        for d in ["Downloads", "Schreibtisch", "Desktop"] {
            let p = rjoin(&home, d);
            if s.s.try_exists(&p).await.unwrap_or(false) {
                return Ok(p);
            }
        }
        Self::ablage(s).await
    }

    /// Lokale Dateien hochladen; gibt die Pfade auf dem Server zurück.
    pub async fn upload_files(&self, files: &[PathBuf]) -> Result<Vec<String>, String> {
        let s = self.sftp().await?;
        let dir = Self::drop_dir(&s).await?;
        let mut out = Vec::new();
        for f in files {
            out.push(sftp::upload(&s, f, &dir, false, |_| {}).await?);
        }
        Ok(out)
    }

    /// Bild als PNG hochladen; gibt den Pfad auf dem Server zurück.
    pub async fn upload_png(&self, png: &[u8]) -> Result<String, String> {
        let s = self.sftp().await?;
        let dir = Self::ablage(&s).await?;
        // Direkt hochladen, ohne Umweg über eine vorhersagbare Datei im gemeinsamen Temp-Ordner.
        let name = format!("Bild {}.png", chrono::Local::now().format("%Y-%m-%d %H.%M.%S"));
        let target = s.unique(&dir, &name, false).await?;
        let mut f = s.s.create(&target).await.map_err(|e| format!("{target}: {e}"))?;
        tokio::io::AsyncWriteExt::write_all(&mut f, png).await.map_err(|e| format!("{target}: {e}"))?;
        tokio::io::AsyncWriteExt::shutdown(&mut f).await.map_err(|e| format!("{target}: {e}"))?;
        Ok(target)
    }

    /// Dateien vom Server laden und als Dateien in die lokale Zwischenablage legen.
    pub async fn download_to_clipboard(&self, remote: &[String]) -> Result<usize, String> {
        let s = self.sftp().await?;
        // Der Server bestimmt den Inhalt der Zwischenablage: nur einzelne Dateien, höchstens CLIP_FILES Stück und
        // CLIP_BYTES zusammen, keine Ordnerbäume (security-review-2026-11-11, S-06).
        if remote.len() > CLIP_FILES {
            return Err(format!("Zwischenablage: mehr als {CLIP_FILES} Dateien, nicht übernommen"));
        }
        let mut total = 0u64;
        for r in remote {
            let m = s.s.metadata(r).await.map_err(|e| e.to_string())?;
            if !m.is_regular() {
                return Err("Zwischenablage: Ordner und Sonderdateien übernimmt Sesam nicht automatisch; bitte im Dateifenster holen".into());
            }
            total = total.saturating_add(m.size.unwrap_or(u64::MAX));
        }
        if total > CLIP_BYTES {
            return Err("Zwischenablage: Dateien zusammen über 512 MB, nicht übernommen; bitte im Dateifenster holen".into());
        }
        let dir = self.download_dir.join("Sesam-Ablage");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        // Gemeldete Grössen können lügen: das Limit gilt auch beim Streamen.
        let budget = Arc::new(std::sync::atomic::AtomicU64::new(CLIP_BYTES));
        let local = sftp::BUDGET
            .scope(budget, async {
                let mut local = Vec::new();
                for r in remote {
                    local.push(PathBuf::from(sftp::download(&s, r, &dir, false, |_| {}).await?));
                }
                Ok::<_, String>(local)
            })
            .await?;
        write_local_files(&local)?;
        *self.last.lock().unwrap() = Last::Files(local.clone());
        Ok(local.len())
    }

    pub fn download_dir(&self) -> &Path {
        &self.download_dir
    }
}

#[cfg(test)]
mod tests {
    /// Kopiertes bleibt lesbar, auch für andere (Linux: braucht X oder Wayland, z. B. `xvfb-run cargo test -- --ignored kopiertes`).
    #[cfg(desktop)]
    #[test]
    #[ignore]
    fn kopiertes_bleibt_in_der_zwischenablage() {
        super::set_text("sesam-probe").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let other = std::thread::spawn(|| arboard::Clipboard::new().unwrap().get_text().unwrap()).join().unwrap();
        assert_eq!(other, "sesam-probe");
        assert_eq!(super::get_text().unwrap(), "sesam-probe");
    }

    use super::*;

    #[test]
    fn parses_only_pure_file_uri_lists() {
        assert_eq!(
            file_uris("file:///home/mike/a%20b.txt\r\nfile:///tmp/%C3%A4.png\n"),
            Some(vec!["/home/mike/a b.txt".into(), "/tmp/ä.png".into()])
        );
        assert_eq!(file_uris("/etc/hosts"), None, "reine Pfade sind Text, keine Dateien");
        assert_eq!(file_uris("file:///a\nHallo"), None);
        assert_eq!(file_uris("file://server/share"), None);
        assert_eq!(file_uris("file:///kaputt%zz"), None);
        assert_eq!(file_uris(""), None);
    }

    #[test]
    fn png_roundtrip() {
        let rgba = [255u8, 0, 0, 255, 0, 255, 0, 128];
        let png = encode_png(2, 1, &rgba).unwrap();
        let mut r = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(&buf[..8], &rgba);
        assert_ne!(hash(&rgba), hash(&[0u8; 8]));
    }
}
