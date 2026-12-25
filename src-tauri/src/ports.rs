//! Lauschende TCP-Ports des Servers einer offenen Shell: ss, netstat (Linux, Windows) oder lsof (macOS), je nachdem, was da ist.
use russh::client::Handle;

use crate::ssh::{posix, Client};

#[derive(serde::Serialize, Debug, PartialEq, Clone)]
pub struct Port {
    pub port: u16,
    /// Ziel für den Tunnel aus Sicht des Servers: 127.0.0.1, ::1 oder die eine Adresse, auf der der Dienst lauscht.
    pub host: String,
    /// Name des Programms, leer ohne Rechte dafür.
    pub process: String,
    /// Nur auf dem Server selbst erreichbar.
    pub local: bool,
}

// Zuerst mit sudo ohne Rückfrage: nur root sieht die Programme anderer Benutzer.
const LIST: &str = "if command -v ss >/dev/null 2>&1; then sudo -n ss -Hltnp 2>/dev/null || ss -Hltnp; elif [ $(uname) = Darwin ]; then sudo -n lsof -nP -iTCP -sTCP:LISTEN 2>/dev/null || lsof -nP -iTCP -sTCP:LISTEN; elif command -v netstat >/dev/null 2>&1; then sudo -n netstat -ltnp 2>/dev/null || netstat -ltnp 2>/dev/null; else exit 9; fi";

pub async fn list(h: &Handle<Client>, windows: bool) -> Result<Vec<Port>, String> {
    let cmd = if windows { "netstat -ano -p TCP".to_string() } else { posix(LIST) };
    let o = crate::scp::Remote::run(h, cmd).await?;
    if o.code == 9 {
        return Err("Auf dem Server fehlen ss und netstat (Paket iproute2).".into());
    }
    Ok(parse(&String::from_utf8_lossy(&o.out)))
}

/// `0.0.0.0:80`, `[::1]:631`, `127.0.0.53%lo:53`, `*:22` → (Adresse, Port)
fn addr(s: &str) -> Option<(&str, u16)> {
    let (a, p) = s.rsplit_once(':')?;
    Some((a.trim_start_matches('[').trim_end_matches(']').split('%').next().unwrap_or(""), p.parse().ok()?))
}

pub fn parse(out: &str) -> Vec<Port> {
    let mut list: Vec<Port> = Vec::new();
    for line in out.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        let (at, process) = match t.first() {
            // ss: LISTEN 0 511 0.0.0.0:80 0.0.0.0:* users:(("nginx",pid=1,fd=6))
            Some(&"LISTEN") if t.len() >= 5 => (t[3], line.split("((\"").nth(1).and_then(|x| x.split('"').next()).unwrap_or("").to_string()),
            // netstat unter Linux: tcp 0 0 0.0.0.0:22 0.0.0.0:* LISTEN 812/sshd: /usr/sbin
            Some(x) if x.starts_with("tcp") && t.get(5) == Some(&"LISTEN") => (t[3], t.get(6).and_then(|x| x.split_once('/')).map_or("", |x| x.1).trim_end_matches(':').to_string()),
            // Windows, in jeder Sprache: TCP 0.0.0.0:135 0.0.0.0:0 ABHÖREN 1234
            Some(&"TCP") if t.get(2).is_some_and(|r| r.ends_with(":0")) => (t[1], String::new()),
            // lsof: nginx 123 user 6u IPv4 0x0 0t0 TCP *:80 (LISTEN)
            Some(x) if t.last() == Some(&"(LISTEN)") && t.len() >= 9 => (t[t.len() - 2], x.replace("\\x20", " ")),
            _ => continue,
        };
        let Some((a, port)) = addr(at) else { continue };
        let any = matches!(a, "" | "*" | "0.0.0.0" | "::");
        let local = a.starts_with("127.") || a == "::1";
        let host = if any || a == "127.0.0.1" { "127.0.0.1" } else { a }.to_string();
        match list.iter_mut().find(|p| p.port == port) {
            // Derselbe Port auf IPv4 und IPv6: ein Eintrag, 127.0.0.1 bevorzugt.
            Some(p) => {
                p.local &= local;
                if host == "127.0.0.1" {
                    p.host = host;
                }
                if p.process.is_empty() {
                    p.process = process;
                }
            }
            None => list.push(Port { port, host, process, local }),
        }
    }
    list.sort_by_key(|p| p.port);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ss_netstat_lsof_windows() {
        let p = |port, host: &str, process: &str, local| Port { port, host: host.into(), process: process.into(), local };
        let ss = "LISTEN 0 511    0.0.0.0:80    0.0.0.0:*  users:((\"nginx\",pid=1,fd=6),(\"nginx\",pid=2,fd=6))\nLISTEN 0 244 127.0.0.1:5432 0.0.0.0:*\nLISTEN 0 4096 127.0.0.53%lo:53 0.0.0.0:* users:((\"systemd-resolve\",pid=5,fd=1))\nLISTEN 0 511 [::]:80 [::]:*\nLISTEN 0 5 [::1]:631 [::]:*\nLISTEN 0 5 *:22 *:*\n";
        assert_eq!(parse(ss), [p(22, "127.0.0.1", "", false), p(53, "127.0.0.53", "systemd-resolve", true), p(80, "127.0.0.1", "nginx", false), p(631, "::1", "", true), p(5432, "127.0.0.1", "", true)]);
        let ns = "Proto Recv-Q Send-Q Local Address Foreign Address State PID/Program name\ntcp        0      0 0.0.0.0:22              0.0.0.0:*               LISTEN      812/sshd: /usr/sbin\ntcp6 0 0 :::22 :::* LISTEN -\ntcp 0 0 10.0.0.5:9000 0.0.0.0:* LISTEN 7/php-fpm\n";
        assert_eq!(parse(ns), [p(22, "127.0.0.1", "sshd", false), p(9000, "10.0.0.5", "php-fpm", false)]);
        let mac = "COMMAND PID USER FD TYPE DEVICE SIZE/OFF NODE NAME\nPython 71 anna 5u IPv6 0xabc 0t0 TCP *:8000 (LISTEN)\n";
        assert_eq!(parse(mac), [p(8000, "127.0.0.1", "Python", false)]);
        let win = "  Proto  Lokale Adresse  Remoteadresse  Status  PID\r\n  TCP    0.0.0.0:135   0.0.0.0:0   ABHÖREN   1100\r\n  TCP    192.168.1.5:50000   1.2.3.4:443   HERGESTELLT  5\r\n  TCP    [::]:135  [::]:0  ABHÖREN  1100\r\n";
        assert_eq!(parse(win), [p(135, "127.0.0.1", "", false)]);
    }
}
