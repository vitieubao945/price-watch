//! Kiểu dữ liệu và định dạng file JSON dùng chung giữa watcher và dashboard.
//!
//! File trong repo / trên GitHub Pages:
//! - `config/watchlist.json` → [`config::Watchlist`] (dashboard sửa)
//! - `data/latest.json`      → [`data::Latest`] (watcher ghi mỗi lần chạy, không commit)
//! - `data/history/<source>-<code>.json` → `Vec<`[`data::HistoryPoint`]`>`

pub mod config;
pub mod data;
pub mod format;
pub mod model;

pub const WATCHLIST_PATH: &str = "config/watchlist.json";
pub const LATEST_PATH: &str = "data/latest.json";
pub const STATE_PATH: &str = "data/state.json";
pub const HISTORY_DIR: &str = "data/history";
