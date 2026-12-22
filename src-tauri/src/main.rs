// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|arg| arg == "--uninstall-fonts") {
        std::process::exit(subsync_studio_lib::run_uninstall_fonts_cli());
    }
    subsync_studio_lib::run()
}
