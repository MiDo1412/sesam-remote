//! «Erklären»: markierte Terminal-Zeilen mit dem eigenen Anthropic-Schlüssel an Claude schicken (Messages API,
//! kein SDK für Rust), oder an ein lokales Modell mit OpenAI-kompatibler Schnittstelle (Ollama, LM Studio, llama.cpp).
//! Nur auf ausdrücklichen Klick, nur der markierte Text und die Art des Systems.

use serde_json::{Value, json};
use std::time::Duration;

const URL: &str = "https://api.anthropic.com/v1/messages";
pub const MODEL: &str = "claude-opus-5-5";

fn system(lang: &str) -> String {
    let lang = if lang == "en" { "English" } else { "German (Swiss spelling, no ß)" };
    format!(
        "You help an administrator who selected lines in a terminal (SSH or local shell) and asked what they mean. \
Explain briefly in {lang}: what happened, the likely cause, and what to do. At most 120 words, plain sentences. \
If one shell command is the obvious next step, end with exactly one fenced code block containing only that command. \
Never suggest destructive commands (deleting data, disabling security) without saying so plainly."
    )
}

fn user(text: &str, os: &str) -> String {
    format!("System: {}\n\nSelected terminal text:\n{text}", if os.is_empty() { "unknown" } else { os })
}

/// Lokales Modell: Basisadresse («http://localhost:11434») oder die volle Adresse von …/chat/completions.
pub fn local_url(base: &str) -> String {
    let b = base.trim().trim_end_matches('/');
    if b.ends_with("/chat/completions") { b.into() } else if b.ends_with("/v1") { format!("{b}/chat/completions") } else { format!("{b}/v1/chat/completions") }
}

pub fn local_request(text: &str, os: &str, lang: &str, model: &str) -> Value {
    json!({
        "model": model.trim(),
        "stream": false,
        "messages": [{ "role": "system", "content": system(lang) }, { "role": "user", "content": user(text, os) }],
    })
}

/// Antwort eines lokalen Modells (OpenAI-Format).
pub fn local_answer(status: u16, body: &[u8]) -> Result<String, String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| format!("Unerwartete Antwort vom lokalen Modell (HTTP {status})"))?;
    if status != 200 {
        let msg = v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or("unbekannter Fehler");
        return Err(format!("Lokales Modell: {msg} (HTTP {status})"));
    }
    match v["choices"][0]["message"]["content"].as_str().map(str::trim) {
        Some(t) if !t.is_empty() => Ok(t.to_string()),
        _ => Err("Das lokale Modell hat keinen Text geliefert.".into()),
    }
}

pub fn request(text: &str, os: &str, lang: &str, model: &str) -> Value {
    json!({
        "model": if model.trim().is_empty() { MODEL } else { model.trim() },
        "max_tokens": 4000,
        "output_config": { "effort": "low" },
        "fallbacks": "default",
        "system": system(lang),
        "messages": [{ "role": "user", "content": user(text, os) }],
    })
}

/// Antwort lesen: Text oder eine verständliche Fehlermeldung.
pub fn answer(status: u16, body: &[u8]) -> Result<String, String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| format!("Unerwartete Antwort (HTTP {status})"))?;
    if status != 200 {
        let msg = v["error"]["message"].as_str().unwrap_or("unbekannter Fehler");
        return Err(match status {
            401 | 403 => "Der API-Schlüssel wurde abgelehnt. Bitte in den Einstellungen prüfen.".into(),
            429 => "Zu viele Anfragen oder Guthaben aufgebraucht; bitte später erneut versuchen.".into(),
            _ => format!("Claude: {msg} (HTTP {status})"),
        });
    }
    if v["stop_reason"] == "refusal" {
        return Err("Claude hat die Anfrage abgelehnt.".into());
    }
    let text: Vec<&str> = v["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    if text.is_empty() {
        return Err("Claude hat keinen Text geliefert.".into());
    }
    Ok(text.join("\n").trim().to_string())
}

fn check(text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.len() > 32 * 1024 {
        return Err("Bitte einige Zeilen markieren (höchstens 32 KB).".into());
    }
    Ok(())
}

pub async fn explain_local(base: &str, model: &str, text: &str, os: &str, lang: &str) -> Result<String, String> {
    check(text)?;
    if model.trim().is_empty() {
        return Err("Bitte unter Einstellungen › Shell das Modell angeben (zum Beispiel «llama3.2»).".into());
    }
    let body = serde_json::to_vec(&local_request(text, os, lang, model)).map_err(|e| e.to_string())?;
    // Lokale Modelle sind auf schwacher Hardware langsam.
    let (status, reply) = crate::kdc::post(&local_url(base), "application/json", "", &body, Duration::from_secs(300)).await?;
    local_answer(status, &reply)
}

pub async fn explain(key: &str, model: &str, text: &str, os: &str, lang: &str) -> Result<String, String> {
    check(text)?;
    if key.is_empty() || key.contains(['\r', '\n']) {
        return Err("Kein gültiger API-Schlüssel".into());
    }
    let body = serde_json::to_vec(&request(text, os, lang, model)).map_err(|e| e.to_string())?;
    let headers = format!("x-api-key: {key}\r\nanthropic-version: 2026-10-21\r\nanthropic-beta: server-side-fallback-2026-07-01\r\n");
    let (status, reply) = crate::kdc::post(URL, "application/json", &headers, &body, Duration::from_secs(120)).await?;
    answer(status, &reply)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn lokales_modell_ueber_http() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = vec![0; 8192];
            let n = s.read(&mut buf).await.unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).starts_with("POST /v1/chat/completions HTTP/1.1"));
            let body = r#"{"choices":[{"message":{"content":"Alles gut."}}]}"#;
            s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        });
        let r = super::explain_local(&format!("http://127.0.0.1:{port}"), "llama3.2", "error", "Linux", "de").await;
        assert_eq!(r.unwrap(), "Alles gut.");
    }

    #[test]
    fn antwort_lesen() {
        let ok = br#"{"content":[{"type":"thinking","thinking":""},{"type":"text","text":"Port belegt.\n```\nss -ltnp\n```"}],"stop_reason":"end_turn"}"#;
        assert!(super::answer(200, ok).unwrap().ends_with("```"));
        assert!(super::answer(401, br#"{"error":{"message":"invalid x-api-key"}}"#).unwrap_err().contains("abgelehnt"));
        assert!(super::answer(200, br#"{"content":[],"stop_reason":"refusal"}"#).is_err());
        let r = super::request("x", "", "en", "");
        assert_eq!(r["model"], super::MODEL);
        assert!(r["system"].as_str().unwrap().contains("English"));
        assert_eq!(super::local_url("http://localhost:11434/"), "http://localhost:11434/v1/chat/completions");
        assert_eq!(super::local_url("http://pc:1234/v1"), "http://pc:1234/v1/chat/completions");
        assert_eq!(super::local_answer(200, br#"{"choices":[{"message":{"role":"assistant","content":" Port belegt. "}}]}"#).unwrap(), "Port belegt.");
        assert!(super::local_answer(404, br#"{"error":"model 'x' not found"}"#).unwrap_err().contains("not found"));
        assert_eq!(super::local_request("x", "", "de", "llama3.2")["messages"][0]["role"], "system");
    }
}
