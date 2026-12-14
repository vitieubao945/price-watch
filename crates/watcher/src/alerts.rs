//! Đánh giá ngưỡng. Mỗi quy tắc (vd. "doji:14:sell_below") báo khi giá chạm ngưỡng,
//! rồi chờ giá quay lại (cách ngưỡng ≥ rearm_margin) mới sẵn sàng báo lần sau.
//! Đổi giá trị ngưỡng trên dashboard thì quy tắc được reset.
//!
//! Bước lặp (`repeat_step`): khi đã chạm ngưỡng mà giá tiếp tục đi xa thêm ≥ bước
//! (theo chiều của ngưỡng) so với giá của lần báo trước thì báo tiếp.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use pricewatch_core::config::WatchItem;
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
    /// Bước lặp sau khi đã chạm ngưỡng; `None` = chỉ báo một lần.
    pub repeat: Option<f64>,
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

    /// Giá đã đi xa thêm ≥ bước lặp so với giá lần báo trước (theo chiều ngưỡng)?
    pub fn moved_on(&self, price: f64, last: f64) -> bool {
        let Some(step) = self.repeat else {
            return false;
        };
        let eps = 1e-9;
        match self.dir {
            Dir::Above => price >= last + step - eps,
            Dir::Below => price <= last - step + eps,
        }
    }
}

pub fn rules(item: &WatchItem) -> Vec<Rule> {
    let (a, r) = (&item.alerts, &item.repeat_step);
    [
        ("buy_above", Side::Buy, Dir::Above, a.buy_above, r.buy_above),
        ("buy_below", Side::Buy, Dir::Below, a.buy_below, r.buy_below),
        (
            "sell_above",
            Side::Sell,
            Dir::Above,
            a.sell_above,
            r.sell_above,
        ),
        (
            "sell_below",
            Side::Sell,
            Dir::Below,
            a.sell_below,
            r.sell_below,
        ),
    ]
    .into_iter()
    .filter_map(|(name, side, dir, t, repeat)| {
        t.filter(|v| v.is_finite()).map(|threshold| Rule {
            name,
            side,
            dir,
            threshold,
            repeat: repeat.filter(|s| s.is_finite() && *s > 0.0),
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
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RuleState {
    pub threshold: f64,
    pub triggered: bool,
    #[serde(default)]
    pub last_notified: Option<String>,
    /// Giá lúc báo gần nhất (mốc cho bước lặp).
    #[serde(default)]
    pub last_price: Option<f64>,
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
    /// Báo lặp: giá của lần báo trước. `None` = lần đầu chạm ngưỡng.
    pub prev: Option<f64>,
}

impl State {
    /// Cập nhật trạng thái theo giá mới và trả về các cảnh báo cần gửi.
    /// Cảnh báo chưa được `mark_sent` sẽ được thử lại ở lần chạy sau.
    pub fn evaluate(&mut self, item: &WatchItem, quote: &Quote) -> Vec<Firing> {
        let mut out = Vec::new();
        for rule in rules(item) {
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
                last_price: None,
            });
            if st.threshold != rule.threshold {
                st.threshold = rule.threshold;
                st.triggered = false;
                st.last_price = None;
            }
            if st.triggered {
                if rule.rearmed(price, item.rearm_margin) {
                    st.triggered = false;
                    st.last_price = None;
                } else if let Some(last) = st.last_price.filter(|l| rule.moved_on(price, *l)) {
                    out.push(Firing {
                        state_key,
                        rule,
                        price,
                        prev: Some(last),
                    });
                }
                continue;
            }
            if rule.hit(price) {
                out.push(Firing {
                    state_key,
                    rule,
                    price,
                    prev: None,
                });
            }
        }
        out
    }

    pub fn mark_sent(&mut self, firing: &Firing, at: &str) {
        if let Some(st) = self.rules.get_mut(&firing.state_key) {
            st.triggered = true;
            st.last_price = Some(firing.price);
            st.last_notified = Some(at.to_string());
        }
    }

    /// Xoá trạng thái của các quy tắc không còn trong watchlist.
    pub fn prune(&mut self, items: &[WatchItem]) {
        let live: Vec<String> = items
            .iter()
            .flat_map(|i| {
                rules(i)
                    .into_iter()
                    .map(move |r| format!("{}:{}", i.key(), r.name))
            })
            .collect();
        self.rules.retain(|k, _| live.contains(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pricewatch_core::config::Alerts;

    fn item(alerts: Alerts, margin: f64) -> WatchItem {
        WatchItem {
            source: "doji".into(),
            code: "14".into(),
            label: None,
            alerts,
            repeat_step: Alerts::default(),
            rearm_margin: margin,
            actions: true,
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
    fn repeats_every_step_beyond_threshold() {
        let mut it = item(
            Alerts {
                buy_above: Some(1750.0),
                sell_below: Some(1500.0),
                ..Default::default()
            },
            10.0,
        );
        it.repeat_step = Alerts {
            buy_above: Some(50.0),
            sell_below: Some(20.0),
            ..Default::default()
        };
        let mut s = State::default();
        // Mua vào > 1750, mỗi +50.
        assert_eq!(run(&mut s, &it, &quote(1752.0, 1800.0)), 1, "chạm 1750");
        assert_eq!(
            run(&mut s, &it, &quote(1790.0, 1800.0)),
            0,
            "+38: chưa đủ bước"
        );
        let f = s.evaluate(&it, &quote(1802.0, 1800.0));
        assert_eq!(f.len(), 1, "+50 so với 1752");
        assert_eq!(f[0].prev, Some(1752.0));
        s.mark_sent(&f[0], "t");
        assert_eq!(
            run(&mut s, &it, &quote(1780.0, 1800.0)),
            0,
            "giảm lại: không báo"
        );
        assert_eq!(
            run(&mut s, &it, &quote(1851.0, 1800.0)),
            0,
            "+49 so với 1802"
        );
        assert_eq!(
            run(&mut s, &it, &quote(1852.0, 1800.0)),
            1,
            "+50 so với 1802"
        );
        // Bán ra < 1500, mỗi −20.
        assert_eq!(run(&mut s, &it, &quote(1852.0, 1499.0)), 1, "chạm 1500");
        assert_eq!(run(&mut s, &it, &quote(1852.0, 1480.0)), 0, "−19");
        assert_eq!(run(&mut s, &it, &quote(1852.0, 1479.0)), 1, "−20");
        // Quay lại qua margin: re-arm, mốc lặp bị xoá.
        assert_eq!(run(&mut s, &it, &quote(1852.0, 1511.0)), 0);
        assert_eq!(s.rules["doji:14:sell_below"].last_price, None);
        assert_eq!(run(&mut s, &it, &quote(1852.0, 1500.0)), 1, "chạm lại");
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
}
