//! Dual Commander — a fast, cross-platform, dual-pane file manager with
//! Total Commander keyboard shortcuts.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("Dual Commander {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        println!(
            "Dual Commander {}\n\nUsage: dual-commander [LEFT_DIR] [RIGHT_DIR]\n\nOptions:\n  -h, --help     Show this help\n  -V, --version  Show the version\n\nPress F1 inside the application for keyboard shortcuts.",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    dual_commander::run();
}
