//! Aufruf über die Konsole (docs/hilfe/konsole.md): `sesam-remote "Büro-PC" --view shell`, `sesam-remote rdp://host --user mike`.
//! Alles wird hier zu einem sesam://-Link, den die Oberfläche wie einen Klick auf eine Verknüpfung öffnet. Namen werden
//! schon hier aufgelöst, damit ein Aufruf aus einer anderen Software eine klare Fehlermeldung und einen Exit-Code bekommt.
//! Passwörter nimmt Sesam bewusst nicht als Parameter an: Befehlszeilen sind für andere Programme sichtbar.

use crate::library::Connection;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub enum Cmd {
    /// Keine Parameter oder ein sesam://-Link (den das Deep-Link-Plugin übernimmt): normal starten.
    Start,
    Help,
    Version,
    List { json: bool },
    Mcp,
    /// Verbindungen ohne Geheimnisse in eine Datei (managed.rs), ohne Fenster; `group` leer = alle.
    Export { file: String, group: String },
    /// In der Oberfläche öffnen.
    Link(String),
}

/// Exit-Codes für aufrufende Software.
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_NOT_FOUND: i32 = 3;

#[derive(Debug, PartialEq)]
pub struct Error {
    pub code: i32,
    pub text: String,
}
fn usage(t: impl Into<String>) -> Error {
    Error { code: EXIT_USAGE, text: t.into() }
}
fn not_found(t: impl Into<String>) -> Error {
    Error { code: EXIT_NOT_FOUND, text: t.into() }
}

pub const HELP: &str = "Sesam Remote – Aufruf über die Konsole

  sesam-remote [ZIEL] [OPTIONEN]
  sesam [ZIEL] [OPTIONEN]        kurz, nach der Installation (Windows, .deb) bzw. Einstellungen › Über

ZIEL
  NAME oder ID                   gespeicherte Verbindung öffnen
  ssh://[benutzer@]host[:port]   schnelle Verbindung, nichts wird gespeichert;
                                 ebenso rdp://, vnc://, sftp://, ftp://, ftps://
  HOST --protocol rdp            schnelle Verbindung ohne Schema
  sesam://…                      Sesam-Link (wie eine Verknüpfung)

OPTIONEN
  --view desktop|shell|files     Ansicht (ohne: Standardansicht der Verbindung)
  --user NAME                    Benutzername (schnelle Verbindung)
  --port NUMMER                  Port (schnelle Verbindung)
  --protocol rdp|vnc|ssh|sftp|ftp|ftps
  --credential NAME              gespeicherte Zugangsdaten (Name oder ID) für die
                                 schnelle Verbindung; ohne fragt Sesam nach dem Passwort
  --fullscreen                   Desktop im Vollbild öffnen
  --workspace NAME               Arbeitsbereich öffnen
  --new                          Fenster «Neue Verbindung»
  --quick                        Fenster «Schnelle Verbindung»
  --list [--json]                gespeicherte Verbindungen auflisten (ohne Zugangsdaten)
  --import DATEI                 Verbindungen aus einer Datei übernehmen (Sesam-Export, .rdp,
                                 SSH-Konfiguration); Sesam zeigt vorher die Auswahl
  --export DATEI [--group NAME]  Verbindungen ohne Passwörter in eine Datei, z. B. für Intune
  --mcp                          MCP-Server für KI-Assistenten (stdio), siehe Hilfe › Konsole und KI-Assistenten
  --help, --version

Beispiele
  sesam-remote \"Büro-PC\"
  sesam-remote \"Webserver\" --view files
  sesam-remote rdp://10.0.0.5 --user CONTOSO\\mike --fullscreen
  sesam-remote 10.0.0.7 --protocol ssh --credential \"Admin-Schlüssel\"

Exit-Codes: 0 ok, 2 falscher Aufruf, 3 Verbindung, Zugangsdaten oder Arbeitsbereich nicht gefunden.
Passwörter nimmt Sesam nicht als Parameter an, weil andere Programme Befehlszeilen mitlesen können.
";

/// Was Sesam aus der Bibliothek braucht, um Namen aufzulösen.
#[derive(Default)]
pub struct Lib {
    pub connections: Vec<Connection>,
    /// (ID, Name) der gespeicherten Zugangsdaten.
    pub creds: Vec<(String, String)>,
    pub workspaces: Vec<String>,
}

impl Lib {
    pub fn load(library: &Path) -> Self {
        let creds = crate::creds::load(&library.with_file_name("credentials.json")).unwrap_or_default();
        Lib {
            connections: crate::library::load(library).unwrap_or_default(),
            creds: creds.into_iter().map(|c| (c.id, c.name)).collect(),
            workspaces: crate::jumps::workspaces(library),
        }
    }
}

/// Bibliothek ohne Tauri finden: portabler Ordner, sonst wie Tauris `app_data_dir` (Datenordner + Bundle-ID).
pub fn library_file() -> Option<PathBuf> {
    let dir = crate::portable::data_dir().or_else(|| dirs::data_dir().map(|d| d.join("ch.sesam.remote")))?;
    Some(dir.join("library.json"))
}

/// Name oder ID → Verbindung; gleiche Namen sind ein Fehler statt eines Zufallstreffers.
pub fn find_connection<'a>(lib: &'a Lib, key: &str) -> Result<&'a Connection, Error> {
    if let Some(c) = lib.connections.iter().find(|c| c.id == key) {
        return Ok(c);
    }
    let hits: Vec<_> = lib.connections.iter().filter(|c| c.name.trim().eq_ignore_ascii_case(key.trim())).collect();
    match hits.as_slice() {
        [c] => Ok(c),
        [] => Err(not_found(format!("Keine Verbindung «{key}» in der Bibliothek. «sesam-remote --list» zeigt alle."))),
        _ => Err(usage(format!(
            "Mehrere Verbindungen heissen «{key}». Bitte die ID angeben: {}",
            hits.iter().map(|c| format!("{} ({})", c.id, if c.group.is_empty() { "ohne Gruppe" } else { &c.group })).collect::<Vec<_>>().join(", ")
        ))),
    }
}

fn find_cred(lib: &Lib, key: &str) -> Result<String, Error> {
    let hits: Vec<_> = lib.creds.iter().filter(|(id, name)| id == key || name.trim().eq_ignore_ascii_case(key.trim())).collect();
    match hits.as_slice() {
        [(id, _)] => Ok(id.clone()),
        [] => Err(not_found(format!("Keine gespeicherten Zugangsdaten «{key}» (Einstellungen › Zugangsdaten)."))),
        _ => Err(usage(format!("Mehrere Zugangsdaten heissen «{key}». Bitte die ID angeben."))),
    }
}

const PROTOCOLS: [&str; 6] = ["rdp", "vnc", "ssh", "sftp", "ftp", "ftps"];
const VIEWS: [&str; 3] = ["desktop", "shell", "files"];

/// `[benutzer@]host[:port]`, IPv6 in Klammern.
fn split_target(t: &str) -> Result<(Option<String>, String, Option<u16>), Error> {
    let t = t.trim().trim_end_matches('/');
    let (user, rest) = match t.rfind('@') {
        Some(i) if i > 0 => (Some(t[..i].to_string()), &t[i + 1..]),
        _ => (None, t),
    };
    let (host, port) = if let Some(r) = rest.strip_prefix('[') {
        let (h, after) = r.split_once(']').ok_or_else(|| usage(format!("Adresse «{t}» unvollständig")))?;
        (h.to_string(), after.strip_prefix(':'))
    } else {
        match rest.split_once(':') {
            Some((h, p)) if !p.contains(':') => (h.to_string(), Some(p)),
            _ => (rest.to_string(), None),
        }
    };
    let port = port.map(|p| p.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| usage(format!("Port «{p}» ist keine Zahl von 1 bis 65535")))).transpose()?;
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c == '/') {
        return Err(usage(format!("«{t}» ist keine gültige Adresse")));
    }
    Ok((user, host, port))
}

fn link(host: &str, pairs: &[(&str, &str)]) -> String {
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs.iter().filter(|(_, v)| !v.is_empty()) {
        q.append_pair(k, v);
    }
    let q = q.finish();
    if q.is_empty() { format!("sesam://{host}") } else { format!("sesam://{host}?{q}") }
}

/// `args` ohne Programmnamen.
pub fn parse(args: &[String], lib: &Lib) -> Result<Cmd, Error> {
    let mut target: Option<String> = None;
    let mut opt: std::collections::HashMap<&'static str, String> = Default::default();
    let mut flags: Vec<&'static str> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        match name {
            "-h" | "-?" | "/?" | "--help" => return Ok(Cmd::Help),
            "-V" | "--version" => return Ok(Cmd::Version),
            "--mcp" => return Ok(Cmd::Mcp),
            "--list" | "--json" | "--fullscreen" | "--new" | "--quick" => flags.push(match name {
                "--list" => "list",
                "--json" => "json",
                "--fullscreen" => "fullscreen",
                "--new" => "new",
                _ => "quick",
            }),
            "--view" | "--user" | "--port" | "--protocol" | "--credential" | "--workspace" | "--import" | "--export" | "--group" => {
                let key = &name[2..];
                let key: &'static str = ["view", "user", "port", "protocol", "credential", "workspace", "import", "export", "group"].into_iter().find(|k| *k == key).unwrap();
                let v = inline.or_else(|| it.next().cloned()).ok_or_else(|| usage(format!("{name} braucht einen Wert")))?;
                opt.insert(key, v);
            }
            n if n.starts_with('-') && n.len() > 1 => return Err(usage(format!("Unbekannte Option «{n}». «sesam-remote --help» zeigt alle."))),
            _ if target.is_some() => return Err(usage(format!("Nur ein Ziel möglich, «{a}» ist zu viel. Namen mit Leerzeichen in Anführungszeichen setzen."))),
            _ => target = Some(a.clone()),
        }
    }
    let has = |f: &str| flags.contains(&f);
    if let Some(file) = opt.get("export") {
        return Ok(Cmd::Export { file: file.clone(), group: opt.get("group").cloned().unwrap_or_default() });
    }
    if let Some(file) = opt.get("import") {
        // Die laufende App hat ein anderes Arbeitsverzeichnis: Pfad hier vollständig machen
        let p = std::path::absolute(file).map_err(|e| usage(format!("{file}: {e}")))?;
        if !p.is_file() {
            return Err(not_found(format!("Datei «{file}» gibt es nicht")));
        }
        return Ok(Cmd::Link(link("import", &[("file", &p.to_string_lossy())])));
    }
    if has("list") {
        return Ok(Cmd::List { json: has("json") });
    }
    let view = opt.get("view").map(|v| v.to_ascii_lowercase()).unwrap_or_default();
    if !view.is_empty() && !VIEWS.contains(&view.as_str()) {
        return Err(usage(format!("--view kennt desktop, shell und files, nicht «{view}»")));
    }
    let fs = if has("fullscreen") { "1" } else { "" };
    if has("new") || has("quick") {
        return Ok(Cmd::Link(link(if has("new") { "new" } else { "quick" }, &[])));
    }
    if let Some(w) = opt.get("workspace") {
        let name = lib.workspaces.iter().find(|x| x.eq_ignore_ascii_case(w.trim())).ok_or_else(|| not_found(format!("Kein Arbeitsbereich «{w}»")))?;
        return Ok(Cmd::Link(link("workspace", &[("name", name)])));
    }
    let Some(target) = target else {
        return if opt.is_empty() && flags.is_empty() { Ok(Cmd::Start) } else { Err(usage("Ziel fehlt: Name einer Verbindung oder Adresse wie rdp://host")) };
    };
    if target.to_ascii_lowercase().starts_with("sesam:") {
        return Ok(Cmd::Start); // Deep-Link-Plugin
    }
    // Schema im Ziel oder --protocol: schnelle Verbindung
    let scheme = target.split_once("://").map(|(s, r)| (s.to_ascii_lowercase(), r.to_string()));
    let proto = match (&scheme, opt.get("protocol")) {
        (Some((s, _)), _) => Some(s.clone()),
        (None, Some(p)) => Some(p.to_ascii_lowercase()),
        _ => None,
    };
    if let Some(proto) = proto {
        if !PROTOCOLS.contains(&proto.as_str()) {
            return Err(usage(format!("Protokoll «{proto}» kennt Sesam nicht (rdp, vnc, ssh, sftp, ftp, ftps)")));
        }
        let (u, host, p) = split_target(scheme.as_ref().map_or(target.as_str(), |(_, r)| r.as_str()))?;
        let port = match opt.get("port") {
            Some(p) => Some(p.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| usage(format!("--port «{p}» ist keine Zahl von 1 bis 65535")))?),
            None => p,
        };
        let user = opt.get("user").cloned().or(u).unwrap_or_default();
        let cred = opt.get("credential").map(|c| find_cred(lib, c)).transpose()?.unwrap_or_default();
        let port = port.map(|p| p.to_string()).unwrap_or_default();
        return Ok(Cmd::Link(link("connect", &[("proto", &proto), ("host", &host), ("port", &port), ("user", &user), ("credential", &cred), ("view", &view), ("fullscreen", fs)])));
    }
    for k in ["user", "port", "credential"] {
        if opt.contains_key(k) {
            return Err(usage(format!("--{k} gilt nur für schnelle Verbindungen (Adresse mit Schema oder --protocol); gespeicherte Verbindungen nehmen ihre eigenen Angaben")));
        }
    }
    let c = find_connection(lib, &target)?;
    Ok(Cmd::Link(link("open", &[("id", &c.id), ("view", &view), ("fullscreen", fs)])))
}

/// Dienste einer Verbindung für Liste und MCP.
pub fn services(c: &Connection) -> Vec<String> {
    let mut s = Vec::new();
    if let Some(p) = c.rdp_port {
        s.push(format!("rdp:{p}"));
    }
    if let Some(p) = c.vnc_port {
        s.push(format!("vnc:{p}"));
    }
    if let Some(p) = c.ssh_port {
        s.push(format!("ssh:{p}"));
    }
    if let Some(p) = c.ftp_port {
        s.push(format!("ftp:{p}"));
    }
    s
}

/// Verbindung ohne Geheimnisse und ohne interne Felder.
pub fn summary(c: &Connection) -> serde_json::Value {
    serde_json::json!({ "id": c.id, "name": c.name, "group": c.group, "address": c.address, "user": c.user, "os": c.os, "services": services(c), "defaultView": c.default_view })
}

/// `--export`: wie «Exportieren …» in der App (commands/library.rs connections_export).
pub fn export(file: &str, group: &str) -> Result<String, Error> {
    let library = &library_file().ok_or_else(|| usage("Kein Datenordner für die Bibliothek gefunden"))?;
    let items: Vec<Connection> = crate::library::load(library).map_err(usage)?.into_iter().filter(|c| group.is_empty() || c.group.eq_ignore_ascii_case(group.trim())).collect();
    if items.is_empty() {
        return Err(not_found(if group.is_empty() { "Die Bibliothek ist leer.".to_string() } else { format!("Keine Verbindungen in der Gruppe «{group}»") }));
    }
    let groups = crate::library::merged_groups(crate::library::load_groups(&library.with_file_name("groups.json")).unwrap_or_default(), &items);
    std::fs::write(file, crate::managed::export(&items, &groups).map_err(usage)?).map_err(|e| usage(format!("{file}: {e}")))?;
    Ok(format!("{} Verbindung(en) nach {file} exportiert, ohne Passwörter und Zugangsdaten.\n", items.len()))
}

pub fn list_text(lib: &Lib, json: bool) -> String {
    let mut items: Vec<_> = lib.connections.iter().collect();
    items.sort_by(|a, b| (a.group.to_lowercase(), a.name.to_lowercase()).cmp(&(b.group.to_lowercase(), b.name.to_lowercase())));
    if json {
        return serde_json::to_string_pretty(&items.iter().map(|c| summary(c)).collect::<Vec<_>>()).unwrap_or_default() + "\n";
    }
    if items.is_empty() {
        return "Die Bibliothek ist leer.\n".into();
    }
    let w = items.iter().map(|c| c.name.chars().count()).max().unwrap_or(0).min(40);
    items.iter().map(|c| format!("{:<w$}  {:<14}  {:<28}  {}\n", c.name, c.group, c.address, services(c).join(" "))).collect()
}

const DETACHED: &str = "SESAM_DETACHED";

/// Kam dieser Prozess aus `detach`? Die Marke verschwindet gleich wieder, sonst erbten sie die Shells im
/// lokalen Terminal und ein «sesam» dort hielte die Konsole fest.
pub fn take_detached_mark() -> bool {
    let set = std::env::var_os(DETACHED).is_some();
    // SAFETY: läuft als Erstes in `run()`, bevor weitere Threads entstehen
    unsafe { std::env::remove_var(DETACHED) };
    set
}

/// Mit einer Konsole verbunden: Unix-Terminal bzw. Windows-Konsole des aufrufenden Programms (eine Batch-Datei wie
/// sesam.cmd wartet sonst, bis Sesam beendet ist).
fn from_console() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{AttachConsole, FreeConsole, ATTACH_PARENT_PROCESS};
        if AttachConsole(ATTACH_PARENT_PROCESS).is_ok() {
            let _ = FreeConsole();
            return true;
        }
        false
    }
    #[cfg(not(windows))]
    {
        use std::io::IsTerminal;
        std::io::stderr().is_terminal()
    }
}

/// Oberfläche losgelöst von der Konsole starten (gleiche Parameter); `true` = dieser Prozess kann enden.
/// Nur im Release: `tauri dev` braucht den Prozess im Terminal.
pub fn detach(args: &[String]) -> bool {
    if cfg!(debug_assertions) || !from_console() {
        return false;
    }
    // AppImage: die eingehängte Datei verschwindet mit diesem Prozess, darum die AppImage selbst starten
    let Some(exe) = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok()) else { return false };
    let mut c = std::process::Command::new(exe);
    c.args(args).env(DETACHED, "1").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0); // Strg+C und Schliessen des Terminals treffen Sesam nicht
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0000_0008); // DETACHED_PROCESS
    c.spawn().is_ok()
}

/// Kurzbefehl «sesam» für macOS und die Linux-AppImage (Windows: MSI, .deb: Paket). `(Ziel, Inhalt)`;
/// `None`, wenn nicht nötig oder schon eingerichtet.
pub fn command_offer() -> Option<(PathBuf, String)> {
    if cfg!(windows) {
        return None;
    }
    let exe = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok())?;
    if exe.starts_with("/usr/") {
        return None; // .deb legt /usr/bin/sesam selbst an
    }
    let target = if cfg!(target_os = "macos") { PathBuf::from("/usr/local/bin/sesam") } else { dirs::home_dir()?.join(".local/bin/sesam") };
    let body = command_script(&exe);
    (std::fs::read_to_string(&target).ok().as_deref() != Some(body.as_str())).then_some((target, body))
}

/// Kleines Skript statt eines Links: Sesam findet so seinen echten Ort (portabler Betrieb, Mac-App).
pub fn command_script(exe: &Path) -> String {
    format!("#!/bin/sh\n# Sesam Remote: Kurzbefehl «sesam» (Einstellungen › Über)\nexec '{}' \"$@\"\n", exe.to_string_lossy().replace('\'', "'\\''"))
}

/// Schreibt den Kurzbefehl; macOS fragt dafür nach dem Administrator-Passwort (/usr/local/bin gehört root).
pub fn command_install() -> Result<String, String> {
    let (target, body) = command_offer().ok_or("Der Befehl «sesam» ist schon eingerichtet.")?;
    #[cfg(target_os = "macos")]
    {
        let tmp = std::env::temp_dir().join(format!("sesam-befehl-{}", std::process::id()));
        std::fs::write(&tmp, &body).map_err(|e| e.to_string())?;
        let q = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"));
        let sh = format!("mkdir -p /usr/local/bin && install -m 755 {} {}", q(&tmp), q(&target));
        let script = format!("do shell script \"{}\" with administrator privileges", sh.replace('\\', "\\\\").replace('"', "\\\""));
        let out = std::process::Command::new("osascript").args(["-e", &script]).output().map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&tmp);
        let out = out?;
        if !out.status.success() {
            return Err(format!("Nicht eingerichtet: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        return Ok(format!("In einem neuen Terminal-Fenster startet «sesam» jetzt Sesam ({}).", target.display()));
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let dir = target.parent().ok_or("Kein Ordner")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        std::fs::write(&target, body).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        let on_path = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d == dir));
        Ok(if on_path {
            format!("In einem neuen Terminal startet «sesam» jetzt Sesam ({}).", target.display())
        } else {
            format!("Eingerichtet in {}. Der Ordner kommt bei der nächsten Anmeldung in PATH; bis dahin den vollen Pfad nehmen.", target.display())
        })
    }
}

/// Windows-Release ist eine Fenster-App ohne eigene Konsole: Ausgabe in die Konsole, aus der Sesam gestartet wurde.
/// Umgeleitete Kanäle (`sesam --version > datei`, `| findstr`) bleiben: AttachConsole setzt sonst alle drei
/// auf die Konsole zurück und die Datei bliebe leer.
pub fn attach_console() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{
            AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        let kept: Vec<_> = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
            .into_iter()
            .filter_map(|k| GetStdHandle(k).ok().filter(|h| !h.is_invalid() && !h.0.is_null()).map(|h| (k, h)))
            .collect();
        if kept.len() == 3 {
            return; // alles umgeleitet, keine Konsole nötig
        }
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        for (k, h) in kept {
            let _ = SetStdHandle(k, h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(id: &str, name: &str) -> Connection {
        Connection { id: id.into(), name: name.into(), address: "10.0.0.1".into(), ssh_port: Some(22), ..Default::default() }
    }
    fn lib() -> Lib {
        Lib {
            connections: vec![conn("a1", "Büro-PC"), conn("b2", "Web"), conn("c3", "Web")],
            creds: vec![("k1".into(), "Admin-Schlüssel".into())],
            workspaces: vec!["Morgen".into()],
        }
    }
    fn p(a: &[&str]) -> Result<Cmd, Error> {
        parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &lib())
    }
    fn l(s: &str) -> Result<Cmd, Error> {
        Ok(Cmd::Link(s.into()))
    }

    #[test]
    fn gespeicherte_verbindung() {
        assert_eq!(p(&["büro-pc"]), l("sesam://open?id=a1"));
        assert_eq!(p(&["a1", "--view", "files", "--fullscreen"]), l("sesam://open?id=a1&view=files&fullscreen=1"));
        assert_eq!(p(&["b2", "--view=shell"]), l("sesam://open?id=b2&view=shell"));
        assert_eq!(p(&["Web"]).unwrap_err().code, EXIT_USAGE); // zwei gleiche Namen
        assert_eq!(p(&["Fehlt"]).unwrap_err().code, EXIT_NOT_FOUND);
        assert_eq!(p(&["a1", "--user", "x"]).unwrap_err().code, EXIT_USAGE);
        assert_eq!(p(&["a1", "--view", "tv"]).unwrap_err().code, EXIT_USAGE);
    }

    #[test]
    fn schnelle_verbindung() {
        assert_eq!(p(&["rdp://10.0.0.5:3390", "--user", "CONTOSO\\mike"]), l("sesam://connect?proto=rdp&host=10.0.0.5&port=3390&user=CONTOSO%5Cmike"));
        assert_eq!(p(&["ssh://root@[fe80::1]:2222"]), l("sesam://connect?proto=ssh&host=fe80%3A%3A1&port=2222&user=root"));
        assert_eq!(p(&["10.0.0.7", "--protocol", "SSH", "--credential", "admin-schlüssel"]), l("sesam://connect?proto=ssh&host=10.0.0.7&credential=k1"));
        assert_eq!(p(&["vnc://host", "--port", "5901"]), l("sesam://connect?proto=vnc&host=host&port=5901"));
        assert_eq!(p(&["telnet://host"]).unwrap_err().code, EXIT_USAGE);
        assert_eq!(p(&["rdp://host:99999"]).unwrap_err().code, EXIT_USAGE);
        assert_eq!(p(&["rdp://"]).unwrap_err().code, EXIT_USAGE);
        assert_eq!(p(&["ssh://h", "--credential", "nix"]).unwrap_err().code, EXIT_NOT_FOUND);
    }

    #[test]
    fn kurzbefehl_skript() {
        assert_eq!(command_script(Path::new("/Applications/Sesam Remote.app/Contents/MacOS/sesam-remote")), "#!/bin/sh\n# Sesam Remote: Kurzbefehl «sesam» (Einstellungen › Über)\nexec '/Applications/Sesam Remote.app/Contents/MacOS/sesam-remote' \"$@\"\n");
        assert!(command_script(Path::new("/home/a'b/x")).contains("exec '/home/a'\\''b/x'"));
    }

    #[test]
    fn sonstiges() {
        assert_eq!(p(&[]), Ok(Cmd::Start));
        assert_eq!(p(&["sesam://open?id=a1"]), Ok(Cmd::Start));
        assert_eq!(p(&["--list", "--json"]), Ok(Cmd::List { json: true }));
        assert_eq!(p(&["/?"]), Ok(Cmd::Help));
        assert_eq!(p(&["--mcp"]), Ok(Cmd::Mcp));
        assert_eq!(p(&["--quick"]), l("sesam://quick"));
        assert_eq!(p(&["--workspace", "morgen"]), l("sesam://workspace?name=Morgen"));
        assert_eq!(p(&["--workspace", "x"]).unwrap_err().code, EXIT_NOT_FOUND);
        assert_eq!(p(&["--bogus"]).unwrap_err().code, EXIT_USAGE);
        assert_eq!(p(&["a", "b"]).unwrap_err().code, EXIT_USAGE);
        assert_eq!(p(&["--view"]).unwrap_err().code, EXIT_USAGE);
        assert_eq!(p(&["--export", "a.json", "--group", "Büro"]), Ok(Cmd::Export { file: "a.json".into(), group: "Büro".into() }));
        assert_eq!(p(&["--import", "/gibt/es/nicht.json"]).unwrap_err().code, EXIT_NOT_FOUND);
        let f = std::env::temp_dir().join("sesam cli import.json");
        std::fs::write(&f, "[]").unwrap();
        assert_eq!(p(&["--import", f.to_str().unwrap()]), l(&format!("sesam://import?file={}", url::form_urlencoded::byte_serialize(f.to_string_lossy().as_bytes()).collect::<String>())));
    }
}
