mod alerts;
mod notify;
mod sources;
mod store;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{FixedOffset, SecondsFormat, Utc};
use pricewatch_core::config::{WatchItem, Watchlist};
use pricewatch_core::data::{HistoryPoint, Latest, SourceStatus};
use pricewatch_core::model::{Quote, history_file};
use pricewatch_core::{HISTORY_DIR, LATEST_PATH, STATE_PATH, WATCHLIST_PATH, format};

use alerts::{Dir, Firing, Side, State, StepMove};
use notify::Notifier;

/// Báo "nguồn lỗi" sau chừng này lần lấy giá thất bại liên tiếp (10 phút/lần → 30 phút).
const FAIL_ALERT_AFTER: u32 = 3;

const HELP: &str = "\
pricewatch: theo dõi giá, cảnh báo Telegram khi chạm ngưỡng

Cách dùng:
  pricewatch check [--dry-run] [--actions-only] [--root DIR]
      Lấy giá mọi nguồn, ghi data/latest.json, lịch sử các mã trong
      config/watchlist.json, gửi cảnh báo khi chạm ngưỡng.
      --dry-run: không ghi file, không gửi Telegram (chỉ in ra).
      --actions-only: chỉ các mã có `actions: true` (và chỉ gọi nguồn của chúng);
      dùng trên GitHub Actions.
  pricewatch snapshot [--root DIR]
      Chỉ lấy giá mới nhất vào data/latest.json cho dashboard trên máy.
      Không ghi lịch sử/trạng thái (GitHub Actions lo phần đó), không gửi tin,
      nên `git pull` không bị conflict.
  pricewatch list [SOURCE]
      In bảng giá hiện tại của một nguồn (vd. doji) để tìm mã cần theo dõi.
  pricewatch notify-test [TIN NHẮN]
      Gửi thử một tin Telegram.
  pricewatch telegram-chat-id
      In chat id của những ai vừa nhắn cho bot (để điền TELEGRAM_CHAT_ID).

Cấu hình đọc từ .env (xem .env.example) hoặc biến môi trường.";

fn main() {
    // Khi chạy trên máy: đọc .env (tìm từ thư mục hiện tại trở lên). Biến đã có sẵn
    // trong môi trường (vd. Secrets trên GitHub Actions) được ưu tiên.
    let _ = dotenvy::dotenv();
    if let Err(e) = run() {
        eprintln!("lỗi: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut root = PathBuf::from(".");
    let mut dry_run = false;
    let mut actions_only = false;
    let mut args = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--root" => root = it.next().context("--root cần một đường dẫn")?.into(),
            "--dry-run" => dry_run = true,
            "--actions-only" => actions_only = true,
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            _ => args.push(a),
        }
    }
    match args.first().map(String::as_str) {
        Some("check") => check(&root, dry_run, actions_only),
        Some("snapshot") => snapshot(&root),
        Some("telegram-chat-id") => notify::print_chat_ids(&sources::http_agent()),
        Some("list") => list(args.get(1).map(String::as_str)),
        Some("notify-test") => {
            let text = match args[1..].join(" ") {
                t if t.trim().is_empty() => {
                    "✅ Price Watch: tin nhắn thử, Telegram đã hoạt động.".to_string()
                }
                t => t,
            };
            let notifier = Notifier::from_env();
            if !notifier.send(&sources::http_agent(), &text)? {
                bail!("chưa gửi Telegram: {}", notifier.describe());
            }
            println!("Đã gửi qua {}", notifier.describe());
            Ok(())
        }
        _ => {
            println!("{HELP}");
            bail!("thiếu lệnh")
        }
    }
}

fn check(root: &Path, dry_run: bool, actions_only: bool) -> Result<()> {
    let http = sources::http_agent();
    let notifier = if dry_run {
        Notifier::Console
    } else {
        Notifier::from_env()
    };
    let mut watch: Watchlist = store::read_json(&root.join(WATCHLIST_PATH))?;
    if actions_only {
        watch.items.retain(|i| i.actions);
    }
    let mut state: State = store::read_json(&root.join(STATE_PATH))?;
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    let dashboard_url = std::env::var("DASHBOARD_URL")
        .ok()
        .filter(|u| !u.trim().is_empty());
    let mut send_failures = 0u32;
    let mut send = |text: &str| -> bool {
        let text = match &dashboard_url {
            Some(u) => format!("{text}\n{u}"),
            None => text.to_string(),
        };
        match notifier.send(&http, &text) {
            Ok(delivered) => delivered,
            Err(e) => {
                eprintln!("  ! gửi thông báo lỗi: {e:#}");
                send_failures += 1;
                false
            }
        }
    };

    println!("Kiểm tra lúc {now}; thông báo qua {}", notifier.describe());
    if actions_only {
        let keys: Vec<String> = watch.items.iter().map(|i| i.key()).collect();
        println!(
            "  --actions-only: {}",
            if keys.is_empty() {
                "không có mã nào".into()
            } else {
                keys.join(", ")
            }
        );
    }
    let mut latest = Latest {
        checked_at: now.clone(),
        ..Default::default()
    };
    let mut source_names = HashMap::new();

    for src in sources::all() {
        source_names.insert(src.id(), src.name());
        if actions_only && !watch.items.iter().any(|i| i.source == src.id()) {
            // Không mã nào của nguồn này chạy trên Actions: không gọi, quên trạng thái lỗi cũ.
            state.sources.remove(src.id());
            continue;
        }
        let st = state.sources.entry(src.id().to_string()).or_default();
        let mut status = SourceStatus {
            id: src.id().into(),
            name: src.name().into(),
            url: src.url(),
            ok: true,
            error: None,
        };
        match src.fetch(&http) {
            Ok(quotes) => {
                println!("  {}: {} mã", src.name(), quotes.len());
                if st.alerted {
                    let ok = send(&format!("✅ {}: đã lấy được giá trở lại.", src.name()));
                    st.alerted = !ok;
                }
                st.consecutive_failures = 0;
                st.last_error = None;
                latest.quotes.extend(quotes);
            }
            Err(e) => {
                let msg = format!("{e:#}");
                eprintln!("  ! {}: {msg}", src.name());
                st.consecutive_failures += 1;
                st.last_error = Some(msg.clone());
                if st.consecutive_failures >= FAIL_ALERT_AFTER && !st.alerted {
                    st.alerted = send(&format!(
                        "⚠️ {}: không lấy được giá {} lần liên tiếp.\n{msg}",
                        src.name(),
                        st.consecutive_failures
                    ));
                }
                status.ok = false;
                status.error = Some(msg);
            }
        }
        latest.sources.push(status);
    }

    let by_key: HashMap<String, &Quote> = latest.quotes.iter().map(|q| (q.key(), q)).collect();
    for item in &watch.items {
        let Some(quote) = by_key.get(&item.key()) else {
            let source_ok = latest.sources.iter().any(|s| s.id == item.source && s.ok);
            if source_ok {
                eprintln!(
                    "  ! không thấy mã {} trong nguồn {}",
                    item.code, item.source
                );
            }
            continue;
        };
        record_history(root, quote, &now, dry_run)?;
        for firing in state.evaluate(item, quote) {
            let source_name = source_names
                .get(item.source.as_str())
                .copied()
                .unwrap_or(&item.source);
            let text = alert_text(item, quote, source_name, &firing);
            if send(&text) {
                state.mark_sent(&firing, &now);
            }
        }
        if let Some(m) = state.evaluate_step(item, quote) {
            let source_name = source_names
                .get(item.source.as_str())
                .copied()
                .unwrap_or(&item.source);
            if send(&step_text(item, quote, source_name, &m)) {
                state.mark_step_sent(&m, &now);
            }
        }
    }
    state.prune(&watch.items);

    if dry_run {
        println!("(dry-run: không ghi file)");
    } else {
        store::write_json(&root.join(LATEST_PATH), &latest)?;
        if store::write_json(&root.join(STATE_PATH), &state)? {
            println!("  cập nhật {STATE_PATH}");
        }
    }
    if send_failures > 0 {
        bail!("{send_failures} thông báo gửi không thành công (sẽ thử lại lần sau)");
    }
    Ok(())
}

/// Thêm điểm vào lịch sử nếu giá khác điểm cuối.
fn record_history(root: &Path, q: &Quote, now: &str, dry_run: bool) -> Result<()> {
    let path = root
        .join(HISTORY_DIR)
        .join(history_file(&q.source, &q.code));
    let mut hist: Vec<HistoryPoint> = store::read_json(&path)?;
    if hist
        .last()
        .is_some_and(|p| p.buy == q.buy && p.sell == q.sell)
    {
        return Ok(());
    }
    println!(
        "  {} {}: mua {} / bán {}",
        q.key(),
        q.name,
        format::opt_price(q.buy),
        format::opt_price(q.sell)
    );
    hist.push(HistoryPoint {
        t: now.to_string(),
        buy: q.buy,
        sell: q.sell,
    });
    if !dry_run {
        store::write_json(&path, &hist)?;
    }
    Ok(())
}

fn alert_text(item: &WatchItem, q: &Quote, source_name: &str, f: &Firing) -> String {
    let side = match f.rule.side {
        Side::Buy => "mua vào",
        Side::Sell => "bán ra",
    };
    let (arrow, op) = match f.rule.dir {
        Dir::Above => ("📈", "≥"),
        Dir::Below => ("📉", "≤"),
    };
    let name = item
        .label
        .as_deref()
        .filter(|l| !l.trim().is_empty())
        .unwrap_or(&q.name);
    let vn = FixedOffset::east_opt(7 * 3600).expect("UTC+7 hợp lệ");
    let at = Utc::now().with_timezone(&vn).format("%H:%M %d/%m/%Y");
    format!(
        "{arrow} {name} ({source_name})\nGiá {side}: {} {} {op} ngưỡng {}\nLúc {at} (giờ VN)",
        format::price(f.price),
        q.unit,
        format::price(f.rule.threshold),
    )
}

fn step_text(item: &WatchItem, q: &Quote, source_name: &str, m: &StepMove) -> String {
    let name = item
        .label
        .as_deref()
        .filter(|l| !l.trim().is_empty())
        .unwrap_or(&q.name);
    let line = |label: &str, from: Option<f64>, to: Option<f64>| match (from, to) {
        (Some(f), Some(t)) => {
            let d = t - f;
            let sign = if d >= 0.0 { "+" } else { "−" };
            format!(
                "\n{label}: {} → {} ({sign}{})",
                format::price(f),
                format::price(t),
                format::price(d.abs())
            )
        }
        (_, Some(t)) => format!("\n{label}: {}", format::price(t)),
        _ => String::new(),
    };
    let delta = |f: Option<f64>, t: Option<f64>| f.zip(t).map(|(f, t)| t - f).unwrap_or(0.0);
    let (db, ds) = (delta(m.from_buy, m.buy), delta(m.from_sell, m.sell));
    let main = if db.abs() >= ds.abs() { db } else { ds };
    let arrow = if main >= 0.0 { "📈" } else { "📉" };
    let vn = FixedOffset::east_opt(7 * 3600).expect("UTC+7 hợp lệ");
    let at = Utc::now().with_timezone(&vn).format("%H:%M %d/%m/%Y");
    format!(
        "{arrow} {name} ({source_name})\nGiá đổi ≥ {} {} so với lần báo trước{}{}\nLúc {at} (giờ VN)",
        format::price(m.step),
        q.unit,
        line("Mua vào", m.from_buy, m.buy),
        line("Bán ra", m.from_sell, m.sell),
    )
}

/// Chỉ ghi data/latest.json (không commit) cho dashboard chạy trên máy.
fn snapshot(root: &Path) -> Result<()> {
    let http = sources::http_agent();
    let mut latest = Latest {
        checked_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        ..Default::default()
    };
    for src in sources::all() {
        let mut status = SourceStatus {
            id: src.id().into(),
            name: src.name().into(),
            url: src.url(),
            ok: true,
            error: None,
        };
        match src.fetch(&http) {
            Ok(quotes) => {
                println!("  {}: {} mã", src.name(), quotes.len());
                latest.quotes.extend(quotes);
            }
            Err(e) => {
                eprintln!("  ! {}: {e:#}", src.name());
                status.ok = false;
                status.error = Some(format!("{e:#}"));
            }
        }
        latest.sources.push(status);
    }
    store::write_json(&root.join(LATEST_PATH), &latest)?;
    println!("Đã ghi {LATEST_PATH}");
    Ok(())
}

fn list(source: Option<&str>) -> Result<()> {
    let http = sources::http_agent();
    let all = sources::all();
    let picked: Vec<_> = all
        .iter()
        .filter(|s| source.is_none_or(|id| s.id() == id))
        .collect();
    if picked.is_empty() {
        let ids: Vec<_> = all.iter().map(|s| s.id()).collect();
        bail!(
            "không có nguồn {:?}; có: {}",
            source.unwrap_or_default(),
            ids.join(", ")
        );
    }
    for src in picked {
        println!("== {} ({}) {}", src.name(), src.id(), src.url());
        for q in src.fetch(&http)? {
            println!(
                "{:>6}  {:<8} {:<40} mua {:>10}  bán {:>10}  {}",
                q.code,
                q.category,
                q.name,
                format::opt_price(q.buy),
                format::opt_price(q.sell),
                q.unit
            );
        }
    }
    Ok(())
}
