//! SSH-Shell und lokale Terminals.

use crate::forward::Rule;
use crate::*;

/// Pfad der Bibliothek für Stellen ohne Tauri-State (Sprungserver nachschlagen).
pub(crate) static LIBRARY_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub(crate) fn ssh_target(c: &Connection, trust: Option<String>) -> Result<ssh::Target, String> {
    let mut t = ssh_target_direct(c, trust)?;
    if !c.jump_host.is_empty() {
        let path = LIBRARY_FILE.get().ok_or("Bibliothek nicht geladen")?;
        let j = find(&LibraryPath(path.clone()), &c.jump_host).map_err(|_| "Sprungserver nicht mehr in der Bibliothek".to_string())?;
        // Nur eine Stufe: der Sprungserver selbst verbindet direkt.
        t.jump = Some(Box::new(ssh_target_direct(&j, None)?));
    }
    Ok(t)
}

pub(crate) fn ssh_target_direct(c: &Connection, trust: Option<String>) -> Result<ssh::Target, String> {
    let (password, key) = (login_secret(c, Kind::Password)?, login_secret(c, Kind::SshKey)?);
    // Laut Bibliothek gespeichert, im Schlüsselbund aber nicht (anderer Build, Gerät gewechselt, Sicherung ohne Geheimnisse):
    // klar sagen statt nur «Anmeldung abgelehnt».
    let missing = [(c.has_password && c.credential_id.is_none() && password.is_none(), "Passwort"), (c.has_key && c.credential_id.is_none() && key.is_none(), "SSH-Schlüssel")];
    for (gone, what) in missing {
        if gone {
            tracing::warn!(conn = %c.id, "{what} laut Bibliothek gespeichert, im Schlüsselbund aber nicht gefunden");
        }
    }
    if password.is_none() && key.is_none() && missing.iter().any(|(g, _)| *g) && !c.ssh_agent {
        let what = match (missing[0].0, missing[1].0) {
            (true, true) => "Passwort und der SSH-Schlüssel fehlen",
            (true, false) => "Passwort fehlt",
            _ => "SSH-Schlüssel fehlt",
        };
        let art = if missing[0].0 { "Das gespeicherte" } else { "Der gespeicherte" };
        return Err(format!("{art} {what} im Schlüsselbund dieses Geräts (Verbindung «{}»). Bitte unter «Bearbeiten» neu eintragen.", c.name));
    }
    Ok(ssh::Target {
        host: c.address.clone(),
        port: c.ssh_port.ok_or_else(|| format!("SSH ist für «{}» ausgeschaltet", c.name))?,
        user: c.user.clone(),
        password,
        key,
        trusted: trust,
        opts: ssh::Options {
            legacy: c.ssh_legacy,
            keepalive: c.ssh_keepalive,
            compression: c.ssh_compression,
            agent: c.ssh_agent,
            agent_forward: c.agent_forward,
        },
        forwards: Vec::new(), remotes: Default::default(),
        jump: None,
        totp: login_totp(c)?,
    })
}

#[tauri::command]
pub(crate) async fn shell_open(
    path: State<'_, LibraryPath>,
    shells: State<'_, ssh::Shells>,
    id: String,
    cols: u32,
    rows: u32,
    trust: Option<String>,
    slot: Option<u32>,
    on_event: Channel<ssh::ShellEvent>,
) -> Result<String, String> {
    let c = find(&path, &id)?;
    let mut t = ssh_target(&c, trust)?;
    t.forwards = c.forwards.iter().map(|l| forward::parse(l)).collect::<Result<_, _>>()?;
    let relay = relay::Relay::new(on_event);
    // Gehaltene Shell: je Verbindung und Tab-Nummer eine tmux-Sitzung, beim Neuverbinden wieder angehängt.
    let hold = (c.persist_shell == "tmux").then(|| format!("sesam-{}-{}", c.id.chars().filter(char::is_ascii_alphanumeric).take(8).collect::<String>(), slot.unwrap_or(0)));
    let shell = ssh::open_with(t, cols, rows, relay.clone(), hold.as_deref()).await?;
    let sid = new_sid(&c.id);
    touch(&path, &c.id);
    shells.0.lock().await.insert(sid.clone(), shell);
    relay::SHELLS.lock().unwrap().insert(sid.clone(), relay);
    Ok(sid)
}

#[tauri::command]
pub(crate) async fn shell_write(shells: State<'_, ssh::Shells>, sid: String, data: Vec<u8>) -> Result<(), String> {
    if let Some(t) = local_term(&sid) {
        return t.write(&data);
    }
    if let Some(r) = line::send(&sid, line::Cmd::Data(data.clone())) {
        return r;
    }
    shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.write(data).await
}

/// Lokales Terminal zu dieser Sitzungs-ID (die Shell-Befehle bedienen SSH und lokal gleich).
pub(crate) fn local_term(sid: &str) -> Option<Arc<localterm::Term>> {
    localterm::TERMS.lock().unwrap().get(sid).cloned()
}

/// Lokales Terminal mit einem Profil starten (PowerShell, cmd, WSL, zsh, Python …).
#[tauri::command]
pub(crate) fn term_open(profile: localterm::Spec, cols: u16, rows: u16, on_event: Channel<ssh::ShellEvent>) -> Result<String, String> {
    let relay = relay::Relay::new(on_event);
    let term = localterm::open(&profile, cols, rows, relay.clone())?;
    let sid = new_sid("local");
    localterm::TERMS.lock().unwrap().insert(sid.clone(), term);
    relay::SHELLS.lock().unwrap().insert(sid.clone(), relay);
    Ok(sid)
}

/// Konsole über Telnet oder die serielle Schnittstelle (`via`: "telnet" | "serial").
#[tauri::command]
pub(crate) async fn line_open(path: State<'_, LibraryPath>, id: String, via: String, cols: u16, rows: u16, on_event: Channel<ssh::ShellEvent>) -> Result<String, String> {
    let c = find(&path, &id)?;
    let relay = relay::Relay::new(on_event);
    let tx = match via.as_str() {
        "telnet" => line::telnet(&c.address, c.telnet_port.ok_or("Telnet ist für diese Verbindung ausgeschaltet")?, cols, rows, relay.clone()).await?,
        "serial" => line::serial(&line::parse_serial(&c.serial)?, relay.clone())?,
        _ => return Err("Unbekannte Konsole".into()),
    };
    let sid = new_sid(&c.id);
    touch(&path, &c.id);
    line::LINES.lock().unwrap().insert(sid.clone(), tx);
    relay::SHELLS.lock().unwrap().insert(sid.clone(), relay);
    Ok(sid)
}

/// Shell über Mosh: `mosh-server` über SSH starten, dann über UDP verbinden. Geht das nicht (Server ohne Mosh, UDP gesperrt),
/// beginnt der Fehler mit `MOSH:`, und die Oberfläche nimmt SSH.
#[tauri::command]
pub(crate) async fn mosh_open(path: State<'_, LibraryPath>, shells: State<'_, ssh::Shells>, id: String, cols: u16, rows: u16, trust: Option<String>, on_event: Channel<ssh::ShellEvent>) -> Result<String, String> {
    use scp::Remote;
    let c = find(&path, &id)?;
    if !c.jump_host.is_empty() {
        return Err(format!("MOSH:{}", "Mosh geht nicht über einen Sprungserver"));
    }
    let mut t = ssh_target(&c, trust)?;
    t.forwards = c.forwards.iter().map(|l| forward::parse(l)).collect::<Result<_, _>>()?;
    let relay = relay::Relay::new(on_event);
    let h = Arc::new(ssh::connect(&t).await?);
    let mosh = async {
        let o = h.run(ssh::posix(mosh::START)).await?;
        let start = mosh::parse_start(&String::from_utf8_lossy(&[o.out, o.err].concat()))?;
        mosh::open(&c.address, start, cols, rows, relay.clone()).await
    };
    let tx = match mosh.await {
        Ok(tx) => tx,
        Err(e) => {
            let _ = h.disconnect(russh::Disconnect::ByApplication, "", "de").await;
            return Err(format!("MOSH:{e}"));
        }
    };
    let note = relay.clone();
    let forwards = forward::start(&h, &t.forwards, &t.remotes, move |m| {
        let _ = note.send(ssh::ShellEvent::Note { text: m.to_string() });
    })
    .await;
    let sid = new_sid(&c.id);
    touch(&path, &c.id);
    line::LINES.lock().unwrap().insert(sid.clone(), tx);
    shells.0.lock().await.insert(sid.clone(), ssh::Shell::companion(h, forwards, t.remotes.clone()));
    relay::SHELLS.lock().unwrap().insert(sid.clone(), relay);
    Ok(sid)
}

// ---------- Gemeinsame Sitzung (src/share.rs) ----------

/// Shell `sid` teilen; gibt den Link zurück. Läuft sie über SSH, kommt der Weg über den Server dazu.
#[tauri::command]
pub(crate) async fn share_start(path: State<'_, LibraryPath>, shells: State<'_, ssh::Shells>, sid: String, conn: String, name: String, on_event: Channel<share::HostEvent>) -> Result<String, String> {
    let mut s = share::start(name, on_event).await?;
    let ssh = shells.0.lock().await.get(&sid).map(|x| (x.handle(), x.remotes.clone()));
    let port = s.port;
    if let (Some((h, remotes)), Ok(c)) = (ssh, find(&path, &conn)) {
        // Der Server vergibt mit russh keinen freien Port über eine schon benutzte Regel: zufällige Ports probieren.
        for _ in 0..3 {
            let mut r = [0u8; 2];
            let _ = getrandom::fill(&mut r);
            let rule = Rule::Remote { listen: 40000 + u16::from_be_bytes(r) % 20000, host: "127.0.0.1".into(), port };
            if forward::open(&h, &rule, &remotes).await.is_ok() {
                if let Rule::Remote { listen, .. } = &rule {
                    (s.invite.s, s.invite.p) = (c.address.clone(), *listen);
                }
                s.remote = Some(rule);
                break;
            }
        }
    }
    let link = s.invite.link();
    share::SHARES.lock().unwrap().insert(sid, s);
    Ok(link)
}

/// `data` in Base64: Ausgaben gehen so schneller über die Brücke als als Zahlenliste.
#[tauri::command]
pub(crate) fn share_send(sid: String, guest: u32, data: String, cols: Option<u16>, rows: Option<u16>) -> Result<(), String> {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
    share::send(&sid, guest, data, cols.zip(rows))
}
#[tauri::command]
pub(crate) fn share_permit(sid: String, guest: u32, allowed: bool, typing: bool) -> Result<(), String> {
    share::permit(&sid, guest, allowed, typing)
}
#[tauri::command]
pub(crate) async fn share_stop(shells: State<'_, ssh::Shells>, sid: String) -> Result<(), String> {
    let gone = share::SHARES.lock().unwrap().remove(&sid);
    if let Some(rule) = gone.and_then(|s| s.remote.clone()) {
        let ssh = shells.0.lock().await.get(&sid).map(|x| (x.handle(), x.remotes.clone()));
        if let Some((h, remotes)) = ssh {
            forward::close_remote(&h, &rule, &remotes).await;
        }
    }
    Ok(())
}

/// Name der geteilten Verbindung aus einem Link, für die Rückfrage vor dem Beitreten.
#[tauri::command]
pub(crate) fn share_info(link: String) -> Result<String, String> {
    share::Invite::parse(&link).map(|i| i.n.chars().filter(|c| !c.is_control()).collect())
}

/// Einer gemeinsamen Sitzung beitreten: direkt, sonst über eine eigene SSH-Verbindung zum selben Server.
#[tauri::command]
pub(crate) async fn share_join(path: State<'_, LibraryPath>, link: String, name: String, on_event: Channel<ssh::ShellEvent>) -> Result<String, String> {
    let mut i = share::Invite::parse(&link)?;
    let mut line = share::direct(&i).await;
    let mut hint = String::new();
    if line.is_none() && i.p != 0 {
        let host = i.s.to_lowercase();
        let c = library::load(&path.0)?.into_iter().find(|c| c.ssh_port.is_some() && c.address.trim().to_lowercase() == host);
        match c {
            None => hint = format!(" Über den Server geht es auch: dafür braucht es eine eigene SSH-Verbindung zu {} in der Bibliothek.", i.s),
            Some(c) => {
                let h = Arc::new(ssh::connect(&ssh_target(&c, None)?).await.map_err(|e| {
                    if e.starts_with(ssh::HOSTKEY_UNKNOWN) { format!("«{}» zuerst einmal selbst verbinden, damit Sesam den Server kennt.", c.name) } else { format!("{}: {e}", c.name) }
                })?);
                let (rule, task) = forward::open_free(&h, "127.0.0.1", i.p).await?;
                if let Rule::Local { listen, .. } = rule {
                    i.a = vec![([127, 0, 0, 1], listen).into()];
                    line = share::direct(&i).await;
                }
                // Der Lauscher wird nicht mehr gebraucht; die offene Verbindung läuft in ihrem eigenen Task weiter.
                task.abort();
            }
        }
    }
    let line = line.ok_or_else(|| format!("Nicht erreichbar. Beide müssen im selben Netz oder VPN sein, und die Freigabe muss noch laufen.{hint}"))?;
    let relay = relay::Relay::new(on_event);
    let sid = new_sid("share");
    line::LINES.lock().unwrap().insert(sid.clone(), share::join(line, &name, relay.clone()));
    relay::SHELLS.lock().unwrap().insert(sid.clone(), relay);
    Ok(sid)
}

/// BREAK auf der Leitung (seriell und Telnet).
#[tauri::command]
pub(crate) fn line_break(sid: String) -> Result<(), String> {
    line::send(&sid, line::Cmd::Break).ok_or("Keine serielle Verbindung")?
}

/// Serielle Anschlüsse dieses Computers, USB-Adapter zuerst.
#[tauri::command]
pub(crate) async fn serial_ports() -> Vec<line::Port> {
    tauri::async_runtime::spawn_blocking(line::ports).await.unwrap_or_default()
}

/// Erkanntes Betriebssystem eintragen (nur wenn noch keins gewählt ist), für das Symbol in der Bibliothek.
#[tauri::command]
pub(crate) fn conn_set_os(path: State<LibraryPath>, id: String, os: String) -> Result<bool, String> {
    if !["raspberry", "ubuntu", "linux"].contains(&os.as_str()) {
        return Err("Unbekanntes System".into());
    }
    let _g = LIBRARY_LOCK.lock().unwrap();
    let mut lib = library::load(&path.0)?;
    let Some(c) = lib.iter_mut().find(|c| c.id == id) else { return Ok(false) };
    if !(c.os.is_empty() || (c.os == "linux" && os != "linux")) {
        return Ok(false);
    }
    c.os = os;
    library::save(&path.0, &lib)?;
    Ok(true)
}

/// Dateien auf die Shell gezogen: über dieselbe SSH-Verbindung (eigener SFTP-Kanal) in `dir` laden
/// ("" = Home), nie überschreiben. Gibt die Pfade auf dem Server zurück.
#[tauri::command]
pub(crate) async fn shell_upload(shells: State<'_, ssh::Shells>, sid: String, files: Vec<String>, dir: String) -> Result<Vec<String>, String> {
    let h = shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.handle();
    let s = Arc::new(sftp::over(&h).await?);
    let dir = if dir.trim().is_empty() { s.s.canonicalize(".").await.map_err(|e| e.to_string())? } else { dir };
    let mut out = Vec::new();
    for f in files {
        out.push(sftp::upload(&s, std::path::Path::new(&f), &dir, false, |_| {}).await?);
    }
    Ok(out)
}

/// Tunnel einer offenen Shell (forward.rs): Schalter im Fenster «Ports und Tunnel» und Klick auf `localhost:3000` in der
/// Ausgabe. Sie enden mit der Shell.
#[tauri::command]
pub(crate) async fn shell_forwards(shells: State<'_, ssh::Shells>, sid: String) -> Result<Vec<String>, String> {
    let g = shells.0.lock().await;
    Ok(g.get(&sid).ok_or("Shell geschlossen")?.forwards.lock().unwrap().lines())
}

/// Regel (`L8080 localhost:80`, `R…`, `D…`) ein- oder ausschalten.
#[tauri::command]
pub(crate) async fn shell_forward_set(shells: State<'_, ssh::Shells>, sid: String, rule: String, on: bool) -> Result<(), String> {
    let rule = forward::parse(&rule)?;
    let (h, remotes) = {
        let g = shells.0.lock().await;
        let s = g.get(&sid).ok_or("Shell geschlossen")?;
        let running = s.forwards.lock().unwrap().lines().contains(&rule.line());
        if running == on {
            return Ok(());
        }
        if !on {
            s.forwards.lock().unwrap().stop(&rule);
        }
        (s.handle(), s.remotes.clone())
    };
    if !on {
        forward::close_remote(&h, &rule, &remotes).await;
        return Ok(());
    }
    let task = forward::open(&h, &rule, &remotes).await?;
    keep_forward(&shells, &sid, rule, task).await
}

/// `host:port` des Servers hier öffnen; gibt den lokalen Port zurück. Ist der Tunnel schon offen, denselben.
#[tauri::command]
pub(crate) async fn shell_forward_open(shells: State<'_, ssh::Shells>, sid: String, host: String, port: u16) -> Result<u16, String> {
    // Prüft Host und Port wie eine gespeicherte Regel.
    let Rule::Local { host, .. } = forward::parse(&Rule::Local { listen: 1, host, port }.line())? else { return Err("Ungültiges Ziel".into()) };
    let h = {
        let g = shells.0.lock().await;
        let s = g.get(&sid).ok_or("Shell geschlossen")?;
        if let Some(p) = s.forwards.lock().unwrap().local_to(&host, port) {
            return Ok(p);
        }
        s.handle()
    };
    let (rule, task) = forward::open_free(&h, &host, port).await?;
    let Rule::Local { listen, .. } = rule else { unreachable!() };
    keep_forward(&shells, &sid, rule, Some(task)).await?;
    Ok(listen)
}

async fn keep_forward(shells: &ssh::Shells, sid: &str, rule: Rule, task: Option<tokio::task::JoinHandle<()>>) -> Result<(), String> {
    match shells.0.lock().await.get(sid) {
        Some(s) => s.forwards.lock().unwrap().push(rule, task),
        None => {
            // Shell inzwischen geschlossen: nichts offen lassen.
            task.iter().for_each(|t| t.abort());
            return Err("Shell geschlossen".into());
        }
    }
    Ok(())
}

/// Lauschende TCP-Ports des Servers.
#[tauri::command]
pub(crate) async fn shell_ports(path: State<'_, LibraryPath>, shells: State<'_, ssh::Shells>, sid: String, id: String) -> Result<Vec<ports::Port>, String> {
    let h = shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.handle();
    ports::list(&h, find(&path, &id).is_ok_and(|c| c.os == "windows")).await
}

/// Weiterleitungen, die beim Öffnen jeder Shell dieser Verbindung starten.
#[tauri::command]
pub(crate) fn conn_set_forwards(path: State<LibraryPath>, id: String, forwards: Vec<String>) -> Result<(), String> {
    let _g = LIBRARY_LOCK.lock().unwrap();
    let mut lib = library::load(&path.0)?;
    let c = lib.iter_mut().find(|c| c.id == id).ok_or("Verbindung nicht gefunden")?;
    if c.managed_keys.iter().any(|k| k == "forwards") {
        return Err("Die Weiterleitungen dieser Verbindung gibt die IT vor.".into());
    }
    c.forwards = forwards;
    c.validate()?;
    library::save(&path.0, &lib)
}

/// Gehaltene Sesam-Shells (tmux) auf dem Server dieser Shell.
#[tauri::command]
pub(crate) async fn shell_held_list(shells: State<'_, ssh::Shells>, sid: String) -> Result<Vec<(String, bool, u64)>, String> {
    let h = shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.handle();
    ssh::tmux_list(&h).await
}

#[tauri::command]
pub(crate) async fn shell_held_kill(shells: State<'_, ssh::Shells>, sid: String, name: String) -> Result<(), String> {
    let h = shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.handle();
    ssh::tmux_kill(&h, &name).await
}

/// Shell dieser Verbindung künftig halten (tmux) bzw. nicht mehr.
#[tauri::command]
pub(crate) fn conn_set_persist(path: State<LibraryPath>, id: String, on: bool) -> Result<(), String> {
    let _g = LIBRARY_LOCK.lock().unwrap();
    let mut lib = library::load(&path.0)?;
    let c = lib.iter_mut().find(|c| c.id == id).ok_or("Verbindung nicht gefunden")?;
    c.persist_shell = if on { "tmux".into() } else { String::new() };
    library::save(&path.0, &lib)
}

/// Rechner der Shell befragen (Raspberry-Pi-Erkennung, Temperatur, Unterspannung).
#[tauri::command]
pub(crate) async fn shell_probe(shells: State<'_, ssh::Shells>, sid: String) -> Result<ssh::Probe, String> {
    let h = shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.handle();
    ssh::probe(&h).await
}

#[tauri::command]
pub(crate) async fn shell_resize(shells: State<'_, ssh::Shells>, sid: String, cols: u32, rows: u32) -> Result<(), String> {
    if let Some(t) = local_term(&sid) {
        return t.resize(cols.min(u16::MAX as u32) as u16, rows.min(u16::MAX as u32) as u16);
    }
    if let Some(r) = line::send(&sid, line::Cmd::Resize(cols.min(u16::MAX as u32) as u16, rows.min(u16::MAX as u32) as u16)) {
        return r;
    }
    shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.resize(cols, rows).await
}

#[tauri::command]
pub(crate) async fn shell_close(shells: State<'_, ssh::Shells>, sid: String) -> Result<(), String> {
    relay::SHELLS.lock().unwrap().remove(&sid);
    if let Some(t) = localterm::TERMS.lock().unwrap().remove(&sid) {
        t.close();
    }
    line::LINES.lock().unwrap().remove(&sid);
    share::SHARES.lock().unwrap().remove(&sid); // der Port auf dem Server endet mit der SSH-Verbindung
    if let Some(s) = shells.0.lock().await.remove(&sid) {
        s.close().await;
    }
    Ok(())
}

/// Antwort auf eine Rückfrage des SSH-Servers (Einmalcode usw.), `None` = abgebrochen.
#[tauri::command]
pub(crate) fn ssh_prompt_answer(id: u64, answers: Option<Vec<String>>) {
    ssh::answer(id, answers);
}

// ---------- Shell-Gedächtnis und «Erklären» ----------

const MEMORY_VAULT: &str = "sesam-memory";
const AI_VAULT: &str = "sesam-ai";

fn memory_key() -> Result<zeroize::Zeroizing<[u8; 32]>, String> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut k = zeroize::Zeroizing::new([0u8; 32]);
    match vault::get(MEMORY_VAULT, Kind::Password)? {
        Some(s) if b64.decode(&s).is_ok_and(|v| v.len() == 32) => k.copy_from_slice(&b64.decode(&s).unwrap()),
        _ => {
            getrandom::fill(k.as_mut()).map_err(|e| e.to_string())?;
            vault::set(MEMORY_VAULT, Kind::Password, &b64.encode(k.as_ref()))?;
        }
    }
    Ok(k)
}

fn memory_dir(path: &LibraryPath) -> PathBuf {
    path.0.with_file_name("memory")
}

/// Ausgabe einer Shell ins Gedächtnis (Steuersequenzen werden entfernt). `days`: Aufbewahrung.
#[tauri::command]
pub(crate) async fn memory_append(path: State<'_, LibraryPath>, conn: String, name: String, text: String, days: u32) -> Result<(), String> {
    let dir = memory_dir(&path);
    tauri::async_runtime::spawn_blocking(move || {
        let x = crate::memory::plain(&text);
        if x.trim().is_empty() {
            return Ok(());
        }
        let e = crate::memory::Entry { t: chrono::Utc::now().timestamp_millis(), c: conn, n: name.chars().take(200).collect(), x: x.chars().take(64 * 1024).collect() };
        crate::memory::append(&dir, &*memory_key()?, &e)?;
        crate::memory::prune(&dir, days.clamp(1, 3650) as i64);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn memory_search(path: State<'_, LibraryPath>, query: String) -> Result<Vec<crate::memory::Entry>, String> {
    let dir = memory_dir(&path);
    tauri::async_runtime::spawn_blocking(move || crate::memory::search(&dir, &*memory_key()?, &query, 100)).await.map_err(|e| e.to_string())?
}

/// Gedächtnis löschen (alle Tage, Schlüssel bleibt).
#[tauri::command]
pub(crate) fn memory_clear(path: State<LibraryPath>) -> Result<(), String> {
    match std::fs::remove_dir_all(memory_dir(&path)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Eigener Anthropic-Schlüssel für «Erklären»: mit `set` setzen (leer = entfernen), sonst nur abfragen.
/// Liefert, ob einer gespeichert ist.
#[tauri::command]
pub(crate) async fn ai_key(set: bool, key: Option<String>) -> Result<bool, String> {
    let key = key.unwrap_or_default();
    if set && !key.trim().is_empty() {
        diag::add_secret(key.trim());
        vault::set(AI_VAULT, Kind::Password, key.trim())?;
    } else if set {
        vault::delete(AI_VAULT, Kind::Password)?;
    }
    Ok(vault::get(AI_VAULT, Kind::Password)?.is_some())
}

#[tauri::command]
pub(crate) async fn ai_explain(text: String, os: String, lang: String, model: String, url: Option<String>) -> Result<String, String> {
    if let Some(u) = url.filter(|u| !u.trim().is_empty()) {
        return crate::assist::explain_local(&u, &model, &text, &os, &lang).await;
    }
    let key = zeroize::Zeroizing::new(vault::get(AI_VAULT, Kind::Password)?.ok_or("Kein API-Schlüssel gespeichert (Einstellungen › Shell)")?);
    diag::add_secret(&key);
    crate::assist::explain(&key, &model, &text, &os, &lang).await
}

/// Assistent der Shell. Gespeicherte Passwörter in Frage und Shell-Zeilen ersetzt Sesam, bevor etwas das Gerät verlässt.
#[tauri::command]
pub(crate) async fn ai_chat(messages: Vec<assist::Msg>, screen: String, os: String, lang: String, model: String, url: String) -> Result<String, String> {
    let screen = screen.lines().map(diag::redact).collect::<Vec<_>>().join("\n");
    let key = zeroize::Zeroizing::new(if url.trim().is_empty() { vault::get(AI_VAULT, Kind::Password)?.ok_or("Kein API-Schlüssel gespeichert (Einstellungen › Shell)")? } else { String::new() });
    if !key.is_empty() {
        diag::add_secret(&key);
    }
    assist::chat(&key, &url, &model, &messages, &screen, &os, &lang).await
}

/// Container-Türen: Docker/Podman-Container auf dem Server dieser Shell.
#[tauri::command]
pub(crate) async fn shell_containers(shells: State<'_, ssh::Shells>, sid: String) -> Result<crate::containers::Listing, String> {
    let h = shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.handle();
    crate::containers::list(&h).await
}

#[tauri::command]
pub(crate) async fn shell_container_action(shells: State<'_, ssh::Shells>, sid: String, engine: String, sudo: bool, name: String, action: String) -> Result<(), String> {
    let h = shells.0.lock().await.get(&sid).ok_or("Shell geschlossen")?.handle();
    crate::containers::act(&h, &engine, sudo, &name, &action).await
}

/// Shell-Aufzeichnung (asciicast): fertige Zeilen anhängen; `false` = Grenze erreicht, nichts mehr geschrieben.
#[tauri::command]
pub(crate) async fn rec_append(path: State<'_, LibraryPath>, name: String, lines: String, days: u32) -> Result<bool, String> {
    let dir = crate::record::dir(&path.0);
    tauri::async_runtime::spawn_blocking(move || {
        // Beim ersten Schreiben einer Datei aufräumen (Kopfzeile kommt zuerst).
        if lines.starts_with("{\"version\"") {
            crate::record::prune(&dir, days.clamp(1, 3650) as u64);
        }
        crate::record::append(&dir, &name, &lines)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) fn rec_list(path: State<LibraryPath>) -> Vec<crate::record::Entry> {
    crate::record::list(&crate::record::dir(&path.0))
}

#[tauri::command]
pub(crate) async fn rec_read(path: State<'_, LibraryPath>, name: String) -> Result<String, String> {
    let dir = crate::record::dir(&path.0);
    tauri::async_runtime::spawn_blocking(move || crate::record::read(&dir, &name)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) fn rec_delete(path: State<LibraryPath>, name: String) -> Result<(), String> {
    crate::record::delete(&crate::record::dir(&path.0), &name)
}

/// Ordner der Aufzeichnungen (zum Zeigen im Finder/Explorer).
#[tauri::command]
pub(crate) fn rec_dir(path: State<LibraryPath>) -> Result<String, String> {
    let d = crate::record::dir(&path.0);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d.to_string_lossy().into_owned())
}

/// Kubernetes über die offene Shell (`sid`) oder mit dem kubectl dieses Computers (`sid` leer).
macro_rules! kube_via {
    ($shells:expr, $sid:expr, |$via:ident| $body:expr) => {{
        if $sid.is_empty() {
            let $via = kube::Via::Local;
            $body
        } else {
            let h = $shells.0.lock().await.get(&$sid).ok_or("Shell geschlossen")?.handle();
            let $via = kube::Via::Ssh(&h);
            $body
        }
    }};
}

#[tauri::command]
pub(crate) async fn kube_open(shells: State<'_, ssh::Shells>, sid: String, context: String) -> Result<kube::Cluster, String> {
    kube_via!(shells, sid, |via| kube::open(&via, &context).await)
}

#[tauri::command]
pub(crate) async fn kube_list(shells: State<'_, ssh::Shells>, sid: String, tool: usize, context: String, ns: String, kind: String) -> Result<Vec<kube::Item>, String> {
    kube_via!(shells, sid, |via| kube::list(&via, tool, &context, &ns, &kind).await)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn kube_act(shells: State<'_, ssh::Shells>, sid: String, tool: usize, context: String, ns: String, kind: String, name: String, action: String, replicas: u32) -> Result<String, String> {
    kube_via!(shells, sid, |via| kube::act(&via, tool, &context, &ns, &kind, &name, &action, replicas).await)
}
