use wasm_bindgen::JsValue;

const KEY_TOKEN: &str = "pricewatch.token";

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

pub fn storage_get(key: &str) -> Option<String> {
    storage()?.get_item(key).ok()?.filter(|v| !v.is_empty())
}

pub fn storage_set(key: &str, value: &str) {
    if let Some(s) = storage() {
        let _ = if value.is_empty() {
            s.remove_item(key)
        } else {
            s.set_item(key, value)
        };
    }
}

/// Token: ưu tiên token lúc build (`settings::github_token`), sau đó token đã lưu trong
/// trình duyệt. Mở trang với `#token=<token>` để lưu (hoặc `#token=` để xoá); phần `#…`
/// được xoá khỏi thanh địa chỉ ngay.
pub fn resolve_token(build_time: Option<&str>) -> Option<String> {
    if let Some(t) = build_time.map(str::trim).filter(|t| !t.is_empty()) {
        return Some(t.to_string());
    }
    if let Some(w) = web_sys::window() {
        let loc = w.location();
        if let Some(t) = loc
            .hash()
            .ok()
            .and_then(|h| h.strip_prefix("#token=").map(str::to_string))
        {
            storage_set(KEY_TOKEN, t.trim());
            if let (Ok(history), Ok(path)) = (w.history(), loc.pathname()) {
                let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&path));
            }
        }
    }
    storage_get(KEY_TOKEN)
}

/// Đoán "owner/repo" từ địa chỉ GitHub Pages: https://<owner>.github.io/<repo>/
pub fn guess_repo() -> Option<String> {
    let loc = web_sys::window()?.location();
    let host = loc.hostname().ok()?;
    let owner = host.strip_suffix(".github.io")?;
    let path = loc.pathname().ok()?;
    let repo = path
        .trim_start_matches('/')
        .split('/')
        .next()
        .filter(|s| !s.is_empty())?;
    Some(format!("{owner}/{repo}"))
}

/// "2026-12-14T03:13:17Z" → "10:13 14/12/2026" (giờ Việt Nam).
pub fn vn_time(iso: &str) -> String {
    let date = js_sys::Date::new(&JsValue::from_str(iso));
    if date.get_time().is_nan() {
        return iso.to_string();
    }
    let opts = js_sys::Object::new();
    for (k, v) in [
        ("timeZone", "Asia/Ho_Chi_Minh"),
        ("hour", "2-digit"),
        ("minute", "2-digit"),
        ("day", "2-digit"),
        ("month", "2-digit"),
        ("year", "numeric"),
    ] {
        let _ = js_sys::Reflect::set(&opts, &k.into(), &v.into());
    }
    let _ = js_sys::Reflect::set(&opts, &"hour12".into(), &false.into());
    date.to_locale_string("vi-VN", &opts).into()
}

/// Số phút từ `iso` tới bây giờ.
pub fn minutes_ago(iso: &str) -> Option<i64> {
    let t = js_sys::Date::new(&JsValue::from_str(iso)).get_time();
    if t.is_nan() {
        return None;
    }
    Some(((js_sys::Date::now() - t) / 60_000.0).floor() as i64)
}

pub fn ago_text(iso: &str) -> String {
    match minutes_ago(iso) {
        Some(m) if m < 1 => "vừa xong".into(),
        Some(m) if m < 60 => format!("{m} phút trước"),
        Some(m) if m < 60 * 24 => format!("{} giờ trước", m / 60),
        Some(m) => format!("{} ngày trước", m / (60 * 24)),
        None => iso.into(),
    }
}
