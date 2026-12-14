//! Mỗi trang giá là một `Source`. Thêm trang mới: tạo module mới, implement
//! `Source`, rồi đăng ký trong `all()`.

pub mod doji;
pub mod giabac;

use std::time::Duration;

use anyhow::{Result, anyhow};

use pricewatch_core::model::Quote;

pub trait Source {
    /// Id ngắn, dùng trong watchlist ("doji").
    fn id(&self) -> &'static str;
    /// Tên hiển thị ("DOJI").
    fn name(&self) -> &'static str;
    /// Trang gốc để người dùng bấm vào xem (từ biến môi trường, có thể rỗng).
    fn url(&self) -> String;
    fn fetch(&self, http: &ureq::Agent) -> Result<Vec<Quote>>;
}

pub fn all() -> Vec<Box<dyn Source>> {
    vec![Box::new(doji::Doji), Box::new(giabac::GiaBac)]
}

pub fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (compatible; pricewatch/0.1)")
        .build()
}

/// Đọc biến môi trường bắt buộc (từ `.env` khi chạy trên máy, từ Secrets/Variables trên GitHub Actions).
pub fn env_required(name: &str) -> Result<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| anyhow!("thiếu biến môi trường {name} (xem .env.example)"))
}
