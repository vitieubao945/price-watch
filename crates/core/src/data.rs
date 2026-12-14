use serde::{Deserialize, Serialize};

use crate::model::Quote;

/// `data/latest.json`: kết quả lần kiểm tra gần nhất, tất cả mã của mọi nguồn.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Latest {
    /// RFC 3339, UTC.
    pub checked_at: String,
    pub sources: Vec<SourceStatus>,
    pub quotes: Vec<Quote>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SourceStatus {
    pub id: String,
    pub name: String,
    pub url: String,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// Một điểm trong `data/history/<source>-<code>.json`. Chỉ thêm khi giá đổi.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryPoint {
    /// RFC 3339, UTC: lúc watcher thấy giá này.
    pub t: String,
    pub buy: Option<f64>,
    pub sell: Option<f64>,
}
