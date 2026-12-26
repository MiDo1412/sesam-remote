//! Cloud-Inventar: Maschinen bei Hetzner Cloud, Proxmox VE, Amazon EC2, Microsoft Azure und OpenStack (z. B. Infomaniak
//! Public Cloud) lesen und als Verbindungen führen. Sesam liest nur; das Geheimnis jeder Quelle liegt im Tresor.
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::kdc::{Reply, request};
use crate::library::Connection;

/// Quelle ohne Geheimnis (`sesam.cloudSources`, auch per IT vorgebbar); alle Werte als Text.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    /// hetzner | proxmox | aws | azure | openstack
    pub kind: String,
    pub name: String,
    /// Proxmox: `https://pve.firma.ch:8006`; OpenStack: Adresse von Keystone.
    pub url: String,
    /// Proxmox: Token-ID `sesam@pve!inventar`; AWS: Access Key; Azure: Client-ID; OpenStack: ID der Anwendungs-Zugangsdaten.
    pub account: String,
    /// Azure: Mandant.
    pub tenant: String,
    /// AWS: Regionen mit Komma, leer = alle freigeschalteten; OpenStack: Region.
    pub region: String,
    /// Proxmox mit eigenem Zertifikat: bestätigter SHA-256-Fingerabdruck.
    pub fingerprint: String,
    pub group: String,
    pub user: String,
    pub credential_id: String,
    /// "private" = interne Adresse bevorzugen.
    pub address: String,
    /// "true" = Maschinen, die es nicht mehr gibt, aus der Bibliothek entfernen.
    pub remove: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub public: String,
    pub private: String,
    /// "windows" | "linux" | "" (unbekannt)
    pub os: String,
}

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub found: usize,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// In der Bibliothek, beim Anbieter nicht mehr vorhanden.
    pub gone: Vec<String>,
    /// Namen ohne Adresse (ausgeschaltet, kein Gast-Agent).
    pub no_address: Vec<String>,
    /// Von der Person aus der Bibliothek gelöscht.
    pub hidden: usize,
}

const WAIT: Duration = Duration::from_secs(40);

/// Vor dem ersten Abruf und vor jedem Speichern: nur https und nur Zeichen, die in Adressen und Kopfzeilen nichts anrichten.
fn check(s: &Source, secret: &str) -> Result<(), String> {
    let bad = |t: &str| t.chars().any(|c| c.is_control() || c.is_whitespace());
    if s.id.is_empty() || s.id.len() > 40 || !s.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Quelle: ungültige ID".into());
    }
    if bad(&s.account) || bad(&s.tenant) || bad(&s.region) || bad(secret) {
        return Err("Zugangsdaten der Quelle enthalten Leerzeichen".into());
    }
    if secret.is_empty() {
        return Err("Token fehlt".into());
    }
    if ["proxmox", "openstack"].contains(&s.kind.as_str()) && !url::Url::parse(&s.url).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some() && u.username().is_empty()) {
        return Err("Adresse muss mit https:// beginnen".into());
    }
    if s.kind == "azure" && !s.tenant.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)) {
        return Err("Azure: Mandant ungültig".into());
    }
    if s.kind == "aws" && !s.region.split(',').all(|r| r.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
        return Err("AWS: Region ungültig".into());
    }
    Ok(())
}

pub async fn machines(s: &Source, secret: &str) -> Result<Vec<Machine>, String> {
    check(s, secret)?;
    let mut v = match s.kind.as_str() {
        "hetzner" => hetzner(secret).await,
        "proxmox" => proxmox(s, secret).await,
        "aws" => aws(s, secret).await,
        "azure" => azure(s, secret).await,
        "openstack" => openstack(s, secret).await,
        _ => Err("Unbekannter Anbieter".into()),
    }?;
    for m in &mut v {
        if m.name.trim().is_empty() {
            m.name.clone_from(&m.id);
        }
        m.name = m.name.chars().filter(|c| !c.is_control()).take(120).collect();
        // Adressen kommen von aussen: nur echte IP-Adressen und Hostnamen.
        for a in [&mut m.public, &mut m.private] {
            if a.parse::<std::net::IpAddr>().is_err() && !a.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)) {
                a.clear();
            }
        }
    }
    Ok(v)
}

/// Verständlicher Grund statt nur des Status.
fn fail(who: &str, r: &Reply) -> String {
    let v = json_body(r);
    let why = ["/error/message", "/error_description", "/error/details/0/message", "/message", "/unauthorized/message"].iter().find_map(|p| v.pointer(p).and_then(Value::as_str)).unwrap_or("");
    let why: String = why.lines().next().unwrap_or("").chars().take(200).collect();
    match r.status {
        401 => format!("{who}: Token oder Schlüssel wird nicht angenommen. {why}"),
        403 => format!("{who}: Dem Zugang fehlen Leserechte. {why}"),
        n => format!("{who} antwortet mit {n}. {why}"),
    }
    .trim()
    .to_string()
}
fn json_body(r: &Reply) -> Value {
    serde_json::from_slice(&r.body).unwrap_or(Value::Null)
}
fn text<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p).and_then(Value::as_str).unwrap_or("")
}
fn list<'a>(v: &'a Value, p: &str) -> &'a [Value] {
    v.pointer(p).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}
async fn get(who: &str, url: &str, headers: &str, pin: &str) -> Result<Value, String> {
    let r = request("GET", url, "", headers, b"", WAIT, pin).await?;
    if r.status != 200 {
        return Err(fail(who, &r));
    }
    Ok(json_body(&r))
}

// ---------- Hetzner Cloud ----------

async fn hetzner(token: &str) -> Result<Vec<Machine>, String> {
    let auth = format!("Authorization: Bearer {token}\r\n");
    let (mut out, mut page) = (Vec::new(), 1u64);
    loop {
        let v = get("Hetzner", &format!("https://api.hetzner.cloud/v1/servers?per_page=50&page={page}"), &auth, "").await?;
        out.extend(list(&v, "/servers").iter().map(hetzner_server));
        match v.pointer("/meta/pagination/next_page").and_then(Value::as_u64) {
            Some(n) if n > page && n < 200 => page = n,
            _ => return Ok(out),
        }
    }
}
fn hetzner_server(s: &Value) -> Machine {
    let v4 = text(s, "/public_net/ipv4/ip");
    // IPv6 kommt als Netz «2001:db8::/64»; der Server antwortet auf ::1 darin.
    let v6 = text(s, "/public_net/ipv6/ip").split('/').next().filter(|a| a.ends_with("::")).map(|a| format!("{a}1")).unwrap_or_default();
    Machine {
        id: s["id"].as_u64().map(|n| n.to_string()).unwrap_or_default(),
        name: text(s, "/name").into(),
        public: if v4.is_empty() { v6 } else { v4.into() },
        private: text(s, "/private_net/0/ip").into(),
        os: if text(s, "/image/os_flavor").is_empty() { "" } else { "linux" }.into(),
    }
}

// ---------- Proxmox VE ----------

async fn proxmox(s: &Source, secret: &str) -> Result<Vec<Machine>, String> {
    let base = format!("{}/api2/json", s.url.trim_end_matches('/'));
    let auth = format!("Authorization: PVEAPIToken={}={secret}\r\n", s.account);
    let v = get("Proxmox", &format!("{base}/cluster/resources?type=vm"), &auth, &s.fingerprint).await?;
    let vms: Vec<Value> = list(&v, "/data").iter().filter(|m| m["template"].as_u64().unwrap_or(0) == 0).cloned().collect();
    if vms.is_empty() {
        return Err("Proxmox: Keine Maschinen sichtbar. Dem Token fehlt wohl das Recht VM.Audit (Rolle PVEAuditor auf «/vms»)".into());
    }
    // Die Adresse kennt nur der Gast (QEMU-Agent) bzw. der Container: je Maschine nachfragen, höchstens acht zugleich.
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
    let mut jobs = tokio::task::JoinSet::new();
    for (i, m) in vms.into_iter().enumerate() {
        let (base, auth, pin, gate) = (base.clone(), auth.clone(), s.fingerprint.clone(), gate.clone());
        jobs.spawn(async move {
            let _g = gate.acquire_owned().await;
            let (lxc, node, id) = (text(&m, "/type") == "lxc", text(&m, "/node").to_string(), m["vmid"].as_u64().unwrap_or(0));
            let mut out = Machine { id: id.to_string(), name: text(&m, "/name").into(), os: if lxc { "linux" } else { "" }.into(), ..Default::default() };
            let at = format!("{base}/nodes/{node}/{}/{id}", if lxc { "lxc" } else { "qemu" });
            if !lxc && let Ok(c) = get("Proxmox", &format!("{at}/config"), &auth, &pin).await {
                let t = text(&c, "/data/ostype");
                out.os = if t.starts_with('w') { "windows" } else if t.starts_with('l') { "linux" } else { "" }.into();
            }
            if text(&m, "/status") == "running" {
                let path = if lxc { "interfaces" } else { "agent/network-get-interfaces" };
                if let Ok(n) = get("Proxmox", &format!("{at}/{path}"), &auth, &pin).await {
                    (out.public, out.private) = guest_addresses(&n);
                }
            }
            (i, out)
        });
    }
    let mut out: Vec<(usize, Machine)> = jobs.join_all().await;
    out.sort_by_key(|x| x.0);
    Ok(out.into_iter().map(|x| x.1).collect())
}
/// (öffentlich, intern) aus den Schnittstellen des Gasts, ohne Loopback und Brücken von Docker und Co.
fn guest_addresses(v: &Value) -> (String, String) {
    let ifs = if v.pointer("/data/result").is_some() { list(v, "/data/result") } else { list(v, "/data") };
    let mut all = Vec::new();
    for i in ifs {
        let name = text(i, "/name");
        if ["lo", "docker", "br-", "veth", "virbr", "cni", "flannel", "cali", "tailscale", "wg"].iter().any(|p| name.starts_with(p)) || name.contains("Loopback") {
            continue;
        }
        for k in ["/inet", "/inet6"] {
            all.push(text(i, k).split('/').next().unwrap_or("").to_string());
        }
        all.extend(list(i, "/ip-addresses").iter().map(|a| text(a, "/ip-address").to_string()));
    }
    split_addresses(all.iter().map(String::as_str))
}
/// Erste öffentliche und erste interne Adresse, IPv4 vor IPv6.
fn split_addresses<'a>(all: impl Iterator<Item = &'a str>) -> (String, String) {
    use std::net::IpAddr;
    let mut ips: Vec<IpAddr> = all.filter_map(|a| a.parse().ok()).collect();
    ips.sort_by_key(IpAddr::is_ipv6);
    let usable = |a: &IpAddr| match a {
        IpAddr::V4(a) => !a.is_loopback() && !a.is_link_local() && !a.is_unspecified(),
        IpAddr::V6(a) => !a.is_loopback() && !a.is_unicast_link_local() && !a.is_unspecified(),
    };
    let private = |a: &IpAddr| match a {
        IpAddr::V4(a) => a.is_private() || (a.octets()[0] == 100 && (64..128).contains(&a.octets()[1])),
        IpAddr::V6(a) => a.is_unique_local(),
    };
    let first = |want: bool| ips.iter().find(|a| usable(a) && private(a) == want).map(IpAddr::to_string).unwrap_or_default();
    (first(false), first(true))
}

// ---------- Amazon EC2 (Query API, Signature Version 4) ----------

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn sha256(b: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(b))
}
/// `Authorization` für eine Anfrage; `headers` klein geschrieben und sortiert, `time` als `20260101T000000Z`.
#[allow(clippy::too_many_arguments)]
fn sigv4(key: &str, secret: &str, region: &str, service: &str, time: &str, method: &str, query: &str, headers: &[(&str, &str)], body: &[u8]) -> String {
    let mac = |k: &[u8], m: &str| ring::hmac::sign(&ring::hmac::Key::new(ring::hmac::HMAC_SHA256, k), m.as_bytes()).as_ref().to_vec();
    let date = &time[..8];
    let names = headers.iter().map(|h| h.0).collect::<Vec<_>>().join(";");
    let head: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let canonical = format!("{method}\n/\n{query}\n{head}\n{names}\n{}", sha256(body));
    let scope = format!("{date}/{region}/{service}/aws4_request");
    let to_sign = format!("AWS4-HMAC-SHA256\n{time}\n{scope}\n{}", sha256(canonical.as_bytes()));
    let k = [region, service, "aws4_request"].iter().fold(mac(format!("AWS4{secret}").as_bytes(), date), |k, m| mac(&k, m));
    format!("AWS4-HMAC-SHA256 Credential={key}/{scope}, SignedHeaders={names}, Signature={}", hex(&mac(&k, &to_sign)))
}
async fn ec2(s: &Source, secret: &str, region: &str, form: &str) -> Result<String, String> {
    const TYPE: &str = "application/x-www-form-urlencoded; charset=utf-8";
    let host = format!("ec2.{region}.amazonaws.com{}", if region.starts_with("cn-") { ".cn" } else { "" });
    let time = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let body = format!("{form}&Version=2016-11-15");
    let auth = sigv4(&s.account, secret, region, "ec2", &time, "POST", "", &[("content-type", TYPE), ("host", &host), ("x-amz-date", &time)], body.as_bytes());
    let r = request("POST", &format!("https://{host}/"), TYPE, &format!("X-Amz-Date: {time}\r\nAuthorization: {auth}\r\n"), body.as_bytes(), WAIT, "").await?;
    let xml = String::from_utf8_lossy(&r.body).into_owned();
    if r.status == 200 {
        return Ok(xml);
    }
    let why = roxmltree::Document::parse(&xml).ok().and_then(|d| d.descendants().find(|n| n.tag_name().name() == "Message").and_then(|n| n.text()).map(str::to_string)).unwrap_or_default();
    Err(match r.status {
        401 => "AWS nimmt den Schlüssel nicht an. Access Key und Secret prüfen".into(),
        403 => format!("AWS: Dem Schlüssel fehlen Leserechte (ec2:DescribeInstances, ec2:DescribeRegions). {}", why.chars().take(160).collect::<String>()),
        n => format!("AWS {region} antwortet mit {n}. {}", why.chars().take(200).collect::<String>()),
    })
}
async fn aws(s: &Source, secret: &str) -> Result<Vec<Machine>, String> {
    let mut regions: Vec<String> = s.region.split(',').filter(|r| !r.is_empty()).map(str::to_string).collect();
    if regions.is_empty() {
        let xml = ec2(s, secret, "us-east-1", "Action=DescribeRegions").await?;
        let d = roxmltree::Document::parse(&xml).map_err(|e| format!("AWS: {e}"))?;
        regions = d.descendants().filter(|n| n.tag_name().name() == "regionName").filter_map(|n| n.text()).map(str::to_string).collect();
    }
    let mut jobs = tokio::task::JoinSet::new();
    for region in regions {
        let (s, secret) = (s.clone(), secret.to_string());
        jobs.spawn(async move {
            let (mut out, mut next) = (Vec::new(), String::new());
            for _ in 0..50 {
                let more = if next.is_empty() { String::new() } else { format!("&NextToken={}", url::form_urlencoded::byte_serialize(next.as_bytes()).collect::<String>()) };
                let xml = ec2(&s, &secret, &region, &format!("Action=DescribeInstances&MaxResults=1000{more}")).await?;
                next = ec2_instances(&xml, &mut out)?;
                if next.is_empty() {
                    break;
                }
            }
            Ok::<_, String>(out)
        });
    }
    let mut out = Vec::new();
    for r in jobs.join_all().await {
        out.extend(r?); // eine Region fehlt: lieber gar kein Ergebnis als «verschwundene» Maschinen
    }
    Ok(out)
}
/// Maschinen einer Antwort anhängen; gibt `nextToken` zurück.
fn ec2_instances(xml: &str, out: &mut Vec<Machine>) -> Result<String, String> {
    let d = roxmltree::Document::parse(xml).map_err(|e| format!("AWS: {e}"))?;
    for set in d.descendants().filter(|n| n.tag_name().name() == "instancesSet") {
        for i in set.children().filter(|n| n.tag_name().name() == "item") {
            let sub = |k: &str| i.children().find(|c| c.tag_name().name() == k);
            let val = |k: &str| sub(k).and_then(|c| c.text()).unwrap_or("").trim().to_string();
            let state = sub("instanceState").and_then(|s| s.children().find(|c| c.tag_name().name() == "name")).and_then(|c| c.text()).unwrap_or("");
            if state == "terminated" || state == "shutting-down" {
                continue;
            }
            let tag = |k: &str| {
                let get = |t: roxmltree::Node, n: &str| t.children().find(|c| c.tag_name().name() == n).and_then(|c| c.text()).unwrap_or("").to_string();
                sub("tagSet").and_then(|t| t.children().find(|t| get(*t, "key") == k)).map(|t| get(t, "value")).unwrap_or_default()
            };
            out.push(Machine { id: val("instanceId"), name: tag("Name"), public: val("ipAddress"), private: val("privateIpAddress"), os: if val("platform") == "windows" { "windows" } else { "linux" }.into() });
        }
    }
    Ok(d.root_element().children().find(|c| c.tag_name().name() == "nextToken").and_then(|c| c.text()).unwrap_or("").to_string())
}

// ---------- Microsoft Azure (Resource Graph, alle Abonnements des Dienstprinzipals) ----------

async fn azure(s: &Source, secret: &str) -> Result<Vec<Machine>, String> {
    let form: String = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([("grant_type", "client_credentials"), ("client_id", &s.account), ("client_secret", secret), ("scope", "https://management.azure.com/.default")])
        .finish();
    let r = request("POST", &format!("https://login.microsoftonline.com/{}/oauth2/v2.0/token", s.tenant), "application/x-www-form-urlencoded", "", form.as_bytes(), WAIT, "").await?;
    let v = json_body(&r);
    let token = text(&v, "/access_token");
    if r.status != 200 || token.is_empty() || token.contains(['\r', '\n']) {
        return Err(fail("Azure", &r));
    }
    let auth = format!("Authorization: Bearer {token}\r\n");
    let rows = async |query: &str| -> Result<Vec<Value>, String> {
        let (mut out, mut skip) = (Vec::new(), String::new());
        for _ in 0..50 {
            let mut options = json!({ "resultFormat": "objectArray", "$top": 1000 });
            if !skip.is_empty() {
                options["$skipToken"] = json!(skip);
            }
            let body = json!({ "query": query, "options": options }).to_string();
            let r = request("POST", "https://management.azure.com/providers/Microsoft.ResourceGraph/resources?api-version=2024-04-01", "application/json", &auth, body.as_bytes(), WAIT, "").await?;
            if r.status != 200 {
                return Err(fail("Azure", &r));
            }
            let v = json_body(&r);
            out.extend(list(&v, "/data").iter().cloned());
            skip = v.get("$skipToken").and_then(Value::as_str).unwrap_or("").to_string();
            if skip.is_empty() {
                break;
            }
        }
        Ok(out)
    };
    let (vms, nics, ips) = tokio::try_join!(
        rows("resources | where type =~ 'microsoft.compute/virtualmachines' | project id = tolower(id), vm = tostring(properties.vmId), name, os = tostring(properties.storageProfile.osDisk.osType) | order by id asc"),
        rows("resources | where type =~ 'microsoft.network/networkinterfaces' and isnotempty(properties.virtualMachine.id) | project id = tolower(id), vm = tolower(tostring(properties.virtualMachine.id)), ipc = properties.ipConfigurations | order by id asc"),
        rows("resources | where type =~ 'microsoft.network/publicipaddresses' and isnotempty(properties.ipAddress) | project id = tolower(id), ip = tostring(properties.ipAddress) | order by id asc"),
    )?;
    if vms.is_empty() {
        return Err("Azure: Keine Maschinen sichtbar. Der App-Registrierung fehlt wohl die Rolle «Leser» auf dem Abonnement".into());
    }
    Ok(azure_join(&vms, &nics, &ips))
}
fn azure_join(vms: &[Value], nics: &[Value], ips: &[Value]) -> Vec<Machine> {
    vms.iter()
        .map(|m| {
            let id = text(m, "/id");
            let configs: Vec<&Value> = nics.iter().filter(|n| text(n, "/vm") == id).flat_map(|n| list(n, "/ipc")).collect();
            let public = configs.iter().find_map(|c| {
                let want = text(c, "/properties/publicIPAddress/id").to_ascii_lowercase();
                ips.iter().find(|p| !want.is_empty() && text(p, "/id") == want).map(|p| text(p, "/ip"))
            });
            Machine {
                id: Some(text(m, "/vm")).filter(|v| !v.is_empty()).unwrap_or(id).into(),
                name: text(m, "/name").into(),
                public: public.unwrap_or("").into(),
                private: configs.iter().map(|c| text(c, "/properties/privateIPAddress")).find(|a| !a.is_empty()).unwrap_or("").into(),
                os: text(m, "/os").to_ascii_lowercase(),
            }
        })
        .collect()
}

// ---------- OpenStack (Infomaniak Public Cloud, OVHcloud …) ----------

async fn openstack(s: &Source, secret: &str) -> Result<Vec<Machine>, String> {
    let base = s.url.trim_end_matches('/');
    let base = if base.ends_with("/v3") { base.to_string() } else { format!("{base}/v3") };
    let body = json!({ "auth": { "identity": { "methods": ["application_credential"], "application_credential": { "id": s.account, "secret": secret } } } }).to_string();
    let r = request("POST", &format!("{base}/auth/tokens"), "application/json", "", body.as_bytes(), WAIT, &s.fingerprint).await?;
    if r.status != 201 {
        return Err(fail("OpenStack", &r));
    }
    let token = r.header("x-subject-token").ok_or("OpenStack: Antwort ohne Token")?;
    let v = json_body(&r);
    let nova = list(&v, "/token/catalog")
        .iter()
        .filter(|c| text(c, "/type") == "compute")
        .flat_map(|c| list(c, "/endpoints"))
        .find(|e| text(e, "/interface") == "public" && (s.region.is_empty() || text(e, "/region") == s.region))
        .map(|e| text(e, "/url").trim_end_matches('/').to_string())
        .filter(|u| u.starts_with("https://"))
        .ok_or("OpenStack: Dienst «compute» in dieser Region nicht gefunden")?;
    let auth = format!("X-Auth-Token: {token}\r\n");
    let (mut out, mut marker) = (Vec::new(), String::new());
    for _ in 0..200 {
        let v = get("OpenStack", &format!("{nova}/servers/detail?limit=100{marker}"), &auth, &s.fingerprint).await?;
        let page = list(&v, "/servers");
        out.extend(page.iter().map(nova_server));
        match page.last() {
            Some(l) if v.get("servers_links").is_some() => marker = format!("&marker={}", text(l, "/id")),
            _ => break,
        }
    }
    Ok(out)
}
fn nova_server(s: &Value) -> Machine {
    let all: Vec<&Value> = s["addresses"].as_object().into_iter().flat_map(|o| o.values()).filter_map(Value::as_array).flatten().collect();
    // Eine Floating IP ist die Adresse von aussen, auch wenn sie in einer privaten Cloud wie eine interne aussieht.
    let floating = all.iter().find(|a| text(a, "/OS-EXT-IPS:type") == "floating").map(|a| text(a, "/addr"));
    let (public, private) = split_addresses(all.iter().filter(|a| text(a, "/OS-EXT-IPS:type") != "floating").map(|a| text(a, "/addr")));
    let win = text(s, "/metadata/os_type").eq_ignore_ascii_case("windows") || text(s, "/metadata/os_distro").eq_ignore_ascii_case("windows");
    Machine { id: text(s, "/id").into(), name: text(s, "/name").into(), public: floating.map_or(public, str::to_string), private, os: if win { "windows" } else { "" }.into() }
}

// ---------- Bibliothek ----------

fn conn_id(key: &str) -> String {
    format!("cloud-{:016x}", crate::managed::fnv(key))
}

/// Bibliothek an die gefundenen Maschinen angleichen. Neues kommt dazu, Adresse und (nicht selbst geänderter) Name
/// folgen dem Anbieter; alles andere gehört der Person. Gibt die IDs entfernter Verbindungen zurück.
pub fn apply(items: &mut Vec<Connection>, s: &Source, found: &[Machine], hidden: &[String], default_group: &str) -> (Report, Vec<String>) {
    let mut r = Report { found: found.len(), ..Default::default() };
    let key = |m: &Machine| format!("{}/{}", s.id, m.id);
    for m in found {
        let k = key(m);
        if hidden.contains(&k) {
            r.hidden += 1;
            continue;
        }
        let (a, b) = if s.address == "private" { (&m.private, &m.public) } else { (&m.public, &m.private) };
        let address = if a.is_empty() { b } else { a };
        if let Some(c) = items.iter_mut().find(|c| c.cloud == k) {
            let before = (c.address.clone(), c.name.clone());
            if !address.is_empty() {
                c.address.clone_from(address);
            } else {
                r.no_address.push(m.name.clone());
            }
            if c.name == c.cloud_name {
                c.name.clone_from(&m.name);
            }
            c.cloud_name.clone_from(&m.name);
            if before != (c.address.clone(), c.name.clone()) {
                r.updated += 1;
            }
            continue;
        }
        if address.is_empty() {
            r.no_address.push(m.name.clone());
            continue;
        }
        let win = m.os == "windows";
        items.push(Connection {
            id: conn_id(&k),
            name: m.name.clone(),
            address: address.clone(),
            group: default_group.into(),
            user: s.user.clone(),
            credential_id: Some(s.credential_id.clone()).filter(|c| !c.is_empty()),
            os: if win { "windows" } else if m.os == "linux" { "linux" } else { "" }.into(),
            ssh_port: (!win).then_some(22),
            rdp_port: win.then_some(3389),
            vnc_port: None,
            desktop_protocol: "rdp".into(),
            default_view: if win { "desktop" } else { "shell" }.into(),
            cloud: k,
            cloud_name: m.name.clone(),
            ..Default::default()
        });
        r.added += 1;
    }
    let mine = format!("{}/", s.id);
    let gone = |c: &Connection| c.cloud.starts_with(&mine) && !found.iter().any(|m| key(m) == c.cloud);
    let mut removed = Vec::new();
    // Eine leere Antwort räumt nie auf: eher fehlt ein Recht, als dass alles weg ist.
    if s.remove == "true" && !found.is_empty() {
        items.retain(|c| {
            let g = gone(c);
            if g {
                removed.push(c.id.clone());
            }
            !g
        });
        r.removed = removed.len();
    } else {
        r.gone = items.iter().filter(|c| gone(c)).map(|c| c.name.clone()).collect();
    }
    (r, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Beispiel aus der AWS-Dokumentation («Create a signed AWS API request»).
    #[test]
    fn signatur_wie_dokumentiert() {
        let a = sigv4(
            "AKIDEXAMPLE", "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY", "us-east-1", "iam", "20150830T123600Z", "GET", "Action=ListUsers&Version=2010-05-08",
            &[("content-type", "application/x-www-form-urlencoded; charset=utf-8"), ("host", "iam.amazonaws.com"), ("x-amz-date", "20150830T123600Z")], b"",
        );
        assert!(a.ends_with("Signature=5d672d79c15b13162d9279b0855cfba6789a8edb4c82c400e06b5924a6f2b5d7"), "{a}");
    }

    #[test]
    fn antworten_lesen() {
        let h = hetzner_server(&json!({ "id": 42, "name": "web", "public_net": { "ipv4": null, "ipv6": { "ip": "2001:db8:1::/64" } }, "private_net": [{ "ip": "10.0.0.3" }], "image": { "os_flavor": "ubuntu" } }));
        assert_eq!(h, Machine { id: "42".into(), name: "web".into(), public: "2001:db8:1::1".into(), private: "10.0.0.3".into(), os: "linux".into() });

        let agent = json!({ "data": { "result": [
            { "name": "lo", "ip-addresses": [{ "ip-address": "127.0.0.1" }] },
            { "name": "docker0", "ip-addresses": [{ "ip-address": "172.17.0.1" }] },
            { "name": "eth0", "ip-addresses": [{ "ip-address": "fe80::1" }, { "ip-address": "192.168.1.9" }] }] } });
        assert_eq!(guest_addresses(&agent), (String::new(), "192.168.1.9".into()));
        assert_eq!(guest_addresses(&json!({ "data": [{ "name": "eth0", "inet": "203.0.113.7/24" }] })).0, "203.0.113.7");

        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><DescribeInstancesResponse xmlns="http://ec2.amazonaws.com/doc/2016-11-15/"><reservationSet>
          <item><groupSet><item><groupId>sg-1</groupId></item></groupSet><instancesSet>
            <item><instanceId>i-1</instanceId><instanceState><name>running</name></instanceState><privateIpAddress>10.0.0.5</privateIpAddress><ipAddress>198.51.100.5</ipAddress><platform>windows</platform><tagSet><item><key>env</key><value>x</value></item><item><key>Name</key><value>AD &amp; Co</value></item></tagSet></item>
            <item><instanceId>i-2</instanceId><instanceState><name>terminated</name></instanceState></item>
          </instancesSet></item></reservationSet><nextToken>abc</nextToken></DescribeInstancesResponse>"#;
        let mut out = vec![];
        assert_eq!(ec2_instances(xml, &mut out).unwrap(), "abc");
        assert_eq!(out, [Machine { id: "i-1".into(), name: "AD & Co".into(), public: "198.51.100.5".into(), private: "10.0.0.5".into(), os: "windows".into() }]);

        let az = azure_join(
            &[json!({ "id": "/s/vm1", "vm": "guid", "name": "vm1", "os": "Linux" })],
            &[json!({ "id": "/s/nic", "vm": "/s/vm1", "ipc": [{ "properties": { "privateIPAddress": "10.1.0.4", "publicIPAddress": { "id": "/S/IP1" } } }] })],
            &[json!({ "id": "/s/ip1", "ip": "20.1.2.3" })],
        );
        assert_eq!((az[0].id.as_str(), az[0].public.as_str(), az[0].private.as_str(), az[0].os.as_str()), ("guid", "20.1.2.3", "10.1.0.4", "linux"));

        let n = nova_server(&json!({ "id": "u", "name": "n", "metadata": {}, "addresses": { "net": [{ "addr": "10.5.0.2", "OS-EXT-IPS:type": "fixed" }, { "addr": "195.15.1.1", "OS-EXT-IPS:type": "floating" }] } }));
        assert_eq!((n.public.as_str(), n.private.as_str()), ("195.15.1.1", "10.5.0.2"));
    }

    #[test]
    fn bibliothek_angleichen() {
        let s = Source { id: "q1".into(), kind: "hetzner".into(), user: "root".into(), ..Default::default() };
        let m = |id: &str, name: &str, ip: &str| Machine { id: id.into(), name: name.into(), public: ip.into(), ..Default::default() };
        let mut lib = vec![Connection { id: "eigene".into(), name: "e".into(), address: "h".into(), ..Default::default() }];
        let (r, _) = apply(&mut lib, &s, &[m("1", "web", "1.1.1.1"), m("2", "db", "2.2.2.2"), m("3", "aus", ""), m("4", "weg", "4.4.4.4")], &["q1/4".into()], "Hetzner");
        assert_eq!((r.added, r.no_address.len(), r.hidden, lib.len()), (2, 1, 1, 3));
        assert!(lib.iter().all(|c| c.validate().is_ok()));
        // Selbst umbenannt bleibt, Adresse folgt.
        lib[1].name = "Mein Web".into();
        lib[1].ssh_port = Some(2200);
        let (r, _) = apply(&mut lib, &s, &[m("1", "web-neu", "1.1.1.9")], &[], "Hetzner");
        assert_eq!((lib[1].name.as_str(), lib[1].address.as_str(), lib[1].ssh_port, r.updated), ("Mein Web", "1.1.1.9", Some(2200), 1));
        assert_eq!((r.gone, lib.len()), (vec!["db".to_string()], 3));
        let del = Source { remove: "true".into(), ..s.clone() };
        assert_eq!(apply(&mut lib, &del, &[], &[], "").0.removed, 0);
        let (r, ids) = apply(&mut lib, &del, &[m("1", "web-neu", "1.1.1.9")], &[], "");
        assert_eq!((r.removed, ids.len(), lib.len()), (1, 1, 2));
        assert!(check(&Source { url: "http://x".into(), kind: "proxmox".into(), ..s.clone() }, "t").is_err());
        assert!(check(&s, "a\r\nb").is_err() && check(&s, "").is_err() && check(&s, "tok").is_ok());
    }

    /// Echte Endpunkte mit falschem Schlüssel: Adresse, TLS, Signaturform und Fehlertext müssen stimmen.
    #[tokio::test]
    #[ignore]
    async fn echte_anbieter_lehnen_ab() {
        let s = |kind: &str| Source { id: "q".into(), kind: kind.into(), account: "AKIDEXAMPLE".into(), region: "eu-central-1".into(), tenant: "contoso.onmicrosoft.com".into(), url: "https://api.pub1.infomaniak.cloud/identity".into(), ..Default::default() };
        for kind in ["hetzner", "aws", "azure", "openstack"] {
            let e = machines(&s(kind), "falsch").await.unwrap_err();
            println!("{kind}: {e}");
            assert!(!e.contains("TLS") && !e.contains("Zeit"), "{kind}: {e}");
        }
    }

    /// Nachgebildeter Proxmox-Server mit eigenem Zertifikat auf 127.0.0.1:8006 (Token `sesam@pve!inv`, Geheimnis `geheim`).
    #[tokio::test]
    #[ignore]
    async fn proxmox_mit_eigenem_zertifikat() {
        let mut s = Source { id: "p".into(), kind: "proxmox".into(), url: "https://127.0.0.1:8006/".into(), account: "sesam@pve!inv".into(), ..Default::default() };
        let e = machines(&s, "geheim").await.unwrap_err();
        s.fingerprint = e.strip_prefix(crate::vnc::tls::CERT_UNKNOWN).expect(&e).to_string();
        assert!(machines(&s, "falsch").await.unwrap_err().contains("nicht angenommen"));
        let m = machines(&s, "geheim").await.unwrap();
        let short: Vec<_> = m.iter().map(|m| (m.name.as_str(), m.private.as_str(), m.os.as_str())).collect();
        assert_eq!(short, [("win-dc", "10.1.1.5", "windows"), ("ct-web", "10.1.1.6", "linux"), ("aus", "", "linux")]);
        s.fingerprint = "00".into();
        assert!(machines(&s, "geheim").await.unwrap_err().starts_with(crate::vnc::tls::CERT_CHANGED));
    }
}
