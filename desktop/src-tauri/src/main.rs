#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // D4-A helper mode: runs before Tauri starts and exits without opening a window.
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = paperclip_desktop_lib::console_interrupt::maybe_run(&args) {
        std::process::exit(code);
    }
    paperclip_desktop_lib::run()
}
