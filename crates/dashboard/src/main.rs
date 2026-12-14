mod api;
mod app;
#[allow(dead_code, unused_imports)]
mod components;
mod modal;
mod settings;
mod util;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
