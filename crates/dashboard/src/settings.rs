//! Cấu hình dashboard (không có giao diện cài đặt).
//! Repo và token lấy từ `.env` ở gốc repo lúc build (`build.rs`, mẫu: `.env.example`).

fn non_empty(v: &'static str) -> Option<&'static str> {
    Some(v.trim()).filter(|v| !v.is_empty())
}

/// Repo chứa `config/watchlist.json` ("owner/repo"). Không đặt thì tự đoán từ địa chỉ
/// GitHub Pages: https://<owner>.github.io/<repo>/
pub fn github_repo() -> Option<&'static str> {
    non_empty(env!("PRICEWATCH_GITHUB_REPO"))
}

/// Token để lưu ngưỡng / thêm / xoá mã. Không có thì dashboard ở chế độ chỉ xem.
///
/// Token được nhúng vào file .wasm, nên chỉ đặt `PRICEWATCH_GITHUB_TOKEN` khi build
/// trên máy, đừng đặt cho bản build lên GitHub Pages (ai cũng tải được .wasm).
/// Trên GitHub Pages có thể mở một lần `https://<owner>.github.io/<repo>/#token=<token>`:
/// token lưu trong trình duyệt đó và bị xoá khỏi thanh địa chỉ (`#token=` để xoá).
pub fn github_token() -> Option<&'static str> {
    non_empty(env!("PRICEWATCH_GITHUB_TOKEN"))
}

/// Nhánh dashboard ghi vào (workflow chạy trên nhánh này).
pub const GITHUB_BRANCH: &str = "main";

/// Tự tải lại dữ liệu sau mỗi chừng này giây.
pub const REFRESH_SECS: u64 = 60;

/// Dữ liệu cũ hơn chừng này phút thì cảnh báo (workflow có thể đã dừng).
pub const STALE_MINUTES: i64 = 30;
