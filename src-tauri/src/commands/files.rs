//! Dateien: SFTP, SCP, FTP und lokale Dateien.

use crate::*;

// ---------- Dateien (SFTP, sonst SCP; oder FTP) ----------

#[derive(Clone)]
pub(crate) enum FileSession {
    Sftp(Arc<sftp::Sftp>),
    Scp(Arc<scp::Scp>),
    Ftp(Arc<ftp::Ftp>),
}

impl FileSession {
    fn closed(&self) -> bool {
        match self {
            FileSession::Sftp(s) => s.closed(),
            FileSession::Scp(s) => s.closed(),
            FileSession::Ftp(_) => false, // FTP meldet den Abbruch beim nächsten Befehl selbst
        }
    }
}

/// Offene Dateisitzungen und, für SSH, die Verbindung, mit der sie sich nach einem Abbruch neu aufbauen.
#[derive(Default)]
pub(crate) struct Files(pub(crate) Mutex<HashMap<String, FileSession>>, pub(crate) Mutex<HashMap<String, Connection>>);

#[derive(Default)]
/// Laufende Übertragungen: Aufgabe und Pause-Schalter.
pub(crate) struct Transfers(pub(crate) Arc<Mutex<HashMap<String, (tauri::async_runtime::JoinHandle<()>, Arc<std::sync::atomic::AtomicBool>)>>>);

/// Sitzung zu `sid`. Ist ihre SSH-Verbindung weg (Server neu gestartet, Netzwechsel), baut Sesam sie einmal unter
/// derselben Kennung neu auf, damit Vorschau, Bearbeiten, Übertragungen usw. einfach weiterlaufen.
pub(crate) async fn files_get(files: &Files, sid: &str) -> Result<FileSession, String> {
    files_live(files, sid, FileSession::closed, |c| async move { ssh_files_open(&c, None).await }).await
}

pub(crate) async fn files_live<F, Fut>(files: &Files, sid: &str, closed: fn(&FileSession) -> bool, reopen: F) -> Result<FileSession, String>
where
    F: FnOnce(Connection) -> Fut,
    Fut: std::future::Future<Output = Result<FileSession, String>>,
{
    let s = files.0.lock().unwrap().get(sid).cloned().ok_or("Dateisitzung geschlossen")?;
    if !closed(&s) {
        return Ok(s);
    }
    let Some(c) = files.1.lock().unwrap().get(sid).cloned() else { return Ok(s) };
    tracing::info!("Dateisitzung {sid}: Verbindung weg, baue sie neu auf");
    let fresh = reopen(c).await?;
    // Wurde der Tab inzwischen geschlossen, nicht wieder eintragen.
    let mut map = files.0.lock().unwrap();
    if !map.contains_key(sid) {
        return Err("Dateisitzung geschlossen".into());
    }
    map.insert(sid.to_string(), fresh.clone());
    Ok(fresh)
}

#[derive(serde::Serialize)]
pub(crate) struct FilesOpened {
    pub(crate) sid: String,
    /// `true` = Server ohne SFTP, Übertragung über SCP (eingeschränkt).
    pub(crate) scp: bool,
}

/// FTP-Sitzung öffnen; `trust` = bestätigter Zertifikat-Fingerabdruck, gemerkt unter "host:port" wie bei RDP/VNC.
pub(crate) async fn ftp_open(path: &LibraryPath, c: &Connection, trust: Option<String>, remember: bool) -> Result<ftp::Ftp, String> {
    let port = c.ftp_port.ok_or("FTP ist für diese Verbindung ausgeschaltet")?;
    let pins_path = path.0.with_file_name("known_certs.json");
    let pins = load_pins(&pins_path);
    let pin_key = format!("{}:{port}", c.address);
    let password = login_secret(c, Kind::Password)?.unwrap_or_default();
    diag::add_secret(&password);
    let t = ftp::Target {
        host: c.address.clone(),
        port,
        user: c.user.clone(),
        password,
        security: ftp::Security::parse(&c.ftp_security)?,
        active: c.ftp_active,
        cert: trust.clone().or_else(|| pins.get(&pin_key).cloned()),
        skip_cert_check: c.skip_cert_check,
    };
    let (s, seen) = ftp::Ftp::open(t).await?;
    if let Some(fp) = trust.filter(|fp| remember && seen.as_ref() == Some(fp)) {
        let _ = save_pins(&pins_path, &pin_key, Some(fp));
    }
    Ok(s)
}

/// `trust`: bei SSH der Host-Schlüssel, bei FTPS das Zertifikat (`remember` = merken).
#[tauri::command]
pub(crate) async fn sftp_open(path: State<'_, LibraryPath>, files: State<'_, Files>, id: String, trust: Option<String>, remember: Option<bool>) -> Result<FilesOpened, String> {
    let c = find(&path, &id)?;
    if c.files_over_ftp() {
        let s = ftp_open(&path, &c, trust, remember.unwrap_or(true)).await?;
        let sid = new_sid(&c.id);
        files.0.lock().unwrap().insert(sid.clone(), FileSession::Ftp(Arc::new(s)));
        touch(&path, &c.id);
        return Ok(FilesOpened { sid, scp: false });
    }
    let session = ssh_files_open(&c, trust).await?;
    let sid = new_sid(&c.id);
    touch(&path, &c.id);
    let scp = matches!(session, FileSession::Scp(_));
    files.0.lock().unwrap().insert(sid.clone(), session);
    files.1.lock().unwrap().insert(sid.clone(), c);
    Ok(FilesOpened { sid, scp })
}

/// SSH-Dateisitzung: SFTP, sonst (wenn erlaubt) SCP.
pub(crate) async fn ssh_files_open(c: &Connection, trust: Option<String>) -> Result<FileSession, String> {
    let h = ssh::connect(&ssh_target(c, trust)?).await?;
    Ok(match c.file_transfer.as_str() {
        "scp" => FileSession::Scp(Arc::new(scp::Scp::new(h))),
        mode => match sftp::start(h).await {
            Ok(s) => FileSession::Sftp(Arc::new(s)),
            Err((_, e)) if mode == "sftp" => return Err(e),
            Err((h, e)) => {
                tracing::info!("SFTP nicht verfügbar ({e}), weiter mit SCP");
                FileSession::Scp(Arc::new(scp::Scp::new(h)))
            }
        },
    })
}

#[tauri::command]
pub(crate) async fn sftp_list(files: State<'_, Files>, sid: String, path: String) -> Result<sftp::Listing, String> {
    match files_get(&files, &sid).await? {
        FileSession::Sftp(s) => s.list(&path).await,
        FileSession::Scp(s) => s.list(&path).await,
        FileSession::Ftp(s) => s.list(&path).await,
    }
}

#[tauri::command]
pub(crate) async fn sftp_mkdir(files: State<'_, Files>, sid: String, dir: String, name: String) -> Result<String, String> {
    match files_get(&files, &sid).await? {
        FileSession::Sftp(s) => s.mkdir(&dir, &name).await,
        FileSession::Scp(s) => s.mkdir(&dir, &name).await,
        FileSession::Ftp(s) => s.mkdir(&dir, &name).await,
    }
}

#[tauri::command]
pub(crate) async fn sftp_rename(files: State<'_, Files>, sid: String, path: String, name: String) -> Result<String, String> {
    match files_get(&files, &sid).await? {
        FileSession::Sftp(s) => s.rename(&path, &name).await,
        FileSession::Ftp(s) => s.rename(&path, &name).await,
        FileSession::Scp(_) => Err(scp::LIMITED.into()),
    }
}

#[tauri::command]
pub(crate) async fn sftp_remove(files: State<'_, Files>, sid: String, path: String) -> Result<(), String> {
    match files_get(&files, &sid).await? {
        FileSession::Sftp(s) => s.remove(&path).await,
        FileSession::Ftp(s) => s.remove(&path).await,
        FileSession::Scp(_) => Err(scp::LIMITED.into()),
    }
}

#[tauri::command]
pub(crate) async fn sftp_chmod(files: State<'_, Files>, sid: String, path: String, mode: u32) -> Result<(), String> {
    match files_get(&files, &sid).await? {
        FileSession::Sftp(s) => s.chmod(&path, mode).await,
        FileSession::Ftp(s) => s.chmod(&path, mode).await,
        FileSession::Scp(_) => Err(scp::LIMITED.into()),
    }
}

pub(crate) async fn ssh_files(files: &Files, sid: &str) -> Result<Arc<sftp::Sftp>, String> {
    match files_get(files, sid).await? {
        FileSession::Sftp(s) => Ok(s),
        _ => Err("Nur bei Dateien über SSH möglich".into()),
    }
}

/// Besitzer und Gruppe («benutzer:gruppe») für den Rechte-Dialog; Linux `stat -c`, BSD/macOS `stat -f`.
#[tauri::command]
pub(crate) async fn sftp_owner(files: State<'_, Files>, sid: String, path: String) -> Result<String, String> {
    let q = scp::quote(&path)?;
    ssh_files(&files, &sid).await?.exec(&format!("stat -c '%U:%G' -- {q} 2>/dev/null || stat -f '%Su:%Sg' -- {q}"), false, None).await
}

/// Rechte und Besitzer setzen, auf Wunsch rekursiv und mit sudo (nur nach Bestätigung in der Oberfläche).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn sftp_set_perms(files: State<'_, Files>, sid: String, path: String, mode: Option<u32>, owner: Option<String>, recursive: bool, sudo: bool, password: Option<String>, file_mode: Option<u32>) -> Result<(), String> {
    // Rekursiv getrennt: `mode` für Ordner, `file_mode` für Dateien (z. B. 755/644); Besitzer wie gewohnt.
    let script = match (recursive, mode, file_mode) {
        (true, Some(d), Some(f)) => {
            let own = owner.as_deref().filter(|o| !o.trim().is_empty()).map(|o| sftp::perms_script(&path, None, Some(o), true)).transpose()?;
            let split = fileops::split_perms_script(&path, d, f)?;
            own.map_or(split.clone(), |o| format!("{split} && {o}"))
        }
        _ => sftp::perms_script(&path, mode, owner.as_deref(), recursive)?,
    };
    ssh_files(&files, &sid).await?.exec(&script, sudo, password.as_deref()).await.map(|_| ())
}

/// Temporärer Ordner auf dem Server (für Hochladen mit Administratorrechten).
#[tauri::command]
pub(crate) async fn sftp_tempdir(files: State<'_, Files>, sid: String) -> Result<String, String> {
    ssh_files(&files, &sid).await?.exec("mktemp -d", false, None).await
}

/// Hochgeladenes aus dem temporären Ordner mit sudo an den Zielort verschieben (nie überschreiben).
#[tauri::command]
pub(crate) async fn sftp_sudo_move(files: State<'_, Files>, sid: String, from: String, dest_dir: String, replace: bool, password: Option<String>) -> Result<(), String> {
    let script = sftp::move_script(&from, &dest_dir, replace)?;
    ssh_files(&files, &sid).await?.exec(&script, true, password.as_deref()).await.map(|_| ())
}

/// In den Papierkorb auf dem Server statt löschen; gibt den Pfad im Papierkorb zurück.
#[tauri::command]
pub(crate) async fn sftp_trash(files: State<'_, Files>, sid: String, path: String) -> Result<String, String> {
    ssh_files(&files, &sid).await?.to_trash(&path).await
}

/// Zeitstempel-Ordner im Papierkorb anlegen (für die Erhöhung mit sudo).
#[tauri::command]
pub(crate) async fn sftp_trash_slot(files: State<'_, Files>, sid: String) -> Result<String, String> {
    ssh_files(&files, &sid).await?.trash_slot().await
}

/// Grösse (für das Grössenlimit des Papierkorbs).
#[tauri::command]
pub(crate) async fn sftp_size(files: State<'_, Files>, sid: String, path: String) -> Result<u64, String> {
    ssh_files(&files, &sid).await?.size(&path).await
}

/// Rückgängig: aus dem Papierkorb an den alten Ort.
#[tauri::command]
pub(crate) async fn sftp_restore(files: State<'_, Files>, sid: String, trashed: String, original: String) -> Result<(), String> {
    ssh_files(&files, &sid).await?.restore(&trashed, &original).await
}

/// Papierkorb aufräumen (älter als `days` Tage).
#[tauri::command]
pub(crate) async fn sftp_trash_cleanup(files: State<'_, Files>, sid: String, days: u32) -> Result<usize, String> {
    match files_get(&files, &sid).await? {
        FileSession::Ftp(f) => Ok(f.backup_cleanup(days)),
        _ => ssh_files(&files, &sid).await?.trash_cleanup(days).await,
    }
}

/// Löschen, Umbenennen, Ordner/Datei anlegen oder zum Herunterladen kopieren, mit sudo (nur nach Bestätigung).
#[tauri::command]
pub(crate) async fn sftp_sudo_op(files: State<'_, Files>, sid: String, op: String, path: String, arg: String, password: Option<String>) -> Result<(), String> {
    let script = sftp::sudo_op_script(&op, &path, &arg)?;
    ssh_files(&files, &sid).await?.exec(&script, true, password.as_deref()).await.map(|_| ())
}

#[tauri::command]
pub(crate) async fn sftp_touch(files: State<'_, Files>, sid: String, dir: String, name: String) -> Result<String, String> {
    match files_get(&files, &sid).await? {
        FileSession::Sftp(s) => s.touch(&dir, &name).await,
        FileSession::Ftp(s) => s.touch(&dir, &name).await,
        FileSession::Scp(_) => Err(scp::LIMITED.into()),
    }
}

/// Prüfsumme einer Datei auf dem Server (für «Inhalt prüfen» im Vergleich).
#[tauri::command]
pub(crate) async fn sftp_sha256(files: State<'_, Files>, sid: String, path: String) -> Result<String, String> {
    match files_get(&files, &sid).await? {
        FileSession::Sftp(s) => s.sha256(&path).await,
        FileSession::Scp(s) => s.sha256(&path).await,
        FileSession::Ftp(_) => Err("Inhalt prüfen geht bei FTP nicht (keine Prüfsummen auf dem Server); verglichen wird nach Grösse und Datum.".into()),
    }
}

#[tauri::command]
pub(crate) async fn local_sha256(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || sftp::local_sha256(&path)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) fn local_mkdir(dir: String, name: String) -> Result<String, String> {
    sftp::local_mkdir(&dir, &name)
}

#[tauri::command]
pub(crate) fn local_rename(path: String, name: String) -> Result<String, String> {
    sftp::local_rename(&path, &name)
}

#[tauri::command]
pub(crate) fn local_touch(dir: String, name: String) -> Result<String, String> {
    sftp::local_touch(&dir, &name)
}

/// Eigener Thread: der Papierkorb unter Windows braucht COM im Single-Thread-Modus.
#[tauri::command]
pub(crate) async fn local_trash(paths: Vec<String>) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || tx.send(sftp::local_trash(&paths)));
    rx.await.map_err(|_| "Löschen abgebrochen".to_string())?
}

/// Profile des lokalen Terminals (installierte Shells und Interpreter).
#[tauri::command]
pub(crate) async fn term_profiles() -> Vec<profiles::Profile> {
    tauri::async_runtime::spawn_blocking(profiles::detect).await.unwrap_or_default()
}

// ---------- Archive, Kopieren/Verschieben, Eigenschaften, Suche (src/fileops.rs) ----------

/// Archiv auf dem Server erstellen; gibt den Pfad zurück.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn sftp_archive(files: State<'_, Files>, sid: String, dir: String, names: Vec<String>, out: String, format: String, level: String, sudo: bool, password: Option<String>) -> Result<String, String> {
    let script = fileops::create_script(&dir, &names, &out, fileops::fmt_for_create(&format)?, &level)?;
    ssh_files(&files, &sid).await?.exec(&script, sudo, password.as_deref()).await?;
    Ok(sftp::rjoin(&dir, &out))
}

/// Archiv auf dem Server entpacken; gibt den neuen Namen in `dest_dir` zurück.
#[tauri::command]
pub(crate) async fn sftp_extract(files: State<'_, Files>, sid: String, archive: String, dest_dir: String, mode: String, sudo: bool, password: Option<String>) -> Result<String, String> {
    let script = fileops::extract_script(&archive, &dest_dir, &mode)?;
    let out = ssh_files(&files, &sid).await?.exec(&script, sudo, password.as_deref()).await?;
    Ok(out.lines().last().unwrap_or_default().to_string())
}

#[tauri::command]
pub(crate) async fn sftp_archive_list(files: State<'_, Files>, sid: String, archive: String) -> Result<Vec<fileops::ArchiveItem>, String> {
    let out = ssh_files(&files, &sid).await?.exec(&fileops::list_script(&archive)?, false, None).await?;
    Ok(fileops::parse_list(&out))
}

/// Auf dem Server kopieren («copy»), verschieben («move») oder verknüpfen («link») nach `dest_dir/name`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn sftp_copy(files: State<'_, Files>, sid: String, op: String, src: String, dest_dir: String, name: String, sudo: bool, password: Option<String>) -> Result<(), String> {
    if let (FileSession::Ftp(f), "move") = (files_get(&files, &sid).await?, op.as_str()) {
        return f.move_to(&src, &sftp::rjoin(&dest_dir, &name)).await;
    }
    let script = fileops::copy_script(&op, &src, &dest_dir, &name)?;
    ssh_files(&files, &sid).await?.exec(&script, sudo, password.as_deref()).await.map(|_| ())
}

/// Eigenschaften einer Datei auf dem Server.
#[tauri::command]
pub(crate) async fn sftp_props(files: State<'_, Files>, sid: String, path: String) -> Result<fileops::Props, String> {
    let out = ssh_files(&files, &sid).await?.exec(&fileops::props_script(&path)?, false, None).await?;
    Ok(parse_props(&out))
}

fn parse_props(out: &str) -> fileops::Props {
    let mut lines = out.lines();
    let f: Vec<&str> = lines.next().unwrap_or_default().split('|').collect();
    let num = |i: usize| f.get(i).and_then(|v| v.trim().parse::<u64>().ok());
    let kind = f.first().map(|k| k.to_lowercase()).unwrap_or_default();
    let link = f.get(8).map(|n| n.trim()).filter(|n| !n.is_empty()).and_then(|n| match n.split_once(" -> ") {
        Some((_, t)) => Some(t.trim_matches(['\'', '"', '‘', '’']).to_string()),
        None if kind.contains("link") && !n.starts_with('\'') && !n.starts_with('/') || kind.contains("link") => Some(n.trim_matches(['\'', '"']).to_string()),
        None => None,
    });
    fileops::Props {
        kind: if kind.contains("link") { "Verknüpfung".into() } else if kind.contains("directory") { "Ordner".into() } else if kind.contains("regular") { "Datei".into() } else { f.first().unwrap_or(&"").to_string() },
        size: num(1).unwrap_or(0),
        owner: f.get(2).unwrap_or(&"").to_string(),
        group: f.get(3).unwrap_or(&"").to_string(),
        perm: f.get(4).and_then(|p| u32::from_str_radix(p.trim(), 8).ok()),
        modified: num(5),
        accessed: num(6),
        created: num(7).filter(|t| *t > 0),
        link: if kind.contains("link") { link } else { None },
        links: num(9),
        describe: lines.next().unwrap_or_default().trim().to_string(),
    }
}

/// Ordner zählen: (Dateien, Ordner, Byte).
#[tauri::command]
pub(crate) async fn sftp_count(files: State<'_, Files>, sid: String, path: String) -> Result<(u64, u64, u64), String> {
    let out = ssh_files(&files, &sid).await?.exec(&fileops::count_script(&path)?, false, None).await?;
    let n: Vec<u64> = out.split_whitespace().map(|v| v.parse().unwrap_or(0)).collect();
    Ok((n.first().copied().unwrap_or(0), n.get(1).copied().unwrap_or(0), n.get(2).copied().unwrap_or(0) * 1024))
}

#[tauri::command]
pub(crate) async fn sftp_hash(files: State<'_, Files>, sid: String, path: String, algo: String) -> Result<String, String> {
    let out = ssh_files(&files, &sid).await?.exec(&fileops::hash_script(&path, &algo)?, false, None).await?;
    let h = out.split_whitespace().next().unwrap_or_default().to_lowercase();
    if h.is_empty() || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("Unerwartete Antwort: {out}"));
    }
    Ok(h)
}

/// (gesamt, frei) in Byte am Ort auf dem Server.
#[tauri::command]
pub(crate) async fn sftp_free(files: State<'_, Files>, sid: String, path: String) -> Result<(u64, u64), String> {
    let out = ssh_files(&files, &sid).await?.exec(&fileops::free_script(if path.is_empty() { "." } else { &path })?, false, None).await?;
    let n: Vec<u64> = out.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    match n[..] {
        [t, f, ..] => Ok((t, f)),
        _ => Err("Freier Platz unbekannt".into()),
    }
}

/// Text in Dateien suchen; relative Pfade.
#[tauri::command]
pub(crate) async fn sftp_grep(files: State<'_, Files>, sid: String, dir: String, text: String, case: bool, hidden: bool) -> Result<Vec<String>, String> {
    let out = ssh_files(&files, &sid).await?.exec(&fileops::grep_script(&dir, &text, case, hidden)?, false, None).await?;
    Ok(out.lines().filter(|l| !l.is_empty()).map(String::from).collect())
}

/// Benutzer und Gruppen auf dem Server, für die Auswahl im Rechte-Dialog.
#[tauri::command]
pub(crate) async fn sftp_owners(files: State<'_, Files>, sid: String) -> Result<(Vec<String>, Vec<String>), String> {
    let out = ssh_files(&files, &sid).await?.exec(fileops::OWNERS_SCRIPT, false, None).await?;
    let (u, g) = out.split_once("\n--").unwrap_or((&out, ""));
    let list = |s: &str| s.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "--").map(String::from).collect();
    Ok((list(u), list(g)))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn local_archive(dir: String, names: Vec<String>, out: String, format: String, level: String, password: Option<String>) -> Result<String, String> {
    blocking(move || fileops::local_create(&dir, &names, &out, &format, &level, password.as_deref())).await
}

#[tauri::command]
pub(crate) async fn local_extract(archive: String, dest_dir: String, mode: String, password: Option<String>) -> Result<String, String> {
    blocking(move || fileops::local_extract(&archive, &dest_dir, &mode, password.as_deref())).await
}

#[tauri::command]
pub(crate) async fn local_archive_list(archive: String) -> Result<Vec<fileops::ArchiveItem>, String> {
    blocking(move || fileops::local_list_archive(&archive)).await
}

#[tauri::command]
pub(crate) async fn local_copy(op: String, src: String, dest_dir: String, name: String) -> Result<String, String> {
    blocking(move || fileops::local_copy(&op, &src, &dest_dir, &name)).await
}

#[tauri::command]
pub(crate) async fn local_props(path: String) -> Result<fileops::Props, String> {
    blocking(move || fileops::local_props(&path)).await
}

#[tauri::command]
pub(crate) async fn local_count(path: String) -> Result<(u64, u64, u64), String> {
    blocking(move || fileops::local_count(&path)).await
}

#[tauri::command]
pub(crate) async fn local_hash(path: String, algo: String) -> Result<String, String> {
    blocking(move || fileops::local_hash(&path, &algo)).await
}

#[tauri::command]
pub(crate) async fn local_free(path: String) -> Result<(u64, u64), String> {
    blocking(move || fileops::local_free(&path)).await
}

#[tauri::command]
pub(crate) async fn local_chmod(path: String, mode: u32, recursive: bool, file_mode: Option<u32>) -> Result<(), String> {
    blocking(move || fileops::local_chmod(&path, mode, recursive, file_mode)).await
}

#[tauri::command]
pub(crate) async fn local_grep(dir: String, text: String, case: bool, hidden: bool) -> Result<Vec<sftp::Entry>, String> {
    blocking(move || fileops::local_grep(&dir, &text, case, hidden)).await
}

#[cfg(test)]
mod props_tests {
    #[test]
    fn gnu_and_bsd() {
        let p = super::parse_props("regular file|1234|www-data|www-data|644|1700000000|1700000001|0|'/srv/a'|1|42\nHTML document, ASCII text");
        assert_eq!((p.kind.as_str(), p.size, p.perm, p.created, p.describe.as_str()), ("Datei", 1234, Some(0o644), None, "HTML document, ASCII text"));
        let l = super::parse_props("symbolic link|9|mike|staff|777|1|1|1|'/srv/l' -> '/etc/hosts'|1|7");
        assert_eq!((l.kind.as_str(), l.link.as_deref()), ("Verknüpfung", Some("/etc/hosts")));
        let b = super::parse_props("Symbolic Link|9|mike|staff|755|1|1|1|/etc/hosts|1|7");
        assert_eq!(b.link.as_deref(), Some("/etc/hosts"));
        let d = super::parse_props("Directory|96|mike|staff|755|1|1|1||3|7");
        assert_eq!((d.kind.as_str(), d.link), ("Ordner", None));
    }
}
