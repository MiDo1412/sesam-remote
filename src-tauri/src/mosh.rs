//! Shell über Mosh (State Synchronization Protocol, https://mosh.org/mosh-paper.pdf): `mosh-server` startet über SSH, danach
//! läuft die Shell verschlüsselt über UDP und übersteht Netzwechsel, Ruhezustand und schlechte Leitungen. Eigene Umsetzung,
//! damit sie ohne Zusatzprogramm auf allen Plattformen läuft (auch iPad).
//!
//! Der Server schickt Unterschiede zwischen Bildschirmständen als Steuerfolgen. Sesam führt keine alten Stände: ein
//! Unterschied, der nicht auf dem gezeigten Stand aufbaut (verlorenes oder überholtes Paket), wird abgelehnt und der
//! gezeigte Stand bestätigt; der Server schickt dann einen passenden.
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use ocb3::aead::{Aead, KeyInit, consts::U12};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};

use crate::line::Cmd;
use crate::relay::Relay;
use crate::ssh::ShellEvent;

type Ocb = ocb3::Ocb3<aes::Aes128, U12>;

const TO_CLIENT: u64 = 1 << 63;
const VERSION: u64 = 2;
/// Nutzlast je Paket: passt mit IPv6, UDP, Verschlüsselung und Köpfen in 1280 Bytes (kleinste IPv6-MTU).
const CHUNK: usize = 1100;
const HEARTBEAT: Duration = Duration::from_secs(3);
/// Stand «Ende» beider Seiten.
const FIN: u64 = u64::MAX;

/// Start auf dem Server; die Antwort ist `MOSH CONNECT <Port> <Schlüssel>`. Ohne Kontakt beendet sich eine verwaiste
/// Sitzung nach einer Woche.
pub const START: &str = "PATH=\"$PATH:/usr/local/bin:/opt/homebrew/bin:/opt/local/bin\"; command -v mosh-server >/dev/null 2>&1 || { echo NOMOSH; exit 0; }; \
l=$(locale -a 2>/dev/null | grep -iE -m1 \"^(C|en_US)[.]utf-?8$\"); echo \"SSH $SSH_CONNECTION\"; \
MOSH_SERVER_NETWORK_TMOUT=604800 mosh-server new -s -c 256 -l \"LANG=${l:-C.UTF-8}\" 2>&1";

/// (Port, Schlüssel, Server über IPv6 erreicht)
pub fn parse_start(out: &str) -> Result<(u16, [u8; 16], bool), String> {
    use base64::Engine;
    if out.lines().any(|l| l.trim() == "NOMOSH") {
        return Err("mosh-server fehlt auf dem Server (Paket «mosh»)".into());
    }
    let v6 = out.lines().find_map(|l| l.strip_prefix("SSH ")).and_then(|l| l.split_whitespace().next()).is_some_and(|a| a.contains(':') && !a.contains('.'));
    let line = out.lines().find_map(|l| l.trim().strip_prefix("MOSH CONNECT ")).ok_or_else(|| {
        // Die eigentliche Meldung (etwa eine fehlende UTF-8-Locale) steht in den ersten Zeilen.
        format!("mosh-server startet nicht: {}", out.lines().filter(|l| !l.starts_with("SSH ") && !l.trim().is_empty()).take(3).collect::<Vec<_>>().join(" "))
    })?;
    let mut p = line.split_whitespace();
    let port = p.next().and_then(|p| p.parse().ok());
    let key = p.next().and_then(|k| base64::engine::general_purpose::STANDARD_NO_PAD.decode(k.trim_end_matches('=')).ok()).and_then(|k| k.try_into().ok());
    match (port, key) {
        (Some(p), Some(k)) => Ok((p, k, v6)),
        _ => Err("Antwort von mosh-server nicht verstanden".into()),
    }
}

// ---------- Protocol Buffers (nur Zahlen und Bytefelder) ----------

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
fn put_num(out: &mut Vec<u8>, field: u64, v: u64) {
    varint(out, field << 3);
    varint(out, v);
}
fn put_bytes(out: &mut Vec<u8>, field: u64, v: &[u8]) {
    varint(out, field << 3 | 2);
    varint(out, v.len() as u64);
    out.extend_from_slice(v);
}
enum Val<'a> {
    Num(u64),
    Bytes(&'a [u8]),
}
fn take_varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let (&x, rest) = b.split_first()?;
        *b = rest;
        v |= u64::from(x & 0x7f) << shift;
        if x < 0x80 {
            return Some(v);
        }
    }
    None
}
fn fields(mut b: &[u8]) -> Option<Vec<(u64, Val<'_>)>> {
    let mut v = Vec::new();
    while !b.is_empty() {
        let tag = take_varint(&mut b)?;
        let val = match tag & 7 {
            0 => Val::Num(take_varint(&mut b)?),
            2 => {
                let n = usize::try_from(take_varint(&mut b)?).ok()?;
                let (x, rest) = b.split_at_checked(n)?;
                b = rest;
                Val::Bytes(x)
            }
            1 | 5 => {
                b = b.get(if tag & 7 == 1 { 8 } else { 4 }..)?;
                continue;
            }
            _ => return None,
        };
        v.push((tag >> 3, val));
    }
    Some(v)
}

#[derive(Default, Debug, PartialEq)]
struct Instruction {
    old: u64,
    new: u64,
    ack: u64,
    throwaway: u64,
    diff: Vec<u8>,
}
impl Instruction {
    fn encode(&self, chaff: &[u8]) -> Vec<u8> {
        let mut o = Vec::with_capacity(self.diff.len() + 48);
        for (f, v) in [(1, VERSION), (2, self.old), (3, self.new), (4, self.ack), (5, self.throwaway)] {
            put_num(&mut o, f, v);
        }
        put_bytes(&mut o, 6, &self.diff);
        put_bytes(&mut o, 7, chaff);
        o
    }
    fn decode(b: &[u8]) -> Option<Self> {
        let mut i = Self::default();
        for (f, v) in fields(b)? {
            match (f, v) {
                (1, Val::Num(v)) if v != VERSION => return None,
                (2, Val::Num(v)) => i.old = v,
                (3, Val::Num(v)) => i.new = v,
                (4, Val::Num(v)) => i.ack = v,
                (5, Val::Num(v)) => i.throwaway = v,
                (6, Val::Bytes(v)) => i.diff = v.to_vec(),
                _ => {}
            }
        }
        Some(i)
    }
}

/// Eingaben und Grössenänderungen für den Server.
fn user_diff<'a>(events: impl Iterator<Item = &'a Cmd>) -> Vec<u8> {
    let mut out = Vec::new();
    for e in events {
        let (mut inner, mut one) = (Vec::new(), Vec::new());
        match e {
            Cmd::Data(d) => {
                put_bytes(&mut inner, 4, d);
                put_bytes(&mut one, 2, &inner);
            }
            Cmd::Resize(c, r) => {
                put_num(&mut inner, 5, u64::from(*c));
                put_num(&mut inner, 6, u64::from(*r));
                put_bytes(&mut one, 3, &inner);
            }
            Cmd::Break => continue,
        }
        put_bytes(&mut out, 1, &one);
    }
    out
}
/// Steuerfolgen aus dem Unterschied des Servers.
fn host_text(diff: &[u8]) -> Option<Vec<u8>> {
    let mut text = Vec::new();
    for (f, v) in fields(diff)? {
        if let (1, Val::Bytes(one)) = (f, v) {
            for (f, v) in fields(one)? {
                if let (2, Val::Bytes(h)) = (f, v) {
                    for (f, v) in fields(h)? {
                        if let (4, Val::Bytes(s)) = (f, v) {
                            text.extend_from_slice(s);
                        }
                    }
                }
            }
        }
    }
    Some(text)
}

// ---------- Sitzung ----------

/// Zustand ohne Netz und Uhr: Pakete hinein, Pakete heraus.
struct Session {
    aead: Ocb,
    seq: u64,
    frag_id: u64,
    parts: (u64, Vec<Option<Vec<u8>>>, Option<usize>),
    start: Instant,
    /// Zeitstempel der Gegenseite, der noch zurückzugeben ist.
    their_ts: Option<(u16, Instant)>,
    newest_seq: u64,
    srtt: f64,
    rttvar: f64,
    measured: bool,

    /// Noch nicht bestätigte Eingaben; `base` sind die schon bestätigten davor.
    events: VecDeque<Cmd>,
    base: u64,
    /// Gesendete Stände (Nummer, Anzahl Eingaben); der erste ist der bestätigte.
    sent: VecDeque<(u64, u64)>,
    /// Gezeigter Stand des Servers.
    shown: u64,
    peer_fin: bool,
}

struct Got {
    text: Vec<u8>,
    /// Der Server wartet auf eine Bestätigung.
    ack: bool,
}

impl Session {
    fn new(key: &[u8; 16]) -> Self {
        Self {
            aead: Ocb::new(key.into()),
            seq: 0,
            frag_id: 0,
            parts: (0, vec![], None),
            start: Instant::now(),
            their_ts: None,
            newest_seq: 0,
            srtt: 1000.0,
            rttvar: 500.0,
            measured: false,
            events: VecDeque::new(),
            base: 0,
            sent: VecDeque::from([(0, 0)]),
            shown: 0,
            peer_fin: false,
        }
    }
    fn now16(&self) -> u16 {
        self.start.elapsed().as_millis() as u16
    }
    fn rto(&self) -> Duration {
        Duration::from_millis((self.srtt + 4.0 * self.rttvar).clamp(50.0, 1000.0) as u64)
    }
    fn total(&self) -> u64 {
        self.base + self.events.len() as u64
    }
    fn unacked(&self) -> bool {
        !self.events.is_empty()
    }

    /// Alles seit dem letzten bestätigten Stand als neuer Stand; `fin` beendet die Sitzung.
    fn packets(&mut self, fin: bool) -> Vec<Vec<u8>> {
        let old = self.sent[0].0;
        let new = if fin { FIN } else { self.sent.iter().map(|s| s.0).filter(|n| *n != FIN).max().unwrap_or(0) + 1 };
        let total = self.total();
        if self.sent.back().map(|s| s.0) != Some(new) {
            self.sent.push_back((new, total));
        }
        // Lange offline: mittlere Stände vergessen, der bestätigte und die neuesten genügen.
        while self.sent.len() > 64 {
            self.sent.remove(1);
        }
        let mut chaff = [0u8; 17];
        let _ = getrandom::fill(&mut chaff);
        let n = 1 + usize::from(chaff[16] % 16);
        let diff = user_diff(self.events.iter());
        let i = Instruction { old, new, ack: if self.peer_fin { FIN } else { self.shown }, throwaway: old, diff }.encode(&chaff[..n]);
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        let _ = z.write_all(&i);
        let body = z.finish().unwrap_or_default();
        self.frag_id += 1;
        let last = body.chunks(CHUNK).count() - 1;
        let id = self.frag_id;
        body.chunks(CHUNK)
            .enumerate()
            .map(|(k, part)| {
                let mut p = id.to_be_bytes().to_vec();
                p.extend((k as u16 | if k == last { 0x8000 } else { 0 }).to_be_bytes());
                p.extend_from_slice(part);
                self.seal(&p)
            })
            .collect()
    }

    fn seal(&mut self, payload: &[u8]) -> Vec<u8> {
        let ts = self.now16();
        // Zeitstempel zurückgeben, um die eigene Wartezeit berichtigt; nach einer Sekunde ist er wertlos.
        let reply = self.their_ts.take().filter(|(_, at)| at.elapsed() < Duration::from_secs(1)).map_or(u16::MAX, |(t, at)| t.wrapping_add(at.elapsed().as_millis() as u16));
        let mut plain = [ts.to_be_bytes(), reply.to_be_bytes()].concat();
        plain.extend_from_slice(payload);
        let tail = self.seq.to_be_bytes();
        self.seq += 1;
        let mut out = tail.to_vec();
        out.extend(self.aead.encrypt(&nonce(tail).into(), plain.as_slice()).expect("OCB"));
        out
    }

    /// Paket vom Server; `None` = nicht echt oder unverständlich.
    fn receive(&mut self, packet: &[u8]) -> Option<Got> {
        let (tail, body) = packet.split_first_chunk::<8>()?;
        let n = u64::from_be_bytes(*tail);
        if n & TO_CLIENT == 0 {
            return None;
        }
        let plain = self.aead.decrypt(&nonce(*tail).into(), body).ok()?;
        let (ts, rest) = plain.split_first_chunk::<2>()?;
        let (reply, frag) = rest.split_first_chunk::<2>()?;
        let seq = n & !TO_CLIENT;
        if seq >= self.newest_seq {
            self.newest_seq = seq;
            self.their_ts = Some((u16::from_be_bytes(*ts), Instant::now()));
            let reply = u16::from_be_bytes(*reply);
            let r = f64::from(self.now16().wrapping_sub(reply));
            if reply != u16::MAX && r < 5000.0 {
                if self.measured {
                    self.rttvar = 0.75 * self.rttvar + 0.25 * (self.srtt - r).abs();
                    self.srtt = 0.875 * self.srtt + 0.125 * r;
                } else {
                    (self.srtt, self.rttvar, self.measured) = (r, r / 2.0, true);
                }
            }
        }
        let none = Some(Got { text: vec![], ack: false });
        let Some(body) = self.assemble(frag) else { return none };
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(body.as_slice()).take(16 << 20).read_to_end(&mut raw).ok()?;
        let i = Instruction::decode(&raw)?;
        self.acked(i.ack);
        if i.new == FIN {
            // Letzter Stand: was noch passt, anzeigen, dann Ende.
            let text = if !self.peer_fin && i.old == self.shown { host_text(&i.diff)? } else { vec![] };
            self.peer_fin = true;
            return Some(Got { text, ack: true });
        }
        if i.new <= self.shown || i.old != self.shown {
            // Schon gezeigt oder auf einem anderen Stand aufgebaut: sagen, welchen Stand Sesam hat.
            return Some(Got { text: vec![], ack: i.new > self.shown || !i.diff.is_empty() });
        }
        let text = host_text(&i.diff)?;
        self.shown = i.new;
        Some(Got { ack: !i.diff.is_empty(), text })
    }

    fn assemble(&mut self, frag: &[u8]) -> Option<Vec<u8>> {
        let (id, rest) = frag.split_first_chunk::<8>()?;
        let (num, data) = rest.split_first_chunk::<2>()?;
        let (id, num) = (u64::from_be_bytes(*id), u16::from_be_bytes(*num));
        let (k, last) = (usize::from(num & 0x7fff), num & 0x8000 != 0);
        if id < self.parts.0 {
            return None;
        }
        if id != self.parts.0 {
            self.parts = (id, vec![], None);
        }
        let (_, parts, total) = &mut self.parts;
        if parts.len() <= k {
            parts.resize(k + 1, None);
        }
        parts[k] = Some(data.to_vec());
        if last {
            *total = Some(k + 1);
        }
        if *total != Some(parts.len()) || parts.iter().any(Option::is_none) {
            return None;
        }
        // Ein doppeltes Paket stört nicht: der Stand ist dann schon gezeigt.
        Some(parts.iter().flatten().flatten().copied().collect())
    }

    fn acked(&mut self, n: u64) {
        let Some(at) = self.sent.iter().position(|s| s.0 == n) else { return };
        self.sent.drain(..at);
        while self.base < self.sent[0].1 {
            self.events.pop_front();
            self.base += 1;
        }
    }
    fn fin_acked(&self) -> bool {
        self.sent[0].0 == FIN
    }
}

fn nonce(tail: [u8; 8]) -> [u8; 12] {
    let mut n = [0; 12];
    n[4..].copy_from_slice(&tail);
    n
}

async fn socket(to: std::net::SocketAddr) -> std::io::Result<UdpSocket> {
    let s = UdpSocket::bind(if to.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" }).await?;
    s.connect(to).await?;
    Ok(s)
}

/// Verbinden; kehrt zurück, sobald der Server über UDP geantwortet hat.
pub async fn open(host: &str, start: (u16, [u8; 16], bool), cols: u16, rows: u16, events: Relay<ShellEvent>) -> Result<mpsc::UnboundedSender<Cmd>, String> {
    let (port, key, v6) = start;
    let addrs: Vec<_> = tokio::net::lookup_host((host, port)).await.map_err(|e| format!("Mosh: {e}"))?.collect();
    // mosh-server lauscht nur auf der Adresse, über die SSH kam.
    let to = *addrs.iter().find(|a| a.is_ipv6() == v6).or(addrs.first()).ok_or("Name nicht gefunden")?;
    let sock = socket(to).await.map_err(|e| format!("Mosh: {e}"))?;
    let (tx, rx) = mpsc::unbounded_channel();
    let (ready, wait) = oneshot::channel();
    let mut s = Session::new(&key);
    s.events.push_back(Cmd::Resize(cols, rows));
    tauri::async_runtime::spawn(run(s, sock, to, rx, events, ready));
    match tokio::time::timeout(Duration::from_secs(6), wait).await {
        Ok(Ok(())) => Ok(tx),
        _ => Err(format!("Keine Antwort über UDP {port}. Eine Firewall muss UDP 60000–61000 zum Server durchlassen")),
    }
}

async fn run(mut s: Session, mut sock: UdpSocket, to: std::net::SocketAddr, mut rx: mpsc::UnboundedReceiver<Cmd>, events: Relay<ShellEvent>, ready: oneshot::Sender<()>) {
    let mut ready = Some(ready);
    let mut buf = vec![0u8; 4096];
    let ago = |secs| Instant::now().checked_sub(Duration::from_secs(secs)).unwrap_or_else(Instant::now);
    let (mut heard, mut sent_at, mut hopped) = (Instant::now(), ago(10), Instant::now());
    // Wann eine Bestätigung bzw. neue Eingaben spätestens hinausgehen.
    let mut due = Some(Instant::now());
    let mut refused = 0;
    let mut quiet = 0u64;
    let mut closing: Option<Instant> = None;
    loop {
        let now = Instant::now();
        let silent = now - heard;
        // Verloren gegangene Eingaben wiederholen; ohne Lebenszeichen nur noch im Takt der Lebenszeichen.
        let again = if closing.is_some() { Duration::from_millis(250) } else if s.unacked() && silent < Duration::from_secs(10) { s.rto() } else { HEARTBEAT };
        let next = due.unwrap_or(sent_at + again).min(sent_at + again).max(sent_at + Duration::from_millis(8));
        if now >= next {
            due = None;
            sent_at = now;
            for p in s.packets(closing.is_some()) {
                if sock.send(&p).await.is_err() && hopped.elapsed() > Duration::from_secs(1) {
                    // Netz gewechselt: der alte Anschluss hängt an einer Adresse, die es nicht mehr gibt.
                    hopped = now;
                    if let Ok(n) = socket(to).await {
                        sock = n;
                    }
                }
            }
            if silent > Duration::from_secs(10) && hopped.elapsed() > Duration::from_secs(10) {
                hopped = now;
                if let Ok(n) = socket(to).await {
                    sock = n;
                }
            }
            if closing.is_some_and(|at| now > at) {
                return;
            }
            if silent > Duration::from_secs(7) && closing.is_none() && silent.as_secs() / 5 != quiet {
                quiet = silent.as_secs() / 5;
                let _ = events.send(ShellEvent::Note { text: format!("Keine Antwort seit {} s. Die Sitzung läuft auf dem Server weiter, Sesam verbindet von selbst wieder.", silent.as_secs()) });
            }
            continue;
        }
        tokio::select! {
            r = sock.recv(&mut buf) => match r {
                Ok(n) => {
                    let Some(got) = s.receive(&buf[..n]) else { continue };
                    heard = Instant::now();
                    refused = 0;
                    if quiet > 0 {
                        quiet = 0;
                        let _ = events.send(ShellEvent::Note { text: String::new() });
                    }
                    if let Some(r) = ready.take() {
                        if r.send(()).is_err() {
                            return; // zu spät, die Shell läuft schon über SSH
                        }
                        // Der Server geht von einem leeren Bildschirm aus.
                        let _ = events.send(ShellEvent::Data { data: b"\x1b[0m\x1b[H\x1b[2J".to_vec() });
                    }
                    if !got.text.is_empty() && closing.is_none() && events.send(ShellEvent::Data { data: got.text }).is_err() {
                        closing = Some(Instant::now() + Duration::from_secs(2));
                    }
                    if s.peer_fin {
                        // Dem Server das Ende bestätigen, mehrmals, weil niemand mehr nachfragt.
                        for _ in 0..3 {
                            for p in s.packets(false) {
                                let _ = sock.send(&p).await;
                            }
                            tokio::time::sleep(Duration::from_millis(60)).await;
                        }
                        let _ = events.send(ShellEvent::Closed { reason: "Shell beendet".into() });
                        return;
                    }
                    if closing.is_some() && s.fin_acked() {
                        return;
                    }
                    if got.ack && due.is_none() {
                        due = Some(Instant::now() + Duration::from_millis(60));
                    }
                }
                // Windows und Linux melden «Port zu» am nächsten Empfang; einzelne Meldungen sind kein Beweis.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused || e.kind() == std::io::ErrorKind::ConnectionReset => {
                    refused += 1;
                    if closing.is_some() || (refused >= 4 && heard.elapsed() > HEARTBEAT) {
                        let _ = events.send(ShellEvent::Closed { reason: "mosh-server läuft nicht mehr (Server neu gestartet?)".into() });
                        return;
                    }
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            },
            c = rx.recv(), if closing.is_none() => match c {
                None => {
                    closing = Some(Instant::now() + Duration::from_secs(2));
                    due = Some(Instant::now());
                }
                Some(c) => {
                    s.events.push_back(c);
                    due = Some(Instant::now());
                }
            },
            _ = tokio::time::sleep_until(next.into()) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::tests::{collect, wait};

    /// Gegenstück des Servers: Paket mit der anderen Richtung.
    fn from_server(key: &[u8; 16], seq: u64, frag: u64, i: Instruction) -> Vec<Vec<u8>> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&i.encode(b"x")).unwrap();
        let body = z.finish().unwrap();
        let n = body.chunks(20).count();
        body.chunks(20)
            .enumerate()
            .map(|(k, part)| {
                let mut p = vec![0, 0, 0xff, 0xff];
                p.extend(frag.to_be_bytes());
                p.extend((k as u16 | if k + 1 == n { 0x8000 } else { 0 }).to_be_bytes());
                p.extend_from_slice(part);
                let tail = (TO_CLIENT | (seq + k as u64)).to_be_bytes();
                [tail.to_vec(), Ocb::new(key.into()).encrypt(&nonce(tail).into(), p.as_slice()).unwrap()].concat()
            })
            .collect()
    }
    fn screen(s: &str) -> Vec<u8> {
        let (mut h, mut one, mut out) = (vec![], vec![], vec![]);
        put_bytes(&mut h, 4, s.as_bytes());
        put_bytes(&mut one, 2, &h);
        put_bytes(&mut out, 1, &one);
        out
    }

    #[test]
    fn start_lesen() {
        let ok = "SSH 10.0.0.2 50111 10.0.0.1 22\n\nMOSH CONNECT 60001 AAECAwQFBgcICQoLDA0ODw\n\nmosh-server (mosh 1.4.0)\n";
        assert_eq!(parse_start(ok).unwrap(), (60001, std::array::from_fn(|i| i as u8), false));
        assert!(parse_start(&ok.replace("10.0.0.2", "fe80::1")).unwrap().2);
        assert!(!parse_start(&ok.replace("10.0.0.2", "::ffff:10.0.0.2")).unwrap().2);
        assert!(parse_start("NOMOSH\n").unwrap_err().contains("fehlt"));
        assert!(parse_start("SSH a\nmosh-server needs a UTF-8 native locale to run.").unwrap_err().contains("UTF-8"));
    }

    #[test]
    fn staende_und_verluste() {
        let key = [7; 16];
        let mut s = Session::new(&key);
        s.events.push_back(Cmd::Resize(80, 24));
        s.packets(false); // Stand 1
        s.events.push_back(Cmd::Data(b"ls".to_vec()));
        s.packets(false); // Stand 2
        let mut feed = |s: &mut Session, seq, i: Instruction| {
            let (mut text, mut ack) = (vec![], false);
            // Verkehrt herum: Teile eines Stands dürfen in beliebiger Folge ankommen.
            for p in from_server(&key, seq, seq, i).into_iter().rev() {
                let g = s.receive(&p).unwrap();
                text.extend(g.text);
                ack |= g.ack;
            }
            (String::from_utf8(text).unwrap(), ack)
        };
        let i = |old, new, ack, t: &str| Instruction { old, new, ack, throwaway: 0, diff: screen(t) };
        assert_eq!(feed(&mut s, 0, i(0, 1, 1, "eins, eine Zeile mit genug Text für mehrere Teile")).0, "eins, eine Zeile mit genug Text für mehrere Teile");
        assert_eq!((s.base, s.events.len(), s.sent[0].0), (1, 1, 1)); // nur die Grösse ist bestätigt
        // Stand 3 baut auf dem verlorenen Stand 2 auf: ablehnen und Stand 1 bestätigen.
        assert_eq!(feed(&mut s, 100, i(2, 3, 2, "drei")), (String::new(), true));
        assert_eq!((s.shown, s.events.len()), (1, 0));
        assert_eq!(feed(&mut s, 200, i(1, 4, 2, "vier")).0, "vier");
        assert_eq!(feed(&mut s, 300, i(1, 4, 2, "vier")).0, ""); // doppelt
        // Verfälscht oder zurückgespiegelt: verwerfen.
        let mut bad = from_server(&key, 400, 400, i(4, 5, 2, "x")).remove(0);
        *bad.last_mut().unwrap() ^= 1;
        assert!(s.receive(&bad).is_none());
        let own = s.packets(false).remove(0);
        assert!(s.receive(&own).is_none() && s.receive(b"kurz").is_none());
        assert!(feed(&mut s, 500, i(4, FIN, 2, "")).1 && s.peer_fin);
    }

    /// Echter mosh-server über SSH, dazwischen eine Leitung, die ein Viertel der Pakete verliert.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn echter_mosh_server() {
        use crate::scp::Remote;
        let h = crate::ssh::test_handle(Default::default()).await;
        let boot = async || {
            let o = h.run(crate::ssh::posix(START)).await.unwrap();
            parse_start(&String::from_utf8_lossy(&o.out)).unwrap()
        };
        // 1. direkt
        let (ev, rx) = collect();
        let tx = open("127.0.0.1", boot().await, 101, 37, ev).await.unwrap();
        tokio::task::spawn_blocking(move || {
            wait(&rx, "$");
            tx.send(Cmd::Data(b"stty size; echo Gr\xc3\xbcezi-$((6*7))\r".to_vec())).ok();
            assert!(wait(&rx, "Grüezi-42").contains("37 101"));
            tx.send(Cmd::Resize(120, 40)).ok();
            tx.send(Cmd::Data(b"sleep 1; stty size\r".to_vec())).ok();
            wait(&rx, "40 120");
            tx.send(Cmd::Data(b"exit\r".to_vec())).ok();
            wait(&rx, "[closed: Shell beendet]");
        })
        .await
        .unwrap();

        // 2. mit Verlust und mittendrin gewechselter Absenderadresse
        let (port, key, v6) = boot().await;
        let front = std::sync::Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let at = front.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut back = socket(([127, 0, 0, 1], port).into()).await.unwrap();
            let (mut client, mut n) = (None, 0u32);
            let (mut a, mut b) = (vec![0; 4096], vec![0; 4096]);
            loop {
                let (up, len) = tokio::select! {
                    Ok((l, from)) = front.recv_from(&mut a) => { client = Some(from); (true, l) }
                    Ok(l) = back.recv(&mut b) => (false, l),
                };
                n += 1;
                if n == 60 {
                    back = socket(([127, 0, 0, 1], port).into()).await.unwrap(); // neues Netz
                }
                if n % 4 == 3 {
                    continue; // verloren
                }
                if up {
                    let _ = back.send(&a[..len]).await;
                } else if let Some(c) = client {
                    let _ = front.send_to(&b[..len], c).await;
                }
            }
        });
        let (ev, rx) = collect();
        let tx = open("127.0.0.1", (at, key, v6), 80, 24, ev).await.unwrap();
        let slow = tokio::task::spawn_blocking(move || {
            wait(&rx, "$");
            for i in 0..12 {
                tx.send(Cmd::Data(format!("echo n$(({i}+100))\r").into_bytes())).ok();
                wait(&rx, &format!("n{}", i + 100));
            }
            drop(tx);
        });
        slow.await.unwrap();
        // Tab geschlossen: der Server muss die Sitzung beenden.
        for i in 0.. {
            let left = h.run(crate::ssh::posix("pgrep -u $(id -u) mosh-server | wc -l")).await.unwrap();
            if left.out.starts_with(b"0") {
                break;
            }
            assert!(i < 30, "mosh-server läuft weiter");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}
