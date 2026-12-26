//! Was eine RDP-Verbindung vom Gerät mitbringt: Zeitzone, Tastaturlayout und Gerätename wie mstsc, dazu die
//! Zwischenablage in nur eine Richtung und die Ausgabe als Remotedesktop-Datei (.rdp).

use crate::library::Connection;
use ironrdp_cliprdr::backend::{CliprdrBackend, CliprdrBackendFactory};
use ironrdp_cliprdr::pdu::{
    ClipboardFormat, ClipboardGeneralCapabilityFlags, FileContentsRequest, FileContentsResponse, FileDescriptor, FormatDataRequest, FormatDataResponse,
    LockDataId,
};
use ironrdp_pdu::rdp::client_info::{DayOfWeek, DayOfWeekOccurrence, Month, OptionalSystemTime, SystemTime, TimezoneInfo};

/// Zeitzone dieses Geräts samt Sommerzeit-Regel des laufenden Jahres (MS-RDPBCGR 2.2.1.11.1.1.1.1).
/// Windows erwartet die Umstellung als «n-ter Wochentag im Monat um hh:mm Ortszeit (alte Zeit)».
pub fn local_timezone() -> TimezoneInfo {
    use chrono::{Datelike, Local, Offset, TimeZone, Timelike, Utc};
    let year = Local::now().year();
    let offset_at = |t: chrono::DateTime<Utc>| Local.from_utc_datetime(&t.naive_utc()).offset().fix().local_minus_utc() / 60;
    let start = Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).unwrap();
    let (jan, jul) = (offset_at(start), offset_at(Utc.with_ymd_and_hms(year, 7, 1, 0, 0, 0).unwrap()));
    let std_off = jan.min(jul);
    let name = zone_name();
    let mut tz = TimezoneInfo { bias: -std_off, standard_name: name.clone(), daylight_name: name, ..Default::default() };
    if jan == jul {
        return tz;
    }
    // Stündlich durchs Jahr: jede Änderung des Versatzes ist eine Umstellung.
    let mut prev = jan;
    for h in 1..(366 * 24) {
        let t = start + chrono::Duration::hours(h);
        let now = offset_at(t);
        if now == prev {
            continue;
        }
        // Ortszeit vor der Umstellung, so wie Windows sie angibt.
        let local = (t + chrono::Duration::minutes(i64::from(prev))).naive_utc();
        let at = system_time(local.month(), local.weekday().num_days_from_sunday(), local.day(), local.hour(), days_in_month(year, local.month()));
        if now > prev {
            tz.daylight_date = OptionalSystemTime(Some(at));
            tz.daylight_bias = -(now - std_off);
        } else {
            tz.standard_date = OptionalSystemTime(Some(at));
        }
        prev = now;
    }
    tz
}

fn days_in_month(year: i32, month: u32) -> u32 {
    use chrono::NaiveDate;
    let (y, m) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    NaiveDate::from_ymd_opt(y, m, 1).and_then(|d| d.pred_opt()).map(|d| chrono::Datelike::day(&d)).unwrap_or(31)
}

/// «Letzter Sonntag» heisst bei Windows Vorkommen 5, sonst zählt der Tag im Monat.
fn system_time(month: u32, weekday: u32, day: u32, hour: u32, month_days: u32) -> SystemTime {
    let months = [
        Month::January, Month::February, Month::March, Month::April, Month::May, Month::June, Month::July, Month::August, Month::September,
        Month::October, Month::November, Month::December,
    ];
    let days = [DayOfWeek::Sunday, DayOfWeek::Monday, DayOfWeek::Tuesday, DayOfWeek::Wednesday, DayOfWeek::Thursday, DayOfWeek::Friday, DayOfWeek::Saturday];
    let occ = if day + 7 > month_days {
        DayOfWeekOccurrence::Last
    } else {
        [DayOfWeekOccurrence::First, DayOfWeekOccurrence::Second, DayOfWeekOccurrence::Third, DayOfWeekOccurrence::Fourth][((day - 1) / 7) as usize]
    };
    SystemTime { month: months[(month - 1) as usize], day_of_week: days[weekday as usize % 7], day: occ, hour: hour as u16, minute: 0, second: 0, milliseconds: 0 }
}

/// Name der Zeitzone, wie Windows sie führt («W. Europe Standard Time») und wie ihn auch mstsc meldet; damit stimmt
/// die Uhr der Sitzung (an Windows Server 2025 geprüft). Unbekannte Zonen: IANA-Name. Höchstens 31 Zeichen.
fn zone_name() -> String {
    let iana = std::env::var("TZ").ok().filter(|t| !t.is_empty()).or_else(|| iana_time_zone::get_timezone().ok()).unwrap_or_default();
    windows_zone(&iana).unwrap_or(&iana).chars().take(31).collect()
}

fn windows_zone(iana: &str) -> Option<&'static str> {
    include_str!("windowszones.txt").lines().filter(|l| !l.starts_with('#')).find_map(|l| l.split_once('=').filter(|(_, z)| z.split(' ').any(|z| z == iana)).map(|(w, _)| w))
}

/// Gerätename für den Server: eigener Name, sonst der Rechnername (NetBIOS: höchstens 15 Zeichen).
pub fn client_name(own: &str) -> String {
    let n = if own.trim().is_empty() { gethostname::gethostname().to_string_lossy().into_owned() } else { own.trim().to_string() };
    let n: String = n.split('.').next().unwrap_or_default().chars().filter(|c| !c.is_control() && !c.is_whitespace()).take(15).collect();
    if n.is_empty() { "Sesam".into() } else { n }
}

/// Tastaturlayout: eingestellte Windows-Layout-ID, sonst das aktive Layout dieses Geräts (0 = Standard des Servers).
pub fn keyboard_layout(own: &str) -> u32 {
    if let Ok(v) = u32::from_str_radix(own.trim(), 16) {
        return v;
    }
    detect_layout()
}

#[cfg(windows)]
fn detect_layout() -> u32 {
    // Untere 16 Bit des HKL = Sprache des Layouts (z. B. 0x0807 Deutsch (Schweiz)), wie mstsc sie meldet.
    let hkl = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout(0) };
    (hkl.0 as usize & 0xFFFF) as u32
}

#[cfg(target_os = "macos")]
fn detect_layout() -> u32 {
    let out = std::process::Command::new("defaults").args(["read", "com.apple.HIToolbox", "AppleCurrentKeyboardLayoutInputSourceID"]).output();
    out.ok().map(|o| layout_for(&String::from_utf8_lossy(&o.stdout))).unwrap_or(0)
}

#[cfg(target_os = "linux")]
fn detect_layout() -> u32 {
    let out = std::process::Command::new("setxkbmap").arg("-query").output().ok().filter(|o| o.status.success());
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().split(',').next().unwrap_or("").to_string()).unwrap_or_default();
    let (layout, variant) = (get("layout:"), get("variant:"));
    layout_for(&format!("xkb:{layout}:{variant}"))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn detect_layout() -> u32 {
    0
}

/// Bekannte Layouts (Mac-Eingabequelle oder `xkb:layout:variante`) als Windows-Layout-ID.
pub fn layout_for(source: &str) -> u32 {
    let s = source.trim().to_ascii_lowercase();
    const TABLE: &[(&[&str], u32)] = &[
        (&["swissgerman", "xkb:ch:", "xkb:ch:de"], 0x0807),
        (&["swissfrench", "xkb:ch:fr"], 0x100C),
        (&["keylayout.german", "xkb:de:"], 0x0407),
        (&["austrian", "xkb:at:"], 0x0C07),
        (&["keylayout.french", "xkb:fr:"], 0x040C),
        (&["belgian", "xkb:be:"], 0x080C),
        (&["keylayout.british", "xkb:gb:"], 0x0809),
        (&["keylayout.us", "abc", "xkb:us:"], 0x0409),
        (&["usinternational", "xkb:us:intl"], 0x0002_0409),
        (&["keylayout.italian", "xkb:it:"], 0x0410),
        (&["keylayout.spanish", "xkb:es:"], 0x040A),
        (&["portuguese", "xkb:pt:"], 0x0816),
        (&["brazilian", "xkb:br:"], 0x0416),
        (&["dutch", "xkb:nl:"], 0x0413),
        (&["swedish", "xkb:se:"], 0x041D),
        (&["norwegian", "xkb:no:"], 0x0414),
        (&["danish", "xkb:dk:"], 0x0406),
        (&["finnish", "xkb:fi:"], 0x040B),
        (&["polish", "xkb:pl:"], 0x0415),
        (&["czech", "xkb:cz:"], 0x0405),
        (&["turkish", "xkb:tr:"], 0x041F),
    ];
    // Längste passende Bezeichnung gewinnt (usinternational vor keylayout.us, xkb:ch:fr vor xkb:ch:).
    TABLE
        .iter()
        .flat_map(|(keys, id)| keys.iter().map(move |k| (*k, *id)))
        .filter(|(k, _)| if k.starts_with("xkb:") { s == *k || (k.ends_with(':') && s.starts_with(k)) } else { s.contains(k) })
        .max_by_key(|(k, _)| k.len())
        .map(|(_, id)| id)
        .unwrap_or(0)
}

/// Zwischenablage nur vom Server hierher: Hinweise des Servers auf neue Inhalte erreichen das Backend nicht.
/// Die Gegenrichtung sperrt die Sitzungsschleife (`rdp::Options::clip_to_remote`).
pub struct NoRemoteCopy(pub Box<dyn CliprdrBackendFactory + Send>);

impl CliprdrBackendFactory for NoRemoteCopy {
    fn build_cliprdr_backend(&self) -> Box<dyn CliprdrBackend> {
        Box::new(Blocked(self.0.build_cliprdr_backend()))
    }
}

#[derive(Debug)]
struct Blocked(Box<dyn CliprdrBackend>);
ironrdp_pdu::impl_as_any!(Blocked);

impl CliprdrBackend for Blocked {
    fn temporary_directory(&self) -> &str {
        self.0.temporary_directory()
    }
    fn client_capabilities(&self) -> ClipboardGeneralCapabilityFlags {
        self.0.client_capabilities()
    }
    fn on_ready(&mut self) {
        self.0.on_ready()
    }
    fn on_request_format_list(&mut self) {
        self.0.on_request_format_list()
    }
    fn on_format_list_response(&mut self, ok: bool) {
        self.0.on_format_list_response(ok)
    }
    fn on_process_negotiated_capabilities(&mut self, c: ClipboardGeneralCapabilityFlags) {
        self.0.on_process_negotiated_capabilities(c)
    }
    fn on_remote_copy(&mut self, _: &[ClipboardFormat]) {
        self.0.on_remote_copy(&[])
    }
    fn on_format_data_request(&mut self, r: FormatDataRequest) {
        self.0.on_format_data_request(r)
    }
    fn on_format_data_response(&mut self, r: FormatDataResponse<'_>) {
        self.0.on_format_data_response(r)
    }
    fn on_file_contents_request(&mut self, r: FileContentsRequest) {
        self.0.on_file_contents_request(r)
    }
    fn on_file_contents_response(&mut self, r: FileContentsResponse<'_>) {
        self.0.on_file_contents_response(r)
    }
    fn on_lock(&mut self, id: LockDataId) {
        self.0.on_lock(id)
    }
    fn on_unlock(&mut self, id: LockDataId) {
        self.0.on_unlock(id)
    }
    fn on_remote_file_list(&mut self, _: &[FileDescriptor], _: Option<u32>) {}
}

/// Verbindung als Remotedesktop-Datei für mstsc, die Windows-App oder andere Programme (ohne Passwort).
pub fn rdp_file(c: &Connection) -> String {
    let mut l: Vec<String> = Vec::new();
    let port = c.rdp_port.unwrap_or(3389);
    let addr = if c.address.contains(':') { format!("[{}]", c.address) } else { c.address.clone() };
    l.push(format!("full address:s:{addr}{}", if port == 3389 { String::new() } else { format!(":{port}") }));
    let user = if c.rdp_user.is_empty() { c.user.as_str() } else { c.rdp_user.as_str() };
    if !user.is_empty() {
        l.push(format!("username:s:{}", if c.rdp_domain.is_empty() { user.to_string() } else { format!("{}\\{user}", c.rdp_domain) }));
    }
    l.push("screen mode id:i:2".into());
    l.push(format!("use multimon:i:{}", u8::from(c.rdp_all_monitors)));
    l.push(format!("dynamic resolution:i:{}", u8::from(c.fit_to_window)));
    if c.rdp_scale != 0 {
        l.push(format!("desktopscalefactor:i:{}", c.rdp_scale));
    }
    let (conn, bpp, wall, anim, themes, smooth) = match c.rdp_performance.as_str() {
        "low" => (2, 16, 1, 1, 1, 0),
        "balanced" => (4, 32, 1, 1, 0, 1),
        _ => (6, 32, 0, 0, 0, 1),
    };
    l.extend([
        format!("connection type:i:{conn}"),
        format!("session bpp:i:{bpp}"),
        format!("disable wallpaper:i:{wall}"),
        format!("disable menu anims:i:{anim}"),
        format!("disable themes:i:{themes}"),
        format!("allow font smoothing:i:{smooth}"),
    ]);
    l.push(format!("audiomode:i:{}", if c.play_audio { 0 } else { 2 }));
    l.push(format!("audiocapturemode:i:{}", u8::from(c.rdp_microphone)));
    l.push(format!("redirectclipboard:i:{}", u8::from(c.shared_clipboard)));
    l.push(format!("redirectprinters:i:{}", u8::from(!c.rdp_printers.is_empty())));
    l.push(format!("redirectsmartcards:i:{}", u8::from(c.rdp_smartcard)));
    if c.rdp_drives {
        l.push("drivestoredirect:s:*".into());
    }
    l.push(format!("enablecredsspsupport:i:{}", u8::from(!c.rdp_login_screen)));
    l.push(format!("authentication level:i:{}", if c.skip_cert_check { 0 } else { 2 }));
    if c.rdp_entra {
        l.push("enablerdsaadauth:i:1".into());
    }
    if c.rdp_webauthn {
        l.push("redirectwebauthn:i:1".into());
    }
    if !c.rdp_gateway.is_empty() {
        l.extend([format!("gatewayhostname:s:{}", c.rdp_gateway), "gatewayusagemethod:i:1".into(), "gatewayprofileusagemethod:i:1".into()]);
    }
    if !c.rdp_start_program.is_empty() {
        l.push(format!("alternate shell:s:{}", c.rdp_start_program));
        l.push(format!("shell working directory:s:{}", c.rdp_start_dir));
    }
    if !c.rdp_load_balance.is_empty() {
        l.push(format!("loadbalanceinfo:s:{}", c.rdp_load_balance));
    }
    if !c.rdp_kdc.is_empty() && c.rdp_kdc.starts_with("https://") {
        l.push(format!("kdcproxyname:s:{}", c.rdp_kdc.trim_start_matches("https://").split('/').next().unwrap_or_default()));
    }
    let mut out = l.join("\r\n");
    out.push_str("\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_zonennamen() {
        for (i, w) in [("Europe/Zurich", "W. Europe Standard Time"), ("America/New_York", "Eastern Standard Time"), ("Asia/Kolkata", "India Standard Time"), ("Etc/UTC", "UTC")] {
            assert_eq!(windows_zone(i), Some(w), "{i}");
        }
        assert_eq!(windows_zone("Mond/Krater"), None);
    }

    #[test]
    fn zeitzone_mit_sommerzeit() {
        let tz = local_timezone();
        // Je nach Rechner mit oder ohne Sommerzeit; mit Regel braucht es beide Daten.
        assert_eq!(tz.daylight_date.0.is_some(), tz.standard_date.0.is_some());
        let st = system_time(3, 0, 29, 2, 31);
        assert!(matches!(st.day, DayOfWeekOccurrence::Last));
        assert!(matches!(system_time(11, 0, 2, 2, 30).day, DayOfWeekOccurrence::First));
    }

    #[test]
    fn layouts() {
        assert_eq!(layout_for("com.apple.keylayout.SwissGerman"), 0x0807);
        assert_eq!(layout_for("com.apple.keylayout.SwissFrench"), 0x100C);
        assert_eq!(layout_for("com.apple.keylayout.USInternational-PC"), 0x0002_0409);
        assert_eq!(layout_for("com.apple.keylayout.US"), 0x0409);
        assert_eq!(layout_for("xkb:ch:"), 0x0807);
        assert_eq!(layout_for("xkb:ch:fr"), 0x100C);
        assert_eq!(layout_for("xkb:de:nodeadkeys"), 0x0407);
        assert_eq!(layout_for("unbekannt"), 0);
        assert_eq!(keyboard_layout("00000807"), 0x0807);
    }

    #[test]
    fn geraetename() {
        assert_eq!(client_name("Mein-Laptop.example.ch"), "Mein-Laptop");
        assert_eq!(client_name("abcdefghijklmnopqrst"), "abcdefghijklmno");
        assert!(!client_name("").is_empty());
    }

    #[test]
    fn rdp_datei_hin_und_zurueck() {
        let c = Connection {
            name: "PC".into(),
            address: "pc01.firma.ch".into(),
            rdp_port: Some(3390),
            rdp_domain: "FIRMA".into(),
            rdp_user: "anna".into(),
            rdp_gateway: "gw.firma.ch".into(),
            rdp_start_program: "C:\\Tools\\app.exe".into(),
            rdp_load_balance: "tsv://MS Terminal Services Plugin.1.Apps".into(),
            rdp_printers: "default".into(),
            rdp_performance: "low".into(),
            ..Default::default()
        };
        let text = rdp_file(&c);
        let back = crate::import::rdp_file(text.as_bytes(), "PC").unwrap().connection;
        assert_eq!((back.address.as_str(), back.rdp_port, back.rdp_domain.as_str(), back.rdp_user.as_str()), ("pc01.firma.ch", Some(3390), "FIRMA", "anna"));
        assert_eq!((back.rdp_gateway.as_str(), back.rdp_start_program.as_str(), back.rdp_load_balance.as_str()), (c.rdp_gateway.as_str(), c.rdp_start_program.as_str(), c.rdp_load_balance.as_str()));
        assert_eq!((back.rdp_printers.as_str(), back.rdp_performance.as_str()), ("all", "low"));
    }
}
