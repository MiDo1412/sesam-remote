//! Linux, AppImage: Sesam auf Wunsch in den Programmstarter aufnehmen. Liegt die Datei in
//! «Downloads», auf dem Schreibtisch oder in /tmp, zieht sie nach ~/Applications um; dazu ein Eintrag in
//! ~/.local/share/applications samt Symbol, auf Wunsch auch auf dem Schreibtisch. Das .deb-Paket bringt seinen
//! Eintrag selbst mit, portable Fassungen hinterlassen absichtlich nichts im System.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::{AppHandle, Manager, Runtime};

const ID: &str = "ch.sesam.remote";
const FILE: &str = "Sesam-Remote.AppImage";
static ICON: &[u8] = include_bytes!("../icons/128x128@2x.png");

/// Neuer Ort der laufenden AppImage nach dem Umzug (Updater und Neustart brauchen ihn, `$APPIMAGE` ist veraltet).
static MOVED: OnceLock<PathBuf> = OnceLock::new();

pub fn moved() -> Option<&'static Path> {
    MOVED.get().map(PathBuf::as_path)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Offer {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Exec= nach der Desktop-Entry-Spezifikation: in Anführungszeichen, `"` `` ` `` `$` `\` maskiert, `%` verdoppelt.
pub fn exec_quote(p: &Path) -> String {
    let mut s = String::from("\"");
    for c in p.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                s.push('\\');
                s.push(c);
            }
            '%' => s.push_str("%%"),
            _ => s.push(c),
        }
    }
    s.push('"');
    s
}

pub fn entry(exe: &Path) -> String {
    let q = exec_quote(exe);
    // TryExec ist ein einfacher Pfad (ohne Anführungszeichen), nur der Rückstrich wird verdoppelt.
    let t = exe.to_string_lossy().replace('\\', "\\\\");
    format!(
        "[Desktop Entry]\nType=Application\nName=Sesam Remote\nGenericName=Remote Desktop\nGenericName[de]=Fernzugriff\n\
         Comment=Desktop, shell and files of remote computers\nComment[de]=Bildschirm, Shell und Dateien entfernter Rechner\n\
         Exec={q} %u\nTryExec={t}\nIcon={ID}\nTerminal=false\nCategories=Network;RemoteAccess;\n\
         Keywords=RDP;VNC;SSH;SFTP;Remote;\nStartupWMClass=sesam-remote\nStartupNotify=true\n"
    )
}

/// Vorübergehende Orte, aus denen die Datei besser umzieht.
fn temporary(dir: &Path, downloads: Option<&Path>, desktop: Option<&Path>) -> bool {
    Some(dir) == downloads || Some(dir) == desktop || dir.starts_with("/tmp")
}

/// Was einzurichten wäre; `None`, wenn nichts zu tun ist. Rein, damit es testbar bleibt.
pub fn plan(img: &Path, existing_entry: Option<&str>, home: &Path, downloads: Option<&Path>, desktop: Option<&Path>) -> Option<Offer> {
    if existing_entry.is_some_and(|e| e.contains(&format!("Exec={} ", exec_quote(img)))) {
        return None;
    }
    let dir = img.parent()?;
    let to = if temporary(dir, downloads, desktop) { home.join("Applications").join(FILE) } else { img.to_path_buf() };
    Some(Offer { from: img.to_path_buf(), to })
}

fn entry_file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    Some(app.path().data_dir().ok()?.join("applications").join(format!("{ID}.desktop")))
}

pub fn offer<R: Runtime>(app: &AppHandle<R>) -> Option<Offer> {
    if !cfg!(target_os = "linux") || crate::portable::data_dir().is_some() {
        return None;
    }
    let img = moved().map(Path::to_path_buf).or_else(|| std::env::var_os("APPIMAGE").map(PathBuf::from))?;
    let existing = entry_file(app).and_then(|f| std::fs::read_to_string(f).ok());
    let p = app.path();
    let home = p.home_dir().ok()?;
    // Ohne user-dirs.dirs (minimale Systeme) die üblichen Namen.
    let downloads = p.download_dir().unwrap_or_else(|_| home.join("Downloads"));
    let desktop = p.desktop_dir().unwrap_or_else(|_| home.join("Desktop"));
    plan(&img, existing.as_deref(), &home, Some(&downloads), Some(&desktop))
}

/// Umziehen (falls nötig), Eintrag und Symbol schreiben. Gibt den Ort der AppImage zurück.
pub fn install<R: Runtime>(app: &AppHandle<R>, on_desktop: bool) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let o = offer(app).ok_or("Sesam ist schon im Programmstarter")?;
    let err = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    if o.to != o.from {
        let dir = o.to.parent().unwrap();
        std::fs::create_dir_all(dir).map_err(|e| err(dir, e))?;
        // Anderes Dateisystem: kopieren, dann erst das Original löschen (die laufende Kopie bleibt eingehängt).
        if std::fs::rename(&o.from, &o.to).is_err() {
            std::fs::copy(&o.from, &o.to).map_err(|e| err(&o.to, e))?;
            let _ = std::fs::remove_file(&o.from);
        }
        let _ = MOVED.set(o.to.clone());
    }
    std::fs::set_permissions(&o.to, std::fs::Permissions::from_mode(0o755)).map_err(|e| err(&o.to, e))?;
    let data = app.path().data_dir().map_err(|e| e.to_string())?;
    let icon = data.join("icons/hicolor/256x256/apps").join(format!("{ID}.png"));
    std::fs::create_dir_all(icon.parent().unwrap()).map_err(|e| err(&icon, e))?;
    std::fs::write(&icon, ICON).map_err(|e| err(&icon, e))?;
    let file = entry_file(app).ok_or("Datenordner unbekannt")?;
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| err(&file, e))?;
    let text = entry(&o.to);
    std::fs::write(&file, &text).map_err(|e| err(&file, e))?;
    let _ = std::process::Command::new("update-desktop-database").arg(file.parent().unwrap()).status();
    if on_desktop {
        let dir = app.path().desktop_dir().or_else(|_| app.path().home_dir().map(|h| h.join("Desktop"))).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| err(&dir, e))?;
        let link = dir.join(format!("{ID}.desktop"));
        std::fs::write(&link, &text).map_err(|e| err(&link, e))?;
        std::fs::set_permissions(&link, std::fs::Permissions::from_mode(0o755)).map_err(|e| err(&link, e))?;
        // GNOME startet Verknüpfungen auf dem Schreibtisch erst, wenn sie als vertrauenswürdig markiert sind.
        let _ = std::process::Command::new("gio").args(["set"]).arg(&link).args(["metadata::trusted", "true"]).status();
    }
    tracing::info!(path = %o.to.display(), on_desktop, "In den Programmstarter aufgenommen");
    Ok(o.to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_nach_spezifikation() {
        assert_eq!(exec_quote(Path::new("/home/a b/x.AppImage")), "\"/home/a b/x.AppImage\"");
        assert_eq!(exec_quote(Path::new("/h/$x\"`\\100%")), "\"/h/\\$x\\\"\\`\\\\100%%\"");
    }

    #[test]
    fn aus_downloads_nach_applications() {
        let home = Path::new("/home/m");
        let dl = Path::new("/home/m/Downloads");
        let o = plan(Path::new("/home/m/Downloads/Sesam-Remote_Linux.AppImage"), None, home, Some(dl), None).unwrap();
        assert_eq!(o.to, Path::new("/home/m/Applications/Sesam-Remote.AppImage"));
        // Schon an einem festen Ort: bleibt dort, bekommt nur den Eintrag.
        let o = plan(Path::new("/opt/apps/Sesam.AppImage"), None, home, Some(dl), None).unwrap();
        assert_eq!(o.to, o.from);
    }

    #[test]
    fn eingerichtet_heisst_nichts_zu_tun() {
        let img = Path::new("/home/m/Applications/Sesam-Remote.AppImage");
        let e = entry(img);
        assert!(e.contains("\nTryExec=/home/m/Applications/Sesam-Remote.AppImage\n"), "TryExec ohne Anführungszeichen");
        assert!(plan(img, Some(&e), Path::new("/home/m"), None, None).is_none());
        // Eintrag zeigt auf einen alten Ort: neu anbieten.
        assert!(plan(Path::new("/srv/Sesam.AppImage"), Some(&e), Path::new("/home/m"), None, None).is_some());
    }
}
