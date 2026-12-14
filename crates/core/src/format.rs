/// Định dạng giá kiểu Việt Nam: 1613 → "1.613", 43.518474 → "43,52".
pub fn price(v: f64) -> String {
    let neg = v < 0.0;
    let v = v.abs();
    let cents = (v * 100.0).round() as u64;
    let (int, frac) = (cents / 100, cents % 100);
    let digits = int.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    if frac != 0 {
        out.push_str(&format!(",{frac:02}"));
    }
    if neg { format!("-{out}") } else { out }
}

pub fn opt_price(v: Option<f64>) -> String {
    v.map(price).unwrap_or_else(|| "—".into())
}

/// Số để điền sẵn vào ô nhập: 1600.0 → "1600", 43.5 → "43.5".
pub fn plain(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// Đọc giá người dùng gõ. Rỗng → `Ok(None)`.
/// Chấp nhận "1600", "1.600" (dấu chấm ngăn nghìn), "1.600,5", "43,52", "43.52".
pub fn parse_price(input: &str) -> Result<Option<f64>, String> {
    let s: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() {
        return Ok(None);
    }
    let normalized = if s.contains(',') {
        s.replace('.', "").replace(',', ".")
    } else if is_thousands_grouped(&s) {
        s.replace('.', "")
    } else {
        s
    };
    match normalized.parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 => Ok(Some(v)),
        _ => Err(format!("\"{input}\" không phải số hợp lệ")),
    }
}

/// "1.600" hoặc "1.234.567": nhóm 3 chữ số ngăn bằng dấu chấm.
fn is_thousands_grouped(s: &str) -> bool {
    let mut parts = s.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    let rest: Vec<&str> = parts.collect();
    !rest.is_empty()
        && (1..=3).contains(&first.len())
        && first.chars().all(|c| c.is_ascii_digit())
        && rest
            .iter()
            .all(|p| p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_user_input() {
        assert_eq!(parse_price(""), Ok(None));
        assert_eq!(parse_price("  "), Ok(None));
        assert_eq!(parse_price("1600"), Ok(Some(1600.0)));
        assert_eq!(parse_price("1.600"), Ok(Some(1600.0)));
        assert_eq!(parse_price("1.234.567"), Ok(Some(1234567.0)));
        assert_eq!(parse_price("1.600,5"), Ok(Some(1600.5)));
        assert_eq!(parse_price("43,52"), Ok(Some(43.52)));
        assert_eq!(parse_price("43.52"), Ok(Some(43.52)));
        assert_eq!(parse_price("1 600"), Ok(Some(1600.0)));
        assert!(parse_price("abc").is_err());
        assert!(parse_price("-5").is_err());
        assert_eq!(plain(1600.0), "1600");
        assert_eq!(plain(43.5), "43.5");
    }

    #[test]
    fn formats_vietnamese_style() {
        assert_eq!(price(1613.0), "1.613");
        assert_eq!(price(13200.0), "13.200");
        assert_eq!(price(1234567.0), "1.234.567");
        assert_eq!(price(43.518474), "43,52");
        assert_eq!(price(999.0), "999");
        assert_eq!(price(0.5), "0,50");
        assert_eq!(opt_price(None), "—");
    }
}
