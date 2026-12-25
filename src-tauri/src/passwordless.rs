//! «Ohne Passwort anmelden»: SSH von Passwort auf Schlüssel umstellen, auf Wunsch die Passwort-Anmeldung am Server
//! sperren (mit Rücknahme, wenn danach keine Anmeldung mehr klappt), und für die GNOME-Bildschirmfreigabe ein
//! zufälliges RDP-Passwort setzen, das nur Sesam kennt. Die Skripte stehen hier fest; Geheimnisse gehen nur über
//! stdin, nie als Argument (Argumente sieht jeder Benutzer des Servers in `ps`).

use crate::scp::Output;
use crate::ssh::{self, Client, Target};
use russh::ChannelMsg;
use russh::client::Handle;

/// Datei der Sperre. «00-» vor den Dateien der Distributionen (z. B. 50-cloud-init.conf mit
/// «PasswordAuthentication yes»): sshd nimmt bei doppelten Einträgen den ersten.
pub const LOCK_FILE: &str = "/etc/ssh/sshd_config.d/00-sesam-nur-schluessel.conf";

/// sshd neu laden, je nach System. macOS startet sshd pro Verbindung (launchd), dort greift die Datei sofort.
const RELOAD: &str = r#"reload() {
  if [ "$(uname -s)" = Darwin ]; then return 0; fi
  if command -v systemctl >/dev/null 2>&1; then systemctl reload ssh 2>/dev/null && return 0; systemctl reload sshd 2>/dev/null && return 0; fi
  if command -v rc-service >/dev/null 2>&1; then rc-service sshd reload 2>/dev/null && return 0; fi
  if command -v service >/dev/null 2>&1; then service ssh reload 2>/dev/null && return 0; service sshd reload 2>/dev/null && return 0; fi
  for p in /run/sshd.pid /var/run/sshd.pid; do [ -s "$p" ] && kill -HUP "$(cat "$p")" && return 0; done
  return 1
}"#;

/// Als root: Passwort- und Rückfrage-Anmeldung abschalten. Vorher `sshd -t`, danach `sshd -T` als Beweis; bei jedem
/// Fehler ist die Datei wieder weg. Eine Zweifaktor-Rückfrage (AuthenticationMethods … keyboard-interactive) bleibt an.
pub fn lock_script() -> String {
    format!(
        r##"{RELOAD}
f={LOCK_FILE}
S=$(command -v sshd || echo /usr/sbin/sshd)
[ -d /etc/ssh/sshd_config.d ] || {{ echo "Auf diesem Server gibt es /etc/ssh/sshd_config.d nicht, Sesam ändert die Hauptdatei nicht. Nichts geändert." >&2; exit 3; }}
T=$("$S" -T 2>/dev/null)
kbd=KbdInteractiveAuthentication
printf '%s\n' "$T" | grep -qi '^kbdinteractiveauthentication ' || kbd=ChallengeResponseAuthentication
line="$kbd no"
printf '%s\n' "$T" | grep -i '^authenticationmethods ' | grep -qi keyboard && line="# $kbd stays on (two-factor prompt)"
printf '# Written by Sesam Remote: sign-in with keys only.\n# To undo: delete this file and reload sshd.\nPasswordAuthentication no\n%s\n' "$line" > "$f"
chmod 644 "$f"
if ! "$S" -t; then rm -f "$f"; echo "sshd lehnt die neue Einstellung ab. Nichts geändert." >&2; exit 4; fi
if ! "$S" -T 2>/dev/null | grep -qi '^passwordauthentication no'; then rm -f "$f"; echo "Eine andere Einstellung des Servers erlaubt Passwörter weiterhin (steht in sshd_config vor dem Include). Nichts geändert." >&2; exit 5; fi
reload || {{ rm -f "$f"; echo "sshd liess sich nicht neu laden. Nichts geändert." >&2; exit 6; }}
echo gesperrt"##
    )
}

/// Als root: die Sperre zurücknehmen.
pub fn unlock_script() -> String {
    format!("{RELOAD}\nrm -f {LOCK_FILE} && reload && echo entsperrt")
}

/// Als SSH-Benutzer: Zugangsdaten der eigenen GNOME-Bildschirmfreigabe setzen. stdin: Benutzername, Passwort.
// shortcut: grdctl nimmt das Passwort nur als Argument, es steht also kurz in `ps`; über stdin, sobald grdctl das kann.
pub const GNOME_RDP: &str = r#"uid=$(id -u); b=/run/user/$uid/bus
command -v grdctl >/dev/null 2>&1 || { echo "Auf dem Rechner fehlt gnome-remote-desktop (grdctl)." >&2; exit 4; }
[ -S "$b" ] || { echo "Dieser Benutzer ist am Rechner nicht angemeldet. Die Bildschirmfreigabe läuft nur in einer angemeldeten Sitzung." >&2; exit 3; }
export DBUS_SESSION_BUS_ADDRESS="unix:path=$b" XDG_RUNTIME_DIR="/run/user/$uid"
IFS= read -r N; IFS= read -r P
grdctl rdp set-credentials "$N" "$P" || { echo "GNOME hat die Zugangsdaten nicht gespeichert. Meldet sich der Benutzer automatisch an, ist sein Schlüsselbund gesperrt (Hilfe › RDP mit GNOME)." >&2; exit 5; }
grdctl rdp disable-view-only 2>/dev/null; grdctl rdp enable
systemctl --user restart gnome-remote-desktop.service 2>/dev/null
echo gesetzt"#;

/// Mehrzeiliges Skript für `sh -c` in einfache Anführungszeichen (scp::quote lehnt Zeilenumbrüche ab).
pub fn sh(script: &str) -> Result<String, String> {
    if script.contains('\0') {
        return Err("Ungültiges Skript".into());
    }
    Ok(format!("sh -c '{}'", script.replace('\'', r"'\''")))
}

/// `script` als root: direkt, wenn schon root; sonst sudo (mit Passwort über stdin oder `sudo -n`).
pub fn as_root(script: &str, root: bool, password: bool) -> Result<String, String> {
    let s = sh(script)?;
    Ok(match (root, password) {
        (true, _) => s,
        (false, true) => format!("sudo -S -p '' -- {s}"),
        (false, false) => format!("sudo -n -- {s}"),
    })
}

/// Befehl ausführen, `input` geht über stdin (danach EOF).
pub async fn run(h: &Handle<Client>, cmd: String, input: &str) -> Result<Output, String> {
    let mut ch = h.channel_open_session().await.map_err(|e| e.to_string())?;
    ch.exec(true, cmd).await.map_err(|e| e.to_string())?;
    if !input.is_empty() {
        ch.data(input.as_bytes()).await.map_err(|e| e.to_string())?;
    }
    ch.eof().await.map_err(|e| e.to_string())?;
    let mut o = Output { code: 255, out: Vec::new(), err: Vec::new() };
    while let Some(msg) = ch.wait().await {
        match msg {
            ChannelMsg::Data { data } => o.out.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, .. } => o.err.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status } => o.code = exit_status,
            ChannelMsg::Failure => return Err("Der Server lehnt Befehle ab (exec)".into()),
            _ => {}
        }
    }
    Ok(o)
}

/// Windows (OpenSSH-Server): Schlüssel eintragen. Administratoren nutzen dort laut Standard-sshd_config
/// (Match Group administrators) C:\ProgramData\ssh\administrators_authorized_keys, nur für Administratoren und SYSTEM.
const WIN_INSTALL: &str = r#"$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8
$k='__KEY__'
$admin=$null -ne ([Security.Principal.WindowsIdentity]::GetCurrent().Groups | Where-Object { $_.Value -eq 'S-1-5-32-544' })
$cfg=Join-Path $env:ProgramData 'ssh\sshd_config'
$match=(Test-Path $cfg) -and (Select-String -Path $cfg -Pattern '^\s*Match\s+Group\s+administrators' -Quiet)
if ($admin -and $match) { $f=Join-Path $env:ProgramData 'ssh\administrators_authorized_keys' } else { $d=Join-Path $env:USERPROFILE '.ssh'; New-Item -ItemType Directory -Force -Path $d | Out-Null; $f=Join-Path $d 'authorized_keys' }
$raw=if (Test-Path $f) { [IO.File]::ReadAllText($f) } else { '' }
if (($raw -split "`r?`n") -contains $k) { 'vorhanden' } else {
  $pre=if ($raw.Length -and -not $raw.EndsWith("`n")) { "`r`n" } else { '' }
  [IO.File]::AppendAllText($f, "$pre$k`r`n"); 'eingetragen' }
if ($admin -and $match) { icacls.exe $f /inheritance:r /grant '*S-1-5-32-544:F' /grant '*S-1-5-18:F' | Out-Null; if ($LASTEXITCODE) { exit 5 } }"#;

/// Windows: Passwort-Anmeldung sperren (Zeile ganz oben in sshd_config, die erste gilt), `sshd -t` vorher.
/// Weil ein Neustart des Dienstes die offene Verbindung trennen kann, stellt eine geplante Aufgabe als SYSTEM die
/// alte Datei nach 3 Minuten wieder her, wenn Sesam die Sperre nicht vorher mit einer neuen Anmeldung bestätigt.
const WIN_LOCK: &str = r#"$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8
function Fail($m, $c) { [Console]::Error.WriteLine($m); exit $c }
$p=[Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { Fail 'Zum Sperren braucht es ein Administratorkonto. Nichts geändert.' 3 }
$cfg=Join-Path $env:ProgramData 'ssh\sshd_config'; $bak="$cfg.sesam-vorher"
$exe=Join-Path $env:windir 'System32\OpenSSH\sshd.exe'
if (-not (Test-Path $exe)) { $exe=(Get-Command sshd.exe -ErrorAction SilentlyContinue).Source }
if (-not $exe) { Fail 'sshd.exe nicht gefunden. Nichts geändert.' 4 }
$lines=@(Get-Content -Path $cfg)
if ($lines.Count -lt 2 -or $lines[1] -ne 'PasswordAuthentication no') {
  Copy-Item -LiteralPath $cfg -Destination $bak -Force
  [IO.File]::WriteAllLines($cfg, [string[]](@('# Written by Sesam Remote: sign-in with keys only. To undo: restore sshd_config.sesam-vorher and restart sshd.', 'PasswordAuthentication no') + $lines))
}
$t=& $exe -t -f $cfg 2>&1
if ($LASTEXITCODE -ne 0) { if (Test-Path $bak) { Copy-Item -LiteralPath $bak -Destination $cfg -Force }; Fail "sshd lehnt die neue Einstellung ab ($t). Nichts geändert." 4 }
$r="Copy-Item -LiteralPath '$bak' -Destination '$cfg' -Force; Restart-Service sshd -Force; Unregister-ScheduledTask -TaskName SesamSshRueckfall -Confirm:`$false"
$enc=[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($r))
Register-ScheduledTask -TaskName SesamSshRueckfall -Force -User 'NT AUTHORITY\SYSTEM' -RunLevel Highest -Action (New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -NonInteractive -EncodedCommand $enc") -Trigger (New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(3)) | Out-Null
[Console]::Out.WriteLine('gesperrt'); [Console]::Out.Flush()
Restart-Service sshd -Force"#;

/// Windows: Sperre bestätigen (Rückfall-Aufgabe weg) bzw. sofort zurücknehmen.
const WIN_CONFIRM: &str = "Unregister-ScheduledTask -TaskName SesamSshRueckfall -Confirm:$false -ErrorAction Stop; 'ok'";
const WIN_UNLOCK: &str = r#"$ErrorActionPreference='Stop'; $cfg=Join-Path $env:ProgramData 'ssh\sshd_config'
Copy-Item -LiteralPath "$cfg.sesam-vorher" -Destination $cfg -Force; Unregister-ScheduledTask -TaskName SesamSshRueckfall -Confirm:$false -ErrorAction SilentlyContinue; Restart-Service sshd -Force; 'entsperrt'"#;

/// PowerShell-Aufruf, der unter cmd und PowerShell als Standard-Shell gleich läuft (Skript als UTF-16LE Base64).
pub fn ps(script: &str) -> String {
    use base64::Engine;
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    format!("powershell -NoProfile -NonInteractive -EncodedCommand {}", base64::engine::general_purpose::STANDARD.encode(utf16))
}

#[derive(PartialEq, Debug)]
enum Os {
    Unix,
    Windows,
}

/// Unix (uname) oder Windows (PowerShell). Git Bash/MSYS mit uname im PATH zählt als Windows.
async fn detect(h: &Handle<Client>) -> Result<Os, String> {
    let o = run(h, "uname -s".into(), "").await?;
    let u = String::from_utf8_lossy(&o.out).trim().to_uppercase();
    if o.code == 0 && !["MINGW", "MSYS", "CYGWIN"].iter().any(|p| u.starts_with(p)) {
        return Ok(Os::Unix);
    }
    let w = run(h, ps("'windows'"), "").await?;
    if w.code == 0 && String::from_utf8_lossy(&w.out).contains("windows") {
        return Ok(Os::Windows);
    }
    Err("Sesam erkennt das System dieses Servers nicht (weder Unix noch Windows mit PowerShell). Den Schlüssel von Hand eintragen (Einstellungen › Zugangsdaten › Schlüssel kopieren).".into())
}

/// Ablauf «auf Schlüssel umstellen» über `base` (bisherige Anmeldung, ggf. schon mit Schlüssel):
/// Schlüssel aus `base` nehmen oder neu erzeugen, eintragen, Anmeldung nur mit Schlüssel prüfen, neuen Schlüssel
/// mit `save` speichern, auf Wunsch sperren und mit frischer Anmeldung beweisen; scheitert sie, über die noch offene
/// Verbindung zurücknehmen. `name`: Name der Verbindung für die Meldung.
pub async fn switch(base: &Target, name: &str, comment: &str, lock: bool, sudo: Option<String>, save: impl FnOnce(&str) -> Result<(), String>) -> Result<String, String> {
    let h = ssh::connect(base).await?;
    let os = detect(&h).await?;
    let (private, public, new) = match base.key.as_deref() {
        Some(k) => {
            let p = ssh::public_key_of(k).map_err(|_| "Diese Verbindung hat schon einen Schlüssel mit Passphrase. Sesam ersetzt ihn nicht; den öffentlichen Schlüssel unter Zugangsdaten eintragen.".to_string())?;
            (k.to_string(), p, false)
        }
        None => {
            let (k, p) = ssh::generate_ed25519(comment)?;
            (k, p, true)
        }
    };
    let unix = ssh::install_key_script(&public)?;
    let o = run(&h, if os == Os::Windows { ps(&WIN_INSTALL.replace("__KEY__", public.trim())) } else { unix }, "").await?;
    if o.code != 0 {
        return Err(format!("Schlüssel nicht eingetragen (Code {}): {}", o.code, String::from_utf8_lossy(&o.err).trim()));
    }
    let key_only = || {
        let mut t = copy(base);
        (t.password, t.key, t.opts.agent) = (None, Some(private.clone()), false);
        t
    };
    ssh::connect(&key_only()).await.map_err(|e| {
        format!("Der Schlüssel ist eingetragen, aber der Server nimmt ihn nicht an ({e}). Meist ist PubkeyAuthentication aus oder ~/.ssh hat zu offene Rechte. Nichts umgestellt.")
    })?;
    if new {
        save(&private)?;
    }
    if !lock {
        return Ok(format!("«{name}» meldet sich jetzt mit einem Schlüssel an (geprüft). Das Passwort bleibt gespeichert, z. B. für sudo."));
    }
    if os == Os::Windows {
        return lock_windows(&h, name, key_only).await;
    }
    let root = base.user == "root";
    let pw = sudo.or(base.password.clone()).filter(|_| !root);
    let input = pw.as_ref().map(|p| format!("{p}\n")).unwrap_or_default();
    let o = run(&h, as_root(&lock_script(), root, pw.is_some())?, &input).await?;
    if o.code != 0 {
        let e = crate::sftp::sudo_error(String::from_utf8_lossy(&o.err).trim(), o.code);
        // Ohne Passwort für sudo: die Oberfläche fragt nach und ruft nochmals auf (Schlüssel ist dann schon da).
        return Err(if e == crate::sftp::SUDO_PASSWORD { e } else { format!("Der Schlüssel funktioniert, die Passwort-Anmeldung ist aber nicht gesperrt: {e}") });
    }
    // Beweis mit frischer Verbindung; die alte bleibt offen, um notfalls zurückzunehmen.
    // sshd startet beim Neuladen kurz neu (Port kurz zu): einige Sekunden lang erneut versuchen.
    let mut proof = Err(String::new());
    for _ in 0..6 {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        proof = ssh::connect(&key_only()).await.map(|_| ());
        if proof.is_ok() {
            break;
        }
    }
    if let Err(e) = proof {
        let back = matches!(run(&h, as_root(&unlock_script(), root, pw.is_some())?, &input).await, Ok(Output { code: 0, .. }));
        return Err(if back {
            format!("Nach dem Sperren klappte keine neue Anmeldung ({e}). Sesam hat die Sperre zurückgenommen, Passwörter gehen wieder.")
        } else {
            format!("Nach dem Sperren klappte keine neue Anmeldung ({e}), und das Zurücknehmen schlug fehl. Die offene Shell nicht schliessen, {LOCK_FILE} löschen und sshd neu laden.")
        });
    }
    Ok(format!("«{name}» meldet sich jetzt mit einem Schlüssel an (geprüft). Der Server nimmt keine Passwörter mehr an (rückgängig: {LOCK_FILE} löschen und sshd neu laden)."))
}

/// Windows: sperren, mit neuer Anmeldung beweisen und bestätigen; sonst sofort oder nach 3 Minuten zurück.
async fn lock_windows(h: &Handle<Client>, name: &str, key_only: impl Fn() -> Target) -> Result<String, String> {
    // Der Neustart des Dienstes kann diese Verbindung beenden: zählt, ob «gesperrt» ankam, nicht der Exit-Code.
    let o = run(h, ps(WIN_LOCK), "").await.unwrap_or(Output { code: 255, out: Vec::new(), err: Vec::new() });
    if !String::from_utf8_lossy(&o.out).contains("gesperrt") {
        let e = String::from_utf8_lossy(&o.err).trim().to_string();
        return Err(format!("Der Schlüssel funktioniert, die Passwort-Anmeldung ist aber nicht gesperrt: {}", if e.is_empty() { format!("Code {}", o.code) } else { e }));
    }
    let mut proof = Err(String::new());
    for _ in 0..15 {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        proof = ssh::connect(&key_only()).await;
        if proof.is_ok() {
            break;
        }
    }
    match proof {
        Ok(k) => match run(&k, ps(WIN_CONFIRM), "").await {
            Ok(Output { code: 0, .. }) => Ok(format!("«{name}» meldet sich jetzt mit einem Schlüssel an (geprüft). Der Windows-Server nimmt keine Passwörter mehr an (rückgängig: die Sicherung sshd_config.sesam-vorher zurückkopieren und sshd neu starten).")),
            _ => Err("Gesperrt und geprüft, aber Sesam konnte die Rückfall-Aufgabe nicht löschen: In 3 Minuten nimmt der Server die Sperre selbst zurück.".into()),
        },
        Err(e) => {
            let back = matches!(run(h, ps(WIN_UNLOCK), "").await, Ok(Output { code: 0, .. }));
            Err(if back {
                format!("Nach dem Sperren klappte keine neue Anmeldung ({e}). Sesam hat die Sperre zurückgenommen, Passwörter gehen wieder.")
            } else {
                format!("Nach dem Sperren klappte keine neue Anmeldung ({e}). Der Server nimmt die Sperre in 3 Minuten selbst zurück (geplante Aufgabe SesamSshRueckfall).")
            })
        }
    }
}

/// Ziel ohne Weiterleitungen kopieren (Target ist wegen der Geheimnisse nicht Clone), Sprungserver mit.
fn copy(t: &Target) -> Target {
    Target {
        host: t.host.clone(),
        port: t.port,
        user: t.user.clone(),
        password: t.password.clone(),
        key: t.key.clone(),
        trusted: t.trusted.clone(),
        opts: t.opts,
        forwards: Vec::new(), remotes: Default::default(),
        jump: t.jump.as_deref().map(|j| Box::new(copy(j))),
        totp: t.totp.clone(),
    }
}

/// Zufälliges Passwort aus Buchstaben und Ziffern (ohne verwechselbare Zeichen), 24 Stellen ≈ 137 Bit.
pub fn random_password() -> Result<String, String> {
    const A: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut out = String::with_capacity(24);
    while out.len() < 24 {
        let mut b = [0u8; 32];
        getrandom::fill(&mut b).map_err(|e| format!("Zufall nicht verfügbar: {e}"))?;
        // Nur Bytes unter dem grössten Vielfachen der Alphabetlänge: keine Bevorzugung einzelner Zeichen.
        let lim = 256 - 256 % A.len();
        out.extend(b.iter().filter(|&&x| (x as usize) < lim).map(|&x| A[x as usize % A.len()] as char));
    }
    out.truncate(24);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skripte_sind_quotierbar_und_vollstaendig() {
        for s in [lock_script(), unlock_script(), GNOME_RDP.to_string()] {
            assert!(as_root(&s, false, true).unwrap().starts_with("sudo -S -p '' -- sh -c '"));
        }
        let l = lock_script();
        assert!(l.contains("PasswordAuthentication no") && l.contains("\"$S\" -t") && l.contains("rm -f \"$f\""));
        assert!(as_root("true", true, true).unwrap() == "sh -c 'true'");
        assert!(as_root("true", false, false).unwrap().starts_with("sudo -n"));
        // Geheimnisse nie im Skript selbst
        assert!(GNOME_RDP.contains("read -r P") && !GNOME_RDP.contains("$1"));
    }

    #[test]
    #[cfg(unix)]
    fn sperre_mit_sh_pruefen() {
        // Syntax mit dem lokalen sh prüfen (-n: nur lesen, nichts ausführen).
        for s in [lock_script(), unlock_script(), GNOME_RDP.to_string()] {
            let o = std::process::Command::new("sh").args(["-n", "-c", &s]).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
    }

    #[test]
    fn zufallspasswort() {
        let (a, b) = (random_password().unwrap(), random_password().unwrap());
        assert_eq!(a.len(), 24);
        assert_ne!(a, b);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() && !"0O1lI".contains(c)));
    }

    /// Ganzer Ablauf gegen einen echten sshd (nur auf Wunsch, ändert dessen Einstellung und nimmt sie zurück):
    /// SESAM_TEST_PWLESS="host:port:benutzer:passwort", der Benutzer darf sudo mit diesem Passwort.
    #[tokio::test]
    #[ignore]
    async fn umstellen_und_sperren_echter_server() {
        let v = std::env::var("SESAM_TEST_PWLESS").expect("SESAM_TEST_PWLESS");
        let p: Vec<&str> = v.splitn(4, ':').collect();
        let mut pw = Target { host: p[0].into(), port: p[1].parse().unwrap(), user: p[2].into(), password: Some(p[3].into()), key: None, trusted: None, opts: Default::default(), forwards: Vec::new(), remotes: Default::default(), jump: None, totp: None };
        if let Err(e) = ssh::connect(&pw).await {
            pw.trusted = Some(e.rsplit('|').next().unwrap().to_string());
        }
        let saved = std::sync::Mutex::new(None::<String>);
        let r = switch(&pw, "Test", "test@sesam", true, None, |k| {
            *saved.lock().unwrap() = Some(k.to_string());
            Ok(())
        }).await.unwrap();
        assert!(r.contains("keine Passwörter mehr"), "{r}");
        let key = saved.lock().unwrap().clone().expect("Schlüssel gespeichert");
        // Passwort allein geht nicht mehr, Schlüssel schon.
        let e = ssh::connect(&pw).await.err().expect("Passwort muss abgelehnt werden");
        assert!(e.contains("abgelehnt"), "{e}");
        let mut k = copy(&pw);
        (k.password, k.key) = (None, Some(key.clone()));
        let h = ssh::connect(&k).await.unwrap();
        // Zweiter Lauf mit vorhandenem Schlüssel: nichts Neues gespeichert, Sperre bleibt.
        let mut both = copy(&pw);
        both.key = Some(key);
        switch(&both, "Test", "test@sesam", true, None, |_| panic!("nicht neu speichern")).await.unwrap();
        // Aufräumen: Sperre weg, Passwort geht wieder.
        let o = run(&h, as_root(&unlock_script(), false, true).unwrap(), &format!("{}\n", p[3])).await.unwrap();
        assert_eq!(o.code, 0, "{}", String::from_utf8_lossy(&o.err));
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        ssh::connect(&pw).await.unwrap();
    }

    /// PowerShell-Skripte fehlerfrei lesbar (nur wenn pwsh da ist; Windows-Befehle laufen nur auf Windows).
    #[test]
    fn windows_skripte_parsen() {
        for s in [WIN_INSTALL.replace("__KEY__", "ssh-ed25519 AAAA test"), WIN_LOCK.into(), WIN_CONFIRM.into(), WIN_UNLOCK.into()] {
            assert!(!s.contains('\0'));
            let check = format!("$e=$null; [void][System.Management.Automation.Language.Parser]::ParseInput([Text.Encoding]::Unicode.GetString([Convert]::FromBase64String('{}')), [ref]$null, [ref]$e); if ($e) {{ $e; exit 1 }}", ps(&s).rsplit(' ').next().unwrap());
            match std::process::Command::new("pwsh").args(["-NoProfile", "-Command", &check]).output() {
                Ok(o) => assert!(o.status.success(), "{}\n{}", String::from_utf8_lossy(&o.stdout), s),
                Err(_) => return, // kein pwsh: überspringen
            }
        }
        let cmd = ps("'windows ä'");
        let o = std::process::Command::new("pwsh").args(cmd.split(' ').skip(1)).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "windows ä");
    }
}
