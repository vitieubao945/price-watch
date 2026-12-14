//! Gửi thông báo qua Telegram Bot API (chính thức, miễn phí).
//!
//! Cài đặt (một lần):
//! 1. Trong Telegram, nhắn @BotFather lệnh /newbot, đặt tên → nhận bot token.
//! 2. Mở chat với bot vừa tạo, bấm Start (hoặc nhắn bất kỳ) để bot được phép nhắn cho bạn.
//! 3. `pricewatch telegram-chat-id` để lấy chat id của bạn.
//!
//! Biến môi trường: TELEGRAM_API_URL (https://api.telegram.org), TELEGRAM_BOT_TOKEN,
//! TELEGRAM_CHAT_ID. Thiếu biến nào thì chỉ in ra màn hình.

use anyhow::{Context, Result, bail};
use serde::Deserialize;

pub enum Notifier {
    Telegram(Telegram),
    Console,
}

pub struct Telegram {
    api_url: String,
    token: String,
    chat_id: String,
}

fn env(k: &str) -> Option<String> {
    std::env::var(k)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

impl Notifier {
    pub fn from_env() -> Self {
        match (Telegram::api_from_env(), env("TELEGRAM_CHAT_ID")) {
            (Some((api_url, token)), Some(chat_id)) => Notifier::Telegram(Telegram {
                api_url,
                token,
                chat_id,
            }),
            _ => Notifier::Console,
        }
    }

    pub fn describe(&self) -> &'static str {
        match self {
            Notifier::Telegram(_) => "Telegram",
            Notifier::Console => {
                "console (chưa cấu hình TELEGRAM_API_URL/TELEGRAM_BOT_TOKEN/TELEGRAM_CHAT_ID)"
            }
        }
    }

    /// `Ok(true)` = Telegram đã nhận tin; `Ok(false)` = chỉ in ra (chưa cấu hình).
    pub fn send(&self, http: &ureq::Agent, text: &str) -> Result<bool> {
        match self {
            Notifier::Console => {
                println!("[notify] {}", text.replace('\n', " | "));
                Ok(false)
            }
            Notifier::Telegram(tg) => {
                tg.call::<serde_json::Value>(
                    http,
                    "sendMessage",
                    Some(serde_json::json!({
                        "chat_id": tg.chat_id,
                        "text": text,
                        "disable_web_page_preview": true,
                    })),
                )?;
                Ok(true)
            }
        }
    }
}

/// Phản hồi chung của Telegram: `{"ok":true,"result":...}` hoặc `{"ok":false,"description":"..."}`.
#[derive(Deserialize)]
struct Reply<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

impl Telegram {
    fn api_from_env() -> Option<(String, String)> {
        Some((
            env("TELEGRAM_API_URL")?.trim_end_matches('/').to_string(),
            env("TELEGRAM_BOT_TOKEN")?,
        ))
    }

    /// Gọi một method của Bot API. Lỗi không bao giờ chứa URL (URL có bot token).
    fn call<T: serde::de::DeserializeOwned>(
        &self,
        http: &ureq::Agent,
        method: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T> {
        call(http, &self.api_url, &self.token, method, body)
    }
}

fn call<T: serde::de::DeserializeOwned>(
    http: &ureq::Agent,
    api_url: &str,
    token: &str,
    method: &str,
    body: Option<serde_json::Value>,
) -> Result<T> {
    let url = format!("{api_url}/bot{token}/{method}");
    let resp = match body {
        Some(b) => http.post(&url).send_json(b),
        None => http.get(&url).call(),
    };
    let reply: Reply<T> = match resp {
        Ok(r) => r.into_json().context("Telegram trả về không phải JSON")?,
        Err(ureq::Error::Status(code, r)) => {
            let desc = r
                .into_json::<Reply<serde_json::Value>>()
                .ok()
                .and_then(|r| r.description)
                .unwrap_or_default();
            bail!("Telegram trả HTTP {code}: {desc}{}", hint(code))
        }
        Err(e) => bail!("không gọi được Telegram: {}", e.kind()),
    };
    if !reply.ok {
        bail!(
            "Telegram từ chối: {}",
            reply.description.unwrap_or_default()
        );
    }
    reply.result.context("Telegram không trả result")
}

fn hint(code: u16) -> &'static str {
    match code {
        401 | 404 => " (kiểm tra TELEGRAM_BOT_TOKEN)",
        400 | 403 => " (kiểm tra TELEGRAM_CHAT_ID, và đã bấm Start trong chat với bot chưa)",
        _ => "",
    }
}

#[derive(Deserialize)]
struct Update {
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    chat: Chat,
}

#[derive(Deserialize)]
struct Chat {
    id: i64,
    #[serde(default)]
    first_name: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

/// Liệt kê các chat vừa nhắn cho bot (để lấy TELEGRAM_CHAT_ID). Cần TELEGRAM_API_URL + TELEGRAM_BOT_TOKEN.
pub fn print_chat_ids(http: &ureq::Agent) -> Result<()> {
    let Some((api_url, token)) = Telegram::api_from_env() else {
        bail!("cần TELEGRAM_API_URL và TELEGRAM_BOT_TOKEN trong .env");
    };
    let updates: Vec<Update> = call(http, &api_url, &token, "getUpdates", None)?;
    let mut seen = Vec::new();
    for chat in updates
        .into_iter()
        .filter_map(|u| u.message.map(|m| m.chat))
    {
        if seen.contains(&chat.id) {
            continue;
        }
        seen.push(chat.id);
        let name = chat
            .title
            .or(chat.username.map(|u| format!("@{u}")))
            .or(chat.first_name)
            .unwrap_or_default();
        println!("TELEGRAM_CHAT_ID={}   # {name}", chat.id);
    }
    if seen.is_empty() {
        println!(
            "Chưa thấy tin nhắn nào. Mở chat với bot trong Telegram, bấm Start hoặc nhắn bất kỳ, rồi chạy lại."
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_updates_for_chat_ids() {
        let json = r#"{"ok":true,"result":[
            {"update_id":1,"message":{"message_id":1,"chat":{"id":123456789,"first_name":"An","type":"private"},"text":"/start"}},
            {"update_id":2,"edited_message":{"message_id":1,"chat":{"id":5,"type":"private"}}}
        ]}"#;
        let reply: Reply<Vec<Update>> = serde_json::from_str(json).unwrap();
        let chats: Vec<i64> = reply
            .result
            .unwrap()
            .into_iter()
            .filter_map(|u| u.message.map(|m| m.chat.id))
            .collect();
        assert_eq!(chats, vec![123456789]);
    }

    #[test]
    fn parses_error_reply() {
        let reply: Reply<serde_json::Value> = serde_json::from_str(
            r#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"}"#,
        )
        .unwrap();
        assert!(!reply.ok);
        assert_eq!(
            reply.description.as_deref(),
            Some("Bad Request: chat not found")
        );
    }
}
