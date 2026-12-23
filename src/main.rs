#![windows_subsystem = "windows"]

#[cfg(windows)]
mod app;

fn main() {
    #[cfg(windows)]
    app::run();
    #[cfg(not(windows))]
    eprintln!("Gravity only runs on Windows.");
}
