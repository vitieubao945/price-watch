use serde::{Deserialize, Serialize};

use crate::model::item_key;

/// `config/watchlist.json`: các mã đang theo dõi và ngưỡng cảnh báo.
/// Dashboard sửa file này qua GitHub API.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Watchlist {
    #[serde(default)]
    pub items: Vec<WatchItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WatchItem {
    pub source: String,
    pub code: String,
    /// Tên tự đặt; để trống thì dùng tên của nguồn.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub alerts: Alerts,
    /// Bước lặp cho từng ngưỡng: đã chạm ngưỡng mà giá đi tiếp thêm ≥ bước (cùng chiều)
    /// so với lần báo trước thì báo tiếp. `null` = chỉ báo một lần.
    #[serde(default)]
    pub repeat_step: Alerts,
    /// Sau khi đã báo, giá phải quay lại cách ngưỡng ít nhất chừng này
    /// thì mới báo lại lần sau (chống báo liên tục khi giá dao động quanh ngưỡng).
    #[serde(default)]
    pub rearm_margin: f64,
    /// Theo dõi trên GitHub Actions (`check --actions-only`): lưu lịch sử, gửi cảnh báo.
    /// `false` = chỉ xem trên dashboard ở máy.
    #[serde(default)]
    pub actions: bool,
}

impl WatchItem {
    pub fn key(&self) -> String {
        item_key(&self.source, &self.code)
    }
}

/// Ngưỡng cảnh báo. `null` = không đặt.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Alerts {
    #[serde(default)]
    pub buy_above: Option<f64>,
    #[serde(default)]
    pub buy_below: Option<f64>,
    #[serde(default)]
    pub sell_above: Option<f64>,
    #[serde(default)]
    pub sell_below: Option<f64>,
}
