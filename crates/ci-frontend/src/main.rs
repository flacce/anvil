mod ansi;
mod api;
mod app;
mod helpers;
mod login_fx;

fn main() {
    leptos::mount::mount_to_body(app::App);
}
