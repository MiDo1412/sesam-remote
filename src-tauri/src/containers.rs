//! Container-Türen: Docker- und Podman-Container auf dem Server einer offenen Shell auflisten, starten, stoppen,
//! neu starten. Shell und Protokoll im Container tippt die Oberfläche als Befehl in eine neue Shell (src/shellplus.ts).
use russh::client::Handle;

use crate::ssh::{posix, Client};

#[derive(serde::Serialize, Debug, PartialEq, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    /// "docker" oder "podman"
    pub engine: String,
    /// Braucht `sudo -n` (Benutzer nicht in der Gruppe docker, sudo ohne Passwort erlaubt).
    pub sudo: bool,
    pub name: String,
    pub image: String,
    pub status: String,
    pub running: bool,
}

#[derive(serde::Serialize, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub containers: Vec<Container>,
    /// Programme, die da sind, aber den Benutzer nicht lassen (Socket gesperrt, sudo will ein Passwort).
    pub denied: Vec<String>,
    /// Weder docker noch podman gefunden.
    pub none: bool,
}

const LIST: &str = r#"n=0; for e in docker podman; do command -v $e >/dev/null 2>&1 || continue; n=1; f="{{.Names}}|{{.Image}}|{{.Status}}"; if o=$($e ps -a --format "$f" 2>/dev/null); then s=; elif o=$(sudo -n $e ps -a --format "$f" 2>/dev/null); then s=sudo; else echo "$e|!"; continue; fi; [ -n "$o" ] && printf "%s\n" "$o" | sed "s/^/$e|$s|/"; done; [ $n = 1 ] || echo "-|none""#;

/// Name, wie ihn docker/podman vergeben: nur so kommt er später in einen Befehl.
pub fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128 && n.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) && n.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

pub fn parse(out: &str) -> Listing {
    let mut l = Listing::default();
    for line in out.lines().map(str::trim).filter(|x| !x.is_empty()) {
        let p: Vec<&str> = line.splitn(5, '|').collect();
        match p.as_slice() {
            ["-", "none"] => l.none = true,
            [e, "!"] => l.denied.push(e.to_string()),
            [e @ ("docker" | "podman"), s, name, image, status] if valid_name(name) => l.containers.push(Container {
                engine: e.to_string(),
                sudo: *s == "sudo",
                name: name.to_string(),
                image: image.to_string(),
                status: status.to_string(),
                running: status.starts_with("Up"),
            }),
            _ => {}
        }
    }
    l
}

pub async fn list(h: &Handle<Client>) -> Result<Listing, String> {
    let o = crate::scp::Remote::run(h, posix(LIST)).await?;
    Ok(parse(&String::from_utf8_lossy(&o.out)))
}

/// Befehl für eine Aktion; nur bekannte Programme, Aktionen und gültige Namen.
pub fn command(engine: &str, sudo: bool, name: &str, action: &str) -> Result<String, String> {
    if !["docker", "podman"].contains(&engine) || !valid_name(name) {
        return Err("Unbekannter Container".into());
    }
    if !["start", "stop", "restart"].contains(&action) {
        return Err("Unbekannte Aktion".into());
    }
    Ok(format!("{}{engine} {action} {name}", if sudo { "sudo -n " } else { "" }))
}

pub async fn act(h: &Handle<Client>, engine: &str, sudo: bool, name: &str, action: &str) -> Result<(), String> {
    let o = crate::scp::Remote::run(h, command(engine, sudo, name, action)?).await?;
    if o.code == 0 {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&o.err).trim().to_string();
    Err(if err.is_empty() { format!("{engine} {action} meldet Fehler {}", o.code) } else { err })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auflisten() {
        let l = parse("docker||web|nginx:1.27|Up 3 hours\ndocker||db|postgres:17|Exited (0) 2 days ago\npodman|!\ndocker||bad;rm -rf|x|Up\n");
        assert_eq!(l.containers.len(), 2);
        assert!(l.containers[0].running && !l.containers[1].running);
        assert_eq!(l.denied, ["podman"]);
        assert!(!l.none);
        let s = parse("docker|sudo|app_1|img|Up 1 minute (healthy)\n");
        assert!(s.containers[0].sudo);
        assert!(parse("-|none\n").none);
    }

    #[test]
    fn befehle_nur_mit_gueltigen_namen() {
        assert_eq!(command("docker", false, "web", "restart").unwrap(), "docker restart web");
        assert_eq!(command("podman", true, "a.b-c_1", "stop").unwrap(), "sudo -n podman stop a.b-c_1");
        assert!(command("docker", false, "x;id", "stop").is_err());
        assert!(command("docker", false, "-x", "stop").is_err());
        assert!(command("sh", false, "x", "stop").is_err());
        assert!(command("docker", false, "x", "rm").is_err());
    }

    #[test]
    fn skript_ohne_einfache_anfuehrungszeichen() {
        assert!(!LIST.contains('\''));
    }
}
