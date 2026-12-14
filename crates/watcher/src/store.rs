use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};

/// Đọc JSON; file chưa có thì trả `T::default()`.
pub fn read_json<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read_to_string(path) {
        Ok(s) if s.trim().is_empty() => Ok(T::default()),
        Ok(s) => serde_json::from_str(&s)
            .with_context(|| format!("{} sai định dạng JSON", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e).with_context(|| format!("không đọc được {}", path.display())),
    }
}

/// Ghi JSON (đẹp, có xuống dòng cuối). Chỉ ghi khi nội dung đổi, trả về `true` nếu có ghi.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<bool> {
    let mut s = serde_json::to_string_pretty(value)?;
    s.push('\n');
    if fs::read_to_string(path).ok().as_deref() == Some(s.as_str()) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, s).with_context(|| format!("không ghi được {}", path.display()))?;
    Ok(true)
}
