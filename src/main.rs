//! Dual Commander — a fast, cross-platform, dual-pane file manager with
//! Total Commander keyboard shortcuts.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use dual_commander::App;
use eframe::egui;

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("Dual Commander {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        println!(
            "Dual Commander {}\n\nUsage: dual-commander [LEFT_DIR] [RIGHT_DIR]\n\nOptions:\n  -h, --help     Show this help\n  -V, --version  Show the version\n\nPress F1 inside the application for keyboard shortcuts.",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Dual Commander")
            .with_app_id("dual-commander")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0])
            .with_icon(app_icon()),
        persist_window: true,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native("Dual Commander", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

fn app_icon() -> egui::IconData {
    const SIZE: u32 = 64;
    egui::IconData {
        rgba: dual_commander::icon::rgba(SIZE),
        width: SIZE,
        height: SIZE,
    }
}
