//! Sesam-Verwaltung: Verbindungen zentral pflegen und signiert an Sesam Remote verteilen.
//! Admins melden sich mit Entra ID (App-Rolle) oder einem lokalen Passwort an; Geräte holen mit dem Firmentoken
//! ihre Datei (`POST /api/v1/config`). HTTPS macht ein vorgeschalteter Proxy. Anleitung: docs/verwaltung.md.

mod dist;
mod entra;
mod store;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use store::{Device, Package, Store};

struct App {
    store: Store,
    key: ring::signature::Ed25519KeyPair,
    /// Firmentoken, das Sesam als Bearer mitschickt.
    client_token: String,
    public_url: String,
    entra: Option<entra::Entra>,
    password_hash: Option<String>,
    sessions: Mutex<HashMap<String, (String, Instant)>>,
    /// Laufende Entra-Anmeldungen: state → (nonce, seit).
    pending: Mutex<HashMap<String, (String, Instant)>>,
}
type Shared = Arc<App>;

const SESSION: Duration = Duration::from_secs(8 * 3600);
const COOKIE: &str = "sesam_session";

fn random(n: usize) -> String {
    let mut b = vec![0u8; n];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).expect("Zufall");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// Vergleich in konstanter Zeit (Token, Sitzungen).
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(json!({ "error": msg.into() }))).into_response()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("hash-password") {
        // Passwort von stdin, Ausgabe für SESAM_ADMIN_PASSWORD_HASH.
        let mut pw = String::new();
        std::io::stdin().read_line(&mut pw).expect("stdin");
        let salt = argon2::password_hash::SaltString::encode_b64(random(16).as_bytes()).expect("Salz");
        let h = argon2::PasswordHasher::hash_password(&argon2::Argon2::default(), pw.trim_end_matches(['\r', '\n']).as_bytes(), &salt).expect("Hash");
        println!("{h}");
        return;
    }
    let data = std::path::PathBuf::from(env("SESAM_DATA").unwrap_or_else(|| "data".into()));
    std::fs::create_dir_all(&data).expect("Datenordner");
    let key = dist::load_key(&data.join("signing.key")).unwrap_or_else(|e| panic!("{e}"));
    let client_token = env("SESAM_CLIENT_TOKEN").unwrap_or_else(|| {
        let f = data.join("client-token");
        std::fs::read_to_string(&f).map(|s| s.trim().to_string()).ok().filter(|s| s.len() >= 32).unwrap_or_else(|| {
            let t = random(32);
            dist::write_private(&f, t.as_bytes()).expect("client-token");
            t
        })
    });
    let entra = match (env("SESAM_ENTRA_TENANT"), env("SESAM_ENTRA_CLIENT_ID"), env("SESAM_ENTRA_CLIENT_SECRET")) {
        (Some(t), Some(c), Some(s)) => Some(entra::Entra::new(t, c, s, env("SESAM_ADMIN_ROLE").unwrap_or_else(|| "Sesam.Admin".into()))),
        _ => None,
    };
    let password_hash = env("SESAM_ADMIN_PASSWORD_HASH");
    if entra.is_none() && password_hash.is_none() {
        eprintln!("Weder Entra (SESAM_ENTRA_*) noch SESAM_ADMIN_PASSWORD_HASH gesetzt: niemand kann sich anmelden.");
    }
    let app = Arc::new(App {
        store: Store::open(&data.join("sesam-manager.db")).unwrap_or_else(|e| panic!("{e}")),
        key,
        client_token,
        public_url: env("SESAM_PUBLIC_URL").unwrap_or_default().trim_end_matches('/').to_string(),
        entra,
        password_hash,
        sessions: Mutex::default(),
        pending: Mutex::default(),
    });
    eprintln!("Öffentlicher Schlüssel (Richtlinie ManagerKey): {}", dist::public_key(&app.key));
    let listen = env("SESAM_LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into());
    let listener = tokio::net::TcpListener::bind(&listen).await.unwrap_or_else(|e| panic!("{listen}: {e}"));
    eprintln!("Sesam-Verwaltung auf {listen}");
    axum::serve(listener, router(app)).with_graceful_shutdown(async { let _ = tokio::signal::ctrl_c().await; }).await.expect("Server");
}

fn router(app: Shared) -> Router {
    Router::new()
        .route("/", get(|| async { Html(include_str!("ui.html")) }))
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/v1/config", post(config))
        .route("/auth/password", post(password_login))
        .route("/auth/login", get(entra_login))
        .route("/auth/callback", get(entra_callback))
        .route("/auth/logout", post(logout))
        .route("/api/admin/overview", get(overview))
        .route("/api/admin/packages", get(list_packages).post(create_package))
        .route("/api/admin/packages/{id}", put(update_package).delete(delete_package))
        .route("/api/admin/packages/{id}/versions", get(package_versions))
        .route("/api/admin/preview", get(preview))
        .route("/api/admin/groups", get(search_groups))
        .route("/api/admin/groups/names", post(group_names))
        .route("/api/admin/events", get(events))
        .route("/api/admin/devices", get(list_devices))
        .route("/api/admin/devices/{id}", delete(delete_device))
        .with_state(app)
}

// ---------- Geräte ----------

#[derive(Deserialize)]
struct Hello {
    device: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    host: String,
    #[serde(default)]
    os: String,
    #[serde(default)]
    version: String,
    /// Fehler bei der letzten Abfrage (ab Sesam 26.12.2).
    #[serde(default)]
    errors: Vec<String>,
}

async fn config(State(app): State<Shared>, headers: HeaderMap, Json(h): Json<Hello>) -> Response {
    let token = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    if !same(token.trim(), &app.client_token) {
        return err(StatusCode::UNAUTHORIZED, "Token falsch");
    }
    let clip = |s: &str| s.chars().take(200).collect::<String>();
    if h.device.is_empty() || h.device.len() > 64 {
        return err(StatusCode::BAD_REQUEST, "Geräte-ID fehlt");
    }
    // shortcut: Benutzer meldet das Gerät selbst (UPN), nicht durch Entra belegt; wer das Firmentoken hat, kann die
    // Liste eines anderen Benutzers abrufen. Enthält keine Geheimnisse. Ausbau: Entra-Token des Benutzers mitschicken.
    let groups = match &app.entra {
        Some(e) if !h.user.is_empty() => match e.groups_of(&h.user).await {
            Ok(g) => g,
            Err(e) => {
                eprintln!("Gruppen von {}: {e}", h.user);
                return err(StatusCode::BAD_GATEWAY, e);
            }
        },
        _ => Vec::new(),
    };
    let packages = match app.store.packages() {
        Ok(p) => p,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let m = dist::merge(&packages, &h.user, &groups);
    let d = Device {
        id: clip(&h.device),
        user: clip(&h.user),
        host: clip(&h.host),
        os: clip(&h.os),
        version: clip(&h.version),
        last_seen: store::now(),
        packages: m.used,
        connections: m.file["connections"].as_array().map_or(0, |a| a.len() as i64),
        errors: h.errors.iter().take(20).map(|e| clip(e)).collect(),
        first_seen: 0,
    };
    if let Err(e) = app.store.seen(&d) {
        eprintln!("Gerät {}: {e}", d.id);
    }
    Json(dist::sign(&app.key, &m.file)).into_response()
}

// ---------- Anmeldung ----------

fn session_user(app: &App, headers: &HeaderMap) -> Option<String> {
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    let id = cookie.split(';').filter_map(|p| p.trim().split_once('=')).find(|(k, _)| *k == COOKIE)?.1;
    let mut s = app.sessions.lock().unwrap();
    s.retain(|_, (_, until)| *until > Instant::now());
    s.iter().find(|(k, _)| same(k, id)).map(|(_, (u, _))| u.clone())
}

/// Admin-Aufruf: angemeldet, und bei Änderungen der Kopf `X-Sesam` (fremde Seiten können ihn nicht setzen).
fn admin(app: &App, headers: &HeaderMap, change: bool) -> Result<String, Response> {
    let user = session_user(app, headers).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "Nicht angemeldet"))?;
    if change && headers.get("x-sesam").is_none() {
        return Err(err(StatusCode::FORBIDDEN, "Anfrage ohne X-Sesam"));
    }
    Ok(user)
}

fn start_session(app: &App, user: String) -> String {
    let id = random(32);
    app.sessions.lock().unwrap().insert(id.clone(), (user, Instant::now() + SESSION));
    let secure = if app.public_url.starts_with("https://") { "; Secure" } else { "" };
    format!("{COOKIE}={id}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{secure}", SESSION.as_secs())
}

#[derive(Deserialize)]
struct PasswordForm {
    password: String,
}

async fn password_login(State(app): State<Shared>, headers: HeaderMap, Json(f): Json<PasswordForm>) -> Response {
    if headers.get("x-sesam").is_none() {
        return err(StatusCode::FORBIDDEN, "Anfrage ohne X-Sesam");
    }
    let Some(hash) = &app.password_hash else { return err(StatusCode::NOT_FOUND, "Anmeldung mit Passwort ist aus") };
    let ok = argon2::PasswordHash::new(hash).is_ok_and(|h| argon2::PasswordVerifier::verify_password(&argon2::Argon2::default(), f.password.as_bytes(), &h).is_ok());
    if !ok {
        tokio::time::sleep(Duration::from_secs(1)).await; // bremst Raten
        return err(StatusCode::UNAUTHORIZED, "Passwort falsch");
    }
    app.store.log("admin", "Angemeldet", "Passwort");
    ([(header::SET_COOKIE, start_session(&app, "admin".into()))], Json(json!({ "user": "admin" }))).into_response()
}

fn redirect_uri(app: &App) -> String {
    format!("{}/auth/callback", app.public_url)
}

async fn entra_login(State(app): State<Shared>) -> Response {
    let Some(e) = &app.entra else { return err(StatusCode::NOT_FOUND, "Entra ist nicht eingerichtet") };
    if app.public_url.is_empty() {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "SESAM_PUBLIC_URL fehlt");
    }
    let (state, nonce) = (random(24), random(24));
    let mut p = app.pending.lock().unwrap();
    p.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(600));
    p.insert(state.clone(), (nonce.clone(), Instant::now()));
    Redirect::to(&e.authorize_url(&redirect_uri(&app), &state, &nonce)).into_response()
}

#[derive(Deserialize)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
    error_description: Option<String>,
}

async fn entra_callback(State(app): State<Shared>, Query(q): Query<Callback>) -> Response {
    let Some(e) = &app.entra else { return err(StatusCode::NOT_FOUND, "Entra ist nicht eingerichtet") };
    if let Some(d) = q.error_description {
        return (StatusCode::UNAUTHORIZED, Html(format!("<p>Anmeldung abgebrochen: {}</p><p><a href=\"/\">Zurück</a></p>", html_escape(&d)))).into_response();
    }
    let nonce = q.state.as_deref().and_then(|s| app.pending.lock().unwrap().remove(s)).map(|(n, _)| n);
    let (Some(code), Some(nonce)) = (q.code, nonce) else { return err(StatusCode::BAD_REQUEST, "Anmeldung abgelaufen, bitte neu starten") };
    match e.sign_in(&code, &redirect_uri(&app), &nonce).await {
        Ok((name, upn)) => {
            eprintln!("Anmeldung: {upn}");
            app.store.log(&name, "Angemeldet", &upn);
            ([(header::SET_COOKIE, start_session(&app, name))], Redirect::to("/")).into_response()
        }
        Err(m) => (StatusCode::FORBIDDEN, Html(format!("<p>{}</p><p><a href=\"/\">Zurück</a></p>", html_escape(&m)))).into_response(),
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

async fn logout(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if let Some(u) = session_user(&app, &headers) {
        app.sessions.lock().unwrap().retain(|_, (x, _)| *x != u);
    }
    ([(header::SET_COOKIE, format!("{COOKIE}=; Path=/; Max-Age=0"))], StatusCode::NO_CONTENT).into_response()
}

// ---------- Verwaltung ----------

async fn overview(State(app): State<Shared>, headers: HeaderMap) -> Response {
    let user = match session_user(&app, &headers) {
        Some(u) => u,
        None => return Json(json!({ "user": null, "entra": app.entra.is_some(), "password": app.password_hash.is_some() })).into_response(),
    };
    let (devices, packages) = (app.store.devices().unwrap_or_default(), app.store.packages().unwrap_or_default());
    let now = store::now();
    let mut versions: std::collections::BTreeMap<String, usize> = Default::default();
    for d in &devices {
        *versions.entry(d.version.clone()).or_default() += 1;
    }
    let connections: std::collections::HashSet<String> = packages
        .iter()
        .flat_map(|p| p.content.get("connections").and_then(|c| c.as_array()).cloned().unwrap_or_default())
        .map(|c| c.get("id").and_then(|i| i.as_str()).map(String::from).unwrap_or_else(|| c.to_string()))
        .collect();
    Json(json!({
        "user": user,
        "entra": app.entra.is_some(),
        "password": app.password_hash.is_some(),
        "publicKey": dist::public_key(&app.key),
        "clientToken": app.client_token,
        "url": app.public_url,
        "stats": {
            "devices": devices.len(),
            "active": devices.iter().filter(|d| now - d.last_seen < 86_400).count(),
            "stale": devices.iter().filter(|d| now - d.last_seen > 30 * 86_400).count(),
            "errors": devices.iter().filter(|d| !d.errors.is_empty()).count(),
            "users": devices.iter().map(|d| d.user.to_lowercase()).filter(|u| !u.is_empty()).collect::<std::collections::HashSet<_>>().len(),
            "packages": packages.len(),
            "unassigned": packages.iter().filter(|p| p.targets.is_empty()).count(),
            "connections": connections.len(),
            "settings": packages.iter().filter(|p| p.content.get("settings").or(p.content.get("defaults")).and_then(|v| v.as_object()).is_some_and(|o| !o.is_empty())).count(),
            "versions": versions,
        },
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PreviewQuery {
    user: String,
}

/// Was bekommt diese Person? Wie die Abfrage eines Geräts, ohne es zu speichern.
async fn preview(State(app): State<Shared>, headers: HeaderMap, Query(q): Query<PreviewQuery>) -> Response {
    if let Err(r) = admin(&app, &headers, false) {
        return r;
    }
    let user = q.user.trim();
    let (groups, warning) = match &app.entra {
        Some(e) if !user.is_empty() => match e.groups_of(user).await {
            Ok(g) => (g, None),
            Err(e) => (Vec::new(), Some(e)),
        },
        _ => (Vec::new(), None),
    };
    let names = match &app.entra {
        Some(e) => e.group_names(&groups).await.unwrap_or_default(),
        None => Default::default(),
    };
    let packages = app.store.packages().unwrap_or_default();
    let m = dist::merge(&packages, user, &groups);
    Json(json!({
        "groups": groups.iter().map(|g| json!({ "id": g, "name": names.get(g) })).collect::<Vec<_>>(),
        "packages": m.used,
        "file": m.file,
        "conflicts": m.conflicts.iter().map(|(kind, key, kept, hidden)| json!({ "kind": kind, "key": key, "kept": kept, "hidden": hidden })).collect::<Vec<_>>(),
        "warning": warning,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct Search {
    q: String,
}

async fn search_groups(State(app): State<Shared>, headers: HeaderMap, Query(q): Query<Search>) -> Response {
    if let Err(r) = admin(&app, &headers, false) {
        return r;
    }
    let Some(e) = &app.entra else { return err(StatusCode::NOT_FOUND, "Entra ist nicht eingerichtet") };
    match e.search_groups(q.q.trim()).await {
        Ok(g) => Json(g.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>()).into_response(),
        Err(m) => err(StatusCode::BAD_GATEWAY, m),
    }
}

async fn group_names(State(app): State<Shared>, headers: HeaderMap, Json(ids): Json<Vec<String>>) -> Response {
    if let Err(r) = admin(&app, &headers, true) {
        return r;
    }
    match &app.entra {
        Some(e) => Json(e.group_names(&ids).await.unwrap_or_default()).into_response(),
        None => Json(json!({})).into_response(),
    }
}

async fn package_versions(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&app, &headers, false) {
        return r;
    }
    match app.store.versions(id) {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn events(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers, false) {
        return r;
    }
    match app.store.events(500) {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_packages(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers, false) {
        return r;
    }
    match app.store.packages() {
        Ok(p) => Json(p).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn check_package(p: &Package) -> Result<(), String> {
    if p.name.trim().is_empty() || p.name.chars().count() > 100 {
        return Err("Name fehlt oder ist zu lang".into());
    }
    if p.description.chars().count() > 1000 {
        return Err("Beschreibung ist zu lang".into());
    }
    dist::check_content(&p.content)?;
    for t in &p.targets {
        let ok = t == "all" || t.strip_prefix("group:").is_some_and(|g| !g.trim().is_empty()) || t.strip_prefix("user:").is_some_and(|u| u.contains('@') || !u.trim().is_empty());
        if !ok {
            return Err(format!("Unbekanntes Ziel «{t}» (all, group:<Objekt-ID>, user:<UPN>)"));
        }
    }
    Ok(())
}

async fn save(app: &App, headers: &HeaderMap, mut p: Package, id: i64) -> Response {
    let who = match admin(app, headers, true) {
        Ok(u) => u,
        Err(r) => return r,
    };
    p.id = id;
    p.name = p.name.trim().to_string();
    if let Err(e) = check_package(&p) {
        return err(StatusCode::BAD_REQUEST, e);
    }
    match app.store.save_package(&p, &who) {
        Ok(new) => {
            app.store.log(&who, if id == 0 { "Paket angelegt" } else { "Paket geändert" }, &p.name);
            let id = new;
            Json(json!({ "id": id })).into_response()
        }
        Err(e) => err(StatusCode::CONFLICT, e),
    }
}

async fn create_package(State(app): State<Shared>, headers: HeaderMap, Json(p): Json<Package>) -> Response {
    save(&app, &headers, p, 0).await
}

async fn update_package(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<i64>, Json(p): Json<Package>) -> Response {
    save(&app, &headers, p, id).await
}

async fn delete_package(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let who = match admin(&app, &headers, true) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let name = app.store.packages().ok().and_then(|ps| ps.into_iter().find(|p| p.id == id)).map(|p| p.name).unwrap_or_else(|| id.to_string());
    match app.store.delete_package(id) {
        Ok(()) => {
            app.store.log(&who, "Paket gelöscht", &name);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_devices(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers, false) {
        return r;
    }
    match app.store.devices() {
        Ok(d) => Json(d).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_device(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let who = match admin(&app, &headers, true) {
        Ok(u) => u,
        Err(r) => return r,
    };
    match app.store.delete_device(&id) {
        Ok(()) => {
            app.store.log(&who, "Gerät entfernt", &id);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vergleich_und_pakete() {
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
        let p = Package {
            id: 0,
            name: "X".into(),
            description: String::new(),
            content: json!({"format": dist::FORMAT, "connections": []}),
            targets: vec!["all".into(), "group:1".into(), "user:a@b".into()],
            updated: 0,
            updated_by: String::new(),
        };
        assert!(check_package(&p).is_ok());
        assert!(check_package(&Package { targets: vec!["group:".into()], ..p.clone() }).is_err());
        assert!(check_package(&Package { name: " ".into(), ..p }).is_err());
    }
}
