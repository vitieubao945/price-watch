//! Modal điều khiển bằng signal (mở/đóng từ code, đóng được sau khi lưu xong).
//! Dùng lại style và các phần DialogHeader/Title/Footer của Rust/UI (`components/ui/dialog.rs`);
//! Dialog gốc của Rust/UI mở bằng script gắn vào nút trigger nên không đóng được từ code.

use icons::X;
use leptos::prelude::*;
use tw_merge::tw_merge;

#[component]
pub fn Modal(
    #[prop(into)] open: Signal<bool>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(optional, into)] class: String,
    children: ChildrenFn,
) -> impl IntoView {
    let esc = window_event_listener(leptos::ev::keydown, move |e| {
        if e.key() == "Escape" && open.get_untracked() {
            on_close.run(());
        }
    });
    on_cleanup(move || esc.remove());

    // Khoá cuộn trang phía sau khi modal mở.
    Effect::new(move |_| {
        if let Some(body) = document().body() {
            let _ = body
                .style()
                .set_property("overflow", if open.get() { "hidden" } else { "" });
        }
    });

    let class = tw_merge!(
        "fixed top-1/2 left-1/2 z-100 flex w-full max-w-[calc(100%-2rem)] -translate-x-1/2 -translate-y-1/2 flex-col gap-4 overflow-y-auto rounded-2xl border bg-background p-6 shadow-lg max-h-[85vh] sm:max-w-lg",
        class
    );

    view! {
        <Show when=move || open.get()>
            <div class="fixed inset-0 z-60 bg-black/50" on:click=move |_| on_close.run(()) />
            <div role="dialog" aria-modal="true" class=class.clone()>
                <button
                    type="button"
                    aria-label="Đóng"
                    class="absolute top-4 right-4 p-1 rounded-sm opacity-70 hover:opacity-100 focus:outline-none focus:ring-2 focus:ring-ring [&_svg]:size-4"
                    on:click=move |_| on_close.run(())
                >
                    <X />
                </button>
                {children()}
            </div>
        </Show>
    }
}
