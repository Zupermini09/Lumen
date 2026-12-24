// No console window next to the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod logging;
mod player;
mod probe;
mod session;
mod ui;

use lumen_core::jellyfin;

fn main() {
    logging::start();
    if let Some(code) = probe::run() {
        std::process::exit(code);
    }
    if let Err(error) = ui::run() {
        log::error!("the window did not open: {error}");
        eprintln!("Lumen could not open its window. Your graphics driver may be missing or too old.\n({error})");
        std::process::exit(1);
    }
}
