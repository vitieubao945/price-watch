//! Gửi thông báo WhatsApp qua CallMeBot (miễn phí, chỉ gửi tới chính số của bạn).
//! Lấy API key theo https://www.callmebot.com/blog/free-api-whatsapp-messages/ : lưu số
//! của bot vào danh bạ, nhắn "I allow callmebot to send me messages", bot trả lời kèm apikey.
//!
//! Biến môi trường: CALLMEBOT_API_URL, CALLMEBOT_PHONE (vd. +84901234567), CALLMEBOT_APIKEY.
//! Thiếu biến nào thì chỉ in ra màn hình.

use anyhow::{Result, bail};

pub enum Notifier {
    CallMeBot {
        api_url: String,
        phone: String,
        apikey: String,
    },
    Console,
}

impl Notifier {
    pub fn from_env() -> Self {
        let get = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        match (
            get("CALLMEBOT_API_URL"),
            get("CALLMEBOT_PHONE"),
            get("CALLMEBOT_APIKEY"),
        ) {
            (Some(api_url), Some(phone), Some(apikey)) => Notifier::CallMeBot {
                api_url,
                phone,
                apikey,
            },
            _ => Notifier::Console,
        }
    }

    pub fn describe(&self) -> &'static str {
        match self {
            Notifier::CallMeBot { .. } => "WhatsApp (CallMeBot)",
            Notifier::Console => {
                "console (chưa cấu hình CALLMEBOT_API_URL/CALLMEBOT_PHONE/CALLMEBOT_APIKEY)"
            }
        }
    }

    /// `Ok(true)` = đã giao cho WhatsApp; `Ok(false)` = chỉ in ra (chưa cấu hình).
    pub fn send(&self, http: &ureq::Agent, text: &str) -> Result<bool> {
        match self {
            Notifier::Console => {
                println!("[notify] {}", text.replace('\n', " | "));
                Ok(false)
            }
            Notifier::CallMeBot {
                api_url,
                phone,
                apikey,
            } => {
                let url = format!(
                    "{api_url}?phone={}&text={}&apikey={}",
                    urlencoding::encode(phone),
                    urlencoding::encode(text),
                    urlencoding::encode(apikey),
                );
                // Không đưa URL vào lỗi: nó chứa apikey.
                let body = match http.get(&url).call() {
                    Ok(resp) => resp.into_string().unwrap_or_default(),
                    Err(ureq::Error::Status(code, resp)) => {
                        let body = resp.into_string().unwrap_or_default();
                        bail!("CallMeBot trả HTTP {code}: {}", snippet(&body))
                    }
                    Err(e) => bail!("không gọi được CallMeBot: {}", e.kind()),
                };
                let lower = body.to_lowercase();
                if lower.contains("error") || lower.contains("invalid") {
                    bail!("CallMeBot từ chối: {}", snippet(&body));
                }
                Ok(true)
            }
        }
    }
}

fn snippet(html: &str) -> String {
    // CallMeBot trả HTML; bỏ thẻ cho dễ đọc trong log.
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}
