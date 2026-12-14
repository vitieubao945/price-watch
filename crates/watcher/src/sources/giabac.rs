//! Giá bạc Phú Quý trên giabac.vn.
//!
//! - Bảng giá: một đoạn HTML `<table>` (cùng bảng hiển thị trên trang chủ). Mỗi dòng gồm
//!   tên sản phẩm, đơn vị, giá mua vào, giá bán ra (VNĐ, "1,536,000"; "_" là không có giá).
//!   Trang không có mã sản phẩm nên mã được đặt theo tên (`CODES`); tên lạ thì mã là slug của tên.
//! - Giá bạc thế giới: JSON `{"success":true,"worldSilverPriceText":"43.35",...}` (USD/oz).
//!
//! Giá trong nước được đổi sang **nghìn VNĐ** cho thống nhất với DOJI.
//!
//! Biến môi trường: GIABAC_TABLE_URL, GIABAC_WORLD_URL (bắt buộc), GIABAC_PAGE_URL (link hiển thị).

use anyhow::{Context, Result, bail};
use chrono::{NaiveDateTime, SecondsFormat};
use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;

use super::{Source, env_required};
use pricewatch_core::model::Quote;

const SOURCE_ID: &str = "giabac";

/// Tên sản phẩm (đã chuẩn hoá: thường, không dấu, gọn khoảng trắng) → mã.
const CODES: [(&str, &str); 5] = [
    ("bac mieng phu quy 999 1 luong", "pq-mieng-1l"),
    ("bac thoi phu quy 999 10 luong, 5 luong", "pq-thoi-5-10l"),
    ("dong bac my nghe phu quy 999", "pq-my-nghe"),
    ("bac thoi phu quy 999 1kilo", "pq-thoi-1kg"),
    ("bac 999 (mieng-thanh-thoi)", "bac-999-khac"),
];

pub const WORLD_CODE: &str = "the-gioi";

pub struct GiaBac;

impl Source for GiaBac {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }

    fn name(&self) -> &'static str {
        "giabac.vn (Phú Quý)"
    }

    fn url(&self) -> String {
        std::env::var("GIABAC_PAGE_URL")
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn fetch(&self, http: &ureq::Agent) -> Result<Vec<Quote>> {
        let table_url = env_required("GIABAC_TABLE_URL")?;
        let world_url = env_required("GIABAC_WORLD_URL")?;

        let html = http
            .get(&table_url)
            .call()
            .context("gọi bảng giá giabac.vn thất bại")?
            .into_string()
            .context("bảng giá giabac.vn không đọc được")?;
        let mut quotes = parse_table(&html)?;

        let world: World = http
            .get(&world_url)
            .call()
            .context("gọi giá thế giới giabac.vn thất bại")?
            .into_json()
            .context("giá thế giới giabac.vn không phải JSON")?;
        quotes.push(world.into_quote()?);
        Ok(quotes)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct World {
    success: bool,
    world_silver_price_text: Option<String>,
}

impl World {
    fn into_quote(self) -> Result<Quote> {
        if !self.success {
            bail!("giá thế giới giabac.vn trả success=false");
        }
        let text = self.world_silver_price_text.unwrap_or_default();
        let price: f64 = text
            .replace(',', "")
            .trim()
            .parse()
            .with_context(|| format!("giá thế giới giabac.vn không phải số: {text:?}"))?;
        Ok(Quote {
            source: SOURCE_ID.into(),
            code: WORLD_CODE.into(),
            name: "Giá bạc thế giới".into(),
            category: "world".into(),
            buy: Some(price),
            sell: Some(price),
            unit: "USD/oz".into(),
            updated_at: None,
        })
    }
}

fn parse_table(html: &str) -> Result<Vec<Quote>> {
    let doc = Html::parse_fragment(html);
    let sel = |s: &str| Selector::parse(s).expect("selector hợp lệ");
    let (row_sel, cell_sel, unit_sel, title_sel) =
        (sel("tbody tr"), sel("td"), sel(".unit-inline"), sel("p"));

    let updated_at = doc
        .select(&title_sel)
        .next()
        .and_then(|p| parse_updated(&text_of(p)));

    let mut out = Vec::new();
    for row in doc.select(&row_sel) {
        let cells: Vec<ElementRef> = row.select(&cell_sel).collect();
        // Dòng tiêu đề nhóm ("BẠC THƯƠNG HIỆU PHÚ QUÝ") chỉ có 1 ô colspan=4.
        let [name_cell, unit_cell, buy_cell, sell_cell] = cells.as_slice() else {
            continue;
        };
        // Ô tên có chèn <span class="unit-inline"> cho mobile: bỏ phần đó.
        let unit_inline: String = name_cell.select(&unit_sel).map(text_of).collect();
        let name = text_of(*name_cell)
            .replace(&unit_inline, "")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let unit_raw = text_of(*unit_cell);
        let per = unit_raw
            .split('/')
            .nth(1)
            .map(|u| u.trim().to_lowercase())
            .unwrap_or_default();
        out.push(Quote {
            source: SOURCE_ID.into(),
            code: code_for(&name),
            name,
            category: "silver".into(),
            buy: parse_vnd(&text_of(*buy_cell)).map(|v| v / 1000.0),
            sell: parse_vnd(&text_of(*sell_cell)).map(|v| v / 1000.0),
            unit: if per.is_empty() {
                "nghìn VNĐ".into()
            } else {
                format!("nghìn VNĐ/{per}")
            },
            updated_at: updated_at.clone(),
        });
    }
    if out.is_empty() {
        bail!("không đọc được dòng giá nào trong bảng giabac.vn (có thể trang đã đổi giao diện)");
    }
    Ok(out)
}

fn text_of(el: ElementRef) -> String {
    el.text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalize(name: &str) -> String {
    deunicode::deunicode(name)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn code_for(name: &str) -> String {
    let n = normalize(name);
    if let Some((_, code)) = CODES.iter().find(|(k, _)| *k == n) {
        return (*code).to_string();
    }
    let slug: String = n
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    slug.split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// "1,536,000" → 1536000.0; "_" hoặc rỗng → None.
fn parse_vnd(s: &str) -> Option<f64> {
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// "... cập nhật 10:47 14/12/2026" (giờ VN) → "2026-12-14T03:47:00Z".
fn parse_updated(text: &str) -> Option<String> {
    let tail: Vec<&str> = text.split_whitespace().rev().take(2).collect();
    let [date, time] = tail.as_slice() else {
        return None;
    };
    let local = NaiveDateTime::parse_from_str(&format!("{time} {date}"), "%H:%M %d/%m/%Y").ok()?;
    let utc = local - chrono::Duration::hours(7);
    Some(utc.and_utc().to_rfc3339_opts(SecondsFormat::Secs, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_price_table() {
        let quotes = parse_table(include_str!("fixtures/giabac_table.html")).unwrap();
        let get = |code: &str| {
            quotes
                .iter()
                .find(|q| q.code == code)
                .unwrap_or_else(|| panic!("thiếu {code}"))
        };

        let q = get("pq-mieng-1l");
        assert_eq!(q.name, "Bạc miếng Phú Quý 999 1 lượng");
        assert_eq!(q.buy, Some(1538.0));
        assert_eq!(q.sell, Some(1586.0));
        assert_eq!(q.unit, "nghìn VNĐ/lượng");
        assert_eq!(q.updated_at.as_deref(), Some("2026-12-14T04:18:00Z"));

        assert_eq!(get("pq-thoi-5-10l").sell, Some(1586.0));
        assert_eq!(get("pq-thoi-1kg").unit, "nghìn VNĐ/kg");
        let other = get("bac-999-khac");
        assert_eq!(other.buy, Some(1301.07));
        assert_eq!(other.sell, None, "\"_\" = không có giá");
        assert_eq!(quotes.len(), 5);
    }

    #[test]
    fn unknown_product_gets_slug_code() {
        assert_eq!(
            code_for("Bạc thỏi Phú Quý 999 2 Kilo"),
            "bac-thoi-phu-quy-999-2-kilo"
        );
    }

    #[test]
    fn empty_table_is_an_error() {
        assert!(parse_table("<table><tbody></tbody></table>").is_err());
    }

    #[test]
    fn parses_world_price() {
        let w: World = serde_json::from_str(
            r#"{"success":true,"worldSilverPriceText":"43.35","warning":null}"#,
        )
        .unwrap();
        let q = w.into_quote().unwrap();
        assert_eq!(
            (q.code.as_str(), q.buy, q.unit.as_str()),
            (WORLD_CODE, Some(43.35), "USD/oz")
        );
        let bad: World = serde_json::from_str(r#"{"success":false}"#).unwrap();
        assert!(bad.into_quote().is_err());
    }
}
