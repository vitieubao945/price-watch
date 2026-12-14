//! Đọc dữ liệu (file tĩnh trên GitHub Pages) và ghi watchlist (GitHub Contents API).

use base64::{Engine, engine::general_purpose::STANDARD};
use gloo_net::http::{Request, Response};
use pricewatch_core::config::Watchlist;
use pricewatch_core::data::{HistoryPoint, Latest};
use pricewatch_core::model::history_file;
use pricewatch_core::{HISTORY_DIR, LATEST_PATH, WATCHLIST_PATH};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::settings::GITHUB_BRANCH as BRANCH;

fn cache_bust() -> String {
    format!("t={}", js_sys::Date::now() as u64)
}

async fn get_static<T: DeserializeOwned>(path: &str) -> Result<Option<T>, String> {
    let resp = Request::get(&format!("./{path}?{}", cache_bust()))
        .send()
        .await
        .map_err(|e| format!("{path}: {e}"))?;
    if resp.status() == 404 {
        return Ok(None);
    }
    if !resp.ok() {
        return Err(format!("{path}: HTTP {}", resp.status()));
    }
    resp.json::<T>()
        .await
        .map(Some)
        .map_err(|e| format!("{path}: {e}"))
}

pub async fn load_latest() -> Result<Option<Latest>, String> {
    get_static(LATEST_PATH).await
}

pub async fn load_watchlist_static() -> Result<Watchlist, String> {
    Ok(get_static(WATCHLIST_PATH).await?.unwrap_or_default())
}

pub async fn load_history(source: &str, code: &str) -> Result<Vec<HistoryPoint>, String> {
    let path = format!("{HISTORY_DIR}/{}", history_file(source, code));
    Ok(get_static(&path).await?.unwrap_or_default())
}

/// Repo GitHub + token (fine-grained, chỉ repo này, quyền Contents: Read and write).
#[derive(Clone, Debug, PartialEq)]
pub struct GitHub {
    pub repo: String,
    pub token: String,
}

#[derive(Deserialize)]
struct ContentResponse {
    sha: String,
    content: String,
}

impl GitHub {
    fn url(&self) -> String {
        format!(
            "https://api.github.com/repos/{}/contents/{WATCHLIST_PATH}",
            self.repo.trim()
        )
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.token.trim())
    }

    async fn read_with_sha(&self) -> Result<(Watchlist, String), String> {
        let resp = Request::get(&format!("{}?ref={BRANCH}&{}", self.url(), cache_bust()))
            .header("Authorization", &self.auth())
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| format!("không gọi được GitHub: {e}"))?;
        let resp = check(resp).await?;
        let body: ContentResponse = resp.json().await.map_err(|e| e.to_string())?;
        let raw: String = body
            .content
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let bytes = STANDARD.decode(raw).map_err(|e| e.to_string())?;
        let wl = serde_json::from_slice(&bytes)
            .map_err(|e| format!("{WATCHLIST_PATH} sai định dạng: {e}"))?;
        Ok((wl, body.sha))
    }

    pub async fn read(&self) -> Result<Watchlist, String> {
        Ok(self.read_with_sha().await?.0)
    }

    /// Đọc bản mới nhất trên GitHub, sửa bằng `edit`, rồi commit lại.
    /// Push này kích hoạt workflow: kiểm tra giá với ngưỡng mới và cập nhật trang.
    pub async fn update(
        &self,
        message: &str,
        edit: impl Fn(&mut Watchlist),
    ) -> Result<Watchlist, String> {
        // Thử lại một lần nếu file vừa bị đổi giữa lúc đọc và ghi (409).
        for attempt in 0..2 {
            let (mut wl, sha) = self.read_with_sha().await?;
            edit(&mut wl);
            let mut text = serde_json::to_string_pretty(&wl).map_err(|e| e.to_string())?;
            text.push('\n');
            let payload = serde_json::json!({
                "message": message,
                "content": STANDARD.encode(text),
                "sha": sha,
                "branch": BRANCH,
            });
            let resp = Request::put(&self.url())
                .header("Authorization", &self.auth())
                .header("Accept", "application/vnd.github+json")
                .json(&payload)
                .map_err(|e| e.to_string())?
                .send()
                .await
                .map_err(|e| format!("không gọi được GitHub: {e}"))?;
            if resp.status() == 409 && attempt == 0 {
                continue;
            }
            check(resp).await?;
            return Ok(wl);
        }
        Err("GitHub báo xung đột, hãy thử lại".into())
    }
}

async fn check(resp: Response) -> Result<Response, String> {
    if resp.ok() {
        return Ok(resp);
    }
    let status = resp.status();
    let detail = resp.text().await.unwrap_or_default();
    Err(match status {
        401 => "Token GitHub không hợp lệ hoặc đã hết hạn".into(),
        403 => "Token không có quyền ghi (cần Contents: Read and write cho repo này)".into(),
        404 => "Không thấy repo hoặc file (kiểm tra owner/repo và quyền của token)".into(),
        _ => format!(
            "GitHub trả HTTP {status}: {}",
            detail.chars().take(200).collect::<String>()
        ),
    })
}
