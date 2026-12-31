mod ansi;
mod api;
mod app;
mod helpers;
mod login_fx;
mod theme;

fn main() {
    theme::inject_theme_css();
    leptos::mount::mount_to_body(app::App);
}
