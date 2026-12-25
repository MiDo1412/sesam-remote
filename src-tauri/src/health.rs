//! Zustand eines Servers ohne Agent: ein lesendes Shell-Script über SSH, Ausgabe als «schlüssel=wert»-Zeilen.
//! Fehlt etwas (macOS, BusyBox, kein apt), fehlt nur dieser Wert.

use serde::Serialize;

/// POSIX sh; nur lesen, nichts installieren, keine Netzwerkzugriffe (apt-check nutzt die vorhandenen Paketlisten).
pub const SCRIPT: &str = r#"LC_ALL=C; export LC_ALL
if [ -r /etc/os-release ]; then . /etc/os-release; echo "os=$PRETTY_NAME"; else echo "os=$(uname -sr)"; fi
if [ -r /proc/loadavg ]; then echo "load=$(cut -d' ' -f1 /proc/loadavg)"; else echo "load=$(sysctl -n vm.loadavg 2>/dev/null | tr -d '{}' | awk '{print $1}')"; fi
echo "cpus=$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null)"
df -P / 2>/dev/null | awk 'NR==2{sub("%","",$5); print "disk=" $5}'
[ -r /proc/meminfo ] && awk '/^MemTotal:/{t=$2} /^MemAvailable:/{a=$2} END{if(t>0) print "mem=" int(100-a*100/t)}' /proc/meminfo
[ -e /var/run/reboot-required ] && echo "reboot=1"
[ -x /usr/lib/update-notifier/apt-check ] && echo "updates=$(/usr/lib/update-notifier/apt-check 2>&1 | cut -d';' -f1)"
command -v systemctl >/dev/null 2>&1 && echo "failed=$(systemctl --failed --no-legend --plain 2>/dev/null | grep -c .)"
[ -r /proc/uptime ] && echo "uptime=$(cut -d' ' -f1 /proc/uptime)"
if command -v openssl >/dev/null 2>&1 && command -v timeout >/dev/null 2>&1; then e=$(echo | timeout 5 openssl s_client -connect 127.0.0.1:443 -servername "$(hostname -f 2>/dev/null || hostname)" 2>/dev/null | openssl x509 -noout -enddate 2>/dev/null | cut -d= -f2); [ -n "$e" ] && echo "certend=$(date -d "$e" +%s 2>/dev/null)"; fi
true"#;

#[derive(Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub os: String,
    pub load: Option<f32>,
    pub cpus: Option<u32>,
    /// Belegt in Prozent (Wurzel-Dateisystem bzw. Arbeitsspeicher).
    pub disk: Option<u8>,
    pub mem: Option<u8>,
    pub reboot: bool,
    pub updates: Option<u32>,
    /// Ausgefallene systemd-Dienste.
    pub failed: Option<u32>,
    pub uptime: Option<u64>,
    /// Tage bis zum Ablauf des TLS-Zertifikats auf Port 443 (negativ = abgelaufen); None = kein Webserver.
    pub cert_days: Option<i64>,
    /// Was Aufmerksamkeit braucht, als kurze Sätze; leer = alles gut.
    pub attention: Vec<String>,
}

/// `disk_limit`: ab so viel Prozent braucht die Platte Aufmerksamkeit.
pub fn parse(text: &str, disk_limit: u8) -> Health {
    parse_at(text, disk_limit, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64))
}

fn parse_at(text: &str, disk_limit: u8, now: i64) -> Health {
    let mut h = Health::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k {
            "os" => h.os = v.chars().take(80).collect(),
            "load" => h.load = v.parse().ok(),
            "cpus" => h.cpus = v.parse().ok().filter(|n| *n > 0),
            "disk" => h.disk = v.parse().ok().filter(|n| *n <= 100),
            "mem" => h.mem = v.parse().ok().filter(|n| *n <= 100),
            "reboot" => h.reboot = v == "1",
            "updates" => h.updates = v.parse().ok(),
            "failed" => h.failed = v.parse().ok(),
            "certend" => h.cert_days = v.parse::<i64>().ok().filter(|t| *t > 0).map(|t| (t - now).div_euclid(86400)),
            "uptime" => h.uptime = v.parse::<f64>().ok().map(|s| s as u64),
            _ => {}
        }
    }
    h.attention = attention(&h, disk_limit);
    h
}

fn attention(h: &Health, disk_limit: u8) -> Vec<String> {
    let mut a = Vec::new();
    if h.reboot {
        a.push("Neustart nötig".to_string());
    }
    if let Some(d) = h.disk.filter(|d| *d >= disk_limit) {
        a.push(format!("Platte zu {d} % voll"));
    }
    if let Some(n) = h.failed.filter(|n| *n > 0) {
        a.push(format!("{n} Dienst(e) ausgefallen"));
    }
    if let (Some(l), Some(c)) = (h.load, h.cpus)
        && l > c as f32 * 1.5
    {
        a.push(format!("Hohe Last ({l:.1} bei {c} Kernen)"));
    }
    match h.cert_days {
        Some(d) if d < 0 => a.push("Zertifikat abgelaufen".to_string()),
        Some(d) if d < 14 => a.push(format!("Zertifikat läuft in {d} Tagen ab")),
        _ => {}
    }
    if let Some(m) = h.mem.filter(|m| *m >= 95) {
        a.push(format!("Arbeitsspeicher zu {m} % belegt"));
    }
    a
}

#[cfg(test)]
mod tests {
    #[test]
    fn zustand_lesen() {
        let h = super::parse("os=Ubuntu 26.04 LTS\nload=7.5\ncpus=4\ndisk=93\nmem=40\nreboot=1\nupdates=12\nfailed=0\nuptime=12345.67\nmüll\n", 90);
        assert_eq!(h.os, "Ubuntu 26.04 LTS");
        assert_eq!((h.cpus, h.disk, h.updates, h.uptime), (Some(4), Some(93), Some(12), Some(12345)));
        assert_eq!(h.attention, ["Neustart nötig", "Platte zu 93 % voll", "Hohe Last (7.5 bei 4 Kernen)"]);
        let c = super::parse_at("certend=1000000\n", 90, 1000000 - 5 * 86400);
        assert_eq!((c.cert_days, c.attention.as_slice()), (Some(5), ["Zertifikat läuft in 5 Tagen ab".to_string()].as_slice()));
        assert_eq!(super::parse_at("certend=100\n", 90, 100 + 86400).attention, ["Zertifikat abgelaufen"]);
        assert!(super::parse("disk=85\n", 80).attention.len() == 1 && super::parse("disk=85\n", 90).attention.is_empty());
        // macOS: nur ein Teil der Werte, nichts zu beanstanden
        let m = super::parse("os=Darwin 25.0.0\nload=1.2\ncpus=8\ndisk=40\n", 90);
        assert!(m.attention.is_empty() && m.updates.is_none() && !m.reboot);
    }

    #[test]
    #[ignore] // braucht /bin/sh mit /proc (Linux)
    fn script_laeuft_lokal() {
        let out = std::process::Command::new("sh").arg("-c").arg(super::SCRIPT).output().unwrap();
        assert!(out.status.success());
        let h = super::parse(&String::from_utf8_lossy(&out.stdout), 90);
        assert!(!h.os.is_empty() && h.cpus.is_some() && h.disk.is_some(), "{h:?}");
    }
}
