//! Đánh giá ngưỡng. Mỗi quy tắc (vd. "doji:14:sell_below") chỉ báo MỘT lần khi
//! giá chạm ngưỡng, rồi chờ giá quay lại (cách ngưỡng ≥ rearm_margin) mới sẵn
//! sàng báo lần sau. Đổi giá trị ngưỡng trên dashboard thì quy tắc được reset.
//!
//! Biên độ (`step`): báo mỗi khi giá mua hoặc bán đổi ≥ step so với mốc của lần báo
//! trước; lần đầu (hoặc khi đổi step) chỉ ghi mốc, không báo.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use pricewatch_core::config::{Alerts, WatchItem};
use pricewatch_core::model::Quote;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dir {
    Above,
    Below,
}

#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub name: &'static str,
    pub side: Side,
    pub dir: Dir,
    pub threshold: f64,
}

impl Rule {
    pub fn hit(&self, price: f64) -> bool {
        match self.dir {
            Dir::Above => price >= self.threshold,
            Dir::Below => price <= self.threshold,
        }
    }

    pub fn rearmed(&self, price: f64, margin: f64) -> bool {
        let margin = margin.max(0.0);
        match self.dir {
            Dir::Above => price < self.threshold - margin,
            Dir::Below => price > self.threshold + margin,
        }
    }
}

pub fn rules(a: &Alerts) -> Vec<Rule> {
    [
        ("buy_above", Side::Buy, Dir::Above, a.buy_above),
        ("buy_below", Side::Buy, Dir::Below, a.buy_below),
        ("sell_above", Side::Sell, Dir::Above, a.sell_above),
        ("sell_below", Side::Sell, Dir::Below, a.sell_below),
    ]
    .into_iter()
    .filter_map(|(name, side, dir, t)| {
        t.filter(|v| v.is_finite()).map(|threshold| Rule {
            name,
            side,
            dir,
            threshold,
        })
    })
    .collect()
}

/// `data/state.json`
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct State {
    #[serde(default)]
    pub rules: BTreeMap<String, RuleState>,
    #[serde(default)]
    pub sources: BTreeMap<String, SourceState>,
    /// Mốc giá của biên độ, theo mã (vd. "doji:14").
    #[serde(default)]
    pub steps: BTreeMap<String, StepState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StepState {
    pub step: f64,
    pub buy: Option<f64>,
    pub sell: Option<f64>,
    #[serde(default)]
    pub last_notified: Option<String>,
}

/// Giá đã đi quá biên độ. Gọi `State::mark_step_sent` khi gửi thành công.
#[derive(Debug, Clone, PartialEq)]
pub struct StepMove {
    pub key: String,
    pub step: f64,
    pub from_buy: Option<f64>,
    pub from_sell: Option<f64>,
    pub buy: Option<f64>,
    pub sell: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RuleState {
    pub threshold: f64,
    pub triggered: bool,
    #[serde(default)]
    pub last_notified: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SourceState {
    pub consecutive_failures: u32,
    /// Đã gửi cảnh báo "nguồn lỗi" chưa (để báo phục hồi khi nguồn chạy lại).
    pub alerted: bool,
    #[serde(default)]
    pub last_error: Option<String>,
}

/// Một cảnh báo cần gửi. Gọi `State::mark_sent` khi gửi thành công.
#[derive(Debug, Clone)]
pub struct Firing {
    pub state_key: String,
    pub rule: Rule,
    pub price: f64,
}

impl State {
    /// Cập nhật trạng thái theo giá mới và trả về các quy tắc vừa chạm ngưỡng.
    /// Quy tắc chưa được `mark_sent` sẽ được thử lại ở lần chạy sau.
    pub fn evaluate(&mut self, item: &WatchItem, quote: &Quote) -> Vec<Firing> {
        let mut out = Vec::new();
        for rule in rules(&item.alerts) {
            let price = match rule.side {
                Side::Buy => quote.buy,
                Side::Sell => quote.sell,
            };
            let Some(price) = price else { continue };
            let state_key = format!("{}:{}", item.key(), rule.name);
            let st = self.rules.entry(state_key.clone()).or_insert(RuleState {
                threshold: rule.threshold,
                triggered: false,
                last_notified: None,
            });
            if st.threshold != rule.threshold {
                st.threshold = rule.threshold;
                st.triggered = false;
            }
            if st.triggered {
                if rule.rearmed(price, item.rearm_margin) {
                    st.triggered = false;
                }
                continue;
            }
            if rule.hit(price) {
                out.push(Firing {
                    state_key,
                    rule,
                    price,
                });
            }
        }
        out
    }

    /// Biên độ: `Some` khi giá mua hoặc bán đã đổi ≥ step so với mốc.
    pub fn evaluate_step(&mut self, item: &WatchItem, quote: &Quote) -> Option<StepMove> {
        let step = item.step.filter(|s| s.is_finite() && *s > 0.0)?;
        let key = item.key();
        let st = self.steps.entry(key.clone()).or_insert(StepState {
            step,
            buy: None,
            sell: None,
            last_notified: None,
        });
        if st.step != step {
            // Đổi biên độ: ghi lại mốc từ giá hiện tại.
            st.step = step;
            st.buy = None;
            st.sell = None;
        }
        let moved = |base: Option<f64>, now: Option<f64>| matches!((base, now), (Some(b), Some(n)) if (n - b).abs() >= step - 1e-9);
        if moved(st.buy, quote.buy) || moved(st.sell, quote.sell) {
            return Some(StepMove {
                key,
                step,
                from_buy: st.buy,
                from_sell: st.sell,
                buy: quote.buy,
                sell: quote.sell,
            });
        }
        // Chưa có mốc (lần đầu, hoặc nguồn mới có giá): lấy giá hiện tại làm mốc.
        if st.buy.is_none() {
            st.buy = quote.buy;
        }
        if st.sell.is_none() {
            st.sell = quote.sell;
        }
        None
    }

    pub fn mark_step_sent(&mut self, m: &StepMove, at: &str) {
        if let Some(st) = self.steps.get_mut(&m.key) {
            st.buy = m.buy.or(st.buy);
            st.sell = m.sell.or(st.sell);
            st.last_notified = Some(at.to_string());
        }
    }

    pub fn mark_sent(&mut self, firing: &Firing, at: &str) {
        if let Some(st) = self.rules.get_mut(&firing.state_key) {
            st.triggered = true;
            st.last_notified = Some(at.to_string());
        }
    }

    /// Xoá trạng thái của các quy tắc không còn trong watchlist.
    pub fn prune(&mut self, items: &[WatchItem]) {
        let live: Vec<String> = items
            .iter()
            .flat_map(|i| {
                rules(&i.alerts)
                    .into_iter()
                    .map(move |r| format!("{}:{}", i.key(), r.name))
            })
            .collect();
        self.rules.retain(|k, _| live.contains(k));
        let stepped: Vec<String> = items
            .iter()
            .filter(|i| i.step.is_some_and(|s| s.is_finite() && s > 0.0))
            .map(|i| i.key())
            .collect();
        self.steps.retain(|k, _| stepped.contains(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(alerts: Alerts, margin: f64) -> WatchItem {
        WatchItem {
            source: "doji".into(),
            code: "14".into(),
            label: None,
            alerts,
            rearm_margin: margin,
            actions: true,
            step: None,
        }
    }

    fn quote(buy: f64, sell: f64) -> Quote {
        Quote {
            source: "doji".into(),
            code: "14".into(),
            name: "BẠC".into(),
            category: "silver".into(),
            buy: Some(buy),
            sell: Some(sell),
            unit: "nghìn VNĐ".into(),
            updated_at: None,
        }
    }

    fn run(state: &mut State, it: &WatchItem, q: &Quote) -> usize {
        let fired = state.evaluate(it, q);
        for f in &fired {
            state.mark_sent(f, "t");
        }
        fired.len()
    }

    #[test]
    fn fires_once_then_rearms_after_margin() {
        let it = item(
            Alerts {
                sell_below: Some(1600.0),
                ..Default::default()
            },
            10.0,
        );
        let mut s = State::default();
        assert_eq!(run(&mut s, &it, &quote(1550.0, 1650.0)), 0, "chưa chạm");
        assert_eq!(
            run(&mut s, &it, &quote(1500.0, 1600.0)),
            1,
            "chạm ngưỡng (<=)"
        );
        assert_eq!(
            run(&mut s, &it, &quote(1500.0, 1590.0)),
            0,
            "đã báo, không báo lại"
        );
        assert_eq!(
            run(&mut s, &it, &quote(1500.0, 1605.0)),
            0,
            "quay lại nhưng chưa qua margin"
        );
        assert_eq!(
            run(&mut s, &it, &quote(1500.0, 1599.0)),
            0,
            "vẫn đang triggered"
        );
        assert_eq!(
            run(&mut s, &it, &quote(1500.0, 1611.0)),
            0,
            "qua margin: re-arm, không báo"
        );
        assert_eq!(
            run(&mut s, &it, &quote(1500.0, 1600.0)),
            1,
            "chạm lại thì báo lại"
        );
    }

    #[test]
    fn unsent_firing_is_retried() {
        let it = item(
            Alerts {
                buy_above: Some(1700.0),
                ..Default::default()
            },
            0.0,
        );
        let mut s = State::default();
        assert_eq!(s.evaluate(&it, &quote(1700.0, 1800.0)).len(), 1);
        // không mark_sent (gửi lỗi) => lần sau vẫn báo
        assert_eq!(s.evaluate(&it, &quote(1710.0, 1800.0)).len(), 1);
    }

    #[test]
    fn changing_threshold_resets_rule() {
        let mut it = item(
            Alerts {
                buy_above: Some(1700.0),
                ..Default::default()
            },
            0.0,
        );
        let mut s = State::default();
        assert_eq!(run(&mut s, &it, &quote(1720.0, 1800.0)), 1);
        it.alerts.buy_above = Some(1710.0);
        assert_eq!(run(&mut s, &it, &quote(1720.0, 1800.0)), 1);
    }

    #[test]
    fn prune_drops_removed_rules() {
        let it = item(
            Alerts {
                buy_above: Some(1.0),
                sell_below: Some(2.0),
                ..Default::default()
            },
            0.0,
        );
        let mut s = State::default();
        run(&mut s, &it, &quote(5.0, 1.0));
        assert_eq!(s.rules.len(), 2);
        let it2 = item(
            Alerts {
                buy_above: Some(1.0),
                ..Default::default()
            },
            0.0,
        );
        s.prune(&[it2]);
        assert_eq!(s.rules.keys().collect::<Vec<_>>(), ["doji:14:buy_above"]);
    }

    #[test]
    fn step_sets_baseline_then_fires_on_move_both_ways() {
        let mut it = item(Alerts::default(), 0.0);
        it.step = Some(50.0);
        let mut st = State::default();
        // Lần đầu: chỉ ghi mốc.
        assert!(st.evaluate_step(&it, &quote(1587.0, 1657.0)).is_none());
        assert!(st.evaluate_step(&it, &quote(1630.0, 1700.0)).is_none());
        // Mua +50 so với mốc 1587.
        let m = st.evaluate_step(&it, &quote(1637.0, 1706.0)).unwrap();
        assert_eq!((m.from_buy, m.buy), (Some(1587.0), Some(1637.0)));
        // Chưa gửi được: lần sau vẫn báo.
        assert!(st.evaluate_step(&it, &quote(1640.0, 1710.0)).is_some());
        st.mark_step_sent(&m, "t");
        assert!(st.evaluate_step(&it, &quote(1600.0, 1670.0)).is_none());
        // Bán −50 so với mốc mới 1706.
        assert!(st.evaluate_step(&it, &quote(1590.0, 1656.0)).is_some());
        // Đổi biên độ: ghi lại mốc, không báo.
        it.step = Some(100.0);
        assert!(st.evaluate_step(&it, &quote(1400.0, 1450.0)).is_none());
        // Tắt biên độ: prune xoá trạng thái.
        it.step = None;
        st.prune(std::slice::from_ref(&it));
        assert!(st.steps.is_empty());
    }
}
