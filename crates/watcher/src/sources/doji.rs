//! Bảng giá DOJI: https://banggia.doji.vn/gold-price
//!
//! Trang gọi API bảng giá (`DOJI_API_URL`), nhận `{"status":true,"data":"<base64>"}`.
//! `data` là AES-256-CBC/PKCS7: 16 byte đầu là IV, phần còn lại là ciphertext.
//! Khoá nằm công khai trong bundle JS của trang (service giải mã, thuộc tính `_k`:
//! 8 chuỗi hex ghép lại thành 64 ký tự hex).
//! Nếu DOJI đổi khoá, lệnh `check` sẽ báo lỗi giải mã: tìm khoá mới trong file
//! `chunk-*.js` của trang (tìm `_k=[`) rồi cập nhật `DOJI_AES_KEY`.
//!
//! Biến môi trường: DOJI_API_URL, DOJI_AES_KEY (bắt buộc), DOJI_PAGE_URL (link hiển thị).

use aes::Aes256;
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use cbc::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
use serde::Deserialize;

use super::{Source, env_required};
use pricewatch_core::model::Quote;

pub struct Doji;

#[derive(Deserialize)]
struct Envelope {
    status: bool,
    data: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    material_code: String,
    material_name: String,
    price_doji_buy_in: Option<f64>,
    price_doji_sell_out: Option<f64>,
    #[serde(rename = "type")]
    kind: Option<String>,
    update_date: Option<String>,
    is_active: Option<bool>,
}

impl Source for Doji {
    fn id(&self) -> &'static str {
        "doji"
    }

    fn name(&self) -> &'static str {
        "DOJI"
    }

    fn url(&self) -> String {
        std::env::var("DOJI_PAGE_URL")
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn fetch(&self, http: &ureq::Agent) -> Result<Vec<Quote>> {
        let api_url = env_required("DOJI_API_URL")?;
        let key_hex = env_required("DOJI_AES_KEY")?;
        let env: Envelope = http
            .get(&api_url)
            .call()
            .context("gọi API DOJI thất bại")?
            .into_json()
            .context("API DOJI trả về không phải JSON")?;
        if !env.status {
            bail!("API DOJI trả về status=false");
        }
        let data = env
            .data
            .ok_or_else(|| anyhow!("API DOJI không có trường data"))?;
        let plain = decrypt(&data, &key_hex)?;
        let rows: Vec<Row> =
            serde_json::from_slice(&plain).context("dữ liệu DOJI sau giải mã sai định dạng")?;
        Ok(rows.into_iter().filter_map(to_quote).collect())
    }
}

fn to_quote(r: Row) -> Option<Quote> {
    // Trang ẩn các dòng isActive=false; bỏ qua cho giống trang.
    if r.is_active == Some(false) {
        return None;
    }
    let (category, unit) = match r.kind.as_deref() {
        Some("G") => ("gold", "nghìn VNĐ"),
        Some("S") => ("silver", "nghìn VNĐ"),
        Some("W") => ("world", "USD/oz"),
        _ => ("other", ""),
    };
    Some(Quote {
        source: "doji".into(),
        code: r.material_code.trim().to_string(),
        name: r.material_name.trim().to_string(),
        category: category.into(),
        buy: r.price_doji_buy_in,
        sell: r.price_doji_sell_out,
        unit: unit.into(),
        updated_at: r.update_date,
    })
}

fn decrypt(b64: &str, key_hex: &str) -> Result<Vec<u8>> {
    let raw = STANDARD
        .decode(b64.trim())
        .context("data của DOJI không phải base64")?;
    if raw.len() < 32 {
        bail!("data của DOJI quá ngắn ({} byte)", raw.len());
    }
    let (iv, ciphertext) = raw.split_at(16);
    let key = hex::decode(key_hex).context("DOJI_AES_KEY phải là chuỗi hex")?;
    cbc::Decryptor::<Aes256>::new_from_slices(&key, iv)
        .map_err(|e| anyhow!("khoá/IV sai độ dài: {e}"))?
        .decrypt_padded_vec_mut::<Pkcs7>(ciphertext)
        .map_err(|_| {
            anyhow!("giải mã DOJI thất bại, có thể DOJI đã đổi khoá (xem src/sources/doji.rs)")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cbc::cipher::BlockEncryptMut;

    /// Khoá giả chỉ dùng cho test (không phải khoá của DOJI).
    const TEST_KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    fn encrypt(plain: &[u8], iv: [u8; 16]) -> String {
        let key = hex::decode(TEST_KEY).unwrap();
        let ct = cbc::Encryptor::<Aes256>::new_from_slices(&key, &iv)
            .unwrap()
            .encrypt_padded_vec_mut::<Pkcs7>(plain);
        STANDARD.encode([iv.as_slice(), &ct].concat())
    }

    #[test]
    fn decrypts_and_maps_rows() {
        let json = r#"[
          {"materialCode":"14","materialName":"BẠC DOJI 99.9 - 1 LƯỢNG","priceDojiBuyIn":1613,"priceDojiSellOut":1683.0,"type":"S","updateDate":"2026-12-14T03:13:17Z","isActive":null},
          {"materialCode":"10","materialName":"GIÁ NGUYÊN LIỆU 16K","priceDojiBuyIn":7833,"priceDojiSellOut":8833,"type":"G","updateDate":null,"isActive":false}
        ]"#;
        let data = encrypt(json.as_bytes(), [7u8; 16]);
        let rows: Vec<Row> = serde_json::from_slice(&decrypt(&data, TEST_KEY).unwrap()).unwrap();
        let quotes: Vec<Quote> = rows.into_iter().filter_map(to_quote).collect();
        assert_eq!(quotes.len(), 1, "dòng isActive=false bị bỏ");
        assert_eq!(quotes[0].key(), "doji:14");
        assert_eq!(quotes[0].category, "silver");
        assert_eq!(quotes[0].buy, Some(1613.0));
        assert_eq!(quotes[0].sell, Some(1683.0));
    }

    #[test]
    fn wrong_data_is_an_error_not_a_panic() {
        assert!(decrypt("not base64!!", TEST_KEY).is_err());
        assert!(decrypt(&STANDARD.encode([0u8; 48]), TEST_KEY).is_err());
        assert!(decrypt(&STANDARD.encode([0u8; 48]), "zz").is_err());
    }
}
