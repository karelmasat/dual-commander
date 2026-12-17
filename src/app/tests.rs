//! End-to-end tests of the Total Commander keyboard behaviour.
//!
//! The real `App` runs headlessly: every test frame goes through the same path as
//! in the application (`raw_input_hook` -> `App::hook_input`, then `App::frame_ui`
//! inside `egui::Context::run_ui`), so key routing, dialogs, the command line and
//! background operations are all exercised.

use super::*;
use crate::config::TabState;
use crate::dialogs::InputDialog;
use crate::menu::{Menu, MenuItem};
use eframe::egui::{FontId, PointerButton, Pos2, RawInput};
use std::fs;
use std::time::{Duration, Instant};

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CTRL;
const ALT: Modifiers = Modifiers::ALT;
const SHIFT: Modifiers = Modifiers::SHIFT;

fn ctrl_shift() -> Modifiers {
    Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::NONE
    }
}

fn alt_shift() -> Modifiers {
    Modifiers {
        alt: true,
        shift: true,
        ..Modifiers::NONE
    }
}

struct H {
    app: App,
    ctx: egui::Context,
    _tmp: tempfile::TempDir,
    left: PathBuf,
    right: PathBuf,
}

/// Left panel: alpha.txt (5 B), beta.txt, gamma.rs, docs/readme.md (6 B). Right panel: empty.
fn harness() -> H {
    let tmp = tempfile::tempdir().unwrap();
    let left = tmp.path().join("left");
    let right = tmp.path().join("right");
    for (rel, c) in [
        ("alpha.txt", "aaaaa"),
        ("beta.txt", "bb"),
        ("gamma.rs", "fn main() {}"),
        ("docs/readme.md", "# docs"),
    ] {
        let p = left.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, c).unwrap();
    }
    fs::create_dir_all(&right).unwrap();
    let mut st = Persisted::default();
    st.left.tabs = vec![TabState {
        path: left.clone(),
        ..Default::default()
    }];
    st.right.tabs = vec![TabState {
        path: right.clone(),
        ..Default::default()
    }];
    // Never touch the user's real trash from tests.
    st.settings.delete_to_trash = false;
    let ctx = egui::Context::default();
    let app = App::with_state(ctx.clone(), st, &[]);
    let mut h = H {
        app,
        ctx,
        _tmp: tmp,
        left,
        right,
    };
    h.frame(vec![]);
    h.frame(vec![]);
    h
}

impl H {
    fn run(&mut self, mut raw: RawInput) {
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0)));
        self.app.hook_input(&mut raw);
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(raw, |ui| app.frame_ui(ui));
        // No renderer here: drop the texture uploads explicitly (egui asserts otherwise).
        out.textures_delta.clear();
    }

    fn frame_with(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        let mut all = vec![Event::ModifiersChanged(modifiers)];
        all.extend(events);
        self.run(RawInput {
            events: all,
            ..Default::default()
        });
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.frame_with(events, NONE);
    }

    /// Key press + optional text (as winit produces it) + release.
    fn key_text(&mut self, key: Key, physical: Option<Key>, m: Modifiers, text: Option<&str>) {
        let mut ev = vec![Event::Key {
            key,
            physical_key: physical,
            pressed: true,
            repeat: false,
            modifiers: m,
        }];
        if let Some(t) = text {
            ev.push(Event::Text(t.into()));
        }
        ev.push(Event::Key {
            key,
            physical_key: physical,
            pressed: false,
            repeat: false,
            modifiers: m,
        });
        self.frame_with(ev, m);
    }

    fn press(&mut self, key: Key, m: Modifiers) {
        self.key_text(key, Some(key), m, None);
    }

    fn type_text(&mut self, s: &str) {
        self.frame(vec![Event::Text(s.into())]);
    }

    fn names(&self, side: usize) -> Vec<String> {
        self.app.panels[side]
            .tab()
            .entries
            .iter()
            .map(|e| e.name.clone())
            .collect()
    }

    fn selected(&self, side: usize) -> Vec<String> {
        self.app.panels[side]
            .tab()
            .entries
            .iter()
            .filter(|e| e.selected)
            .map(|e| e.name.clone())
            .collect()
    }

    fn cursor_name(&self) -> String {
        self.app
            .tab()
            .cursor_entry()
            .map(|e| e.name.clone())
            .unwrap_or_default()
    }

    fn dir(&self, side: usize) -> PathBuf {
        self.app.panels[side].tab().loc.fs_dir()
    }

    /// Put the cursor of the active panel on `name`.
    fn goto(&mut self, name: &str) {
        let t = self.app.tab_mut();
        let i = t
            .entries
            .iter()
            .position(|e| e.name == name)
            .unwrap_or_else(|| panic!("{name} not listed"));
        t.set_cursor(i);
        self.frame(vec![]);
    }

    fn input(&mut self) -> &mut InputDialog {
        match &mut self.app.dialog {
            Some(Dialog::Input(d)) => d,
            _ => panic!("expected an input dialog"),
        }
    }

    /// Replace the value of the open input dialog and confirm it with Enter.
    fn answer_input(&mut self, value: &str) {
        self.input().value = value.to_string();
        self.press(Key::Enter, NONE);
    }

    fn wait(&mut self, what: &str, cond: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while !cond(&self.app) {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "timed out waiting for {what}"
            );
            std::thread::sleep(Duration::from_millis(5));
            self.frame(vec![]);
        }
    }

    fn wait_ops(&mut self) {
        self.wait("file operations", |a| a.ops.is_empty());
        self.frame(vec![]);
    }

    fn row_h(&self) -> f32 {
        let fs = self.app.settings.font_size;
        self.ctx.fonts_mut(|f| f.row_height(&FontId::proportional(fs))) + 4.0
    }

    /// Screen position of entry `i` in a panel (full view, unscrolled).
    fn row_pos(&self, side: usize, i: usize) -> Pos2 {
        let r = self.app.list_rects[side];
        pos2(r.min.x + 60.0, r.min.y + (i as f32 + 0.5) * self.row_h())
    }

    fn click(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: NONE,
        }]);
        self.frame(vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: NONE,
        }]);
    }
}

use eframe::egui::pos2;

// ------------------------------------------------------------------ navigation

#[test]
fn tab_switches_the_active_panel() {
    let mut h = harness();
    assert_eq!(h.app.active, 0);
    h.press(Key::Tab, NONE);
    assert_eq!(h.app.active, 1);
    h.press(Key::Tab, SHIFT);
    assert_eq!(h.app.active, 0);
}

#[test]
fn cursor_keys_move_the_cursor() {
    let mut h = harness();
    assert_eq!(h.cursor_name(), "..");
    h.press(Key::ArrowDown, NONE);
    assert_eq!(h.cursor_name(), "docs");
    h.press(Key::End, NONE);
    assert_eq!(h.cursor_name(), "gamma.rs");
    h.press(Key::ArrowDown, NONE);
    assert_eq!(h.cursor_name(), "gamma.rs", "stays on the last entry");
    h.press(Key::Home, NONE);
    assert_eq!(h.cursor_name(), "..");
    h.press(Key::PageDown, NONE);
    assert_eq!(h.cursor_name(), "gamma.rs");
    h.press(Key::PageUp, NONE);
    assert_eq!(h.cursor_name(), "..");
}

#[test]
fn enter_opens_directory_and_backspace_returns() {
    let mut h = harness();
    h.goto("docs");
    h.press(Key::Enter, NONE);
    assert_eq!(h.dir(0), h.left.join("docs"));
    assert_eq!(h.names(0), ["..", "readme.md"]);
    h.press(Key::Backspace, NONE);
    assert_eq!(h.dir(0), h.left);
    assert_eq!(h.cursor_name(), "docs", "cursor returns to the directory we came from");
}

#[test]
fn ctrl_pgdn_opens_and_ctrl_pgup_goes_up() {
    let mut h = harness();
    h.goto("docs");
    h.press(Key::PageDown, CTRL);
    assert_eq!(h.dir(0), h.left.join("docs"));
    h.press(Key::PageUp, CTRL);
    assert_eq!(h.dir(0), h.left);
}

#[test]
fn enter_on_dotdot_goes_up() {
    let mut h = harness();
    h.press(Key::Home, NONE);
    h.press(Key::Enter, NONE);
    assert_eq!(h.dir(0), h._tmp.path());
    assert_eq!(h.cursor_name(), "left");
}

#[test]
fn ctrl_backslash_jumps_to_root() {
    let mut h = harness();
    h.press(Key::Backslash, CTRL);
    assert!(h.dir(0).parent().is_none(), "{:?} is not a root", h.dir(0));
}

#[test]
fn alt_left_right_walk_the_history() {
    let mut h = harness();
    h.goto("docs");
    h.press(Key::Enter, NONE);
    h.press(Key::ArrowLeft, ALT);
    assert_eq!(h.dir(0), h.left);
    h.press(Key::ArrowRight, ALT);
    assert_eq!(h.dir(0), h.left.join("docs"));
    h.press(Key::ArrowDown, ALT);
    match &h.app.dialog {
        Some(Dialog::Chooser(c)) => {
            assert_eq!(c.kind, ChooserKind::History);
            assert!(c.items.iter().any(|i| i.label.ends_with("docs")));
        }
        _ => panic!("Alt+Down opens the directory history"),
    }
    h.press(Key::Escape, NONE);
    assert!(h.app.dialog.is_none());
}

#[test]
fn ctrl_left_right_show_directories_in_the_other_panel() {
    let mut h = harness();
    h.goto("docs");
    h.press(Key::ArrowRight, CTRL);
    assert_eq!(
        h.dir(1),
        h.left.join("docs"),
        "Ctrl+Right shows the dir under cursor in the right panel"
    );
    h.press(Key::ArrowLeft, CTRL);
    assert_eq!(
        h.dir(0),
        h.left.join("docs"),
        "Ctrl+Left on the left panel shows the right panel's dir"
    );
}

#[test]
fn ctrl_u_swaps_panels() {
    let mut h = harness();
    h.press(Key::U, CTRL);
    assert_eq!(h.dir(0), h.right);
    assert_eq!(h.dir(1), h.left);
}

#[test]
fn cd_on_the_command_line_changes_directory() {
    let mut h = harness();
    h.type_text("cd docs");
    assert_eq!(h.app.cmd, "cd docs");
    h.press(Key::Enter, NONE);
    assert_eq!(h.dir(0), h.left.join("docs"));
    assert!(h.app.cmd.is_empty());
    assert_eq!(h.app.cmd_history.first().map(String::as_str), Some("cd docs"));
    h.type_text("cd ..");
    h.press(Key::Enter, NONE);
    assert_eq!(h.dir(0), h.left);
}

#[test]
fn ctrl_d_hotlist_add_and_jump() {
    let mut h = harness();
    h.press(Key::D, CTRL);
    h.press(Key::Enter, NONE); // "+ Add current directory"
    assert_eq!(h.app.hotlist, [h.left.clone()]);
    h.goto("docs");
    h.press(Key::Enter, NONE);
    h.press(Key::D, CTRL);
    h.press(Key::Enter, NONE); // first bookmark
    assert_eq!(h.dir(0), h.left);
}

#[test]
fn alt_f1_opens_the_drive_list() {
    let mut h = harness();
    h.press(Key::F1, ALT);
    match &h.app.dialog {
        Some(Dialog::Chooser(c)) => {
            assert_eq!(c.kind, ChooserKind::Drive);
            assert_eq!(c.side, 0);
            assert!(!c.items.is_empty());
        }
        _ => panic!("Alt+F1 opens the drive list"),
    }
    h.press(Key::Escape, NONE);
    h.press(Key::F2, ALT);
    assert!(matches!(&h.app.dialog, Some(Dialog::Chooser(c)) if c.side == 1));
}

// ------------------------------------------------------------------ selection

#[test]
fn insert_selects_and_moves_down() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::Insert, NONE);
    assert_eq!(h.selected(0), ["alpha.txt"]);
    assert_eq!(h.cursor_name(), "beta.txt");
    h.press(Key::ArrowUp, NONE);
    h.press(Key::Insert, NONE);
    assert!(h.selected(0).is_empty(), "Insert toggles");
}

#[test]
fn space_selects_and_computes_directory_size() {
    let mut h = harness();
    h.goto("docs");
    h.press(Key::Space, NONE);
    assert_eq!(h.selected(0), ["docs"]);
    assert_eq!(h.cursor_name(), "alpha.txt");
    h.wait("directory size", |a| {
        a.panels[0]
            .tab()
            .entries
            .iter()
            .any(|e| e.name == "docs" && e.dir_size == Some(6))
    });
}

#[test]
fn shift_arrows_select_while_moving() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::ArrowDown, SHIFT);
    h.press(Key::ArrowDown, SHIFT);
    assert_eq!(h.selected(0), ["alpha.txt", "beta.txt"]);
    assert_eq!(h.cursor_name(), "gamma.rs");
    h.press(Key::Home, NONE);
    h.press(Key::End, SHIFT);
    assert_eq!(h.selected(0), ["docs", "alpha.txt", "beta.txt", "gamma.rs"]);
}

#[test]
fn numpad_plus_selects_a_group() {
    let mut h = harness();
    h.key_text(Key::Plus, Some(Key::Plus), NONE, Some("+"));
    assert!(matches!(h.input().kind, InputKind::SelectGroup { select: true, .. }));
    assert!(h.app.cmd.is_empty(), "the '+' must not reach the command line");
    h.answer_input("*.txt");
    assert!(h.app.dialog.is_none());
    assert_eq!(h.selected(0), ["alpha.txt", "beta.txt"]);
    assert_eq!(h.app.last_select_mask, "*.txt");
}

#[test]
fn numpad_minus_unselects_a_group() {
    let mut h = harness();
    h.press(Key::A, CTRL);
    h.key_text(Key::Minus, Some(Key::Minus), NONE, Some("-"));
    assert!(matches!(h.input().kind, InputKind::SelectGroup { select: false, .. }));
    h.answer_input("*.txt");
    assert_eq!(h.selected(0), ["docs", "gamma.rs"]);
}

#[test]
fn main_keyboard_plus_goes_to_the_command_line() {
    let mut h = harness();
    // '+' typed on the main keyboard: logical Plus, physical key '='.
    h.key_text(Key::Plus, Some(Key::Equals), SHIFT, Some("+"));
    assert!(h.app.dialog.is_none());
    assert_eq!(h.app.cmd, "+");
}

#[test]
fn star_inverts_the_selection() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::Insert, NONE);
    h.type_text("*");
    assert_eq!(h.selected(0), ["beta.txt", "gamma.rs"], "files only, like Num*");
}

#[test]
fn ctrl_a_and_ctrl_minus_select_and_unselect_all() {
    let mut h = harness();
    h.press(Key::A, CTRL);
    assert_eq!(h.selected(0), ["docs", "alpha.txt", "beta.txt", "gamma.rs"]);
    h.key_text(Key::Minus, Some(Key::Minus), CTRL, None);
    assert!(h.selected(0).is_empty());
    h.key_text(Key::Plus, Some(Key::Plus), CTRL, None);
    assert_eq!(h.selected(0).len(), 4, "Ctrl+Num+ selects all");
}

#[test]
fn alt_plus_selects_the_same_extension() {
    let mut h = harness();
    h.goto("beta.txt");
    h.key_text(Key::Plus, Some(Key::Plus), ALT, None);
    assert_eq!(h.selected(0), ["alpha.txt", "beta.txt"]);
    h.key_text(Key::Minus, Some(Key::Minus), ALT, None);
    assert!(h.selected(0).is_empty());
}

#[test]
fn shift_f2_compares_directories() {
    let mut h = harness();
    let src = h.left.join("beta.txt");
    let dst = h.right.join("beta.txt");
    fs::copy(&src, &dst).unwrap();
    let mtime = fs::metadata(&src).unwrap().modified().unwrap();
    fs::File::options()
        .write(true)
        .open(&dst)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    h.press(Key::R, CTRL);
    h.press(Key::Tab, NONE);
    h.press(Key::R, CTRL);
    h.press(Key::F2, SHIFT);
    assert_eq!(
        h.selected(0),
        ["alpha.txt", "gamma.rs"],
        "files missing on the other side"
    );
    assert!(h.selected(1).is_empty());
}

// ------------------------------------------------------------------ command line & quick search

#[test]
fn typed_text_goes_to_the_command_line() {
    let mut h = harness();
    h.key_text(Key::L, Some(Key::L), NONE, Some("l"));
    h.key_text(Key::S, Some(Key::S), NONE, Some("s"));
    assert_eq!(h.app.cmd, "ls");
    h.key_text(Key::Space, Some(Key::Space), NONE, Some(" "));
    assert_eq!(
        h.app.cmd, "ls ",
        "Space types a space once the command line is not empty"
    );
    assert!(h.selected(0).is_empty());
    h.press(Key::Backspace, NONE);
    assert_eq!(h.app.cmd, "ls");
    assert_eq!(h.dir(0), h.left, "Backspace edits the command line instead of going up");
    h.press(Key::Escape, NONE);
    assert!(h.app.cmd.is_empty());
}

#[test]
fn command_line_caret_editing() {
    let mut h = harness();
    h.type_text("ac");
    h.press(Key::ArrowLeft, NONE);
    h.type_text("b");
    assert_eq!(h.app.cmd, "abc");
    h.press(Key::Home, NONE);
    h.press(Key::Delete, NONE);
    assert_eq!(h.app.cmd, "bc");
}

#[test]
fn ctrl_enter_and_ctrl_p_fill_the_command_line() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::Enter, CTRL);
    assert_eq!(h.app.cmd, "alpha.txt ");
    h.press(Key::Escape, NONE);
    h.press(Key::Enter, ctrl_shift());
    assert_eq!(
        h.app.cmd,
        format!("{} ", util::quote_arg(&h.left.join("alpha.txt").to_string_lossy()))
    );
    h.press(Key::Escape, NONE);
    h.press(Key::P, CTRL);
    assert_eq!(h.app.cmd, format!("{}{}", h.left.display(), std::path::MAIN_SEPARATOR));
}

#[test]
fn alt_f8_and_ctrl_e_recall_commands() {
    let mut h = harness();
    h.type_text("cd docs");
    h.press(Key::Enter, NONE);
    h.press(Key::E, CTRL);
    assert_eq!(h.app.cmd, "cd docs");
    h.press(Key::Escape, NONE);
    h.press(Key::F8, ALT);
    assert!(matches!(&h.app.dialog, Some(Dialog::Chooser(c)) if c.kind == ChooserKind::CmdHistory));
    h.press(Key::Enter, NONE);
    assert_eq!(h.app.cmd, "cd docs");
}

#[test]
fn alt_letters_start_quick_search() {
    let mut h = harness();
    h.key_text(Key::G, Some(Key::G), ALT, Some("g"));
    assert_eq!(h.cursor_name(), "gamma.rs");
    assert!(h.app.cmd.is_empty());
    h.key_text(Key::B, Some(Key::B), ALT, Some("b"));
    assert!(h.app.quick.is_some());
    h.press(Key::Escape, NONE);
    assert!(h.app.quick.is_none());
    h.key_text(Key::B, Some(Key::B), ALT, Some("b"));
    assert_eq!(h.cursor_name(), "beta.txt");
    h.press(Key::ArrowDown, NONE);
    assert_eq!(
        h.cursor_name(),
        "beta.txt",
        "Down jumps to the next match (there is none)"
    );
    h.press(Key::Backspace, NONE);
    assert!(h.app.quick.is_none(), "deleting the last character closes quick search");
}

#[test]
fn quick_search_with_plain_letters_when_configured() {
    let mut h = harness();
    h.app.settings.quick_search_letters = true;
    h.type_text("b");
    assert_eq!(h.cursor_name(), "beta.txt");
    assert!(h.app.cmd.is_empty());
}

#[test]
fn quick_search_enter_opens_the_match() {
    let mut h = harness();
    h.key_text(Key::D, Some(Key::D), ALT, Some("d"));
    h.press(Key::Enter, NONE);
    assert_eq!(h.dir(0), h.left.join("docs"));
}

#[test]
fn ctrl_s_quick_filter() {
    let mut h = harness();
    h.press(Key::S, CTRL);
    h.type_text("ta");
    assert_eq!(h.names(0), ["..", "beta.txt"]);
    h.press(Key::Enter, NONE);
    assert!(h.app.quick.is_none());
    assert_eq!(h.names(0), ["..", "beta.txt"], "the filter stays after Enter");
    h.press(Key::Escape, NONE);
    assert_eq!(h.names(0).len(), 5, "Esc removes the filter");
}

// ------------------------------------------------------------------ view, sort, tabs

#[test]
fn ctrl_f3_to_f7_sort() {
    let mut h = harness();
    h.press(Key::F3, CTRL);
    assert!(h.app.tab().sort_desc, "Ctrl+F3 on name-sorted list reverses");
    h.press(Key::F6, CTRL);
    assert_eq!(h.app.tab().sort, SortMode::Size);
    assert_eq!(&h.names(0)[2..], ["gamma.rs", "alpha.txt", "beta.txt"]);
    h.press(Key::F4, CTRL);
    assert_eq!(h.app.tab().sort, SortMode::Ext);
    h.press(Key::F5, CTRL);
    assert_eq!(h.app.tab().sort, SortMode::Date);
    h.press(Key::F7, CTRL);
    assert_eq!(h.app.tab().sort, SortMode::Unsorted);
}

#[test]
fn ctrl_f1_f2_switch_brief_and_full_view() {
    let mut h = harness();
    h.press(Key::F1, CTRL);
    assert_eq!(h.app.tab().view, ViewMode::Brief);
    h.press(Key::ArrowRight, NONE);
    assert_eq!(h.cursor_name(), "gamma.rs", "Right moves one column in brief view");
    h.press(Key::F2, CTRL);
    assert_eq!(h.app.tab().view, ViewMode::Full);
}

#[test]
fn ctrl_f12_custom_mask_and_ctrl_f10_show_all() {
    let mut h = harness();
    h.press(Key::F12, CTRL);
    h.answer_input("*.rs");
    assert_eq!(h.names(0), ["..", "docs", "gamma.rs"]);
    h.press(Key::F10, CTRL);
    assert_eq!(h.names(0).len(), 5);
}

#[cfg(unix)]
#[test]
fn ctrl_h_toggles_hidden_files() {
    let mut h = harness();
    fs::write(h.left.join(".dotfile"), "x").unwrap();
    h.press(Key::R, CTRL);
    assert!(!h.names(0).contains(&".dotfile".to_string()));
    h.press(Key::H, CTRL);
    assert!(h.names(0).contains(&".dotfile".to_string()));
    h.press(Key::H, CTRL);
    assert!(!h.names(0).contains(&".dotfile".to_string()));
}

#[test]
fn ctrl_t_w_tab_manage_folder_tabs() {
    let mut h = harness();
    h.press(Key::T, CTRL);
    assert_eq!(h.app.panels[0].tabs.len(), 2);
    assert_eq!(h.app.panels[0].active, 1);
    h.press(Key::Tab, CTRL);
    assert_eq!(h.app.panels[0].active, 0);
    h.press(Key::Tab, ctrl_shift());
    assert_eq!(h.app.panels[0].active, 1);
    h.press(Key::W, CTRL);
    assert_eq!(h.app.panels[0].tabs.len(), 1);
    h.press(Key::W, CTRL);
    assert_eq!(h.app.panels[0].tabs.len(), 1, "the last tab cannot be closed");
}

#[test]
fn ctrl_up_opens_directory_in_new_tab() {
    let mut h = harness();
    h.goto("docs");
    h.press(Key::ArrowUp, CTRL);
    assert_eq!(h.app.panels[0].tabs.len(), 2);
    assert_eq!(h.dir(0), h.left.join("docs"));
    h.press(Key::ArrowUp, ctrl_shift());
    assert_eq!(
        h.app.panels[1].tabs.len(),
        2,
        "Ctrl+Shift+Up opens it in the other panel"
    );
}

#[test]
fn ctrl_b_branch_view_lists_files_of_subdirectories() {
    let mut h = harness();
    h.press(Key::B, CTRL);
    assert!(matches!(h.app.tab().loc, Location::List { .. }));
    let sep = std::path::MAIN_SEPARATOR;
    assert!(h.names(0).contains(&format!("docs{sep}readme.md")));
    h.press(Key::Backspace, NONE);
    assert_eq!(h.dir(0), h.left);
    assert!(h.app.tab().loc.is_fs());
}

// ------------------------------------------------------------------ file operations

#[test]
fn f5_copies_to_the_other_panel() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::F5, NONE);
    assert!(matches!(h.input().kind, InputKind::CopyTo { is_move: false, .. }));
    let expected = format!("{}{}", h.right.display(), std::path::MAIN_SEPARATOR);
    assert_eq!(h.input().value, expected, "target defaults to the other panel");
    h.press(Key::Enter, NONE);
    h.wait_ops();
    assert_eq!(fs::read_to_string(h.right.join("alpha.txt")).unwrap(), "aaaaa");
    assert!(h.left.join("alpha.txt").exists());
    assert!(
        h.names(1).contains(&"alpha.txt".to_string()),
        "target panel is refreshed"
    );
}

#[test]
fn f5_copies_all_selected_files_and_clears_selection() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::Insert, NONE);
    h.press(Key::Insert, NONE);
    h.press(Key::F5, NONE);
    assert!(h.input().label.contains("2 file(s)"));
    h.press(Key::Enter, NONE);
    h.wait_ops();
    assert!(h.right.join("alpha.txt").exists() && h.right.join("beta.txt").exists());
    assert!(h.selected(0).is_empty());
}

#[test]
fn f6_moves_to_the_other_panel() {
    let mut h = harness();
    h.goto("beta.txt");
    h.press(Key::F6, NONE);
    assert!(matches!(h.input().kind, InputKind::CopyTo { is_move: true, .. }));
    h.press(Key::Enter, NONE);
    h.wait_ops();
    assert!(h.right.join("beta.txt").exists());
    assert!(!h.left.join("beta.txt").exists());
    assert!(!h.names(0).contains(&"beta.txt".to_string()));
}

#[test]
fn shift_f5_copies_within_the_same_directory() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::F5, SHIFT);
    assert_eq!(h.input().value, "alpha.txt");
    h.answer_input("alpha copy.txt");
    h.wait_ops();
    assert_eq!(fs::read_to_string(h.left.join("alpha copy.txt")).unwrap(), "aaaaa");
}

#[test]
fn f7_creates_a_directory_and_focuses_it() {
    let mut h = harness();
    h.press(Key::F7, NONE);
    assert!(matches!(h.input().kind, InputKind::Mkdir));
    h.answer_input("new/inner");
    assert!(h.left.join("new/inner").is_dir());
    assert_eq!(h.cursor_name(), "new");
}

#[test]
fn escape_cancels_a_dialog() {
    let mut h = harness();
    h.press(Key::F7, NONE);
    h.press(Key::Escape, NONE);
    assert!(h.app.dialog.is_none());
    assert_eq!(h.names(0).len(), 5);
}

#[test]
fn shift_f8_deletes_after_confirmation() {
    let mut h = harness();
    h.goto("gamma.rs");
    h.press(Key::F8, SHIFT);
    match &h.app.dialog {
        Some(Dialog::Confirm {
            action: ConfirmAction::Delete { paths, trash },
            ..
        }) => {
            assert_eq!(paths, &[h.left.join("gamma.rs")]);
            assert!(!trash);
        }
        _ => panic!("Shift+F8 asks for confirmation"),
    }
    h.press(Key::Enter, NONE);
    h.wait_ops();
    assert!(!h.left.join("gamma.rs").exists());
}

#[test]
fn delete_key_and_escape_keep_the_file() {
    let mut h = harness();
    h.goto("gamma.rs");
    h.press(Key::Delete, NONE);
    assert!(matches!(h.app.dialog, Some(Dialog::Confirm { .. })));
    h.press(Key::Escape, NONE);
    assert!(h.app.dialog.is_none());
    assert!(h.left.join("gamma.rs").exists());
}

#[test]
fn shift_delete_as_cut_event_deletes_permanently() {
    // On Windows egui reports Shift+Del as a Cut event.
    let mut h = harness();
    h.goto("gamma.rs");
    h.frame_with(vec![Event::Cut], SHIFT);
    assert!(matches!(
        h.app.dialog,
        Some(Dialog::Confirm {
            action: ConfirmAction::Delete { trash: false, .. },
            ..
        })
    ));
}

#[test]
fn shift_f6_renames_in_place() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::F6, SHIFT);
    assert_eq!(h.app.rename.as_ref().map(|r| r.text.as_str()), Some("alpha.txt"));
    h.frame(vec![]);
    h.app.rename.as_mut().unwrap().text = "omega.txt".into();
    h.press(Key::Enter, NONE);
    assert!(h.app.rename.is_none());
    assert!(h.left.join("omega.txt").exists());
    assert!(!h.left.join("alpha.txt").exists());
    assert_eq!(h.cursor_name(), "omega.txt");
}

#[test]
fn shift_f6_escape_cancels_rename() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::F6, SHIFT);
    h.frame(vec![]);
    h.app.rename.as_mut().unwrap().text = "nope.txt".into();
    h.press(Key::Escape, NONE);
    assert!(h.app.rename.is_none());
    assert!(h.left.join("alpha.txt").exists());
}

#[test]
fn clipboard_copy_and_paste_files() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.frame(vec![Event::Copy]);
    let text = h
        .app
        .clipboard
        .as_ref()
        .map(|c| c.text.clone())
        .expect("Ctrl+C copies files");
    h.press(Key::Tab, NONE);
    h.frame(vec![Event::Paste(text)]);
    h.wait_ops();
    assert!(h.right.join("alpha.txt").exists());
    assert!(h.left.join("alpha.txt").exists());
}

#[test]
fn clipboard_cut_and_paste_moves_files() {
    let mut h = harness();
    h.goto("beta.txt");
    h.frame_with(vec![Event::Cut], CTRL);
    let text = h.app.clipboard.as_ref().unwrap().text.clone();
    h.press(Key::Tab, NONE);
    h.frame(vec![Event::Paste(text)]);
    h.wait_ops();
    assert!(h.right.join("beta.txt").exists());
    assert!(!h.left.join("beta.txt").exists());
}

#[test]
fn pasting_foreign_text_goes_to_the_command_line() {
    let mut h = harness();
    h.frame(vec![Event::Paste("echo hi".into())]);
    assert_eq!(h.app.cmd, "echo hi");
}

#[test]
fn alt_f5_packs_and_archives_can_be_browsed_extracted_and_unpacked() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::F5, ALT);
    let zip = h.right.join("alpha.zip");
    assert_eq!(h.input().value, zip.to_string_lossy());
    h.press(Key::Enter, NONE);
    h.wait_ops();
    assert!(zip.is_file());

    // Enter on the zip browses into it
    h.press(Key::Tab, NONE);
    h.goto("alpha.zip");
    h.press(Key::Enter, NONE);
    assert!(matches!(h.app.tab().loc, Location::Archive { .. }));
    assert_eq!(h.names(1), ["..", "alpha.txt"]);

    // F5 inside the archive extracts
    h.goto("alpha.txt");
    h.press(Key::F5, NONE);
    assert!(matches!(h.input().kind, InputKind::ExtractTo { .. }));
    let extracted = h.left.join("extracted");
    h.answer_input(&extracted.to_string_lossy());
    h.wait_ops();
    assert_eq!(fs::read_to_string(extracted.join("alpha.txt")).unwrap(), "aaaaa");

    // Backspace leaves the archive with the cursor on it
    h.press(Key::Backspace, NONE);
    assert_eq!(h.dir(1), h.right);
    assert_eq!(h.cursor_name(), "alpha.zip");

    // Alt+F9 unpacks
    h.press(Key::F9, ALT);
    assert!(matches!(h.input().kind, InputKind::UnpackTo { .. }));
    let out = h.right.join("out");
    h.answer_input(&out.to_string_lossy());
    h.wait_ops();
    assert!(out.join("alpha.txt").is_file());
}

#[test]
fn alt_shift_f5_packs_and_moves() {
    let mut h = harness();
    h.goto("gamma.rs");
    h.press(Key::F5, alt_shift());
    assert_eq!(
        h.input().check.as_ref().map(|c| c.1),
        Some(true),
        "'move to archive' is pre-checked"
    );
    h.press(Key::Enter, NONE);
    h.wait_ops();
    assert!(h.right.join("gamma.zip").is_file());
    assert!(!h.left.join("gamma.rs").exists());
}

// ------------------------------------------------------------------ viewer & tools

#[test]
fn f3_opens_the_lister() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::F3, NONE);
    assert_eq!(h.app.viewers.len(), 1);
    assert_eq!(h.app.viewers[0].path, h.left.join("alpha.txt"));
    h.frame(vec![]);
    h.app.viewers[0].open = false;
    h.frame(vec![]);
    assert!(h.app.viewers.is_empty());
}

#[test]
fn f3_on_a_directory_computes_its_size() {
    let mut h = harness();
    h.goto("docs");
    h.press(Key::F3, NONE);
    assert!(h.app.viewers.is_empty());
    h.wait("directory size", |a| {
        a.panels[0]
            .tab()
            .entries
            .iter()
            .any(|e| e.name == "docs" && e.dir_size == Some(6))
    });
}

#[test]
fn ctrl_q_quick_view_follows_the_cursor() {
    let mut h = harness();
    h.press(Key::Q, CTRL);
    h.goto("alpha.txt");
    assert_eq!(
        h.app.qv.as_ref().map(|v| v.path.clone()),
        Some(h.left.join("alpha.txt"))
    );
    h.press(Key::ArrowDown, NONE);
    h.frame(vec![]);
    assert_eq!(h.app.qv.as_ref().map(|v| v.path.clone()), Some(h.left.join("beta.txt")));
    h.press(Key::Q, CTRL);
    assert!(h.app.qv.is_none());
}

#[test]
fn ctrl_l_shows_occupied_space() {
    let mut h = harness();
    h.press(Key::A, CTRL);
    h.press(Key::L, CTRL);
    h.wait("size summary", |a| matches!(a.dialog, Some(Dialog::Message { .. })));
    match &h.app.dialog {
        Some(Dialog::Message { text, .. }) => assert!(text.contains("25 bytes"), "{text}"),
        _ => unreachable!(),
    }
}

#[test]
fn alt_enter_shows_properties() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::Enter, ALT);
    match &h.app.dialog {
        Some(Dialog::Properties { lines, .. }) => {
            assert!(lines.iter().any(|(k, v)| k == "Name" && v == "alpha.txt"));
            assert!(lines.iter().any(|(k, v)| k == "Size" && v.starts_with("5 bytes")));
        }
        _ => panic!("Alt+Enter shows properties"),
    }
}

#[test]
fn alt_f7_opens_find_files_in_the_current_directory() {
    let mut h = harness();
    h.press(Key::F7, ALT);
    match &h.app.dialog {
        Some(Dialog::Find(f)) => assert_eq!(PathBuf::from(&f.dir), h.left),
        _ => panic!("Alt+F7 opens Find files"),
    }
    h.press(Key::Escape, NONE);
    assert!(h.app.dialog.is_none());
}

#[test]
fn find_feed_to_listbox_shows_results_in_the_panel() {
    let mut h = harness();
    let items = vec![h.left.join("docs/readme.md")];
    let base = h.left.clone();
    let ctx = h.ctx.clone();
    h.app.handle_dialog_out(
        &ctx,
        DlgOut::FindFeed {
            base,
            items,
            masks: "*.md".into(),
        },
    );
    h.frame(vec![]);
    assert!(matches!(h.app.tab().loc, Location::List { .. }));
    assert_eq!(h.names(0).len(), 2);
    assert_eq!(h.app.last_find_mask, "*.md");
}

#[test]
fn ctrl_m_opens_multi_rename_for_the_selection() {
    let mut h = harness();
    h.goto("alpha.txt");
    h.press(Key::Insert, NONE);
    h.press(Key::Insert, NONE);
    h.press(Key::M, CTRL);
    match &h.app.dialog {
        Some(Dialog::MultiRename(m)) => assert_eq!(m.files.len(), 2),
        _ => panic!("Ctrl+M opens the Multi-Rename tool"),
    }
    h.frame(vec![]);
    h.press(Key::Escape, NONE);
    assert!(h.app.dialog.is_none());
}

#[test]
fn f1_opens_help() {
    let mut h = harness();
    h.press(Key::F1, NONE);
    assert!(matches!(h.app.dialog, Some(Dialog::Help)));
    h.frame(vec![]);
    h.press(Key::Escape, NONE);
    assert!(h.app.dialog.is_none());
}

// ------------------------------------------------------------------ mouse & misc

#[test]
fn mouse_click_moves_cursor_and_double_click_opens() {
    let mut h = harness();
    let p = h.row_pos(0, 2);
    h.click(p);
    assert_eq!(h.cursor_name(), "alpha.txt");
    let docs = h.row_pos(0, 1);
    h.click(docs);
    h.click(docs);
    assert_eq!(h.dir(0), h.left.join("docs"), "double-click enters the directory");
}

#[test]
fn long_paths_are_shortened_from_the_front() {
    let mut h = harness();
    let deep = h
        .left
        .join("a_rather_long_directory_name_number_one")
        .join("another_quite_long_directory_name_two")
        .join("and_a_third_long_directory_name_three")
        .join("the_current_folder");
    fs::create_dir_all(&deep).unwrap();
    h.type_text(&format!("cd {}", deep.display()));
    h.press(Key::Enter, NONE);
    h.frame(vec![]);
    assert_eq!(h.dir(0), deep);
    let header = h.app.header_text[0].clone();
    assert!(header.starts_with('…'), "{header}");
    let tail = format!("the_current_folder{}*.*", std::path::MAIN_SEPARATOR);
    assert!(header.ends_with(&tail), "the current folder stays visible: {header}");
    assert!(!h.app.header_text[1].starts_with('…'), "short paths are shown in full");
    // The long prompt is shortened too, so the command line keeps most of the width.
    assert!(h.app.cmd_rect.width() > 1280.0 * 0.55, "{:?}", h.app.cmd_rect);
}

#[test]
fn command_line_field_fills_the_rest_of_the_line() {
    let mut h = harness();
    h.frame(vec![]);
    let r = h.app.cmd_rect;
    assert!(r.max.x > 1280.0 - 24.0, "{r:?}");
}

#[test]
fn quick_clicks_on_different_rows_are_not_a_double_click() {
    let mut h = harness();
    let docs = h.row_pos(0, 1);
    let alpha = h.row_pos(0, 2);
    h.click(docs);
    h.click(alpha);
    assert_eq!(h.dir(0), h.left, "nothing was opened");
    assert_eq!(h.cursor_name(), "alpha.txt");
}

#[test]
fn clicking_the_other_panel_activates_it() {
    let mut h = harness();
    let p = h.row_pos(1, 0);
    h.click(p);
    assert_eq!(h.app.active, 1);
}

#[test]
fn dragging_files_to_the_other_panel_asks_to_copy() {
    let mut h = harness();
    let start = h.row_pos(0, 2); // alpha.txt
    let target = h.row_pos(1, 0);
    h.frame(vec![Event::PointerMoved(start)]);
    h.frame(vec![Event::PointerButton {
        pos: start,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: NONE,
    }]);
    h.frame(vec![Event::PointerMoved(start + egui::vec2(30.0, 0.0))]);
    h.frame(vec![Event::PointerMoved(target)]);
    h.frame(vec![Event::PointerButton {
        pos: target,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: NONE,
    }]);
    match &h.app.dialog {
        Some(Dialog::Input(InputDialog {
            kind: InputKind::CopyTo {
                sources,
                is_move: false,
            },
            ..
        })) => {
            assert_eq!(sources, &[h.left.join("alpha.txt")]);
        }
        _ => panic!("dropping on the other panel opens the copy dialog"),
    }
}

/// A file dropped from another application (egui models these as a trait object).
#[derive(Debug)]
struct TestDrop(PathBuf);

impl egui::DroppedFile for TestDrop {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn dropped_files_from_other_apps_open_the_copy_dialog() {
    let mut h = harness();
    let f = h._tmp.path().join("outside.txt");
    fs::write(&f, "x").unwrap();
    let dropped: egui::DroppedFileHandle = std::sync::Arc::new(TestDrop(f.clone()));
    h.run(RawInput {
        dropped_files: vec![dropped],
        ..Default::default()
    });
    assert!(
        matches!(&h.app.dialog, Some(Dialog::Input(d)) if matches!(&d.kind, InputKind::CopyTo { sources, .. } if sources == std::slice::from_ref(&f)))
    );
}

#[test]
fn every_dialog_renders_in_both_themes() {
    for dark in [false, true] {
        let mut h = harness();
        h.app.settings.dark_mode = dark;
        let dir = h.left.clone();
        let dialogs: Vec<Dialog> = vec![
            Dialog::Help,
            Dialog::Options(Box::new(h.app.settings.clone())),
            Dialog::Message {
                title: "t".into(),
                text: "x".into(),
            },
            Dialog::Find(FindDialog::new(dir.clone(), "*".into())),
            Dialog::MultiRename(MultiRename::new(dir.clone(), vec![dir.join("alpha.txt")])),
            Dialog::Properties {
                title: "p".into(),
                lines: vec![("a".into(), "b".into())],
            },
        ];
        for d in dialogs {
            h.app.dialog = Some(d);
            h.frame(vec![]);
            h.frame(vec![]);
            assert!(h.app.dialog.is_some());
        }
        h.app.dialog = None;
        h.press(Key::F1, CTRL);
        h.press(Key::Q, CTRL);
        h.frame(vec![]);
    }
}

#[test]
fn settings_survive_a_save_and_restore() {
    let mut h = harness();
    h.press(Key::F6, CTRL);
    h.press(Key::T, CTRL);
    h.app.hotlist.push(h.right.clone());
    let st = h.app.persisted();
    assert_eq!(st.left.tabs.len(), 2);
    assert_eq!(st.left.tabs[0].sort, SortMode::Size);
    let restored = App::with_state(egui::Context::default(), st, &[]);
    assert_eq!(restored.panels[0].tabs.len(), 2);
    assert_eq!(restored.panels[0].tabs[0].sort, SortMode::Size);
    assert_eq!(restored.hotlist, [h.right.clone()]);
    assert_eq!(restored.panels[1].tab().loc.fs_dir(), h.right);
}

// ------------------------------------------------------------------ main menu

/// The label and check mark of the main menu item that runs `a`.
fn menu_entry(app: &App, a: Action) -> (String, Option<bool>) {
    app.menu_model()
        .into_iter()
        .flat_map(|m| m.items)
        .find_map(|it| match it {
            MenuItem::Item {
                label, action, checked, ..
            } if action == a => Some((label, checked)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no menu item for {a:?}"))
}

fn is_mkdir_dialog(app: &App) -> bool {
    matches!(&app.dialog, Some(Dialog::Input(d)) if matches!(d.kind, InputKind::Mkdir))
}

#[test]
fn menu_check_marks_and_labels_follow_the_state() {
    let mut h = harness();
    let hidden = h.app.settings.show_hidden;
    assert_eq!(menu_entry(&h.app, Action::ViewFull), ("Full".into(), Some(true)));
    assert_eq!(menu_entry(&h.app, Action::ViewBrief).1, Some(false));
    assert_eq!(
        menu_entry(&h.app, Action::SortName),
        ("Sort by name ↑".into(), Some(true))
    );
    assert_eq!(
        menu_entry(&h.app, Action::SortSize),
        ("Sort by size".into(), Some(false))
    );
    assert_eq!(menu_entry(&h.app, Action::QuickView).1, Some(false));
    assert_eq!(menu_entry(&h.app, Action::ToggleHidden).1, Some(hidden));
    assert_eq!(
        menu_entry(&h.app, Action::Reread).1,
        None,
        "a plain item has no check mark"
    );

    h.press(Key::F1, CTRL); // brief view
    h.press(Key::F3, CTRL); // sort by name, descending
    h.press(Key::H, CTRL); // hidden files
    h.press(Key::Q, CTRL); // quick view
    assert_eq!(menu_entry(&h.app, Action::ViewBrief).1, Some(true));
    assert_eq!(menu_entry(&h.app, Action::ViewFull).1, Some(false));
    assert_eq!(
        menu_entry(&h.app, Action::SortName),
        ("Sort by name ↓".into(), Some(true))
    );
    assert_eq!(menu_entry(&h.app, Action::ToggleHidden).1, Some(!hidden));
    assert_eq!(menu_entry(&h.app, Action::QuickView).1, Some(true));
}

#[test]
fn menu_about_shows_the_version() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    h.app.menu_clicked(&ctx, Action::About);
    match &h.app.dialog {
        Some(Dialog::Message { title, text }) => {
            assert_eq!(title, "About Dual Commander");
            assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
        }
        _ => panic!("About opens no message box"),
    }
}

#[test]
fn menu_clicks_wait_for_the_open_dialog() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    h.app.menu_clicked(&ctx, Action::Mkdir);
    assert!(is_mkdir_dialog(&h.app), "a menu click runs its action");
    // The macOS menu bar stays clickable over a dialog: a click must not replace it.
    h.app.menu_clicked(&ctx, Action::About);
    assert!(is_mkdir_dialog(&h.app));
    h.press(Key::Escape, NONE);
    assert!(h.app.dialog.is_none());
    h.app.menu_clicked(&ctx, Action::About);
    assert!(matches!(h.app.dialog, Some(Dialog::Message { .. })));
}

#[test]
fn macos_menu_bar_has_about_and_quit_only_in_the_application_menu() {
    let h = harness();
    let full = h.app.menu_model();
    let mac = crate::menu::macos_menus(full.clone());
    let titles = |ms: &[Menu]| ms.iter().map(|m| m.title).collect::<Vec<_>>();
    assert_eq!(titles(&mac), titles(&full), "every menu stays");
    let app_menu_item = |it: &MenuItem| {
        matches!(
            it,
            MenuItem::Item {
                action: Action::About | Action::Quit,
                ..
            }
        )
    };
    for m in &mac {
        assert!(!m.items.iter().any(app_menu_item), "{}", m.title);
        let sep = |it: Option<&MenuItem>| matches!(it, Some(MenuItem::Separator));
        assert!(
            !sep(m.items.first()) && !sep(m.items.last()),
            "{}: separator at an end",
            m.title
        );
        assert!(
            !m.items.windows(2).any(|w| sep(w.first()) && sep(w.get(1))),
            "{}: two separators in a row",
            m.title
        );
    }
    let actions = |ms: Vec<Menu>| {
        ms.into_iter()
            .flat_map(|m| m.items)
            .filter(|it| !matches!(it, MenuItem::Separator) && !app_menu_item(it))
            .collect::<Vec<_>>()
    };
    assert_eq!(actions(mac), actions(full), "all other items stay, in order");
}
