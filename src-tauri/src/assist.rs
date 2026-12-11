//! «Erklären»: markierte Terminal-Zeilen mit dem eigenen Anthropic-Schlüssel an Claude schicken (Messages API,
//! kein SDK für Rust). Nur auf ausdrücklichen Klick, nur der markierte Text und die Art des Systems.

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

pub fn request(text: &str, os: &str, lang: &str, model: &str) -> Value {
    json!({
        "model": if model.trim().is_empty() { MODEL } else { model.trim() },
        "max_tokens": 4000,
        "output_config": { "effort": "low" },
        "fallbacks": "default",
        "system": system(lang),
        "messages": [{ "role": "user", "content": format!("System: {}\n\nSelected terminal text:\n{text}", if os.is_empty() { "unknown" } else { os }) }],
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

pub async fn explain(key: &str, model: &str, text: &str, os: &str, lang: &str) -> Result<String, String> {
    if text.trim().is_empty() || text.len() > 32 * 1024 {
        return Err("Bitte einige Zeilen markieren (höchstens 32 KB).".into());
    }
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
    #[test]
    fn antwort_lesen() {
        let ok = br#"{"content":[{"type":"thinking","thinking":""},{"type":"text","text":"Port belegt.\n```\nss -ltnp\n```"}],"stop_reason":"end_turn"}"#;
        assert!(super::answer(200, ok).unwrap().ends_with("```"));
        assert!(super::answer(401, br#"{"error":{"message":"invalid x-api-key"}}"#).unwrap_err().contains("abgelehnt"));
        assert!(super::answer(200, br#"{"content":[],"stop_reason":"refusal"}"#).is_err());
        let r = super::request("x", "", "en", "");
        assert_eq!(r["model"], super::MODEL);
        assert!(r["system"].as_str().unwrap().contains("English"));
    }
}
