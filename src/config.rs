//! User settings and persisted session state (stored by eframe's persistence).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const STORAGE_KEY: &str = "dual_commander_state_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortMode {
    #[default]
    Name,
    Ext,
    Date,
    Size,
    Unsorted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ViewMode {
    #[default]
    Full,
    Brief,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub show_hidden: bool,
    pub dark_mode: bool,
    /// false: Alt+letters start quick search, plain letters go to the command line (TC default).
    /// true: plain letters start quick search.
    pub quick_search_letters: bool,
    pub delete_to_trash: bool,
    pub confirm_delete: bool,
    pub editor: String,
    pub editor_in_terminal: bool,
    pub terminal: String,
    pub date_format: String,
    pub dynamic_sizes: bool,
    pub font_size: f32,
    pub viewer_font_size: f32,
    pub viewer_wrap: bool,
    /// Num+ selects also directories.
    pub select_dirs_with_files: bool,
    pub show_drive_buttons: bool,
    pub show_function_keys: bool,
    pub show_command_line: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_hidden: false,
            dark_mode: false,
            quick_search_letters: false,
            delete_to_trash: true,
            confirm_delete: true,
            editor: crate::util::default_editor(),
            editor_in_terminal: false,
            terminal: String::new(),
            date_format: "%d.%m.%Y %H:%M".into(),
            dynamic_sizes: false,
            font_size: 14.0,
            viewer_font_size: 14.0,
            viewer_wrap: false,
            select_dirs_with_files: false,
            show_drive_buttons: true,
            show_function_keys: true,
            show_command_line: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TabState {
    pub path: PathBuf,
    pub sort: SortMode,
    pub sort_desc: bool,
    pub view: ViewMode,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PanelState {
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
    pub history: Vec<PathBuf>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Persisted {
    pub settings: Settings,
    pub left: PanelState,
    pub right: PanelState,
    pub active_side: usize,
    pub split: f32,
    pub hotlist: Vec<PathBuf>,
    pub cmd_history: Vec<String>,
    pub last_select_mask: String,
    pub last_find_mask: String,
}

impl Default for Persisted {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            left: PanelState::default(),
            right: PanelState::default(),
            active_side: 0,
            split: 0.5,
            hotlist: Vec::new(),
            cmd_history: Vec::new(),
            last_select_mask: "*.*".into(),
            last_find_mask: "*".into(),
        }
    }
}
