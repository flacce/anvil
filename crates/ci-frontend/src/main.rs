mod ansi;
mod api;
mod app;
mod helpers;

fn main() {
    leptos::mount::mount_to_body(app::App);
}
