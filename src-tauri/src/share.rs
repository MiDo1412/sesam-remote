//! Gemeinsame Sitzung: eine Shell per Link mit jemandem teilen, der Sesam hat. Ohne Server dazwischen: der Gast verbindet
//! direkt (gleiches Netz, VPN) oder durch einen SSH-Server, auf den beide kommen (die geteilte Shell meldet dort einen Port
//! auf 127.0.0.1 an). Alles ist mit dem Schlüssel im Link verschlüsselt; zeigen und tippen lassen entscheidet, wer teilt.
//!
//! Ablauf: beide schicken Kennung und Zufall, daraus je Richtung ein Schlüssel (HMAC-SHA256 über das Geheimnis des Links).
//! Der Teilende beweist sich zuerst (`HELLO`), dann nennt der Gast seinen Namen, dann fragt Sesam die teilende Person.
//! shortcut: kein Diffie-Hellman; wer den Link hat UND den Verkehr aufzeichnet, liest mit. X25519 dazu, falls Links je
//! über unsichere Wege aufbewahrt werden sollen (heute gelten sie nur, solange die Freigabe läuft).
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use crate::line::Cmd;
use crate::relay::Relay;
use crate::ssh::ShellEvent;

const MAGIC: &[u8; 8] = b"SESAMsh1";
/// Grösste Nachricht; längere Ausgaben gehen in Stücken.
const MAX: usize = 1 << 20;
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

// Nachrichten: erstes Byte ist die Art.
const HELLO: u8 = 0;
const DATA: u8 = 1;
const SIZE: u8 = 2;
/// Teilender → Gast: darf tippen (1) oder nur zuschauen (0).
const TYPING: u8 = 3;
const BYE: u8 = 4;
const PING: u8 = 5;

/// Inhalt des Links.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Invite {
    /// Schlüssel, 32 Bytes.
    k: String,
    /// Direkte Adressen `ip:port`.
    pub a: Vec<std::net::SocketAddr>,
    /// SSH-Server und Port dort auf 127.0.0.1, wenn die geteilte Shell über SSH läuft.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub s: String,
    #[serde(default)]
    pub p: u16,
    /// Name der geteilten Verbindung.
    pub n: String,
}
impl Invite {
    pub fn link(&self) -> String {
        format!("sesam://share?d={}", B64.encode(serde_json::to_vec(self).unwrap_or_default()))
    }
    pub fn parse(link: &str) -> Result<Self, String> {
        let bad = || "Das ist kein Link zu einer gemeinsamen Sitzung.".to_string();
        let u = url::Url::parse(link.trim()).map_err(|_| bad())?;
        if u.scheme() != "sesam" || u.host_str() != Some("share") {
            return Err(bad());
        }
        let d = u.query_pairs().find(|(k, _)| k == "d").ok_or_else(bad)?.1.into_owned();
        let v: Self = B64.decode(d).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(bad)?;
        v.key().ok_or_else(bad)?;
        if v.a.len() > 16 || v.n.len() > 200 || v.s.len() > 255 {
            return Err(bad());
        }
        Ok(v)
    }
    fn key(&self) -> Option<[u8; 32]> {
        B64.decode(&self.k).ok()?.try_into().ok()
    }
}

// ---------- Verschlüsselte Leitung ----------

struct Half {
    aead: Aes256Gcm,
    n: u64,
}
impl Half {
    fn new(secret: &[u8; 32], who: &[u8], host: &[u8], guest: &[u8]) -> Self {
        let k = ring::hmac::sign(&ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret), &[MAGIC.as_slice(), who, host, guest].concat());
        Self { aead: Aes256Gcm::new_from_slice(k.as_ref()).expect("32 Bytes"), n: 0 }
    }
    fn nonce(&mut self) -> [u8; 12] {
        let mut b = [0; 12];
        b[4..].copy_from_slice(&self.n.to_be_bytes());
        self.n += 1;
        b
    }
}
struct Sender<W> {
    w: W,
    half: Half,
}
struct Receiver<R> {
    r: R,
    half: Half,
}
impl<W: AsyncWriteExt + Unpin> Sender<W> {
    async fn send(&mut self, kind: u8, data: &[u8]) -> Result<(), String> {
        let n = self.half.nonce();
        let mut plain = Vec::with_capacity(data.len() + 1);
        plain.push(kind);
        plain.extend_from_slice(data);
        let c = self.half.aead.encrypt(&Nonce::from(n), plain.as_slice()).map_err(|_| "Verschlüsselung")?;
        let mut out = (c.len() as u32).to_be_bytes().to_vec();
        out.extend(c);
        self.w.write_all(&out).await.map_err(|e| e.to_string())
    }
}
impl<R: AsyncReadExt + Unpin> Receiver<R> {
    /// Nächste Nachricht; ohne Lebenszeichen (alle 15 s) nach 50 s Schluss. Nicht abbruchsicher: nie in `select!`.
    async fn next(&mut self) -> Result<(u8, Vec<u8>), String> {
        let work = async {
            let len = self.r.read_u32().await.map_err(|_| "Verbindung beendet")? as usize;
            if !(17..=MAX + 64).contains(&len) {
                return Err("Verbindung gestört");
            }
            let mut b = vec![0; len];
            self.r.read_exact(&mut b).await.map_err(|_| "Verbindung beendet")?;
            Ok(b)
        };
        let b = tokio::time::timeout(Duration::from_secs(50), work).await.map_err(|_| "Keine Antwort mehr")??;
        let n = self.half.nonce();
        let mut p = self.half.aead.decrypt(&Nonce::from(n), b.as_slice()).map_err(|_| "Der Link passt nicht (mehr) zu dieser Sitzung")?;
        if p.is_empty() {
            return Err("Verbindung gestört".into());
        }
        let kind = p.remove(0);
        Ok((kind, p))
    }
}

type Out = Sender<tokio::net::tcp::OwnedWriteHalf>;
type In = Receiver<tokio::net::tcp::OwnedReadHalf>;
/// Kennung und Zufall tauschen. Die Kennung verhindert, dass ein fremder Dienst auf demselben Port etwas erfährt.
async fn shake(s: TcpStream, secret: &[u8; 32], host: bool) -> Result<(Out, In), String> {
    let _ = s.set_nodelay(true);
    let mut mine = [0u8; 32];
    getrandom::fill(&mut mine).map_err(|e| e.to_string())?;
    let (mut r, mut w) = s.into_split();
    let work = async {
        w.write_all(&[MAGIC.as_slice(), &mine].concat()).await?;
        let mut b = [0u8; 40];
        r.read_exact(&mut b).await?;
        Ok::<_, std::io::Error>(b)
    };
    let theirs = tokio::time::timeout(Duration::from_secs(5), work).await.map_err(|_| "keine Antwort")?.map_err(|e| e.to_string())?;
    let theirs = theirs.strip_prefix(MAGIC.as_slice()).ok_or("kein Sesam")?;
    let (h, g) = if host { (&mine[..], theirs) } else { (theirs, &mine[..]) };
    let (from_host, from_guest) = (Half::new(secret, b"host", h, g), Half::new(secret, b"guest", h, g));
    let (out, inp) = if host { (from_host, from_guest) } else { (from_guest, from_host) };
    Ok((Sender { w, half: out }, Receiver { r, half: inp }))
}

// ---------- Teilen ----------

#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HostEvent {
    /// Jemand mit dem Link möchte dazukommen.
    Ask { guest: u32, name: String, from: String },
    Input { guest: u32, data: Vec<u8> },
    Left { guest: u32 },
}

struct Guest {
    tx: mpsc::Sender<(u8, Vec<u8>)>,
    allowed: bool,
    typing: bool,
}
pub struct Share {
    pub invite: Invite,
    pub port: u16,
    guests: Arc<Mutex<HashMap<u32, Guest>>>,
    accept: tauri::async_runtime::JoinHandle<()>,
    /// Port auf dem SSH-Server, beim Beenden abzumelden.
    pub remote: Option<crate::forward::Rule>,
}
impl Drop for Share {
    fn drop(&mut self) {
        self.accept.abort();
        for (_, g) in self.guests.lock().unwrap().drain() {
            let _ = g.tx.try_send((BYE, vec![]));
        }
    }
}
/// Laufende Freigaben nach Sitzungs-ID der Shell.
pub static SHARES: LazyLock<Mutex<HashMap<String, Share>>> = LazyLock::new(Default::default);

/// Adressen dieses Geräts, unter denen ein Gast es finden kann (LAN, VPN), private zuerst.
fn addresses(port: u16) -> Vec<std::net::SocketAddr> {
    let mut v: Vec<std::net::IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && !i.is_link_local() && !["docker", "br-", "veth", "virbr", "vEthernet"].iter().any(|p| i.name.starts_with(p)))
        .map(|i| i.ip())
        .collect();
    v.sort_by_key(|a| a.is_ipv6());
    v.dedup();
    v.truncate(8);
    v.into_iter().map(|a| (a, port).into()).collect()
}

/// Lauschen und Gäste annehmen. `remote` und `s`/`p` des Links ergänzt der Aufrufer (commands/shell.rs).
pub async fn start(name: String, events: Channel<HostEvent>) -> Result<Share, String> {
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| e.to_string())?;
    // IPv6-Sockel nimmt auf Linux, macOS und iOS auch IPv4 an; unter Windows nicht, dort (und ohne IPv6) reicht IPv4.
    let l = match if cfg!(windows) { Err(std::io::ErrorKind::Unsupported.into()) } else { TcpListener::bind("[::]:0").await } {
        Ok(l) => l,
        Err(_) => TcpListener::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?,
    };
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    let guests: Arc<Mutex<HashMap<u32, Guest>>> = Default::default();
    let all = guests.clone();
    let accept = tauri::async_runtime::spawn(async move {
        // Höchstens acht Gäste und offene Anmeldungen zugleich.
        let gate = Arc::new(tokio::sync::Semaphore::new(8));
        let mut id = 0u32;
        loop {
            let Ok((s, from)) = l.accept().await else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(slot) = gate.clone().try_acquire_owned() else { continue };
            id += 1;
            let (all, events, id) = (all.clone(), events.clone(), id);
            tokio::spawn(async move {
                let _slot = slot;
                if let Err(e) = serve(s, from.ip().to_canonical().to_string(), &secret, id, &all, &events).await {
                    tracing::info!(id, error = %e, "Gemeinsame Sitzung: Gast getrennt");
                }
                if all.lock().unwrap().remove(&id).is_some() {
                    let _ = events.send(HostEvent::Left { guest: id });
                }
            });
        }
    });
    Ok(Share { invite: Invite { k: B64.encode(secret), a: addresses(port), s: String::new(), p: 0, n: name.chars().take(80).collect() }, port, guests, accept, remote: None })
}
async fn serve(s: TcpStream, from: String, secret: &[u8; 32], id: u32, all: &Mutex<HashMap<u32, Guest>>, events: &Channel<HostEvent>) -> Result<(), String> {
    let (mut out, mut inp) = shake(s, secret, true).await?;
    out.send(HELLO, &[]).await?;
    // Erst wer den Schlüssel hat, darf überhaupt fragen.
    let (kind, name) = tokio::time::timeout(Duration::from_secs(15), inp.next()).await.map_err(|_| "keine Anmeldung")??;
    if kind != HELLO {
        return Err("Anmeldung erwartet".into());
    }
    let name: String = String::from_utf8_lossy(&name).chars().filter(|c| !c.is_control()).take(60).collect();
    let (tx, mut rx) = mpsc::channel::<(u8, Vec<u8>)>(2048);
    all.lock().unwrap().insert(id, Guest { tx, allowed: false, typing: false });
    events.send(HostEvent::Ask { guest: id, name, from }).map_err(|e| e.to_string())?;
    let write = async {
        loop {
            match tokio::time::timeout(Duration::from_secs(15), rx.recv()).await {
                Err(_) => out.send(PING, &[]).await?,
                Ok(None) => return Ok(()),
                Ok(Some((kind, data))) => {
                    out.send(kind, &data).await?;
                    if kind == BYE {
                        return Ok(());
                    }
                }
            }
        }
    };
    let read = async {
        loop {
            let (kind, data) = inp.next().await?;
            let may = all.lock().unwrap().get(&id).is_some_and(|g| g.allowed && g.typing);
            match kind {
                DATA if may => events.send(HostEvent::Input { guest: id, data }).map_err(|e| e.to_string())?,
                BYE => return Ok(()),
                _ => {}
            }
        }
    };
    tokio::select! { r = write => r, r = read => r }
}

/// Ausgabe oder Grösse an einen Gast. `Err`, wenn er weg ist oder nicht nachkommt.
pub fn send(sid: &str, guest: u32, data: Vec<u8>, size: Option<(u16, u16)>) -> Result<(), String> {
    let mut shares = SHARES.lock().unwrap();
    let mut guests = shares.get_mut(sid).ok_or("Freigabe beendet")?.guests.lock().unwrap();
    let g = guests.get(&guest).filter(|g| g.allowed).ok_or("Gast nicht dabei")?;
    let mut ok = true;
    if let Some((c, r)) = size {
        ok &= g.tx.try_send((SIZE, [c.to_be_bytes(), r.to_be_bytes()].concat())).is_ok();
    }
    for part in data.chunks(MAX - 1) {
        ok &= g.tx.try_send((DATA, part.to_vec())).is_ok();
    }
    if !ok {
        guests.remove(&guest); // Leitung zu langsam: trennen statt Lücken in der Anzeige
        return Err("Der Gast kommt nicht nach".into());
    }
    Ok(())
}

/// Zulassen, Tippen erlauben oder entziehen; `allowed: false` trennt.
pub fn permit(sid: &str, guest: u32, allowed: bool, typing: bool) -> Result<(), String> {
    let shares = SHARES.lock().unwrap();
    let mut guests = shares.get(sid).ok_or("Freigabe beendet")?.guests.lock().unwrap();
    if !allowed {
        if let Some(g) = guests.remove(&guest) {
            let _ = g.tx.try_send((BYE, b"no".to_vec()));
        }
        return Ok(());
    }
    let g = guests.get_mut(&guest).ok_or("Gast nicht mehr da")?;
    (g.allowed, g.typing) = (true, typing);
    let _ = g.tx.try_send((TYPING, vec![typing.into()]));
    Ok(())
}

// ---------- Mitmachen ----------

async fn reach(to: std::net::SocketAddr, secret: [u8; 32]) -> Result<(Out, In), String> {
    let s = tokio::time::timeout(Duration::from_secs(4), TcpStream::connect(to)).await.map_err(|_| "Zeitüberschreitung")?.map_err(|e| e.to_string())?;
    let (out, mut inp) = shake(s, &secret, false).await?;
    // Die Gegenseite muss den Schlüssel kennen: unter derselben privaten Adresse kann hier ein ganz anderes Gerät stehen.
    match tokio::time::timeout(Duration::from_secs(5), inp.next()).await.map_err(|_| "keine Antwort")?? {
        (HELLO, _) => Ok((out, inp)),
        _ => Err("kein Sesam".into()),
    }
}

/// Der erste Weg, der klappt.
pub async fn direct(i: &Invite) -> Option<Line> {
    let secret = i.key()?;
    let mut tries = tokio::task::JoinSet::new();
    for a in &i.a {
        tries.spawn(reach(*a, secret));
    }
    while let Some(r) = tries.join_next().await {
        if let Ok(Ok(l)) = r {
            return Some(Line(l));
        }
    }
    None
}
pub struct Line((Out, In));

pub fn join(line: Line, name: &str, events: Relay<ShellEvent>) -> mpsc::UnboundedSender<Cmd> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let Line((mut out, mut inp)) = line;
    let name: String = name.chars().take(60).collect();
    let ev = events.clone();
    tauri::async_runtime::spawn(async move {
        let write = async {
            out.send(HELLO, name.as_bytes()).await?;
            loop {
                match tokio::time::timeout(Duration::from_secs(15), rx.recv()).await {
                    Err(_) => out.send(PING, &[]).await?,
                    Ok(None) => {
                        let _ = out.send(BYE, &[]).await;
                        return Err(String::new()); // Tab geschlossen
                    }
                    Ok(Some(Cmd::Data(d))) => {
                        for part in d.chunks(MAX - 1) {
                            out.send(DATA, part).await?;
                        }
                    }
                    Ok(Some(_)) => {} // die Grösse bestimmt, wer teilt
                }
            }
        };
        let mut seen = false;
        let read = async {
            loop {
                let (kind, d) = inp.next().await?;
                let e = match (kind, d.as_slice()) {
                    (DATA, _) => ShellEvent::Data { data: d },
                    (SIZE, &[a, b, c, e]) => ShellEvent::Size { cols: u16::from_be_bytes([a, b]).clamp(2, 1000), rows: u16::from_be_bytes([c, e]).clamp(1, 1000) },
                    (TYPING, &[t]) => {
                        seen = true;
                        ShellEvent::Typing { allowed: t == 1 }
                    }
                    (BYE, b"no") => return Err::<(), _>(if seen { "Du wurdest aus der Sitzung entfernt" } else { "Nicht zugelassen" }.to_string()),
                    (BYE, _) => return Err("Die gemeinsame Sitzung ist beendet".into()),
                    _ => continue,
                };
                ev.send(e).map_err(|e| e.to_string())?;
            }
        };
        let r: Result<(), String> = tokio::select! { r = write => r, r = read => r };
        if let Err(reason) = r && !reason.is_empty() {
            let _ = events.send(ShellEvent::Closed { reason });
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc as std_mpsc;

    fn host_events() -> (Channel<HostEvent>, std_mpsc::Receiver<serde_json::Value>) {
        let (tx, rx) = std_mpsc::channel();
        let tx = Mutex::new(tx);
        let ch = Channel::new(move |b| {
            if let tauri::ipc::InvokeResponseBody::Json(j) = b {
                let _ = tx.lock().unwrap().send(serde_json::from_str(&j).unwrap());
            }
            Ok(())
        });
        (ch, rx)
    }

    #[test]
    fn link_hin_und_zurueck() {
        let i = Invite { k: B64.encode([1; 32]), a: vec!["192.168.1.5:5000".parse().unwrap()], s: "web01".into(), p: 40000, n: "Büro".into() };
        let b = Invite::parse(&i.link()).unwrap();
        assert_eq!((b.a, b.s.as_str(), b.p, b.n.as_str()), (i.a.clone(), "web01", 40000, "Büro"));
        for bad in ["", "https://share?d=x", "sesam://open?id=1", "sesam://share?d=!!", &Invite { k: "AAAA".into(), ..i }.link()] {
            assert!(Invite::parse(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn teilen_zuschauen_tippen_beenden() {
        let (ch, host) = host_events();
        let mut share = start("Webserver".into(), ch).await.unwrap();
        share.invite.a = vec![([127, 0, 0, 1], share.port).into()];
        let invite = Invite::parse(&share.invite.link()).unwrap();
        SHARES.lock().unwrap().insert("t1".into(), share);

        // Falscher Schlüssel: kommt nicht bis zur Frage.
        assert!(direct(&Invite { k: B64.encode([9; 32]), ..invite.clone() }).await.is_none());

        let (ev, guest) = crate::line::tests::collect();
        let tx = join(direct(&invite).await.unwrap(), "Anna\u{7}", ev);
        tokio::task::spawn_blocking(move || {
            let wait = Duration::from_secs(5);
            let ask = host.recv_timeout(wait).unwrap();
            assert_eq!((ask["kind"].as_str(), ask["name"].as_str(), ask["from"].as_str()), (Some("ask"), Some("Anna"), Some("127.0.0.1")));
            let id = ask["guest"].as_u64().unwrap() as u32;
            // Vor dem Zulassen sieht und schreibt der Gast nichts.
            assert!(send("t1", id, b"geheim".to_vec(), None).is_err());
            tx.send(Cmd::Data(b"zu frueh".to_vec())).ok();
            std::thread::sleep(Duration::from_millis(200));
            permit("t1", id, true, false).unwrap();
            assert_eq!(guest.recv_timeout(wait).unwrap(), serde_json::json!({ "kind": "typing", "allowed": false }));
            let big = vec![b'x'; MAX + 10];
            send("t1", id, big.clone(), Some((101, 37))).unwrap();
            assert_eq!(guest.recv_timeout(wait).unwrap(), serde_json::json!({ "kind": "size", "cols": 101, "rows": 37 }));
            let n: usize = (0..2).map(|_| guest.recv_timeout(wait).unwrap()["data"].as_array().unwrap().len()).sum();
            assert_eq!(n, big.len());
            tx.send(Cmd::Data(b"nur schauen".to_vec())).ok();
            std::thread::sleep(Duration::from_millis(200));
            permit("t1", id, true, true).unwrap();
            guest.recv_timeout(wait).unwrap();
            tx.send(Cmd::Data(b"ls\r".to_vec())).ok();
            // Nur die erlaubte Eingabe kommt an.
            assert_eq!(host.recv_timeout(wait).unwrap()["data"], serde_json::json!(b"ls\r"));
            permit("t1", id, false, false).unwrap();
            assert_eq!(guest.recv_timeout(wait).unwrap()["reason"], "Du wurdest aus der Sitzung entfernt");
        })
        .await
        .unwrap();

        // Zweiter Gast: Ende der Freigabe.
        let (ev, guest) = crate::line::tests::collect();
        let _tx = join(direct(&invite).await.unwrap(), "Ben", ev);
        tokio::time::sleep(Duration::from_millis(300)).await;
        SHARES.lock().unwrap().remove("t1");
        let end = tokio::task::spawn_blocking(move || guest.recv_timeout(Duration::from_secs(5)).unwrap()).await.unwrap();
        assert_eq!(end["reason"], "Die gemeinsame Sitzung ist beendet");
        assert!(direct(&invite).await.is_none(), "der Link gilt nach dem Ende nicht mehr");
    }

    /// Der Weg über den gemeinsamen SSH-Server, mit zwei getrennten Verbindungen (wie bei zwei Personen).
    /// `SESAM_TEST_SSH=host:port:benutzer:passwort cargo test --lib share -- --ignored`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn ueber_ssh_server() {
        use crate::forward::{self, Rule};
        let (ch, host) = host_events();
        let mut share = start("Webserver".into(), ch).await.unwrap();
        let (mine, theirs) = (forward::Remotes::default(), forward::Remotes::default());
        let (h1, h2) = (crate::ssh::test_handle(mine.clone()).await, crate::ssh::test_handle(theirs).await);
        let rule = Rule::Remote { listen: 45871, host: "127.0.0.1".into(), port: share.port };
        forward::open(&h1, &rule, &mine).await.unwrap();
        let (local, task) = forward::open_free(&h2, "127.0.0.1", 45871).await.unwrap();
        let Rule::Local { listen, .. } = local else { panic!() };
        share.invite.a = vec![([127, 0, 0, 1], listen).into()];
        let line = direct(&share.invite).await.expect("über den Server");
        task.abort();
        SHARES.lock().unwrap().insert("t2".into(), share);
        let (ev, guest) = crate::line::tests::collect();
        let _tx = join(line, "Anna", ev);
        drop(h2);
        tokio::task::spawn_blocking(move || {
            let wait = Duration::from_secs(5);
            let id = host.recv_timeout(wait).unwrap()["guest"].as_u64().unwrap() as u32;
            permit("t2", id, true, false).unwrap();
            send("t2", id, b"hallo".to_vec(), None).unwrap();
            guest.recv_timeout(wait).unwrap();
            assert_eq!(guest.recv_timeout(wait).unwrap()["data"], serde_json::json!(b"hallo"));
        })
        .await
        .unwrap();
        forward::close_remote(&h1, &rule, &mine).await;
        SHARES.lock().unwrap().remove("t2");
    }
}
