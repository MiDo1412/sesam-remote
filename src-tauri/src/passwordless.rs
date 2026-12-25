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

/// Ablauf «auf Schlüssel umstellen» über `base` (bisherige Anmeldung, ggf. schon mit Schlüssel):
/// Schlüssel aus `base` nehmen oder neu erzeugen, eintragen, Anmeldung nur mit Schlüssel prüfen, neuen Schlüssel
/// mit `save` speichern, auf Wunsch sperren und mit frischer Anmeldung beweisen; scheitert sie, über die noch offene
/// Verbindung zurücknehmen. `name`: Name der Verbindung für die Meldung.
pub async fn switch(base: &Target, name: &str, comment: &str, lock: bool, sudo: Option<String>, save: impl FnOnce(&str) -> Result<(), String>) -> Result<String, String> {
    let h = ssh::connect(base).await?;
    if run(&h, "uname -s".into(), "").await?.code != 0 {
        return Err("Dieser Server ist kein Linux, macOS oder Unix (vermutlich Windows). Dort den Schlüssel von Hand eintragen (Einstellungen › Zugangsdaten › Schlüssel kopieren).".into());
    }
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
    let o = run(&h, ssh::install_key_script(&public)?, "").await?;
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
        forwards: Vec::new(),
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
        let mut pw = Target { host: p[0].into(), port: p[1].parse().unwrap(), user: p[2].into(), password: Some(p[3].into()), key: None, trusted: None, opts: Default::default(), forwards: Vec::new(), jump: None, totp: None };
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
}
