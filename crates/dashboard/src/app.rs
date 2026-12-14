use std::collections::HashMap;
use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use pricewatch_core::config::{Alerts, WatchItem, Watchlist};
use pricewatch_core::data::{HistoryPoint, Latest};
use pricewatch_core::format;
use pricewatch_core::model::Quote;

use crate::api::{self, GitHub};
use crate::components::ui::alert::{Alert, AlertDescription, AlertTitle};
use crate::components::ui::badge::{Badge, BadgeVariant};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::card::{Card, CardContent, CardDescription, CardHeader, CardTitle};
use crate::components::ui::dialog::{DialogDescription, DialogFooter, DialogHeader, DialogTitle};
use crate::components::ui::input::{Input, InputType};
use crate::components::ui::label::Label;
use crate::components::ui::select_native::SelectNative;
use crate::components::ui::skeleton::Skeleton;
use crate::components::ui::table::{
    Table, TableBody, TableCell, TableHead, TableHeader, TableRow, TableWrapper,
};
use crate::modal::Modal;
use crate::settings;
use crate::util;

// ---------------------------------------------------------------------------
// Trạng thái chung
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct Notice {
    ok: bool,
    text: String,
}

#[derive(Clone, Copy)]
struct Ctx {
    latest: RwSignal<Option<Latest>>,
    watch: RwSignal<Watchlist>,
    histories: RwSignal<HashMap<String, Vec<HistoryPoint>>>,
    loaded: RwSignal<bool>,
    load_error: RwSignal<Option<String>>,
    notice: RwSignal<Option<Notice>>,
    busy: RwSignal<bool>,
    github: StoredValue<Option<GitHub>>,
    // Modal đang mở
    adding: RwSignal<bool>,
    editing: RwSignal<Option<WatchItem>>,
    viewing: RwSignal<Option<WatchItem>>,
    deleting: RwSignal<Option<WatchItem>>,
}

impl Ctx {
    fn new() -> Self {
        let repo = settings::github_repo()
            .map(str::to_string)
            .or_else(util::guess_repo);
        let token = util::resolve_token(settings::github_token());
        Self {
            latest: RwSignal::new(None),
            watch: RwSignal::new(Watchlist::default()),
            histories: RwSignal::new(HashMap::new()),
            loaded: RwSignal::new(false),
            load_error: RwSignal::new(None),
            notice: RwSignal::new(None),
            busy: RwSignal::new(false),
            github: StoredValue::new(repo.zip(token).map(|(repo, token)| GitHub { repo, token })),
            adding: RwSignal::new(false),
            editing: RwSignal::new(None),
            viewing: RwSignal::new(None),
            deleting: RwSignal::new(None),
        }
    }

    fn can_edit(&self) -> bool {
        self.github.with_value(Option::is_some)
    }

    fn notify(&self, ok: bool, text: impl Into<String>) {
        let notice = Notice {
            ok,
            text: text.into(),
        };
        self.notice.set(Some(notice.clone()));
        let slot = self.notice;
        set_timeout(
            move || {
                if slot.get_untracked().as_ref() == Some(&notice) {
                    slot.set(None);
                }
            },
            Duration::from_secs(8),
        );
    }

    fn reload(self) {
        spawn_local(async move {
            match api::load_latest().await {
                Ok(latest) => {
                    self.latest.set(latest);
                    self.load_error.set(None);
                }
                Err(e) => self.load_error.set(Some(e)),
            }
            // Có token thì đọc watchlist thẳng từ GitHub (mới hơn bản trên Pages).
            let watch = match self.github.get_value() {
                Some(gh) => match gh.read().await {
                    Ok(w) => Ok(w),
                    Err(_) => api::load_watchlist_static().await,
                },
                None => api::load_watchlist_static().await,
            };
            match watch {
                Ok(w) => self.set_watch(w).await,
                Err(e) => self.load_error.set(Some(e)),
            }
            self.loaded.set(true);
        });
    }

    async fn set_watch(self, w: Watchlist) {
        let mut histories = HashMap::new();
        for it in &w.items {
            if let Ok(points) = api::load_history(&it.source, &it.code).await {
                histories.insert(it.key(), points);
            }
        }
        self.histories.set(histories);
        self.watch.set(w);
    }

    /// Sửa watchlist trên GitHub (một commit; workflow chạy lại với cấu hình mới).
    fn save(
        self,
        message: String,
        edit: impl Fn(&mut Watchlist) + 'static,
        done: impl FnOnce(Result<(), String>) + 'static,
    ) {
        let Some(gh) = self.github.get_value() else {
            done(Err(READ_ONLY_HINT.into()));
            return;
        };
        self.busy.set(true);
        spawn_local(async move {
            let res = gh.update(&message, edit).await;
            if let Ok(w) = &res {
                self.set_watch(w.clone()).await;
            }
            self.busy.set(false);
            done(res.map(|_| ()));
        });
    }
}

const READ_ONLY_HINT: &str =
    "Chế độ chỉ xem: chưa có token GitHub (PRICEWATCH_GITHUB_TOKEN trong .env, xem .env.example).";

// ---------------------------------------------------------------------------
// Trang
// ---------------------------------------------------------------------------

#[component]
pub fn App() -> impl IntoView {
    let ctx = Ctx::new();
    provide_context(ctx);
    ctx.reload();
    set_interval(
        move || ctx.reload(),
        Duration::from_secs(settings::REFRESH_SECS),
    );

    view! {
        <main class="flex flex-col gap-6 p-4 mx-auto max-w-6xl md:p-8">
            <Header />
            <Notices />
            <WatchTable />
            <SourcesFooter />
        </main>
        <AddModal />
        <ThresholdModal />
        <HistoryModal />
        <DeleteModal />
    }
}

#[component]
fn SourcesFooter() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let sources = move || ctx.latest.get().map(|l| l.sources).unwrap_or_default();
    view! {
        <footer class="text-xs text-muted-foreground">
            "Nguồn: "
            {move || {
                sources()
                    .into_iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let sep = if i > 0 { ", " } else { "" };
                        let link = if s.url.is_empty() {
                            view! { <span>{s.name}</span> }.into_any()
                        } else {
                            view! { <a class="underline" href=s.url target="_blank">{s.name}</a> }.into_any()
                        };
                        view! { {sep} {link} }
                    })
                    .collect_view()
            }}
            ". Giá trong nước tính bằng nghìn VNĐ theo đơn vị của từng sản phẩm; giá thế giới tính bằng USD/oz."
        </footer>
    }
}

/// Tên hiển thị của nguồn (từ latest.json), không có thì dùng id.
fn source_name(ctx: &Ctx, id: &str) -> String {
    ctx.latest
        .get()
        .and_then(|l| l.sources.into_iter().find(|s| s.id == id).map(|s| s.name))
        .unwrap_or_else(|| id.to_uppercase())
}

#[component]
fn Header() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let checked = move || ctx.latest.get().map(|l| l.checked_at);
    view! {
        <header class="flex flex-wrap gap-4 justify-between items-end">
            <div>
                <h1 class="text-2xl font-semibold tracking-tight">"Price Watch"</h1>
                <p class="text-sm text-muted-foreground">
                    {move || match checked() {
                        Some(t) => format!("Kiểm tra lần cuối: {} ({})", util::vn_time(&t), util::ago_text(&t)),
                        None => "Chưa có dữ liệu kiểm tra".to_string(),
                    }}
                </p>
            </div>
            <div class="flex flex-wrap gap-2 items-center">
                <Show when=move || checked().and_then(|t| util::minutes_ago(&t)).is_some_and(|m| m > settings::STALE_MINUTES)>
                    <Badge variant=BadgeVariant::Warning>"Dữ liệu cũ, workflow có thể đã dừng"</Badge>
                </Show>
                <Show when=move || !ctx.can_edit()>
                    <Badge variant=BadgeVariant::Muted attr:title=READ_ONLY_HINT>"Chỉ xem"</Badge>
                </Show>
                <Button variant=ButtonVariant::Outline on:click=move |_| ctx.reload()>"Làm mới"</Button>
                <Button variant=ButtonVariant::Success on:click=move |_| ctx.adding.set(true)>"+ Thêm mã"</Button>
            </div>
        </header>
    }
}

#[component]
fn Notices() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let failed_sources = move || {
        ctx.latest
            .get()
            .map(|l| l.sources.into_iter().filter(|s| !s.ok).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    view! {
        {move || ctx.notice.get().map(|n| {
            let class = if n.ok { "border-success/50 bg-success-light text-success-dark" } else { "border-destructive/50 text-destructive" };
            view! {
                <Alert class=class>
                    <div class="flex gap-4 justify-between items-center">
                        <span>{n.text}</span>
                        <Button variant=ButtonVariant::Ghost size=ButtonSize::Sm on:click=move |_| ctx.notice.set(None)>"Đóng"</Button>
                    </div>
                </Alert>
            }
        })}
        {move || ctx.load_error.get().map(|e| view! {
            <Alert class="border-destructive/50 text-destructive">
                <AlertTitle>"Không tải được dữ liệu"</AlertTitle>
                <AlertDescription>{e}</AlertDescription>
            </Alert>
        })}
        <For each=failed_sources key=|s| s.id.clone() let(s)>
            <Alert class="border-warning bg-warning-light text-warning-dark">
                <AlertTitle>{format!("{} đang lỗi", s.name)}</AlertTitle>
                <AlertDescription>{s.error.unwrap_or_default()}</AlertDescription>
            </Alert>
        </For>
    }
}

// ---------------------------------------------------------------------------
// Danh sách mã
// ---------------------------------------------------------------------------

#[component]
fn WatchTable() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let count = move || ctx.watch.get().items.len();
    view! {
        <Card>
            <CardHeader>
                <CardTitle>"Mã đang theo dõi"</CardTitle>
                <CardDescription>
                    {move || format!("{} mã · tự làm mới mỗi {} giây", count(), settings::REFRESH_SECS)}
                </CardDescription>
            </CardHeader>
            <CardContent>
                <TableWrapper class="max-h-none">
                    <Table class="max-w-none">
                        <TableHeader>
                            <TableRow>
                                <TableHead class="pl-4">"Sản phẩm"</TableHead>
                                <TableHead class="text-right">"Mua vào"</TableHead>
                                <TableHead class="text-right">"Bán ra"</TableHead>
                                <TableHead>"Ngưỡng cảnh báo"</TableHead>
                                <TableHead>"Cập nhật"</TableHead>
                                <TableHead class="pr-4 text-right">"Thao tác"</TableHead>
                            </TableRow>
                        </TableHeader>
                        <TableBody>
                            <Show
                                when=move || ctx.loaded.get()
                                fallback=|| view! {
                                    <TableRow>
                                        <TableCell attr:colspan="6"><Skeleton class="w-full h-8" /></TableCell>
                                    </TableRow>
                                }
                            >
                                <Show
                                    when=move || { count() > 0 }
                                    fallback=|| view! {
                                        <TableRow>
                                            <TableCell class="py-10 text-center text-muted-foreground" attr:colspan="6">
                                                "Chưa theo dõi mã nào. Bấm \"+ Thêm mã\" để bắt đầu."
                                            </TableCell>
                                        </TableRow>
                                    }
                                >
                                    <For
                                        each=move || ctx.watch.get().items
                                        // Key gồm cả ngưỡng: lưu xong thì dòng dựng lại với giá trị mới.
                                        key=|it| serde_json::to_string(it).unwrap_or_default()
                                        let(item)
                                    >
                                        <WatchRow item=item />
                                    </For>
                                </Show>
                            </Show>
                        </TableBody>
                    </Table>
                </TableWrapper>
            </CardContent>
        </Card>
    }
}

/// Giá hiện tại của một mã + giá lần trước để tính chênh lệch.
#[derive(Clone, Debug, PartialEq, Default)]
struct Prices {
    buy: Option<f64>,
    sell: Option<f64>,
    prev_buy: Option<f64>,
    prev_sell: Option<f64>,
}

fn use_quote(key: String) -> Memo<Option<Quote>> {
    let ctx = expect_context::<Ctx>();
    Memo::new(move |_| {
        ctx.latest
            .get()
            .and_then(|l| l.quotes.into_iter().find(|q| q.key() == key))
    })
}

fn use_history(key: String) -> Memo<Vec<HistoryPoint>> {
    let ctx = expect_context::<Ctx>();
    Memo::new(move |_| ctx.histories.get().get(&key).cloned().unwrap_or_default())
}

/// Ưu tiên latest.json; nguồn lỗi (không có trong latest) thì lấy điểm lịch sử cuối.
fn prices(quote: Option<&Quote>, history: &[HistoryPoint]) -> Prices {
    let mut it = history.iter().rev();
    let (last, prev) = (it.next(), it.next());
    let (buy, sell) = match quote {
        Some(q) => (q.buy, q.sell),
        None => (last.and_then(|p| p.buy), last.and_then(|p| p.sell)),
    };
    let base = if last.is_some_and(|p| p.buy == buy && p.sell == sell) {
        prev
    } else {
        last
    };
    Prices {
        buy,
        sell,
        prev_buy: base.and_then(|p| p.buy),
        prev_sell: base.and_then(|p| p.sell),
    }
}

fn display_name(item: &WatchItem, quote: Option<&Quote>) -> String {
    item.label
        .clone()
        .filter(|l| !l.trim().is_empty())
        .or_else(|| quote.map(|q| q.name.clone()))
        .unwrap_or_else(|| format!("Mã {}", item.code))
}

#[component]
fn PriceCell(price: Option<f64>, prev: Option<f64>) -> impl IntoView {
    let delta = price
        .zip(prev)
        .map(|(p, q)| p - q)
        .filter(|d| d.abs() > f64::EPSILON);
    view! {
        <div class="flex flex-col items-end">
            <span class="text-base font-semibold tabular-nums">{format::opt_price(price)}</span>
            {delta.map(|d| {
                let (class, sign) = if d > 0.0 { ("text-green-600", "▲ +") } else { ("text-red-600", "▼ −") };
                view! { <span class=format!("text-xs tabular-nums {class}")>{format!("{sign}{}", format::price(d.abs()))}</span> }
            })}
        </div>
    }
}

/// (nhãn, đang chạm ngưỡng?) cho mỗi ngưỡng đã đặt.
/// Có bước lặp thì thêm "(mỗi +50)" / "(mỗi −20)".
fn threshold_badges(a: &Alerts, r: &Alerts, q: Option<&Quote>) -> Vec<(String, bool)> {
    let rules = [
        (
            "Mua",
            "≥",
            a.buy_above,
            r.buy_above,
            q.and_then(|q| q.buy),
            true,
        ),
        (
            "Mua",
            "≤",
            a.buy_below,
            r.buy_below,
            q.and_then(|q| q.buy),
            false,
        ),
        (
            "Bán",
            "≥",
            a.sell_above,
            r.sell_above,
            q.and_then(|q| q.sell),
            true,
        ),
        (
            "Bán",
            "≤",
            a.sell_below,
            r.sell_below,
            q.and_then(|q| q.sell),
            false,
        ),
    ];
    rules
        .into_iter()
        .filter_map(|(side, op, t, step, price, above)| {
            let t = t?;
            let hit = price.is_some_and(|p| if above { p >= t } else { p <= t });
            let mut text = format!("{side} {op} {}", format::price(t));
            if let Some(s) = step.filter(|s| *s > 0.0) {
                let sign = if above { "+" } else { "−" };
                text.push_str(&format!(" (mỗi {sign}{})", format::price(s)));
            }
            Some((text, hit))
        })
        .collect()
}

#[component]
fn WatchRow(item: WatchItem) -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let quote = use_quote(item.key());
    let history = use_history(item.key());

    let name = {
        let item = item.clone();
        move || display_name(&item, quote.get().as_ref())
    };
    let meta = {
        let item = item.clone();
        move || {
            let source = source_name(&ctx, &item.source);
            let mut s = format!("{source} · mã {}", item.code);
            if let Some(q) = quote.get() {
                s.push_str(" · ");
                s.push_str(category_label(&q.category));
                s.push_str(" · ");
                s.push_str(&q.unit);
            }
            s
        }
    };
    let p = Memo::new(move |_| prices(quote.get().as_ref(), &history.get()));
    let badges = {
        let (alerts, repeat) = (item.alerts.clone(), item.repeat_step.clone());
        move || threshold_badges(&alerts, &repeat, quote.get().as_ref())
    };
    let updated = move || quote.get().and_then(|q| q.updated_at);

    let (it_edit, it_view, it_del) = (item.clone(), item.clone(), item.clone());

    view! {
        <TableRow>
            <TableCell class="pl-4">
                <div class="font-medium">{name}</div>
                <div class="text-xs text-muted-foreground">{meta}</div>
            </TableCell>
            <TableCell class="text-right">
                {move || { let p = p.get(); view! { <PriceCell price=p.buy prev=p.prev_buy /> } }}
            </TableCell>
            <TableCell class="text-right">
                {move || { let p = p.get(); view! { <PriceCell price=p.sell prev=p.prev_sell /> } }}
            </TableCell>
            <TableCell>
                <div class="flex flex-wrap gap-1">
                    {move || {
                        let b = badges();
                        if b.is_empty() {
                            view! { <span class="text-xs text-muted-foreground">"Chưa đặt"</span> }.into_any()
                        } else {
                            b.into_iter().map(|(text, hit)| {
                                let variant = if hit { BadgeVariant::Warning } else { BadgeVariant::Outline };
                                let title = if hit { "Giá đang chạm ngưỡng này" } else { "" };
                                view! { <Badge variant=variant attr:title=title>{text}</Badge> }
                            }).collect_view().into_any()
                        }
                    }}
                </div>
            </TableCell>
            <TableCell class="text-xs whitespace-nowrap text-muted-foreground">
                {move || updated().map(|t| view! { <span title=util::vn_time(&t)>{util::ago_text(&t)}</span> })}
            </TableCell>
            <TableCell class="pr-4">
                <div class="flex gap-1 justify-end">
                    <Button variant=ButtonVariant::Outline size=ButtonSize::Sm on:click=move |_| ctx.editing.set(Some(it_edit.clone()))>
                        "Ngưỡng"
                    </Button>
                    <Button variant=ButtonVariant::Ghost size=ButtonSize::Sm on:click=move |_| ctx.viewing.set(Some(it_view.clone()))>
                        "Lịch sử"
                    </Button>
                    <Button variant=ButtonVariant::Destructive size=ButtonSize::Sm on:click=move |_| ctx.deleting.set(Some(it_del.clone()))>
                        "Xoá"
                    </Button>
                </div>
            </TableCell>
        </TableRow>
    }
}

fn category_label(c: &str) -> &'static str {
    match c {
        "gold" => "Vàng",
        "silver" => "Bạc",
        "world" => "Thế giới",
        _ => "Khác",
    }
}

// ---------------------------------------------------------------------------
// Modal
// ---------------------------------------------------------------------------

#[component]
fn FormError(error: RwSignal<Option<String>>) -> impl IntoView {
    view! {
        {move || error.get().map(|e| view! {
            <Alert class="border-destructive/50 text-destructive">
                <AlertDescription>{e}</AlertDescription>
            </Alert>
        })}
    }
}

#[component]
fn ReadOnlyHint() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    view! {
        <Show when=move || !ctx.can_edit()>
            <Alert class="border-warning bg-warning-light text-warning-dark">
                <AlertDescription>{READ_ONLY_HINT}</AlertDescription>
            </Alert>
        </Show>
    }
}

#[component]
fn Field(
    label: &'static str,
    value: RwSignal<String>,
    #[prop(optional)] placeholder: &'static str,
) -> impl IntoView {
    let id = format!("f-{}", js_sys::Math::random().to_bits());
    view! {
        <div class="flex flex-col gap-1.5">
            <Label html_for=id.clone()>{label}</Label>
            <Input id=id r#type=InputType::Text placeholder=placeholder bind_value=value />
        </div>
    }
}

#[component]
fn ThresholdModal() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    view! {
        <Modal open=Signal::derive(move || ctx.editing.get().is_some()) on_close=Callback::new(move |_| ctx.editing.set(None))>
            {move || ctx.editing.get().map(|item| view! { <ThresholdForm item=item /> })}
        </Modal>
    }
}

#[component]
fn ThresholdForm(item: WatchItem) -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let quote = use_quote(item.key());
    let field = |v: Option<f64>| RwSignal::new(v.map(format::plain).unwrap_or_default());
    let buy_above = field(item.alerts.buy_above);
    let buy_below = field(item.alerts.buy_below);
    let sell_above = field(item.alerts.sell_above);
    let sell_below = field(item.alerts.sell_below);
    let margin = RwSignal::new(format::plain(item.rearm_margin));
    let error = RwSignal::new(None::<String>);

    let title = display_name(&item, quote.get_untracked().as_ref());
    let current = move || {
        quote.get().map(|q| {
            format!(
                "Hiện tại: mua {} · bán {} ({})",
                format::opt_price(q.buy),
                format::opt_price(q.sell),
                q.unit
            )
        })
    };

    let key = item.key();
    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let read = |s: RwSignal<String>, name: &str| {
            format::parse_price(&s.get_untracked()).map_err(|e| format!("{name}: {e}"))
        };
        let parsed = (|| -> Result<(Alerts, f64), String> {
            let alerts = Alerts {
                buy_above: read(buy_above, "Mua vào ≥")?,
                buy_below: read(buy_below, "Mua vào ≤")?,
                sell_above: read(sell_above, "Bán ra ≥")?,
                sell_below: read(sell_below, "Bán ra ≤")?,
            };
            Ok((alerts, read(margin, "Khoảng báo lại")?.unwrap_or(0.0)))
        })();
        let (alerts, margin) = match parsed {
            Ok(v) => v,
            Err(e) => return error.set(Some(e)),
        };
        error.set(None);
        let key = key.clone();
        ctx.save(
            format!("dashboard: cập nhật ngưỡng {key}"),
            {
                let key = key.clone();
                move |wl| {
                    if let Some(it) = wl.items.iter_mut().find(|i| i.key() == key) {
                        it.alerts = alerts.clone();
                        it.rearm_margin = margin;
                    }
                }
            },
            move |res| match res {
                Ok(()) => {
                    ctx.editing.set(None);
                    ctx.notify(
                        true,
                        "Đã lưu ngưỡng. Lần kiểm tra kế tiếp (khoảng 1–2 phút) sẽ dùng ngưỡng mới.",
                    );
                }
                Err(e) => error.set(Some(e)),
            },
        );
    };

    view! {
        <form class="flex flex-col gap-4" on:submit=on_submit>
            <DialogHeader>
                <DialogTitle>"Ngưỡng cảnh báo"</DialogTitle>
                <DialogDescription>{title} <br /> {current}</DialogDescription>
            </DialogHeader>
            <ReadOnlyHint />
            <div class="grid grid-cols-2 gap-3">
                <Field label="Mua vào ≥" value=buy_above placeholder="để trống = tắt" />
                <Field label="Mua vào ≤" value=buy_below placeholder="để trống = tắt" />
                <Field label="Bán ra ≥" value=sell_above placeholder="để trống = tắt" />
                <Field label="Bán ra ≤" value=sell_below placeholder="để trống = tắt" />
            </div>
            <Field label="Khoảng báo lại" value=margin placeholder="0" />
            <p class="text-xs text-muted-foreground">
                "Mỗi ngưỡng chỉ báo Telegram một lần khi giá chạm. Giá phải quay lại cách ngưỡng ít nhất \"khoảng báo lại\" thì lần chạm sau mới báo tiếp."
            </p>
            <FormError error=error />
            <DialogFooter>
                <Button variant=ButtonVariant::Outline attr:r#type="button" on:click=move |_| ctx.editing.set(None)>"Huỷ"</Button>
                <Button variant=ButtonVariant::Success attr:r#type="submit" attr:disabled=move || !ctx.can_edit() || ctx.busy.get()>
                    {move || if ctx.busy.get() { "Đang lưu…" } else { "Lưu ngưỡng" }}
                </Button>
            </DialogFooter>
        </form>
    }
}

#[component]
fn HistoryModal() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    view! {
        <Modal
            open=Signal::derive(move || ctx.viewing.get().is_some())
            on_close=Callback::new(move |_| ctx.viewing.set(None))
        >
            {move || ctx.viewing.get().map(|item| view! { <HistoryView item=item /> })}
        </Modal>
    }
}

#[component]
fn HistoryView(item: WatchItem) -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let quote = use_quote(item.key());
    let history = use_history(item.key());
    let title = display_name(&item, quote.get_untracked().as_ref());
    let rows = move || history.get().into_iter().rev().collect::<Vec<_>>();
    view! {
        <DialogHeader>
            <DialogTitle>"Lịch sử giá"</DialogTitle>
            <DialogDescription>{title} " · chỉ ghi lại khi giá thay đổi"</DialogDescription>
        </DialogHeader>
        <Show
            when=move || !history.get().is_empty()
            fallback=|| view! { <p class="text-sm text-muted-foreground">"Chưa có dữ liệu lịch sử."</p> }
        >
            <TableWrapper class="max-h-[55vh]">
                <Table>
                    <TableHeader>
                        <TableRow>
                            <TableHead class="pl-4">"Thời điểm"</TableHead>
                            <TableHead class="text-right">"Mua vào"</TableHead>
                            <TableHead class="pr-4 text-right">"Bán ra"</TableHead>
                        </TableRow>
                    </TableHeader>
                    <TableBody>
                        <For each=rows key=|p| p.t.clone() let(p)>
                            <TableRow>
                                <TableCell class="py-2 pl-4">{util::vn_time(&p.t)}</TableCell>
                                <TableCell class="py-2 text-right tabular-nums">{format::opt_price(p.buy)}</TableCell>
                                <TableCell class="py-2 pr-4 text-right tabular-nums">{format::opt_price(p.sell)}</TableCell>
                            </TableRow>
                        </For>
                    </TableBody>
                </Table>
            </TableWrapper>
        </Show>
        <DialogFooter>
            <Button variant=ButtonVariant::Outline on:click=move |_| ctx.viewing.set(None)>"Đóng"</Button>
        </DialogFooter>
    }
}

#[component]
fn DeleteModal() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    view! {
        <Modal
            open=Signal::derive(move || ctx.deleting.get().is_some())
            on_close=Callback::new(move |_| ctx.deleting.set(None))
        >
            {move || ctx.deleting.get().map(|item| view! { <DeleteConfirm item=item /> })}
        </Modal>
    }
}

#[component]
fn DeleteConfirm(item: WatchItem) -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let quote = use_quote(item.key());
    let title = display_name(&item, quote.get_untracked().as_ref());
    let error = RwSignal::new(None::<String>);
    let key = item.key();
    let on_delete = move |_| {
        let key = key.clone();
        ctx.save(
            format!("dashboard: bỏ theo dõi {key}"),
            {
                let key = key.clone();
                move |wl| wl.items.retain(|i| i.key() != key)
            },
            move |res| match res {
                Ok(()) => {
                    ctx.deleting.set(None);
                    ctx.notify(true, format!("Đã bỏ theo dõi {key}."));
                }
                Err(e) => error.set(Some(e)),
            },
        );
    };
    view! {
        <DialogHeader>
            <DialogTitle>"Bỏ theo dõi mã này?"</DialogTitle>
            <DialogDescription>
                {title} " sẽ biến mất khỏi danh sách và không còn cảnh báo. Lịch sử giá đã lưu vẫn giữ trong repo."
            </DialogDescription>
        </DialogHeader>
        <ReadOnlyHint />
        <FormError error=error />
        <DialogFooter>
            <Button variant=ButtonVariant::Outline on:click=move |_| ctx.deleting.set(None)>"Huỷ"</Button>
            <Button
                variant=ButtonVariant::Destructive
                attr:disabled=move || !ctx.can_edit() || ctx.busy.get()
                on:click=on_delete
            >
                {move || if ctx.busy.get() { "Đang xoá…" } else { "Xoá" }}
            </Button>
        </DialogFooter>
    }
}

#[component]
fn AddModal() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    view! {
        <Modal open=ctx.adding on_close=Callback::new(move |_| ctx.adding.set(false))>
            // Dựng lại form mỗi lần mở để xoá lựa chọn cũ.
            {move || ctx.adding.get().then(|| view! { <AddForm /> })}
        </Modal>
    }
}

#[component]
fn AddForm() -> impl IntoView {
    let ctx = expect_context::<Ctx>();
    let selected = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let options = Memo::new(move |_| {
        let watched: Vec<String> = ctx.watch.get().items.iter().map(|i| i.key()).collect();
        ctx.latest
            .get()
            .map(|l| {
                l.quotes
                    .into_iter()
                    .filter(|q| !watched.contains(&q.key()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    let picked = move || {
        let key = selected.get();
        options.get().into_iter().find(|q| q.key() == key)
    };

    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let Some(q) = picked() else {
            return error.set(Some("Hãy chọn một mã".into()));
        };
        error.set(None);
        let key = q.key();
        let (source, code) = (q.source.clone(), q.code.clone());
        ctx.save(
            format!("dashboard: theo dõi {key}"),
            move |wl| {
                if !wl
                    .items
                    .iter()
                    .any(|i| i.source == source && i.code == code)
                {
                    wl.items.push(WatchItem {
                        source: source.clone(),
                        code: code.clone(),
                        label: None,
                        alerts: Alerts::default(),
                        rearm_margin: 0.0,
                        repeat_step: Alerts::default(),
                        actions: false,
                    });
                }
            },
            move |res| match res {
                Ok(()) => {
                    ctx.adding.set(false);
                    ctx.notify(
                        true,
                        format!("Đã thêm {}. Bấm \"Ngưỡng\" để đặt cảnh báo.", q.name),
                    );
                }
                Err(e) => error.set(Some(e)),
            },
        );
    };

    view! {
        <form class="flex flex-col gap-4" on:submit=on_submit>
            <DialogHeader>
                <DialogTitle>"Thêm mã theo dõi"</DialogTitle>
                <DialogDescription>"Danh sách lấy từ lần kiểm tra gần nhất của các nguồn."</DialogDescription>
            </DialogHeader>
            <ReadOnlyHint />
            <SelectNative
                id="add-item"
                value=selected.read_only()
                on_change=Callback::new(move |ev| selected.set(event_target_value(&ev)))
            >
                <option value="" disabled=true selected=true>"Chọn mã…"</option>
                {move || options.get().into_iter().map(|q| {
                    let text = format!("{} · {} · {} (mã {})", source_name(&ctx, &q.source), category_label(&q.category), q.name, q.code);
                    view! { <option value=q.key()>{text}</option> }
                }).collect_view()}
            </SelectNative>
            {move || picked().map(|q| view! {
                <p class="text-sm text-muted-foreground">
                    {format!("Giá hiện tại: mua {} · bán {} ({})", format::opt_price(q.buy), format::opt_price(q.sell), q.unit)}
                </p>
            })}
            <FormError error=error />
            <DialogFooter>
                <Button variant=ButtonVariant::Outline attr:r#type="button" on:click=move |_| ctx.adding.set(false)>"Huỷ"</Button>
                <Button
                    variant=ButtonVariant::Success
                    attr:r#type="submit"
                    attr:disabled=move || selected.get().is_empty() || !ctx.can_edit() || ctx.busy.get()
                >
                    {move || if ctx.busy.get() { "Đang thêm…" } else { "Thêm" }}
                </Button>
            </DialogFooter>
        </form>
    }
}
