//! Weitere Wege zu einer Konsole neben SSH: Telnet (RFC 854, unverschlüsselt) und die serielle Schnittstelle. Mosh nutzt
//! dieselbe Leitung (mosh.rs). Schreiben, Grösse und Schliessen laufen über die Befehle der Shell (commands/shell.rs).
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::relay::Relay;
use crate::ssh::ShellEvent;

pub enum Cmd {
    Data(Vec<u8>),
    Resize(u16, u16),
    /// Unterbrechung (BREAK), z. B. um einen Switch in ROMMON zu bringen.
    Break,
}
/// Offene Leitungen; fällt der Sender weg, endet die Verbindung.
pub static LINES: std::sync::LazyLock<Mutex<HashMap<String, mpsc::UnboundedSender<Cmd>>>> = std::sync::LazyLock::new(Default::default);

/// Befehl an die Leitung `sid`; `None`, wenn es keine ist.
pub fn send(sid: &str, cmd: Cmd) -> Option<Result<(), String>> {
    Some(LINES.lock().unwrap().get(sid)?.send(cmd).map_err(|_| "Verbindung geschlossen".to_string()))
}

// ---------- Telnet ----------

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const BRK: u8 = 243;
const SE: u8 = 240;
const ECHO: u8 = 1;
const SGA: u8 = 3;
const TTYPE: u8 = 24;
const NAWS: u8 = 31;

/// Telnet-Aushandlung: trennt Text von Steuerfolgen, auch über Paketgrenzen, und sagt, was zu antworten ist.
#[derive(Default)]
pub struct Telnet {
    /// Angefangene Steuerfolge.
    rest: Vec<u8>,
    /// Die Gegenseite spricht Telnet (sonst reine TCP-Konsole, z. B. eines Terminalservers).
    pub spoken: bool,
    /// Schon beantwortete Optionen: nur Änderungen beantworten, sonst antworten sich beide endlos.
    done: HashMap<(u8, u8), bool>,
    naws: bool,
    size: (u16, u16),
}

impl Telnet {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self { size: (cols, rows), ..Default::default() }
    }

    fn window(&self) -> Vec<u8> {
        let mut v = vec![IAC, SB, NAWS];
        for b in [self.size.0.to_be_bytes(), self.size.1.to_be_bytes()].concat() {
            v.push(b);
            if b == IAC {
                v.push(IAC);
            }
        }
        v.extend([IAC, SE]);
        v
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> Vec<u8> {
        self.size = (cols, rows);
        if self.naws { self.window() } else { vec![] }
    }

    /// Eingabe der Person für die Leitung: 0xFF verdoppeln, Enter als CR NUL (RFC 854).
    pub fn encode(&self, data: &[u8]) -> Vec<u8> {
        if !self.spoken {
            return data.to_vec();
        }
        let mut v = Vec::with_capacity(data.len() + 4);
        for (i, &b) in data.iter().enumerate() {
            v.push(b);
            if b == IAC {
                v.push(IAC);
            } else if b == b'\r' && data.get(i + 1) != Some(&b'\n') {
                v.push(0);
            }
        }
        v
    }

    /// (Text für die Anzeige, Antwort an die Gegenseite)
    pub fn feed(&mut self, data: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let mut buf = std::mem::take(&mut self.rest);
        buf.extend_from_slice(data);
        let (mut text, mut reply) = (Vec::with_capacity(buf.len()), Vec::new());
        let mut i = 0;
        while i < buf.len() {
            if buf[i] != IAC {
                // CR NUL ist ein einzelnes CR.
                if !(buf[i] == 0 && self.spoken) {
                    text.push(buf[i]);
                }
                i += 1;
                continue;
            }
            let Some(&cmd) = buf.get(i + 1) else { break };
            match cmd {
                IAC => {
                    text.push(IAC);
                    i += 2;
                }
                WILL | WONT | DO | DONT => {
                    let Some(&opt) = buf.get(i + 2) else { break };
                    self.spoken = true;
                    self.option(cmd, opt, &mut reply);
                    i += 3;
                }
                SB => {
                    let Some(end) = buf[i..].windows(2).position(|w| w == [IAC, SE]) else {
                        // Nie endende Unterverhandlung: nicht den Speicher füllen.
                        if buf.len() - i > 4096 {
                            i = buf.len();
                        }
                        break;
                    };
                    if buf.get(i + 2) == Some(&TTYPE) && buf.get(i + 3) == Some(&1) {
                        reply.extend([IAC, SB, TTYPE, 0]);
                        reply.extend(b"xterm-256color");
                        reply.extend([IAC, SE]);
                    }
                    i += end + 2;
                }
                _ => i += 2, // NOP, GA, AYT …
            }
        }
        self.rest = buf[i..].to_vec();
        (text, reply)
    }

    fn option(&mut self, cmd: u8, opt: u8, reply: &mut Vec<u8>) {
        let on = cmd == WILL || cmd == DO;
        let theirs = cmd == WILL || cmd == WONT; // die Gegenseite will etwas tun
        let ok = on && if theirs { opt == ECHO || opt == SGA } else { [SGA, TTYPE, NAWS].contains(&opt) };
        if self.done.insert((theirs as u8, opt), ok) == Some(ok) {
            return;
        }
        // Ein erstes «WONT»/«DONT» bestätigt nur den Ausgangszustand.
        reply.extend([IAC, match (theirs, ok) { (true, true) => DO, (true, false) => DONT, (false, true) => WILL, (false, false) => WONT }, opt]);
        if opt == NAWS && !theirs {
            self.naws = ok;
            if ok {
                reply.extend(self.window());
            }
        }
    }
}

pub async fn telnet(host: &str, port: u16, cols: u16, rows: u16, events: Relay<ShellEvent>) -> Result<mpsc::UnboundedSender<Cmd>, String> {
    let s = tokio::time::timeout(Duration::from_secs(15), tokio::net::TcpStream::connect((host, port)))
        .await
        .map_err(|_| "Der Rechner antwortet nicht.".to_string())?
        .map_err(|e| format!("Telnet: {e}"))?;
    let _ = s.set_nodelay(true);
    let (tx, mut rx) = mpsc::unbounded_channel();
    tauri::async_runtime::spawn(async move {
        let (mut r, mut w) = s.into_split();
        let mut t = Telnet::new(cols, rows);
        let mut buf = vec![0u8; 16 * 1024];
        let reason = loop {
            let out = tokio::select! {
                n = r.read(&mut buf) => match n {
                    Ok(0) => break "Verbindung beendet".to_string(),
                    Err(e) => break format!("Verbindung unterbrochen: {e}"),
                    Ok(n) => {
                        let (text, reply) = t.feed(&buf[..n]);
                        if !text.is_empty() && events.send(ShellEvent::Data { data: text }).is_err() {
                            return;
                        }
                        reply
                    }
                },
                c = rx.recv() => match c {
                    None => return, // Tab geschlossen
                    Some(Cmd::Data(d)) => t.encode(&d),
                    Some(Cmd::Resize(c, r)) => t.resize(c, r),
                    Some(Cmd::Break) => vec![IAC, BRK],
                },
            };
            if !out.is_empty() && let Err(e) = w.write_all(&out).await {
                break format!("Verbindung unterbrochen: {e}");
            }
        };
        let _ = events.send(ShellEvent::Closed { reason });
    });
    Ok(tx)
}

// ---------- Seriell ----------

/// `COM3 115200 8N1 none`: Anschluss, Baudrate, Datenbits/Parität/Stoppbits, Flusssteuerung (none, hardware, software).
#[derive(Debug, PartialEq, Clone)]
pub struct Serial {
    pub port: String,
    pub baud: u32,
    pub data: u8,
    pub parity: char,
    pub stop: u8,
    pub flow: String,
}

pub fn parse_serial(s: &str) -> Result<Serial, String> {
    let bad = || format!("Serielle Konsole «{s}» nicht verstanden (Beispiel: COM3 115200 8N1 none)");
    // Von hinten lesen: der Name des Anschlusses darf Leerzeichen enthalten.
    let mut p = s.trim().rsplitn(4, ' ');
    let (flow, mode, baud, port) = (p.next().ok_or_else(bad)?, p.next().ok_or_else(bad)?, p.next().ok_or_else(bad)?, p.next().ok_or_else(bad)?.trim());
    let m: Vec<char> = mode.to_ascii_uppercase().chars().collect();
    let [d, parity, st] = m.as_slice() else { return Err(bad()) };
    let baud: u32 = baud.parse().map_err(|_| bad())?;
    let ok = ('5'..='8').contains(d) && "NEO".contains(*parity) && ('1'..='2').contains(st) && ["none", "hardware", "software"].contains(&flow) && (50..=4_000_000).contains(&baud);
    // Nur Geräte: unter Unix /dev/…, unter Windows COM…; sonst öffnete eine eingelesene Verbindung beliebige Dateien.
    let dev = (port.starts_with("/dev/") && !port.contains("..") || port.to_ascii_uppercase().strip_prefix("COM").is_some_and(|n| n.parse::<u16>().is_ok())) && !port.chars().any(char::is_control);
    if !ok || !dev {
        return Err(bad());
    }
    Ok(Serial { port: port.into(), baud, data: *d as u8 - b'0', parity: *parity, stop: *st as u8 - b'0', flow: flow.into() })
}

#[derive(serde::Serialize, Debug)]
pub struct Port {
    pub name: String,
    pub label: String,
}

#[cfg(desktop)]
pub fn ports() -> Vec<Port> {
    use serialport::SerialPortType::*;
    let mut v: Vec<Port> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        // macOS nennt jeden Anschluss doppelt; «tty.…» wartet auf ein Trägersignal, «cu.…» nicht.
        .filter(|p| !p.port_name.starts_with("/dev/tty.") && !p.port_name.ends_with("Bluetooth-Incoming-Port"))
        .map(|p| Port {
            label: match p.port_type {
                UsbPort(u) => u.product.or(u.manufacturer).unwrap_or_else(|| "USB".into()),
                BluetoothPort => "Bluetooth".into(),
                _ => String::new(),
            },
            name: p.port_name,
        })
        .collect();
    // USB-Adapter zuerst: die sucht man fast immer.
    v.sort_by_key(|p| (p.label.is_empty(), p.name.clone()));
    v
}

#[cfg(desktop)]
pub fn serial(s: &Serial, events: Relay<ShellEvent>) -> Result<mpsc::UnboundedSender<Cmd>, String> {
    use serialport::{DataBits, ErrorKind, FlowControl, Parity, StopBits};
    let mut port = serialport::new(&s.port, s.baud)
        .data_bits(match s.data { 5 => DataBits::Five, 6 => DataBits::Six, 7 => DataBits::Seven, _ => DataBits::Eight })
        .parity(match s.parity { 'E' => Parity::Even, 'O' => Parity::Odd, _ => Parity::None })
        .stop_bits(if s.stop == 2 { StopBits::Two } else { StopBits::One })
        .flow_control(match s.flow.as_str() { "hardware" => FlowControl::Hardware, "software" => FlowControl::Software, _ => FlowControl::None })
        .timeout(Duration::from_millis(50))
        .open()
        .map_err(|e| match e.kind() {
            ErrorKind::Io(std::io::ErrorKind::PermissionDenied) if cfg!(target_os = "linux") => format!("Kein Zugriff auf {}. Den Benutzer in die Gruppe «dialout» aufnehmen und neu anmelden: sudo usermod -aG dialout $USER", s.port),
            ErrorKind::Io(std::io::ErrorKind::PermissionDenied) => format!("{} benutzt schon ein anderes Programm.", s.port),
            ErrorKind::NoDevice | ErrorKind::Io(std::io::ErrorKind::NotFound) => format!("{} gibt es nicht. Ist das Kabel eingesteckt?", s.port),
            _ => format!("{}: {e}", s.port),
        })?;
    let mut w = port.try_clone().map_err(|e| e.to_string())?;
    let (tx, mut rx) = mpsc::unbounded_channel();
    // Lesen und Schreiben blockieren: je ein Thread. Der Leser endet, wenn der Schreiber weg ist (Tab geschlossen).
    let open = std::sync::Arc::new(());
    let alive = std::sync::Arc::downgrade(&open);
    std::thread::spawn(move || {
        let _open = open;
        while let Some(c) = rx.blocking_recv() {
            match c {
                Cmd::Data(d) => {
                    // Volle Puffer (Flusssteuerung) melden sich als Zeitüberschreitung: weiter versuchen, höchstens 10 s.
                    let (mut at, until) = (0, std::time::Instant::now() + Duration::from_secs(10));
                    while at < d.len() && std::time::Instant::now() < until {
                        match std::io::Write::write(&mut w, &d[at..]) {
                            Ok(n) => at += n,
                            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock) => {}
                            Err(_) => return,
                        }
                    }
                }
                Cmd::Break => {
                    let _ = w.set_break();
                    std::thread::sleep(Duration::from_millis(400));
                    let _ = w.clear_break();
                }
                Cmd::Resize(..) => {} // eine serielle Leitung kennt keine Fenstergrösse
            }
        }
    });
    let name = s.port.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 8 * 1024];
        while alive.strong_count() > 0 {
            match std::io::Read::read(&mut port, &mut buf) {
                // Auf Unix meldet ein abgezogener USB-Adapter 0 Bytes.
                Ok(0) => break,
                Ok(n) => {
                    if events.send(ShellEvent::Data { data: buf[..n].to_vec() }).is_err() {
                        return;
                    }
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock) => {}
                Err(_) => break,
            }
        }
        let _ = events.send(ShellEvent::Closed { reason: if alive.strong_count() > 0 { format!("{name} ist weg (Kabel abgezogen?)") } else { "Beendet".into() } });
    });
    Ok(tx)
}

#[cfg(not(desktop))]
pub fn ports() -> Vec<Port> {
    vec![]
}
#[cfg(not(desktop))]
pub fn serial(_: &Serial, _: Relay<ShellEvent>) -> Result<mpsc::UnboundedSender<Cmd>, String> {
    Err("Eine serielle Schnittstelle gibt es nur auf Computern.".into())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Relay, das alles in einen Kanal schreibt.
    pub fn collect() -> (Relay<ShellEvent>, std::sync::mpsc::Receiver<serde_json::Value>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let ch = tauri::ipc::Channel::<ShellEvent>::new(move |b| {
            if let tauri::ipc::InvokeResponseBody::Json(j) = b {
                let _ = tx.lock().unwrap().send(serde_json::from_str(&j).unwrap());
            }
            Ok(())
        });
        (Relay::new(ch), rx)
    }
    /// Auf `want` in der Ausgabe warten (oder auf das Ende mit `closed`).
    pub fn wait(rx: &std::sync::mpsc::Receiver<serde_json::Value>, want: &str) -> String {
        let (mut out, until) = (Vec::new(), std::time::Instant::now() + Duration::from_secs(15));
        while std::time::Instant::now() < until {
            let Ok(ev) = rx.recv_timeout(Duration::from_millis(200)) else { continue };
            match ev["kind"].as_str() {
                Some("data") => out.extend(ev["data"].as_array().unwrap().iter().map(|b| b.as_u64().unwrap() as u8)),
                _ => out.extend(format!("[closed: {}]", ev["reason"].as_str().unwrap_or("")).bytes()),
            }
            if String::from_utf8_lossy(&out).contains(want) {
                break;
            }
        }
        let s = String::from_utf8_lossy(&out).into_owned();
        assert!(s.contains(want), "«{want}» fehlt in: {s:?}");
        s
    }

    #[test]
    fn telnet_aushandeln() {
        let mut t = Telnet::new(80, 24);
        assert_eq!(t.encode(b"a\r"), b"a\r"); // noch keine Aushandlung: reine TCP-Konsole
        // Über Paketgrenzen: IAC | DO NAWS, IAC WILL ECHO, Text, verdoppeltes 0xFF
        let (a, r1) = t.feed(&[b'h', IAC]);
        assert_eq!((a.as_slice(), r1.len()), (&b"h"[..], 0));
        let (b, r2) = t.feed(&[DO, NAWS, IAC, WILL, ECHO, b'i', IAC, IAC]);
        assert_eq!(b, [b'i', IAC]);
        assert_eq!(r2, [IAC, WILL, NAWS, IAC, SB, NAWS, 0, 80, 0, 24, IAC, SE, IAC, DO, ECHO]);
        // Wiederholung wird nicht nochmals beantwortet (keine Endlosschleife), Unbekanntes abgelehnt.
        assert!(t.feed(&[IAC, WILL, ECHO]).1.is_empty());
        assert_eq!(t.feed(&[IAC, DO, 99]).1, [IAC, WONT, 99]);
        let (_, r) = t.feed(&[IAC, SB, TTYPE, 1, IAC, SE]);
        assert!(r.starts_with(&[IAC, SB, TTYPE, 0]) && r.ends_with(&[IAC, SE]));
        assert_eq!(t.encode(b"x\r"), b"x\r\0");
        assert_eq!(t.encode(&[IAC]), [IAC, IAC]);
        assert_eq!(t.resize(255, 50), [IAC, SB, NAWS, 0, IAC, IAC, 0, 50, IAC, SE]);
        assert_eq!(t.feed(b"a\r\0b").0, b"a\rb");
    }

    #[test]
    fn serielle_angaben() {
        let s = parse_serial("/dev/cu.usbserial-1 9600 7E1 hardware").unwrap();
        assert_eq!((s.port.as_str(), s.baud, s.data, s.parity, s.stop, s.flow.as_str()), ("/dev/cu.usbserial-1", 9600, 7, 'E', 1, "hardware"));
        assert!(parse_serial("COM12 115200 8N1 none").is_ok());
        for bad in ["", "COM3", "COM3 115200 8N1", "COM3 9 8N1 none", "COM3 9600 9N1 none", "COM3 9600 8X1 none", "/etc/passwd 9600 8N1 none", "/dev/../etc/x 9600 8N1 none", "\\\\server\\x 9600 8N1 none", "COM3 9600 8N1 x"] {
            assert!(parse_serial(bad).is_err(), "{bad}");
        }
    }

    /// Echter Dienst über TCP, der wie ein Telnet-Server verhandelt.
    #[tokio::test]
    async fn telnet_ueber_tcp() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            s.write_all(&[IAC, DO, NAWS, IAC, WILL, ECHO]).await.unwrap();
            s.write_all(b"login: ").await.unwrap();
            let mut got = vec![];
            while !got.ends_with(b"admin\r\0") {
                got.push(s.read_u8().await.unwrap());
            }
            s.write_all(b"willkommen").await.unwrap();
        });
        let (ev, rx) = collect();
        let tx = telnet("127.0.0.1", port, 80, 24, ev).await.unwrap();
        tokio::task::spawn_blocking(move || {
            wait(&rx, "login: ");
            tx.send(Cmd::Data(b"admin\r".to_vec())).ok();
            wait(&rx, "willkommen");
            wait(&rx, "[closed: Verbindung beendet]");
        })
        .await
        .unwrap();
    }

    /// Echter telnetd: `SESAM_TEST_TELNET=2323`, etwa `socat TCP-LISTEN:2323,bind=127.0.0.1,fork EXEC:/usr/sbin/telnetd`
    #[tokio::test]
    #[ignore]
    async fn echter_telnetd() {
        let (ev, rx) = collect();
        let port = std::env::var("SESAM_TEST_TELNET").unwrap().parse().unwrap();
        let tx = telnet("127.0.0.1", port, 101, 37, ev).await.unwrap();
        tokio::task::spawn_blocking(move || {
            let type_ = |s: &str| tx.send(Cmd::Data(s.as_bytes().to_vec())).unwrap();
            wait(&rx, "ogin:");
            type_("tester\r");
            wait(&rx, "assword:");
            type_("Test-1234\r");
            wait(&rx, "$");
            type_("stty size; echo T=$TERM\r");
            assert!(wait(&rx, "T=xterm-256color").contains("37 101"));
            tx.send(Cmd::Resize(120, 40)).unwrap();
            type_("sleep 1; stty size; exit\r");
            wait(&rx, "40 120");
            wait(&rx, "[closed:");
        })
        .await
        .unwrap();
    }

    /// Zwei verbundene Pseudo-Anschlüsse: `socat -d -d pty,link=/dev/sesam-a,raw,echo=0 pty,link=/dev/sesam-b,raw,echo=0`
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn serielle_leitung() {
        let (ev, rx) = collect();
        let a = serial(&parse_serial("/dev/sesam-a 115200 8N1 none").unwrap(), ev).unwrap();
        let mut b = std::fs::OpenOptions::new().read(true).write(true).open("/dev/sesam-b").unwrap();
        std::io::Write::write_all(&mut b, "Switch> Grüezi".as_bytes()).unwrap();
        wait(&rx, "Grüezi");
        a.send(Cmd::Data(b"enable\r".to_vec())).ok();
        let mut got = [0; 7];
        std::io::Read::read_exact(&mut b, &mut got).unwrap();
        assert_eq!(&got, b"enable\r");
        drop(a);
        wait(&rx, "[closed: Beendet]");
        assert!(serial(&parse_serial("/dev/gibtsnicht 9600 8N1 none").unwrap(), collect().0).err().unwrap().contains("gibt es nicht"));
    }
}
