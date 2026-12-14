use serde::{Deserialize, Serialize};

/// Một dòng giá lấy từ một nguồn (một mã sản phẩm tại một thời điểm).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Quote {
    /// Id nguồn, ví dụ "doji".
    pub source: String,
    /// Mã sản phẩm do nguồn đặt, ví dụ "14".
    pub code: String,
    pub name: String,
    /// "gold" | "silver" | "world" | ...
    pub category: String,
    /// Giá mua vào (nguồn mua của khách).
    pub buy: Option<f64>,
    /// Giá bán ra (nguồn bán cho khách).
    pub sell: Option<f64>,
    pub unit: String,
    /// Thời điểm nguồn cập nhật giá, nếu nguồn có trả về.
    pub updated_at: Option<String>,
}

impl Quote {
    pub fn key(&self) -> String {
        item_key(&self.source, &self.code)
    }
}

pub fn item_key(source: &str, code: &str) -> String {
    format!("{source}:{code}")
}

/// Tên file lịch sử cho một mã, ví dụ "doji-14.json".
pub fn history_file(source: &str, code: &str) -> String {
    let safe: String = code
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{source}-{safe}.json")
}
