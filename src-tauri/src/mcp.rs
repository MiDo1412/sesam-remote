//! MCP-Server für KI-Assistenten (docs/hilfe/konsole.md): `sesam-remote --mcp`, JSON-RPC zeilenweise über stdin/stdout.
//! Ohne Fenster und ohne Tauri; liest dieselbe Bibliothek und denselben Schlüsselbund wie die App.
//! Kann: Verbindungen auflisten (ohne Zugangsdaten), sichtbar in Sesam öffnen, den Serverzustand lesen und Befehle
//! ausführen, Letzteres nur auf Verbindungen mit «KI darf Befehle ausführen» (Mike, 2026-12-25). Passwörter und
//! Schlüssel verlassen Sesam nie über diese Schnittstelle.

use crate::cli::{self, Lib};
use crate::{find, ssh_target, LibraryPath};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;

/// Unterstützte Fassungen mit `initialize`-Handshake, neueste zuerst.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Sesam Remote verwaltet Remote-Verbindungen (RDP, VNC, SSH, SFTP, FTP). \
Verbindungen per Name oder ID ansprechen; list_connections zeigt sie. open_connection öffnet sie sichtbar in der Sesam-App. \
run_command geht nur auf Verbindungen, bei denen der Benutzer «KI darf Befehle ausführen» eingeschaltet hat.";

pub fn run() -> i32 {
    let Some(file) = cli::library_file() else {
        eprintln!("Kein Datenordner für die Bibliothek gefunden");
        return 1;
    };
    let _ = crate::LIBRARY_FILE.set(file.clone()); // Sprungserver, gemerkte Zugangsdaten
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let r: Vec<Value> = batch.iter().filter_map(|m| handle(&rt, &file, m)).collect();
                (!r.is_empty()).then(|| Value::Array(r))
            }
            Ok(m) => handle(&rt, &file, &m),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("Kein gültiges JSON: {e}") } })),
        };
        if let Some(r) = reply {
            // serde_json schreibt ohne Zeilenumbrüche: eine Nachricht pro Zeile
            if writeln!(out, "{r}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
    0
}

/// Antwort auf eine Anfrage; Benachrichtigungen (ohne `id`) bekommen keine.
fn handle(rt: &tokio::runtime::Runtime, file: &PathBuf, m: &Value) -> Option<Value> {
    let id = m.get("id").cloned()?;
    let params = m.get("params").cloned().unwrap_or(Value::Null);
    let result = match m.get("method").and_then(Value::as_str).unwrap_or("") {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let v = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
            Ok(json!({
                "protocolVersion": v,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "sesam-remote", "title": "Sesam Remote", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            Ok(match rt.block_on(call(file, name, &args)) {
                Ok(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
                Err(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
            })
        }
        other => Err((-32601, format!("Methode «{other}» gibt es nicht"))),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    })
}

fn tools() -> Value {
    let conn = json!({ "type": "string", "description": "Name oder ID der Verbindung" });
    json!([
        {
            "name": "list_connections",
            "title": "Verbindungen auflisten",
            "description": "Gespeicherte Verbindungen von Sesam ohne Zugangsdaten: ID, Name, Gruppe, Adresse, Benutzer, Betriebssystem, Dienste (z. B. rdp:3389, ssh:22) und ob Befehle erlaubt sind.",
            "inputSchema": { "type": "object", "properties": { "search": { "type": "string", "description": "Optional: nur Verbindungen, deren Name, Gruppe oder Adresse diesen Text enthält" } } },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        },
        {
            "name": "open_connection",
            "title": "Verbindung in Sesam öffnen",
            "description": "Öffnet eine gespeicherte Verbindung sichtbar in der Sesam-App (startet sie bei Bedarf), damit der Benutzer dort weiterarbeitet. Liefert keine Bildschirminhalte zurück.",
            "inputSchema": { "type": "object", "properties": { "connection": conn, "view": { "type": "string", "enum": ["desktop", "shell", "files"], "description": "Optional: Ansicht, sonst die Standardansicht" } }, "required": ["connection"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        },
        {
            "name": "server_status",
            "title": "Serverzustand lesen",
            "description": "Liest über SSH den Zustand eines Servers, ohne etwas zu ändern: Betriebssystem, Last, belegter Platz und Arbeitsspeicher, ausstehende Updates, Neustart nötig, ausgefallene Dienste, Laufzeit, Ablauf des TLS-Zertifikats.",
            "inputSchema": { "type": "object", "properties": { "connection": conn }, "required": ["connection"] },
            "annotations": { "readOnlyHint": true, "openWorldHint": true },
        },
        {
            "name": "run_command",
            "title": "Befehl auf einem Server ausführen",
            "description": "Führt einen Shell-Befehl per SSH aus (mit den gespeicherten Zugangsdaten) und gibt Exit-Code und Ausgabe zurück. Nur auf Verbindungen, bei denen der Benutzer «KI darf Befehle ausführen» eingeschaltet hat. Keine interaktiven Befehle; Abbruch nach 5 Minuten.",
            "inputSchema": { "type": "object", "properties": { "connection": conn, "command": { "type": "string", "description": "Befehl für die Shell des Servers" } }, "required": ["connection", "command"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": true },
        },
    ])
}

fn arg<'a>(args: &'a Value, k: &str) -> Result<&'a str, String> {
    args.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).ok_or_else(|| format!("Parameter «{k}» fehlt"))
}

/// Gespeicherte Verbindung (mit Benutzer aus den Zugangsdaten) per Name oder ID.
fn lookup(file: &PathBuf, key: &str) -> Result<crate::library::Connection, String> {
    let lib = Lib::load(file);
    let id = cli::find_connection(&lib, key).map_err(|e| e.text)?.id.clone();
    find(&LibraryPath(file.clone()), &id)
}

fn hostkey(e: String, name: &str) -> String {
    if e.starts_with(crate::ssh::HOSTKEY_UNKNOWN) {
        format!("Der SSH-Hostschlüssel von «{name}» ist noch nicht bestätigt. Bitte einmal in Sesam die Shell öffnen und den Schlüssel prüfen.")
    } else {
        e
    }
}

async fn call(file: &PathBuf, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "list_connections" => {
            let lib = Lib::load(file);
            let s = args.get("search").and_then(Value::as_str).unwrap_or("").to_lowercase();
            let hits: Vec<Value> = lib
                .connections
                .iter()
                .filter(|c| s.is_empty() || [&c.name, &c.group, &c.address].iter().any(|x| x.to_lowercase().contains(&s)))
                .map(|c| {
                    let mut v = cli::summary(c);
                    v["commandsAllowed"] = json!(c.ai_commands && c.ssh_port.is_some());
                    v
                })
                .collect();
            Ok(serde_json::to_string_pretty(&hits).unwrap_or_default())
        }
        "open_connection" => {
            let c = lookup(file, arg(args, "connection")?)?;
            let view = args.get("view").and_then(Value::as_str).unwrap_or("");
            let mut cmd = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
            cmd.arg(&c.id);
            if !view.is_empty() {
                cmd.args(["--view", view]);
            }
            // Läuft Sesam schon, reicht der neue Prozess das Ziel weiter und endet (Single-Instance).
            cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            cmd.spawn().map_err(|e| format!("Sesam liess sich nicht starten: {e}"))?;
            Ok(format!("«{}» wird in Sesam geöffnet.", c.name))
        }
        "server_status" => {
            let c = lookup(file, arg(args, "connection")?)?;
            if c.ssh_port.is_none() {
                return Err(format!("«{}» hat kein SSH; den Zustand liest Sesam über SSH.", c.name));
            }
            let t = ssh_target(&c, None)?;
            let (_, out) = tokio::time::timeout(std::time::Duration::from_secs(40), crate::ssh::run(&t, crate::health::SCRIPT, 64 * 1024, false))
                .await
                .map_err(|_| "Keine Antwort innerhalb von 40 Sekunden".to_string())?
                .map_err(|e| hostkey(e, &c.name))?;
            Ok(serde_json::to_string_pretty(&crate::health::parse(&out, 90)).unwrap_or_default())
        }
        "run_command" => {
            let c = lookup(file, arg(args, "connection")?)?;
            let command = arg(args, "command")?;
            if !c.ai_commands {
                return Err(format!("Auf «{}» sind Befehle für KI-Assistenten nicht freigegeben. Der Benutzer kann das in Sesam unter «Bearbeiten» mit «KI darf Befehle ausführen» einschalten.", c.name));
            }
            if c.ssh_port.is_none() {
                return Err(format!("«{}» hat kein SSH.", c.name));
            }
            if command.len() > 16 * 1024 {
                return Err("Befehl ist zu lang".into());
            }
            let t = ssh_target(&c, None)?;
            let (code, out) = tokio::time::timeout(std::time::Duration::from_secs(300), crate::ssh::run(&t, command, 256 * 1024, true))
                .await
                .map_err(|_| "Nach 5 Minuten abgebrochen".to_string())?
                .map_err(|e| hostkey(e, &c.name))?;
            tracing::info!(conn = %c.id, code, "MCP-Befehl ausgeführt");
            Ok(format!("Exit-Code {code}\n{out}"))
        }
        other => Err(format!("Werkzeug «{other}» gibt es nicht")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(m: Value) -> Option<Value> {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        // eigener Ordner je Aufruf: die Tests laufen parallel
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("sesam-mcp-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let c = crate::library::Connection { id: "w1".into(), name: "Web".into(), address: "10.0.0.9".into(), ..Default::default() };
        crate::library::save(&dir.join("library.json"), &[c]).unwrap();
        handle(&rt, &dir.join("library.json"), &m)
    }

    #[test]
    fn handshake_und_werkzeuge() {
        let r = ask(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } })).unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        let r = ask(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } })).unwrap();
        assert_eq!(r["result"]["protocolVersion"], VERSIONS[0]);
        assert!(ask(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
        let r = ask(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
        assert_eq!(r["result"]["tools"].as_array().unwrap().len(), 4);
        let r = ask(json!({ "jsonrpc": "2.0", "id": 3, "method": "server/discover" })).unwrap();
        assert_eq!(r["error"]["code"], -32601); // neue Clients fallen damit auf initialize zurück
    }

    #[test]
    fn befehle_nur_mit_freigabe() {
        let r = ask(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "list_connections", "arguments": {} } })).unwrap();
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"commandsAllowed\": false") && !text.to_lowercase().contains("password"));
        let r = ask(json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "run_command", "arguments": { "connection": "Web", "command": "uptime" } } })).unwrap();
        assert_eq!(r["result"]["isError"], true);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("nicht freigegeben"));
    }
}
