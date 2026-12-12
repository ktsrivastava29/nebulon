// Hide the console window on Windows release builds (the GUI is the app).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `nebulon list|send|read|wait|spawn|hook ...` runs as a CLI and exits.
    if let Some(code) = nebulon_lib::cli::maybe_run() {
        std::process::exit(code);
    }
    nebulon_lib::run();
}
