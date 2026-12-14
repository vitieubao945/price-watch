# Price Watch

Theo dõi giá vàng/bạc từ nhiều trang (hiện có: DOJI, giabac.vn/Phú Quý), hiển thị trên dashboard, gửi Telegram khi giá chạm ngưỡng.
Toàn bộ viết bằng Rust: watcher là CLI, dashboard dùng Leptos + [Rust/UI](https://www.rust-ui.com).
Chạy miễn phí trên GitHub Actions (repo public). Dashboard hiện xem trên máy;
đưa lên GitHub Pages là tuỳ chọn (mặc định tắt, xem "Bật GitHub Pages").

```
GitHub Actions (mỗi 10 phút)                    Máy của bạn
┌───────────────────────────────┐  git pull  ┌──────────────────────────────┐
│ pricewatch check              │ ─────────► │ pricewatch snapshot          │
│  ├ lấy giá các nguồn          │  data/     │ trunk serve → Dashboard      │
│  ├ commit lịch sử, trạng thái │            │  xem giá, lịch sử            │
│  └ chạm ngưỡng → Telegram     │            │  sửa ngưỡng ─┐               │
└──────────────▲────────────────┘            └──────────────┼───────────────┘
               └─ push config/watchlist.json ◄──────────────┘ (GitHub API)
```

## Cấu trúc

| Đường dẫn | Nội dung |
|---|---|
| `crates/core` | Kiểu dữ liệu dùng chung (Quote, Watchlist, định dạng file JSON, định dạng số) |
| `crates/watcher` | CLI `pricewatch`: nguồn giá (`src/sources/`), cảnh báo, gửi Telegram |
| `crates/dashboard` | Dashboard Leptos CSR; component Rust/UI trong `src/components/ui/`, cấu hình trong `src/settings.rs` |
| `config/watchlist.json` | Mã đang theo dõi và ngưỡng cảnh báo (dashboard sửa file này) |
| `data/history/*.json` | Lịch sử giá của các mã đang theo dõi (chỉ ghi khi giá đổi) |
| `data/state.json` | Trạng thái cảnh báo (đã báo chưa) và tình trạng nguồn |
| `data/latest.json` | Giá mới nhất mọi mã; sinh mỗi lần chạy (`check`/`snapshot`), không commit |

## Cảnh báo hoạt động thế nào

- Chỉ các mã có `"actions": true` trong `config/watchlist.json` được GitHub Actions theo dõi
  (lưu lịch sử, gửi cảnh báo); mã khác chỉ hiện trên dashboard ở máy. Hiện chỉ có DOJI 14.
  giabac.vn chặn máy chủ GitHub (trả 404) nên mã giabac để `false`.
- Mỗi mã có 4 ngưỡng tuỳ chọn: mua vào ≥, mua vào ≤, bán ra ≥, bán ra ≤ (để trống = tắt).
- Chạm ngưỡng thì báo **một lần**. Muốn báo lại, giá phải quay về cách ngưỡng ít nhất
  `rearm_margin` ("khoảng báo lại"), rồi chạm lần nữa.
- Đổi giá trị ngưỡng thì quy tắc đó được reset.
- **Bước lặp** (`"repeat_step"` trong `config/watchlist.json`, đặt riêng cho từng ngưỡng): đã chạm
  ngưỡng mà giá đi tiếp thêm ≥ bước theo cùng chiều so với lần báo trước thì báo tiếp.
  Hiện DOJI 14: mua vào ≥ 1.750 rồi mỗi +50; bán ra ≤ 1.500 rồi mỗi −20.
- Gửi Telegram lỗi thì lần chạy sau thử lại, và job trên GitHub chuyển đỏ (GitHub gửi email báo).
- Một nguồn lỗi 3 lần liên tiếp (khoảng 30 phút) thì có tin báo lỗi, khi nguồn chạy lại có tin báo phục hồi.

## Cấu hình: `.env`

Mọi key, token và URL nằm trong `.env` ở gốc repo (đã gitignore). Bắt đầu bằng
`cp .env.example .env` rồi điền giá trị; ý nghĩa từng biến ghi trong `.env.example`.

| Biến | Dùng bởi | Trên GitHub Actions đặt ở |
|---|---|---|
| `DOJI_PAGE_URL`, `DOJI_API_URL`, `GIABAC_PAGE_URL`, `GIABAC_TABLE_URL`, `GIABAC_WORLD_URL`, `TELEGRAM_API_URL` | watcher | Variables |
| `DOJI_AES_KEY`, `TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID` | watcher | Secrets |
| `DASHBOARD_URL` | watcher (link trong tin, tuỳ chọn) | Variables |
| `ENABLE_PAGES` | workflow: `true` để deploy dashboard lên Pages | Variables |
| `PRICEWATCH_GITHUB_REPO` | dashboard (lúc build) | tự lấy tên repo |
| `PRICEWATCH_GITHUB_TOKEN` | dashboard (lúc build) | **không đặt** (xem dưới) |

`PRICEWATCH_GITHUB_TOKEN` được nhúng vào file `.wasm`, nên chỉ dùng cho bản chạy trên máy.
Bản trên GitHub Pages là public nên ở chế độ chỉ xem. Muốn sửa ngưỡng từ Pages, mở một lần
`https://<owner>.github.io/<repo>/#token=<token>`: token lưu trong trình duyệt đó và bị xoá
khỏi thanh địa chỉ (mở `#token=` để xoá).

## Cài đặt GitHub (một lần)

1. **Bot Telegram (miễn phí, API chính thức).** Trong Telegram, nhắn
   [@BotFather](https://t.me/BotFather) lệnh `/newbot`, đặt tên → nhận **bot token**
   (`TELEGRAM_BOT_TOKEN`). Mở chat với bot vừa tạo, bấm **Start**, rồi chạy
   `cargo run -p pricewatch -- telegram-chat-id` để lấy `TELEGRAM_CHAT_ID`.
2. **Variables và Secrets của repo** (Settings → Secrets and variables → Actions), theo bảng ở trên.
3. **Token để sửa ngưỡng:** GitHub → Settings → Developer settings → Fine-grained tokens →
   Generate. Repository access: **chỉ repo này**; Permissions: **Contents: Read and write**.
   Ghi vào `PRICEWATCH_GITHUB_TOKEN` trong `.env` (bản chạy trên máy) hoặc dùng link `#token=`.
4. Chạy thử: Actions → watch → Run workflow. Thử Telegram trên máy (đọc `.env`):
   `cargo run -p pricewatch -- notify-test`

## Xem dashboard trên máy

```sh
git pull                                     # lịch sử giá mới nhất do GitHub Actions commit
cargo run -p pricewatch -- snapshot          # giá hiện tại → data/latest.json (không commit)
cd crates/dashboard && trunk serve --open    # http://127.0.0.1:8080
```

Trên máy **dùng `snapshot`, không dùng `check`**: `check` ghi lịch sử/trạng thái (việc của
GitHub Actions), làm `git pull` bị conflict. Chạy lại `snapshot` bất cứ lúc nào để cập nhật giá;
`trunk serve` tự build lại khi `data/` đổi.

## Bật GitHub Pages (tuỳ chọn)

1. Settings → Pages → Source = **GitHub Actions**.
2. Settings → Secrets and variables → Actions → Variables: `ENABLE_PAGES` = `true`
   (thêm `DASHBOARD_URL` = địa chỉ Pages nếu muốn gắn link vào tin Telegram).
3. Lần chạy sau, job `pages` build dashboard và deploy. Bản trên Pages là public, chế độ chỉ xem
   (xem phần token ở trên).

## Phát triển

Cần: rustup (toolchain nightly ghim trong `rust-toolchain.toml`, tự cài), Node/npm, Trunk.

```sh
# Watcher
cargo test                                   # test core + watcher
cargo run -p pricewatch -- list doji         # xem mọi mã của DOJI
cargo run -p pricewatch -- check --dry-run   # chạy thử đầy đủ, không ghi file, không gửi tin

# Dashboard
cd crates/dashboard
npm ci                                       # Tailwind v4 (lần đầu)
trunk serve --open                           # http://127.0.0.1:8080, tự build lại khi sửa code hoặc data/
trunk build --release                        # ra ../../dist
ui add <component>                           # thêm component Rust/UI (cargo install ui-cli)
```

## Thêm một trang giá mới

1. Tạo `crates/watcher/src/sources/<ten>.rs`, implement trait `Source`
   (`id`, `name`, `url`, `fetch` → `Vec<Quote>`).
2. Đăng ký trong `sources::all()` ở `crates/watcher/src/sources/mod.rs`.
3. Chạy `cargo run -p pricewatch -- list <id>` để kiểm tra, rồi thêm mã trên dashboard.

## Ghi chú về giabac.vn

Bảng giá là HTML (`GIABAC_TABLE_URL`), giá thế giới là JSON (`GIABAC_WORLD_URL`). Trang không có mã
sản phẩm nên mã đặt theo tên (bảng `CODES` trong `crates/watcher/src/sources/giabac.rs`): nếu
Phú Quý đổi tên sản phẩm, watcher báo "không thấy mã" và cần cập nhật bảng đó. Giá được đổi sang
nghìn VNĐ cho thống nhất với DOJI.

## Ghi chú về DOJI

API của bảng giá (`DOJI_API_URL`) trả dữ liệu mã hoá AES. Khoá (`DOJI_AES_KEY`) nằm công khai
trong JS của trang. Nếu DOJI đổi khoá, watcher báo lỗi giải mã (và gửi Telegram sau 3 lần lỗi):
xem hướng dẫn cập nhật trong `crates/watcher/src/sources/doji.rs`.
Giá DOJI tính bằng **nghìn VNĐ** (bạc mã 14: giá cho 1 lượng); giá thế giới tính bằng USD/oz.

## Chi phí

| Thành phần | Chi phí |
|---|---|
| GitHub Actions, GitHub Pages nếu bật (repo public) | 0đ |
| Telegram Bot API | 0đ |
