//! Dual Commander — a fast, cross-platform, dual-pane file manager with
//! Total Commander keyboard shortcuts.
//!
//! The application is a library so that integration tests (`tests/`) can use
//! the file listing, panel, file-operation, search and rename modules
//! directly; `main.rs` only opens the window.

pub mod app;
mod app_ui;
pub mod config;
pub mod dialogs;
pub mod drives;
pub mod icon;
pub mod listing;
mod menu;
pub mod multirename;
#[cfg(target_os = "macos")]
mod native_menu;
pub mod ops;
pub mod panel;
pub mod search;
pub mod theme;
pub mod util;
pub mod viewer;

pub use app::App;
