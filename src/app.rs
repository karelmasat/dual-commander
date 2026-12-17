//! Application state, keyboard handling (Total Commander key map) and actions.

use crate::config::{Persisted, Settings, SortMode, ViewMode, STORAGE_KEY};
use crate::dialogs::{
    self, Chooser, ChooserItem, ChooserKind, ChooserValue, ConfirmAction, Dialog, DlgOut, FindDialog, InputDialog,
    InputKind,
};
use crate::drives::{self, SharedDrives};
use crate::listing::{Entry, Location};
use crate::multirename::MultiRename;
use crate::ops::{self, OpHandle, OpKind, OpRequest};
use crate::panel::{Panel, ShowFilter, Tab};
use crate::theme::{self, Colors};
use crate::util;
use crate::viewer::Viewer;
use eframe::egui::{self, Event, Key, Modifiers, Rect};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Help,
    About,
    Reread,
    CompareDirs,
    View,
    ViewCursorOnly,
    Edit,
    EditNew,
    Copy,
    CopySameDir,
    Move,
    RenameInline,
    Mkdir,
    Delete,
    DeletePermanent,
    Pack,
    PackMove,
    Unpack,
    Find,
    Quit,
    DriveLeft,
    DriveRight,
    CmdHistory,
    ViewBrief,
    ViewFull,
    SortName,
    SortExt,
    SortDate,
    SortSize,
    Unsorted,
    ShowAll,
    ShowPrograms,
    ShowCustom,
    ToggleHidden,
    SwitchPanel,
    NextTab,
    PrevTab,
    NewTab,
    CloseTab,
    CloseOtherTabs,
    OpenInNewTab,
    OpenInOtherNewTab,
    Enter,
    Parent,
    Root,
    OpenUnderCursor,
    ShowInLeft,
    ShowInRight,
    HistBack,
    HistForward,
    HistList,
    SelectGroup,
    SelectGroupDirs,
    UnselectGroup,
    SelectAll,
    SelectAllDirs,
    UnselectAll,
    InvertSel,
    InvertSelAll,
    RestoreSel,
    SelectSameExt,
    UnselectSameExt,
    CopyClipboard,
    CutClipboard,
    PasteClipboard,
    Hotlist,
    CalcSpace,
    CalcAllDirs,
    MultiRename,
    PathToCmd,
    NameToCmd,
    FullNameToCmd,
    QuickView,
    QuickFilter,
    Swap,
    SwapWithTabs,
    TargetEqualsSource,
    BranchView,
    Properties,
    Terminal,
    Options,
    ToggleDark,
    CopyNames,
    CopyFullNames,
    FontBigger,
    FontSmaller,
    GoToPath,
    RunInTerminal,
}

pub struct FileClip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    pub text: String,
}

pub struct QuickSearch {
    pub side: usize,
    pub text: String,
    pub filter: bool,
}

pub struct InlineRename {
    pub side: usize,
    pub index: usize,
    pub text: String,
    pub orig: String,
    pub started: bool,
}

pub struct DragFiles {
    pub side: usize,
    pub paths: Vec<PathBuf>,
}

/// Background directory size calculation (Space, Ctrl+L, Alt+Shift+Enter).
/// A directory size result: (directory, bytes, files, subdirectories).
pub type SizeResult = (PathBuf, u64, u64, u64);

pub struct SizeJob {
    pub side: usize,
    pub results: Arc<Mutex<Vec<SizeResult>>>,
    pub done: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
    pub summary: bool,
    pub files_bytes: u64,
    pub files_count: u64,
}

pub struct App {
    pub(crate) panels: [Panel; 2],
    pub(crate) active: usize,
    pub(crate) settings: Settings,
    pub(crate) hotlist: Vec<PathBuf>,
    pub(crate) cmd_history: Vec<String>,
    pub(crate) last_select_mask: String,
    pub(crate) last_find_mask: String,
    pub(crate) cmd: String,
    pub(crate) cmd_cursor: usize,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) ops: Vec<OpHandle>,
    pub(crate) next_id: u64,
    pub(crate) viewers: Vec<Viewer>,
    pub(crate) quick_view: bool,
    pub(crate) qv: Option<Viewer>,
    pub(crate) drives: SharedDrives,
    pub(crate) key_queue: Vec<Event>,
    pub(crate) reinject: Vec<Event>,
    pub(crate) modifiers: Modifiers,
    pub(crate) clipboard: Option<FileClip>,
    pub(crate) quick: Option<QuickSearch>,
    pub(crate) split: f32,
    pub(crate) last_poll: f64,
    pub(crate) status: Option<(String, f64)>,
    pub(crate) drag: Option<DragFiles>,
    pub(crate) list_rects: [Rect; 2],
    /// Last primary click on a panel row (side, row, time), for double-click detection.
    pub(crate) last_click: Option<(usize, usize, f64)>,
    /// Text shown in each panel's path header in the last frame (after eliding).
    pub(crate) header_text: [String; 2],
    /// Screen rectangle of the command-line field in the last frame.
    pub(crate) cmd_rect: Rect,
    pub(crate) rename: Option<InlineRename>,
    pub(crate) colors: Colors,
    pub(crate) applied_style: Option<(bool, f32)>,
    pub(crate) size_jobs: Vec<SizeJob>,
    pub(crate) now: f64,
    pub(crate) ctx: egui::Context,
    /// macOS: the main menu in the system menu bar. `None` in the tests (and if it
    /// could not be built), which then show the in-window menu as on other systems.
    #[cfg(target_os = "macos")]
    pub(crate) native_menu: Option<crate::native_menu::NativeMenu>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let st: Persisted = cc
            .storage
            .and_then(|s| eframe::get_value(s, STORAGE_KEY))
            .unwrap_or_default();
        // Command line: dual-commander [left] [right]
        let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
        let app = Self::with_state(cc.egui_ctx.clone(), st, &args);
        #[cfg(target_os = "macos")]
        let app = {
            // If the native menu cannot be built, the in-window menu is shown instead.
            let native_menu = crate::native_menu::NativeMenu::install(&cc.egui_ctx, app.menu_model()).ok();
            Self { native_menu, ..app }
        };
        app
    }

    /// Build the application from persisted state (also used by the tests,
    /// which drive it headlessly through `egui::Context::run_ui`).
    pub fn with_state(ctx: egui::Context, mut st: Persisted, args: &[String]) -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| util::home_dir());
        for (i, a) in args.iter().take(2).enumerate() {
            let p = util::resolve_path(&cwd, a);
            let ps = if i == 0 { &mut st.left } else { &mut st.right };
            ps.tabs = vec![crate::config::TabState {
                path: p,
                ..Default::default()
            }];
            ps.active_tab = 0;
        }
        let sh = st.settings.show_hidden;
        let home = util::home_dir();
        let left = Panel::from_state(&st.left, sh, if args.is_empty() { home.clone() } else { cwd.clone() });
        let right = Panel::from_state(&st.right, sh, home);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let drives = drives::start_monitor(ctx.clone());
        App {
            panels: [left, right],
            active: st.active_side.min(1),
            colors: theme::colors(st.settings.dark_mode),
            settings: st.settings,
            hotlist: st.hotlist,
            cmd_history: st.cmd_history,
            last_select_mask: if st.last_select_mask.is_empty() {
                "*.*".into()
            } else {
                st.last_select_mask
            },
            last_find_mask: if st.last_find_mask.is_empty() {
                "*".into()
            } else {
                st.last_find_mask
            },
            cmd: String::new(),
            cmd_cursor: 0,
            dialog: None,
            ops: Vec::new(),
            next_id: 1,
            viewers: Vec::new(),
            quick_view: false,
            qv: None,
            drives,
            key_queue: Vec::new(),
            reinject: Vec::new(),
            modifiers: Modifiers::NONE,
            clipboard: None,
            quick: None,
            split: if st.split > 0.05 && st.split < 0.95 {
                st.split
            } else {
                0.5
            },
            last_poll: 0.0,
            status: None,
            drag: None,
            list_rects: [Rect::NOTHING; 2],
            last_click: None,
            header_text: Default::default(),
            cmd_rect: Rect::NOTHING,
            rename: None,
            applied_style: None,
            size_jobs: Vec::new(),
            now: 0.0,
            ctx,
            #[cfg(target_os = "macos")]
            native_menu: None,
        }
    }

    pub fn persisted(&self) -> Persisted {
        Persisted {
            settings: self.settings.clone(),
            left: self.panels[0].to_state(),
            right: self.panels[1].to_state(),
            active_side: self.active,
            split: self.split,
            hotlist: self.hotlist.clone(),
            cmd_history: self.cmd_history.iter().take(100).cloned().collect(),
            last_select_mask: self.last_select_mask.clone(),
            last_find_mask: self.last_find_mask.clone(),
        }
    }

    // ------------------------------------------------------------ helpers

    pub(crate) fn tab(&self) -> &Tab {
        self.panels[self.active].tab()
    }

    pub(crate) fn tab_mut(&mut self) -> &mut Tab {
        let a = self.active;
        self.panels[a].tab_mut()
    }

    pub(crate) fn other_tab(&self) -> &Tab {
        self.panels[1 - self.active].tab()
    }

    /// Whether keyboard input should go to the panels (vs. egui widgets).
    pub(crate) fn panel_mode(&self) -> bool {
        self.dialog.is_none() && self.rename.is_none() && self.ops.iter().all(|o| o.background)
    }

    pub(crate) fn error(&mut self, text: impl Into<String>) {
        self.dialog = Some(Dialog::Message {
            title: "Error".into(),
            text: text.into(),
        });
    }

    pub(crate) fn info(&mut self, title: &str, text: impl Into<String>) {
        self.dialog = Some(Dialog::Message {
            title: title.into(),
            text: text.into(),
        });
    }

    pub(crate) fn flash(&mut self, text: impl Into<String>) {
        self.status = Some((text.into(), self.now + 4.0));
    }

    pub(crate) fn reload(&mut self, side: usize) {
        let sh = self.settings.show_hidden;
        let t = self.panels[side].tab_mut();
        if let Err(e) = t.load(sh, None) {
            // Directory vanished: go up until something exists.
            let mut p = t.loc.fs_dir();
            while !p.is_dir() {
                match p.parent() {
                    Some(par) => p = par.to_path_buf(),
                    None => break,
                }
            }
            if t.navigate(Location::Fs(p), None, sh, false).is_err() {
                self.flash(e);
            }
        }
    }

    pub(crate) fn reload_all(&mut self) {
        self.reload(0);
        self.reload(1);
    }

    pub(crate) fn go(&mut self, side: usize, loc: Location, focus: Option<String>) {
        let sh = self.settings.show_hidden;
        let p = &mut self.panels[side];
        match p.tab_mut().navigate(loc, focus.as_deref(), sh, true) {
            Ok(()) => {
                if let Some(fs) = p.tab().loc.as_fs().map(Path::to_path_buf) {
                    p.remember(&fs);
                }
            }
            Err(e) => self.error(e),
        }
        if side == self.active {
            self.quick = None;
        }
    }

    pub(crate) fn go_parent(&mut self, side: usize) {
        if let Some((loc, name)) = self.panels[side].tab().parent_location() {
            self.go(side, loc, Some(name));
        }
    }

    fn cur_dir(&self) -> PathBuf {
        self.tab().loc.fs_dir()
    }

    fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn insert_cmd(&mut self, s: &str) {
        let byte = self
            .cmd
            .char_indices()
            .nth(self.cmd_cursor)
            .map(|(i, _)| i)
            .unwrap_or(self.cmd.len());
        self.cmd.insert_str(byte, s);
        self.cmd_cursor += s.chars().count();
    }

    // ------------------------------------------------------------ keyboard

    /// Called from `raw_input_hook`: route keyboard events to the panels.
    pub(crate) fn hook_input(&mut self, raw: &mut egui::RawInput) {
        for ev in &raw.events {
            match ev {
                Event::ModifiersChanged(m) | Event::Key { modifiers: m, .. } => self.modifiers = *m,
                Event::WindowFocused(false) => self.modifiers = Modifiers::NONE,
                _ => {}
            }
        }
        if !self.reinject.is_empty() {
            let mut v = std::mem::take(&mut self.reinject);
            v.append(&mut raw.events);
            raw.events = v;
        }
        if self.panel_mode() {
            let mut keep = Vec::with_capacity(raw.events.len());
            for ev in raw.events.drain(..) {
                match ev {
                    Event::Key { .. }
                    | Event::Text(_)
                    | Event::Copy
                    | Event::Cut
                    | Event::Paste(_)
                    | Event::PasteImage(_) => self.key_queue.push(ev),
                    other => keep.push(other),
                }
            }
            raw.events = keep;
        }
    }

    pub(crate) fn process_keys(&mut self, ctx: &egui::Context) {
        let events = std::mem::take(&mut self.key_queue);
        let mut i = 0;
        while i < events.len() {
            if !self.panel_mode() {
                // A dialog was opened by an earlier key: give the rest to egui next frame.
                self.reinject.extend(events[i..].iter().cloned());
                ctx.request_repaint();
                break;
            }
            match &events[i] {
                Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let next_text = match events.get(i + 1) {
                        Some(Event::Text(t)) => Some(t.clone()),
                        _ => None,
                    };
                    if self.handle_key(ctx, *key, *physical_key, *modifiers, next_text.as_deref())
                        && next_text.is_some()
                    {
                        i += 1;
                    }
                }
                Event::Text(t) => self.handle_text(ctx, t),
                Event::Copy => self.action(ctx, Action::CopyClipboard),
                Event::Cut => {
                    // On Windows egui maps Shift+Del to Cut.
                    if self.modifiers.shift && !self.modifiers.ctrl && !self.modifiers.command {
                        if self.cmd.is_empty() {
                            self.action(ctx, Action::DeletePermanent);
                        }
                    } else {
                        self.action(ctx, Action::CutClipboard);
                    }
                }
                Event::Paste(s) => self.paste(ctx, Some(s.clone())),
                Event::PasteImage(_) => self.paste(ctx, None),
                _ => {}
            }
            i += 1;
        }
    }

    fn quick_jump(&mut self) {
        let Some(q) = &self.quick else { return };
        let text = q.text.clone();
        let filter = q.filter;
        let t = self.tab_mut();
        if filter {
            let focus = t.cursor_entry().map(|e| e.name.clone());
            t.quick_filter = Some(text);
            let c = t.cursor;
            t.rebuild_view(focus.as_deref(), c);
        } else if let Some(i) = t.find_quick(&text, t.cursor, true) {
            t.set_cursor(i);
        }
    }

    /// Keys while the quick search / filter box is open. Some(consumed) = handled.
    fn quick_key(&mut self, ctx: &egui::Context, key: Key, m: Modifiers, text: Option<&str>) -> Option<bool> {
        let q = self.quick.as_mut()?;
        let ctrl = m.ctrl || m.mac_cmd;
        match key {
            Key::Escape => {
                if q.filter {
                    let t = self.tab_mut();
                    t.quick_filter = None;
                    let f = t.cursor_entry().map(|e| e.name.clone());
                    let c = t.cursor;
                    t.rebuild_view(f.as_deref(), c);
                }
                self.quick = None;
                Some(true)
            }
            Key::Backspace => {
                q.text.pop();
                if q.text.is_empty() && !q.filter {
                    self.quick = None;
                } else {
                    self.quick_jump();
                }
                Some(true)
            }
            Key::Enter => {
                let filter = q.filter;
                self.quick = None;
                if !filter {
                    self.action(ctx, Action::Enter);
                }
                Some(true)
            }
            Key::ArrowDown | Key::ArrowUp if !q.filter => {
                let text = q.text.clone();
                let t = self.tab_mut();
                let n = t.entries.len().max(1);
                let r = if key == Key::ArrowDown {
                    t.find_quick(&text, (t.cursor + 1) % n, true)
                } else {
                    t.find_quick(&text, (t.cursor + n - 1) % n, false)
                };
                if let Some(i) = r {
                    t.set_cursor(i);
                }
                Some(true)
            }
            _ => {
                if let Some(s) = text.filter(|_| !ctrl) {
                    q.text.push_str(s);
                    self.quick_jump();
                    return Some(true);
                }
                if let Some(c) = key_char(key).filter(|_| m.alt && !ctrl) {
                    q.text.push(c);
                    self.quick_jump();
                    return Some(true);
                }
                if !q.filter
                    || !matches!(
                        key,
                        Key::ArrowDown | Key::ArrowUp | Key::PageDown | Key::PageUp | Key::Home | Key::End
                    )
                {
                    self.quick = None;
                }
                None
            }
        }
    }

    fn handle_text(&mut self, ctx: &egui::Context, t: &str) {
        if let Some(q) = &mut self.quick {
            q.text.push_str(t);
            self.quick_jump();
            return;
        }
        let cmd_empty = self.cmd.is_empty();
        let alt = self.modifiers.alt;
        if cmd_empty
            && !alt
            && self.settings.quick_search_letters
            && !t.trim().is_empty()
            && !matches!(t, "*" | "+" | "-" | "/")
        {
            self.quick = Some(QuickSearch {
                side: self.active,
                text: t.to_string(),
                filter: false,
            });
            self.quick_jump();
            return;
        }
        if cmd_empty && t == "*" {
            self.action(ctx, Action::InvertSel);
            return;
        }
        if cfg!(windows) && cmd_empty && t == "/" {
            self.action(ctx, Action::RestoreSel);
            return;
        }
        if alt {
            return;
        }
        self.insert_cmd(t);
    }

    fn handle_key(
        &mut self,
        ctx: &egui::Context,
        key: Key,
        phys: Option<Key>,
        m: Modifiers,
        text: Option<&str>,
    ) -> bool {
        if self.quick.as_ref().map(|q| q.side != self.active).unwrap_or(false) {
            self.quick = None;
        }
        if self.quick.is_some() {
            if let Some(consumed) = self.quick_key(ctx, key, m, text) {
                return consumed;
            }
        }
        let ctrl = m.ctrl || m.mac_cmd || (cfg!(target_os = "macos") && m.command);
        let alt = m.alt;
        let shift = m.shift;
        let plain = !ctrl && !alt;
        let cmd_empty = self.cmd.is_empty();
        let numpad_plus = phys == Some(Key::Plus);

        use Action as A;
        let act: Option<Action> = match key {
            Key::F1 if alt => Some(A::DriveLeft),
            Key::F1 if ctrl => Some(A::ViewBrief),
            Key::F1 => Some(A::Help),
            Key::F2 if alt => Some(A::DriveRight),
            Key::F2 if ctrl => Some(A::ViewFull),
            Key::F2 if shift => Some(A::CompareDirs),
            Key::F2 => Some(A::Reread),
            Key::F3 if ctrl => Some(A::SortName),
            Key::F3 if shift => Some(A::ViewCursorOnly),
            Key::F3 => Some(A::View),
            Key::F4 if alt => Some(A::Quit),
            Key::F4 if ctrl => Some(A::SortExt),
            Key::F4 if shift => Some(A::EditNew),
            Key::F4 => Some(A::Edit),
            Key::F5 if alt && shift => Some(A::PackMove),
            Key::F5 if alt => Some(A::Pack),
            Key::F5 if ctrl => Some(A::SortDate),
            Key::F5 if shift => Some(A::CopySameDir),
            Key::F5 => Some(A::Copy),
            Key::F6 if ctrl => Some(A::SortSize),
            Key::F6 if shift => Some(A::RenameInline),
            Key::F6 if plain => Some(A::Move),
            Key::F7 if alt => Some(A::Find),
            Key::F7 if ctrl => Some(A::Unsorted),
            Key::F7 if plain => Some(A::Mkdir),
            Key::F8 if alt => Some(A::CmdHistory),
            Key::F8 if shift => Some(A::DeletePermanent),
            Key::F8 if plain => Some(A::Delete),
            Key::F9 if alt => Some(A::Unpack),
            Key::F10 if ctrl => Some(A::ShowAll),
            Key::F11 if ctrl => Some(A::ShowPrograms),
            Key::F12 if ctrl => Some(A::ShowCustom),

            Key::Tab if ctrl && shift => Some(A::PrevTab),
            Key::Tab if ctrl => Some(A::NextTab),
            Key::Tab => Some(A::SwitchPanel),

            Key::Enter if !cmd_empty && plain => {
                self.execute_cmdline(shift);
                return true;
            }
            Key::Enter if ctrl && shift => Some(A::FullNameToCmd),
            Key::Enter if ctrl => Some(A::NameToCmd),
            Key::Enter if alt && shift => Some(A::CalcAllDirs),
            Key::Enter if alt => Some(A::Properties),
            Key::Enter if shift => Some(A::RunInTerminal),
            Key::Enter => Some(A::Enter),

            Key::Backspace if !cmd_empty => {
                if self.cmd_cursor > 0 {
                    let idx = self
                        .cmd
                        .char_indices()
                        .nth(self.cmd_cursor - 1)
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    self.cmd.remove(idx);
                    self.cmd_cursor -= 1;
                }
                return true;
            }
            Key::Backspace if plain => Some(A::Parent),
            Key::Delete if !cmd_empty => {
                if let Some((idx, _)) = self.cmd.char_indices().nth(self.cmd_cursor) {
                    self.cmd.remove(idx);
                }
                return true;
            }
            Key::Delete if shift => Some(A::DeletePermanent),
            Key::Delete if plain => Some(A::Delete),
            Key::Escape => {
                if !cmd_empty {
                    self.cmd.clear();
                    self.cmd_cursor = 0;
                } else if self.tab().quick_filter.is_some() {
                    let t = self.tab_mut();
                    t.quick_filter = None;
                    let f = t.cursor_entry().map(|e| e.name.clone());
                    let c = t.cursor;
                    t.rebuild_view(f.as_deref(), c);
                }
                return true;
            }

            Key::PageUp if ctrl => Some(A::Parent),
            Key::PageDown if ctrl => Some(A::OpenUnderCursor),
            Key::Backslash if ctrl => Some(A::Root),
            Key::ArrowUp if ctrl && shift => Some(A::OpenInOtherNewTab),
            Key::ArrowUp if ctrl => Some(A::OpenInNewTab),
            Key::ArrowLeft if ctrl => Some(A::ShowInLeft),
            Key::ArrowRight if ctrl => Some(A::ShowInRight),
            Key::ArrowLeft if alt => Some(A::HistBack),
            Key::ArrowRight if alt => Some(A::HistForward),
            Key::ArrowDown if alt => Some(A::HistList),

            Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End if !cmd_empty && plain && !shift => {
                let n = self.cmd.chars().count();
                self.cmd_cursor = match key {
                    Key::ArrowLeft => self.cmd_cursor.saturating_sub(1),
                    Key::ArrowRight => (self.cmd_cursor + 1).min(n),
                    Key::Home => 0,
                    _ => n,
                };
                return true;
            }
            Key::ArrowUp
            | Key::ArrowDown
            | Key::PageUp
            | Key::PageDown
            | Key::Home
            | Key::End
            | Key::ArrowLeft
            | Key::ArrowRight
                if !ctrl && !alt =>
            {
                self.move_key(key, shift);
                return true;
            }

            Key::Insert if plain => {
                let t = self.tab_mut();
                let c = t.cursor;
                t.toggle_select(c);
                t.move_cursor(1);
                return true;
            }
            Key::Space if plain && cmd_empty => {
                self.space_select(ctx);
                return true;
            }
            Key::Plus if ctrl => Some(if shift { A::SelectAllDirs } else { A::SelectAll }),
            Key::Plus if alt => Some(A::SelectSameExt),
            Key::Plus if cmd_empty && numpad_plus => Some(if shift { A::SelectGroupDirs } else { A::SelectGroup }),
            Key::Minus if ctrl => Some(A::UnselectAll),
            Key::Minus if alt => Some(A::UnselectSameExt),
            Key::Minus if cmd_empty && plain => Some(A::UnselectGroup),

            Key::A if ctrl => Some(A::SelectAll),
            Key::B if ctrl => Some(A::BranchView),
            Key::C if ctrl => Some(A::CopyClipboard),
            Key::D if ctrl => Some(A::Hotlist),
            Key::H if ctrl => Some(A::ToggleHidden),
            Key::L if ctrl => Some(A::CalcSpace),
            Key::M if ctrl => Some(A::MultiRename),
            Key::P if ctrl => Some(A::PathToCmd),
            Key::Q if ctrl => Some(A::QuickView),
            Key::R if ctrl => Some(A::Reread),
            Key::S if ctrl => Some(A::QuickFilter),
            Key::T if ctrl => Some(A::NewTab),
            Key::U if ctrl && shift => Some(A::SwapWithTabs),
            Key::U if ctrl => Some(A::Swap),
            Key::V if ctrl => Some(A::PasteClipboard),
            Key::W if ctrl && shift => Some(A::CloseOtherTabs),
            Key::W if ctrl => Some(A::CloseTab),
            Key::X if ctrl => Some(A::CutClipboard),
            Key::E if ctrl => {
                // previous command (TC: Ctrl+E)
                if let Some(c) = self.cmd_history.first().cloned() {
                    self.cmd = c;
                    self.cmd_cursor = self.cmd.chars().count();
                }
                return true;
            }
            Key::Equals | Key::Plus if ctrl && alt => Some(A::FontBigger),
            _ => None,
        };
        if let Some(a) = act {
            self.action(ctx, a);
            return true;
        }
        // Alt+letter (or Ctrl+Alt+letter) => quick search
        if alt {
            if let Some(c) = key_char(key) {
                let ch = match text {
                    Some(t) if !cfg!(target_os = "macos") && !t.is_empty() => t.to_string(),
                    _ => c.to_string(),
                };
                self.quick = Some(QuickSearch {
                    side: self.active,
                    text: ch,
                    filter: false,
                });
                self.quick_jump();
                return true;
            }
        }
        false
    }

    fn move_key(&mut self, key: Key, shift: bool) {
        let t = self.tab_mut();
        let n = t.entries.len();
        if n == 0 {
            return;
        }
        let page = t.page_rows.max(1);
        let brief = t.view == ViewMode::Brief;
        let c = t.cursor;
        let target: isize = match key {
            Key::ArrowUp => c as isize - 1,
            Key::ArrowDown => c as isize + 1,
            Key::PageUp if brief => c as isize - (page * t.page_cols.max(1)) as isize + 1,
            Key::PageDown if brief => c as isize + (page * t.page_cols.max(1)) as isize - 1,
            Key::PageUp => c as isize - page as isize + 1,
            Key::PageDown => c as isize + page as isize - 1,
            Key::Home => 0,
            Key::End => n as isize - 1,
            Key::ArrowLeft if brief => c as isize - page as isize,
            Key::ArrowRight if brief => c as isize + page as isize,
            Key::ArrowLeft => 0,
            Key::ArrowRight => n as isize - 1,
            _ => c as isize,
        };
        let target = target.clamp(0, n as isize - 1) as usize;
        if shift {
            match key {
                Key::ArrowUp | Key::ArrowDown => {
                    let st = !t.entries[c].selected;
                    t.set_selected(c, st);
                }
                _ => {
                    let (a, b) = if target > c { (c, target) } else { (target, c) };
                    t.select_range(a, b, true);
                }
            }
        }
        t.set_cursor(target);
    }

    fn space_select(&mut self, ctx: &egui::Context) {
        let t = self.tab();
        let Some(e) = t.cursor_entry().cloned() else { return };
        if e.is_dir && !e.is_up && !e.selected && !matches!(t.loc, Location::Archive { .. }) {
            self.start_size_job(ctx, vec![e.path.clone()], false);
        }
        let t = self.tab_mut();
        let c = t.cursor;
        t.toggle_select(c);
        t.move_cursor(1);
    }

    pub(crate) fn start_size_job(&mut self, ctx: &egui::Context, dirs: Vec<PathBuf>, summary: bool) {
        let results = Arc::new(Mutex::new(Vec::new()));
        let done = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));
        let (r, d, c, ctx2) = (results.clone(), done.clone(), cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            for dir in dirs {
                let (b, f, ds) = crate::listing::dir_size(&dir, &|| c.load(Ordering::Relaxed));
                r.lock().unwrap().push((dir, b, f, ds));
                ctx2.request_repaint();
                if c.load(Ordering::Relaxed) {
                    break;
                }
            }
            d.store(true, Ordering::Release);
            ctx2.request_repaint();
        });
        self.size_jobs.push(SizeJob {
            side: self.active,
            results,
            done,
            cancel,
            summary,
            files_bytes: 0,
            files_count: 0,
        });
    }

    pub(crate) fn poll_size_jobs(&mut self) {
        let mut finished = Vec::new();
        for (i, job) in self.size_jobs.iter().enumerate() {
            // Read `done` before taking the results: everything pushed before the
            // worker set `done` is then guaranteed to be in this batch.
            let done = job.done.load(Ordering::Acquire);
            let res: Vec<(PathBuf, u64, u64, u64)> = std::mem::take(&mut *job.results.lock().unwrap());
            if !res.is_empty() {
                let side = job.side;
                for (path, bytes, _, _) in &res {
                    for p in &mut self.panels[side].tabs {
                        for e in p.entries.iter_mut().filter(|e| e.path == *path && e.is_dir) {
                            e.dir_size = Some(*bytes);
                        }
                    }
                }
                if job.summary {
                    job.results.lock().unwrap().extend(res);
                }
            }
            if done {
                finished.push(i);
            }
        }
        for i in finished.into_iter().rev() {
            let job = self.size_jobs.remove(i);
            if job.summary && !job.cancel.load(Ordering::Relaxed) {
                let res = job.results.lock().unwrap();
                let bytes: u64 = res.iter().map(|r| r.1).sum::<u64>() + job.files_bytes;
                let files: u64 = res.iter().map(|r| r.2).sum::<u64>() + job.files_count;
                let dirs: u64 = res.iter().map(|r| r.3 + 1).sum();
                self.info(
                    "Occupied space",
                    format!(
                        "{} bytes ({})\n\nin {} file(s) and {} directory(ies)",
                        util::format_thousands(bytes),
                        util::format_size_short(bytes),
                        util::format_thousands(files),
                        util::format_thousands(dirs)
                    ),
                );
            }
        }
    }

    // ------------------------------------------------------------ actions

    pub(crate) fn action(&mut self, ctx: &egui::Context, a: Action) {
        let side = self.active;
        let sh = self.settings.show_hidden;
        match a {
            Action::Help => self.dialog = Some(Dialog::Help),
            Action::About => self.info(
                "About Dual Commander",
                format!(
                    "Dual Commander {}\n\nA fast dual-pane file manager with Total Commander keyboard shortcuts.\nWritten in Rust with egui.",
                    env!("CARGO_PKG_VERSION")
                ),
            ),
            Action::Reread => {
                self.reload(side);
                self.flash("Reread");
            }
            Action::CompareDirs => self.compare_dirs(),
            Action::View => self.view(false),
            Action::ViewCursorOnly => self.view(true),
            Action::Edit => self.edit(),
            Action::EditNew => {
                if !self.tab().loc.is_fs() {
                    return self.error("Cannot create files here.");
                }
                let name = self
                    .tab()
                    .cursor_entry()
                    .filter(|e| !e.is_up && !e.is_dir)
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "new.txt".into());
                let stem_len = util::split_ext(&name).0.chars().count();
                self.dialog = Some(Dialog::Input(
                    InputDialog::new("Edit new file", "File name:", name, InputKind::NewFile).with_select(0, stem_len),
                ));
            }
            Action::Copy | Action::Move => self.copy_dialog(a == Action::Move),
            Action::CopySameDir => {
                let Some(e) = self.tab().cursor_entry().filter(|e| !e.is_up).cloned() else {
                    return;
                };
                if !self.tab().loc.is_fs() {
                    return self.error("Not possible here.");
                }
                let stem_len = util::split_ext(&e.name).0.chars().count();
                self.dialog = Some(Dialog::Input(
                    InputDialog::new(
                        "Copy",
                        &format!("Copy \"{}\" to:", e.name),
                        e.name.clone(),
                        InputKind::CopySameDir { src: e.path.clone() },
                    )
                    .with_select(0, if e.is_dir { e.name.chars().count() } else { stem_len }),
                ));
            }
            Action::RenameInline => {
                let t = self.tab();
                if matches!(t.loc, Location::Archive { .. }) {
                    return self.error("Renaming inside archives is not supported.");
                }
                if let Some(e) = t.cursor_entry().filter(|e| !e.is_up) {
                    let name = util::file_name_string(&e.path);
                    self.rename = Some(InlineRename {
                        side,
                        index: t.cursor,
                        text: name.clone(),
                        orig: name,
                        started: false,
                    });
                }
            }
            Action::Mkdir => {
                if !self.tab().loc.is_fs() {
                    return self.error("Cannot create directories here.");
                }
                let name = self
                    .tab()
                    .cursor_entry()
                    .filter(|e| !e.is_up)
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                self.dialog = Some(Dialog::Input(InputDialog::new(
                    "New folder",
                    "New folder (directory):",
                    name,
                    InputKind::Mkdir,
                )));
            }
            Action::Delete => self.delete_dialog(self.settings.delete_to_trash),
            Action::DeletePermanent => self.delete_dialog(false),
            Action::Pack | Action::PackMove => self.pack_dialog(a == Action::PackMove),
            Action::Unpack => self.unpack_dialog(),
            Action::Find => {
                let dir = self.cur_dir();
                self.dialog = Some(Dialog::Find(FindDialog::new(dir, self.last_find_mask.clone())));
            }
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::DriveLeft | Action::DriveRight => {
                let s = if a == Action::DriveLeft { 0 } else { 1 };
                let drives = self.drives.lock().unwrap().clone();
                let cur = self.panels[s].tab().loc.fs_dir();
                let cur_drive = drives::drive_for_path(&drives, &cur).map(|d| d.path.clone());
                let mut sel = drives
                    .iter()
                    .position(|d| Some(&d.path) == cur_drive.as_ref())
                    .unwrap_or(0);
                if let Some(i) = drives
                    .iter()
                    .position(|d| d.kind == drives::DriveKind::Home && cur.starts_with(&d.path))
                {
                    if !cfg!(windows) && cur == drives[i].path {
                        sel = i;
                    }
                }
                let title = if s == 0 {
                    "Change left drive"
                } else {
                    "Change right drive"
                };
                self.dialog = Some(Dialog::Chooser(Chooser::new(
                    title,
                    dialogs::drive_items(&drives),
                    sel,
                    ChooserKind::Drive,
                    s,
                )));
            }
            Action::CmdHistory => {
                let items = self
                    .cmd_history
                    .iter()
                    .map(|c| ChooserItem {
                        label: c.clone(),
                        detail: String::new(),
                        value: ChooserValue::Text(c.clone()),
                        key: None,
                    })
                    .collect();
                self.dialog = Some(Dialog::Chooser(Chooser::new(
                    "Command line history",
                    items,
                    0,
                    ChooserKind::CmdHistory,
                    side,
                )));
            }
            Action::ViewBrief | Action::ViewFull => {
                let t = self.tab_mut();
                t.view = if a == Action::ViewBrief {
                    ViewMode::Brief
                } else {
                    ViewMode::Full
                };
                t.scroll = 0;
                t.ensure_visible = true;
            }
            Action::SortName => self.tab_mut().set_sort(SortMode::Name),
            Action::SortExt => self.tab_mut().set_sort(SortMode::Ext),
            Action::SortDate => self.tab_mut().set_sort(SortMode::Date),
            Action::SortSize => self.tab_mut().set_sort(SortMode::Size),
            Action::Unsorted => self.tab_mut().set_sort(SortMode::Unsorted),
            Action::ShowAll | Action::ShowPrograms => {
                let t = self.tab_mut();
                t.show_filter = if a == Action::ShowAll {
                    ShowFilter::All
                } else {
                    ShowFilter::Programs
                };
                t.quick_filter = None;
                let f = t.cursor_entry().map(|e| e.name.clone());
                let c = t.cursor;
                t.rebuild_view(f.as_deref(), c);
            }
            Action::ShowCustom => {
                let cur = match &self.tab().show_filter {
                    ShowFilter::Custom(m) => m.clone(),
                    _ => "*.*".into(),
                };
                self.dialog = Some(Dialog::Input(InputDialog::new(
                    "Show files",
                    "Show only files matching (e.g. *.txt *.md | *.bak):",
                    cur,
                    InputKind::ShowMask,
                )));
            }
            Action::ToggleHidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                for p in &mut self.panels {
                    for t in &mut p.tabs {
                        let _ = t.load(self.settings.show_hidden, None);
                    }
                }
                self.flash(if self.settings.show_hidden {
                    "Hidden files shown"
                } else {
                    "Hidden files hidden"
                });
            }
            Action::SwitchPanel => {
                self.active = 1 - self.active;
                self.quick = None;
            }
            Action::NextTab | Action::PrevTab => {
                let p = &mut self.panels[side];
                let n = p.tabs.len();
                if n > 1 {
                    p.active = if a == Action::NextTab {
                        (p.active + 1) % n
                    } else {
                        (p.active + n - 1) % n
                    };
                    let _ = p.tab_mut().load(sh, None);
                }
            }
            Action::NewTab => {
                let p = &mut self.panels[side];
                let t = p.tab().duplicate(sh);
                p.tabs.insert(p.active + 1, t);
                if !self.modifiers.shift {
                    p.active += 1;
                }
            }
            Action::CloseTab => {
                let p = &mut self.panels[side];
                if p.tabs.len() > 1 {
                    p.tabs.remove(p.active);
                    p.active = p.active.min(p.tabs.len() - 1);
                    let _ = p.tab_mut().load(sh, None);
                }
            }
            Action::CloseOtherTabs => {
                let p = &mut self.panels[side];
                let keep = p.tabs.remove(p.active);
                p.tabs = vec![keep];
                p.active = 0;
            }
            Action::OpenInNewTab | Action::OpenInOtherNewTab => {
                let target_side = if a == Action::OpenInNewTab { side } else { 1 - side };
                let loc = self
                    .entry_location(self.tab().cursor_entry().cloned())
                    .unwrap_or_else(|| self.tab().loc.clone());
                let mut t = Tab::new(loc);
                t.sort = self.tab().sort;
                t.sort_desc = self.tab().sort_desc;
                t.archive = self.tab().archive.clone();
                match t.load(sh, None) {
                    Ok(()) => {
                        let p = &mut self.panels[target_side];
                        p.tabs.insert(p.active + 1, t);
                        p.active += 1;
                    }
                    Err(e) => self.error(e),
                }
            }
            Action::Enter => self.open_cursor(),
            Action::RunInTerminal => {
                let Some(e) = self.tab().cursor_entry().cloned() else {
                    return;
                };
                if !e.is_dir && self.tab().loc.is_fs() {
                    let cmdline = util::quote_arg(&e.path.to_string_lossy());
                    let cwd = self.cur_dir();
                    if let Err(err) = util::run_shell(&cmdline, &cwd, true, &self.settings.terminal) {
                        self.error(format!("Cannot run: {err}"));
                    }
                } else {
                    self.open_cursor();
                }
            }
            Action::Parent => self.go_parent(side),
            Action::Root => {
                let loc = self.tab().root_location();
                self.go(side, loc, None);
            }
            Action::OpenUnderCursor => {
                let e = self.tab().cursor_entry().cloned();
                if let Some(loc) = self.entry_location(e) {
                    self.go(side, loc, None);
                }
            }
            Action::ShowInLeft | Action::ShowInRight => {
                let target = if a == Action::ShowInLeft { 0 } else { 1 };
                let loc = if target != side {
                    self.entry_location(self.tab().cursor_entry().cloned())
                        .unwrap_or_else(|| self.tab().loc.clone())
                } else {
                    self.other_tab().loc.clone()
                };
                self.go(target, loc, None);
            }
            Action::HistBack | Action::HistForward => {
                let t = self.tab_mut();
                let next = if a == Action::HistBack {
                    t.back.pop()
                } else {
                    t.forward.pop()
                };
                if let Some(loc) = next {
                    let cur = t.loc.clone();
                    match t.navigate(loc, None, sh, false) {
                        Ok(()) => {
                            if a == Action::HistBack {
                                t.forward.push(cur);
                            } else {
                                t.back.push(cur);
                            }
                        }
                        Err(e) => self.error(e),
                    }
                }
            }
            Action::HistList => {
                let items = self.panels[side]
                    .history
                    .iter()
                    .map(|p| ChooserItem {
                        label: p.to_string_lossy().into_owned(),
                        detail: String::new(),
                        value: ChooserValue::Path(p.clone()),
                        key: None,
                    })
                    .collect();
                self.dialog = Some(Dialog::Chooser(Chooser::new(
                    "Directory history",
                    items,
                    0,
                    ChooserKind::History,
                    side,
                )));
            }
            Action::SelectGroup | Action::SelectGroupDirs | Action::UnselectGroup => {
                let select = a != Action::UnselectGroup;
                let dirs = a == Action::SelectGroupDirs || self.settings.select_dirs_with_files || !select;
                let title = if select { "Select" } else { "Unselect" };
                let label = if select {
                    "Select files matching (e.g. *.txt *.md | *.bak):"
                } else {
                    "Unselect files matching:"
                };
                self.dialog = Some(Dialog::Input(InputDialog::new(
                    title,
                    label,
                    self.last_select_mask.clone(),
                    InputKind::SelectGroup { select, dirs },
                )));
            }
            Action::SelectAll => self.tab_mut().select_all(true, true),
            Action::SelectAllDirs => self.tab_mut().select_all(true, true),
            Action::UnselectAll => self.tab_mut().select_all(false, true),
            Action::InvertSel => {
                let d = self.settings.select_dirs_with_files;
                self.tab_mut().invert_selection(d);
            }
            Action::InvertSelAll => self.tab_mut().invert_selection(true),
            Action::RestoreSel => self.tab_mut().restore_selection(),
            Action::SelectSameExt => self.tab_mut().select_same_ext(true),
            Action::UnselectSameExt => self.tab_mut().select_same_ext(false),
            Action::CopyClipboard | Action::CutClipboard => {
                let paths: Vec<PathBuf> = self
                    .tab()
                    .targets()
                    .into_iter()
                    .filter(|e| e.inner.is_none())
                    .map(|e| e.path)
                    .collect();
                if paths.is_empty() {
                    return;
                }
                let text = paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("\n");
                ctx.copy_text(text.clone());
                let cut = a == Action::CutClipboard;
                self.flash(format!(
                    "{} item(s) {} to clipboard",
                    paths.len(),
                    if cut { "cut" } else { "copied" }
                ));
                self.clipboard = Some(FileClip { paths, cut, text });
            }
            Action::PasteClipboard => self.paste(ctx, None),
            Action::Hotlist => self.hotlist_dialog(),
            Action::CalcSpace => {
                let targets = self.tab().targets();
                let targets: Vec<Entry> = if targets.is_empty() {
                    self.tab().entries.iter().filter(|e| !e.is_up).cloned().collect()
                } else {
                    targets
                };
                if !self.tab().loc.is_fs() && !matches!(self.tab().loc, Location::List { .. }) {
                    let bytes: u64 = targets.iter().map(|e| e.total_size()).sum();
                    return self.info(
                        "Occupied space",
                        format!(
                            "{} bytes ({})",
                            util::format_thousands(bytes),
                            util::format_size_short(bytes)
                        ),
                    );
                }
                let dirs: Vec<PathBuf> = targets.iter().filter(|e| e.is_dir).map(|e| e.path.clone()).collect();
                let fb: u64 = targets.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
                let fc = targets.iter().filter(|e| !e.is_dir).count() as u64;
                self.start_size_job(ctx, dirs, true);
                if let Some(j) = self.size_jobs.last_mut() {
                    j.files_bytes = fb;
                    j.files_count = fc;
                }
            }
            Action::CalcAllDirs => {
                if self.tab().loc.is_fs() {
                    let dirs: Vec<PathBuf> = self
                        .tab()
                        .entries
                        .iter()
                        .filter(|e| e.is_dir && !e.is_up)
                        .map(|e| e.path.clone())
                        .collect();
                    self.start_size_job(ctx, dirs, false);
                }
            }
            Action::MultiRename => {
                if matches!(self.tab().loc, Location::Archive { .. }) {
                    return self.error("Renaming inside archives is not supported.");
                }
                let files: Vec<PathBuf> = self.tab().targets().into_iter().map(|e| e.path).collect();
                if files.is_empty() {
                    return;
                }
                self.dialog = Some(Dialog::MultiRename(MultiRename::new(self.cur_dir(), files)));
            }
            Action::PathToCmd => {
                let mut p = self.cur_dir().to_string_lossy().into_owned();
                if !p.ends_with(std::path::MAIN_SEPARATOR) {
                    p.push(std::path::MAIN_SEPARATOR);
                }
                self.insert_cmd(&p);
            }
            Action::NameToCmd | Action::FullNameToCmd => {
                if let Some(e) = self.tab().cursor_entry().filter(|e| !e.is_up).cloned() {
                    let s = if a == Action::NameToCmd {
                        util::file_name_string(&e.path)
                    } else {
                        e.path.to_string_lossy().into_owned()
                    };
                    self.insert_cmd(&format!("{} ", util::quote_arg(&s)));
                }
            }
            Action::QuickView => {
                self.quick_view = !self.quick_view;
                if !self.quick_view {
                    self.qv = None;
                }
            }
            Action::QuickFilter => {
                let text = if self.modifiers.shift {
                    self.tab().quick_filter.clone().unwrap_or_default()
                } else {
                    String::new()
                };
                self.quick = Some(QuickSearch {
                    side,
                    text,
                    filter: true,
                });
                self.quick_jump();
            }
            Action::Swap => {
                let (l, r) = self.panels.split_at_mut(1);
                let la = l[0].active;
                let ra = r[0].active;
                std::mem::swap(&mut l[0].tabs[la], &mut r[0].tabs[ra]);
            }
            Action::SwapWithTabs => {
                let (l, r) = self.panels.split_at_mut(1);
                std::mem::swap(&mut l[0].tabs, &mut r[0].tabs);
                std::mem::swap(&mut l[0].active, &mut r[0].active);
            }
            Action::TargetEqualsSource => {
                let loc = self.tab().loc.clone();
                self.go(1 - side, loc, None);
            }
            Action::BranchView => self.branch_view(),
            Action::Properties => self.properties(),
            Action::Terminal => {
                let cwd = self.cur_dir();
                if let Err(e) = util::open_terminal(&cwd, None, &self.settings.terminal) {
                    self.error(format!(
                        "Cannot open a terminal: {e}\n\nSet the terminal command in Configuration > Options."
                    ));
                }
            }
            Action::Options => self.dialog = Some(Dialog::Options(Box::new(self.settings.clone()))),
            Action::ToggleDark => self.settings.dark_mode = !self.settings.dark_mode,
            Action::CopyNames | Action::CopyFullNames => {
                let names: Vec<String> = self
                    .tab()
                    .targets()
                    .iter()
                    .map(|e| {
                        if a == Action::CopyNames {
                            util::file_name_string(&e.path)
                        } else {
                            e.path.to_string_lossy().into_owned()
                        }
                    })
                    .collect();
                ctx.copy_text(names.join("\n"));
                self.flash(format!("{} name(s) copied to clipboard", names.len()));
            }
            Action::FontBigger => self.settings.font_size = (self.settings.font_size + 1.0).min(24.0),
            Action::FontSmaller => self.settings.font_size = (self.settings.font_size - 1.0).max(9.0),
            Action::GoToPath => {
                let cur = self.cur_dir().to_string_lossy().into_owned();
                self.dialog = Some(Dialog::Input(InputDialog::new(
                    "Go to directory",
                    "Directory:",
                    cur,
                    InputKind::GoTo { side },
                )));
            }
        }
    }

    /// Location represented by an entry (directory, archive), if it can be entered.
    fn entry_location(&self, e: Option<Entry>) -> Option<Location> {
        let e = e?;
        if e.is_up {
            return self.tab().parent_location().map(|x| x.0);
        }
        match &self.tab().loc {
            Location::Archive { archive, .. } => {
                if e.is_dir {
                    Some(Location::Archive {
                        archive: archive.clone(),
                        inner: e.inner.clone().unwrap_or_default(),
                    })
                } else {
                    None
                }
            }
            _ => {
                if e.is_dir {
                    Some(Location::Fs(e.path.clone()))
                } else if util::is_archive_name(&e.name) {
                    Some(Location::Archive {
                        archive: e.path.clone(),
                        inner: String::new(),
                    })
                } else {
                    None
                }
            }
        }
    }

    fn open_cursor(&mut self) {
        let side = self.active;
        let Some(e) = self.tab().cursor_entry().cloned() else {
            return;
        };
        if e.is_up {
            return self.go_parent(side);
        }
        if e.is_dir {
            if let Some(loc) = self.entry_location(Some(e)) {
                self.go(side, loc, None);
            }
            return;
        }
        if let Location::Archive { archive, .. } = &self.tab().loc {
            let archive = archive.clone();
            match ops::extract_to_temp(&archive, e.inner.as_deref().unwrap_or("")) {
                Ok(p) => {
                    if let Err(err) = util::launch(&p) {
                        self.error(format!("Cannot open {}: {err}", p.display()));
                    }
                }
                Err(err) => self.error(err),
            }
            return;
        }
        if util::ext_lower(&e.name) == "zip" {
            self.go(
                side,
                Location::Archive {
                    archive: e.path.clone(),
                    inner: String::new(),
                },
                None,
            );
            return;
        }
        if let Err(err) = util::launch(&e.path) {
            self.error(format!("Cannot open {}: {err}", e.path.display()));
        }
    }

    fn view(&mut self, cursor_only: bool) {
        let t = self.tab();
        let Some(e) = t.cursor_entry().cloned() else { return };
        if e.is_up {
            return;
        }
        if e.is_dir {
            if !matches!(t.loc, Location::Archive { .. }) {
                let ctx = self.ctx.clone();
                self.start_size_job(&ctx, vec![e.path.clone()], false);
            }
            return;
        }
        let path = if let Location::Archive { archive, .. } = &t.loc {
            match ops::extract_to_temp(archive, e.inner.as_deref().unwrap_or("")) {
                Ok(p) => p,
                Err(err) => return self.error(err),
            }
        } else {
            e.path.clone()
        };
        let siblings: Vec<PathBuf> = if t.loc.is_fs() || matches!(t.loc, Location::List { .. }) {
            let sel: Vec<PathBuf> = t
                .entries
                .iter()
                .filter(|x| x.selected && !x.is_dir)
                .map(|x| x.path.clone())
                .collect();
            if !sel.is_empty() && !cursor_only {
                sel
            } else {
                t.entries.iter().filter(|x| !x.is_dir).map(|x| x.path.clone()).collect()
            }
        } else {
            vec![path.clone()]
        };
        let id = self.next_id();
        let v = Viewer::new(
            id,
            path.clone(),
            crate::viewer::siblings_of(&siblings, &path),
            self.settings.viewer_font_size,
            self.settings.viewer_wrap,
        );
        self.viewers.push(v);
    }

    fn edit(&mut self) {
        let t = self.tab();
        let Some(e) = t.cursor_entry().cloned() else { return };
        if e.is_up || e.is_dir {
            return;
        }
        let path = if let Location::Archive { archive, .. } = &t.loc {
            match ops::extract_to_temp(archive, e.inner.as_deref().unwrap_or("")) {
                Ok(p) => {
                    self.flash("Editing a temporary copy; changes are not written back into the archive.");
                    p
                }
                Err(err) => return self.error(err),
            }
        } else {
            e.path.clone()
        };
        if let Err(err) = util::open_in_editor(
            &self.settings.editor,
            &path,
            self.settings.editor_in_terminal,
            &self.settings.terminal,
        ) {
            self.error(format!(
                "Cannot start editor \"{}\": {err}\n\nConfigure it in Configuration > Options.",
                self.settings.editor
            ));
        }
    }

    fn copy_dialog(&mut self, is_move: bool) {
        let t = self.tab();
        let targets = t.targets();
        if targets.is_empty() {
            return;
        }
        let other = self.other_tab();
        let dest = match &other.loc {
            Location::Fs(p) => {
                let mut s = p.to_string_lossy().into_owned();
                if !s.ends_with(std::path::MAIN_SEPARATOR) {
                    s.push(std::path::MAIN_SEPARATOR);
                }
                s
            }
            Location::Archive { .. } => {
                return self
                    .error("Copying into an archive is not supported.\nUse Alt+F5 (Pack) to create a zip archive.");
            }
            Location::List { base, .. } => base.to_string_lossy().into_owned(),
        };
        let what = if targets.len() == 1 {
            format!("\"{}\"", targets[0].name)
        } else {
            let files = targets.iter().filter(|e| !e.is_dir).count();
            let dirs = targets.len() - files;
            format!("{files} file(s), {dirs} director(ies)")
        };
        if let Location::Archive { archive, inner } = &t.loc {
            if is_move {
                return self.error("Moving out of an archive is not supported. Use F5 to extract.");
            }
            let inner_paths: Vec<String> = targets.iter().filter_map(|e| e.inner.clone()).collect();
            let kind = InputKind::ExtractTo {
                archive: archive.clone(),
                inner: inner_paths,
                strip: inner.clone(),
            };
            self.dialog = Some(Dialog::Input(InputDialog::new(
                "Extract",
                &format!("Extract {what} to:"),
                dest,
                kind,
            )));
            return;
        }
        let sources: Vec<PathBuf> = targets.iter().map(|e| e.path.clone()).collect();
        let verb = if is_move { "Move/rename" } else { "Copy" };
        let title = if is_move { "Move" } else { "Copy" };
        self.dialog = Some(Dialog::Input(InputDialog::new(
            title,
            &format!("{verb} {what} to:"),
            dest,
            InputKind::CopyTo { sources, is_move },
        )));
    }

    fn delete_dialog(&mut self, trash: bool) {
        let t = self.tab();
        if matches!(t.loc, Location::Archive { .. }) {
            return self.error("Deleting from archives is not supported.");
        }
        let targets = t.targets();
        if targets.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = targets.iter().map(|e| e.path.clone()).collect();
        if !self.settings.confirm_delete {
            return self.start_op(OpRequest {
                kind: OpKind::Delete { trash },
                sources: paths,
                dest: PathBuf::new(),
            });
        }
        let what = if targets.len() == 1 {
            format!(
                "{} \"{}\"",
                if targets[0].is_dir { "the directory" } else { "the file" },
                targets[0].name
            )
        } else {
            format!("the {} selected files/directories", targets.len())
        };
        let how = if trash {
            "move to the trash"
        } else {
            "PERMANENTLY delete"
        };
        let title = if trash { "Delete" } else { "Delete permanently" };
        self.dialog = Some(Dialog::Confirm {
            title: title.into(),
            text: format!("Do you really want to {how} {what}?"),
            action: ConfirmAction::Delete { paths, trash },
        });
    }

    fn pack_dialog(&mut self, move_files: bool) {
        let t = self.tab();
        if !t.loc.is_fs() {
            return self.error("Packing is only possible from a normal directory.");
        }
        let targets = t.targets();
        if targets.is_empty() {
            return;
        }
        let name = if targets.len() == 1 {
            format!(
                "{}.zip",
                if targets[0].is_dir {
                    targets[0].name.as_str()
                } else {
                    util::split_ext(&targets[0].name).0
                }
            )
        } else {
            let n = t.title();
            format!("{}.zip", if n.is_empty() || n == "/" { "archive" } else { &n })
        };
        let dest_dir = match &self.other_tab().loc {
            Location::Fs(p) => p.clone(),
            _ => self.cur_dir(),
        };
        let dest = dest_dir.join(&name).to_string_lossy().into_owned();
        let stem_start = dest.chars().count() - name.chars().count();
        let stem_end = dest.chars().count() - 4;
        let sources = targets.iter().map(|e| e.path.clone()).collect();
        let base = self.cur_dir();
        self.dialog = Some(Dialog::Input(
            InputDialog::new(
                "Pack files",
                &format!("Pack {} item(s) to zip archive:", targets.len()),
                dest,
                InputKind::PackTo { sources, base },
            )
            .with_check("Move to archive (delete originals)", move_files)
            .with_select(stem_start, stem_end),
        ));
    }

    fn unpack_dialog(&mut self) {
        let t = self.tab();
        if !t.loc.is_fs() && !matches!(t.loc, Location::List { .. }) {
            return self.error("Select a zip archive in a normal directory.");
        }
        let archives: Vec<PathBuf> = t
            .targets()
            .into_iter()
            .filter(|e| !e.is_dir && util::is_archive_name(&e.name))
            .map(|e| e.path)
            .collect();
        if archives.is_empty() {
            return self.error("No zip archive selected.");
        }
        let dest = match &self.other_tab().loc {
            Location::Fs(p) => p.clone(),
            _ => self.cur_dir(),
        };
        self.dialog = Some(Dialog::Input(
            InputDialog::new(
                "Unpack",
                &format!("Unpack {} archive(s) to:", archives.len()),
                dest.to_string_lossy().into_owned(),
                InputKind::UnpackTo { archives },
            )
            .with_check("Unpack each archive to a separate subdirectory", false),
        ));
    }

    fn hotlist_dialog(&mut self) {
        let side = self.active;
        let cur = self.cur_dir();
        let mut items: Vec<ChooserItem> = self
            .hotlist
            .iter()
            .enumerate()
            .map(|(i, p)| ChooserItem {
                label: p.to_string_lossy().into_owned(),
                detail: String::new(),
                value: ChooserValue::Path(p.clone()),
                key: char::from_digit(((i + 1) % 10) as u32, 10).filter(|_| i < 10),
            })
            .collect();
        if self.hotlist.contains(&cur) {
            items.push(ChooserItem {
                label: format!("- Remove \"{}\" from hotlist", cur.display()),
                detail: String::new(),
                value: ChooserValue::RemoveHotlist,
                key: None,
            });
        } else {
            items.push(ChooserItem {
                label: format!("+ Add \"{}\"", cur.display()),
                detail: String::new(),
                value: ChooserValue::AddHotlist,
                key: Some('a'),
            });
        }
        self.dialog = Some(Dialog::Chooser(Chooser::new(
            "Directory hotlist",
            items,
            0,
            ChooserKind::Hotlist,
            side,
        )));
    }

    fn compare_dirs(&mut self) {
        use std::collections::HashMap;
        let maps: Vec<HashMap<String, (Option<std::time::SystemTime>, u64)>> = (0..2)
            .map(|s| {
                self.panels[s]
                    .tab()
                    .entries
                    .iter()
                    .filter(|e| !e.is_dir)
                    .map(|e| (e.name.to_lowercase(), (e.mtime, e.size)))
                    .collect()
            })
            .collect();
        let mut count = 0;
        for s in 0..2 {
            let other = &maps[1 - s];
            for e in self.panels[s].tab_mut().entries.iter_mut() {
                if e.is_dir || e.is_up {
                    e.selected = false;
                    continue;
                }
                let sel = match other.get(&e.name.to_lowercase()) {
                    None => true,
                    Some((t, size)) => {
                        let newer = match (e.mtime, t) {
                            (Some(a), Some(b)) => a.duration_since(*b).map(|d| d.as_secs() > 2).unwrap_or(false),
                            _ => false,
                        };
                        newer || (e.mtime == *t && e.size != *size)
                    }
                };
                e.selected = sel;
                if sel {
                    count += 1;
                }
            }
        }
        if count == 0 {
            self.info(
                "Compare directories",
                "The file lists are identical (by name, date and size).",
            );
        } else {
            self.flash(format!("{count} differing / newer file(s) selected"));
        }
    }

    fn branch_view(&mut self) {
        let Some(base) = self.tab().loc.as_fs().map(Path::to_path_buf) else {
            return;
        };
        let sh = self.settings.show_hidden;
        let started = std::time::Instant::now();
        let mut items = Vec::new();
        let mut stack = vec![base.clone()];
        let mut truncated = false;
        while let Some(d) = stack.pop() {
            if started.elapsed().as_secs() > 5 || items.len() > 300_000 {
                truncated = true;
                break;
            }
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for de in rd.flatten() {
                let name = de.file_name().to_string_lossy().into_owned();
                if !sh && name.starts_with('.') {
                    continue;
                }
                match de.file_type() {
                    Ok(ft) if ft.is_dir() => stack.push(de.path()),
                    Ok(_) => items.push(de.path()),
                    Err(_) => {}
                }
            }
        }
        let title = format!("Branch view: {}", base.display());
        let loc = Location::List {
            title,
            base,
            items: Arc::new(items),
        };
        let side = self.active;
        self.go(side, loc, None);
        if truncated {
            self.flash("Branch view truncated (too many files)");
        }
    }

    fn properties(&mut self) {
        let Some(e) = self.tab().cursor_entry().cloned() else {
            return;
        };
        if e.is_up {
            return;
        }
        let mut lines: Vec<(String, String)> = Vec::new();
        let fmt = |t: Option<std::time::SystemTime>| util::format_time(t, "%d.%m.%Y %H:%M:%S");
        lines.push(("Name".into(), e.name.clone()));
        if let Some(inner) = &e.inner {
            lines.push(("Archive".into(), e.path.display().to_string()));
            lines.push(("Path in archive".into(), inner.clone()));
            lines.push((
                "Size".into(),
                format!("{} bytes", util::format_thousands(e.total_size())),
            ));
            lines.push(("Modified".into(), fmt(e.mtime)));
        } else {
            lines.push((
                "Location".into(),
                e.path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
            ));
            let lmd = std::fs::symlink_metadata(&e.path).ok();
            let md = std::fs::metadata(&e.path).ok();
            let kind = if e.is_link {
                "Symbolic link"
            } else if e.is_dir {
                "Directory"
            } else {
                "File"
            };
            lines.push(("Type".into(), kind.into()));
            if e.is_link {
                if let Ok(t) = std::fs::read_link(&e.path) {
                    lines.push(("Link target".into(), t.display().to_string()));
                }
            }
            let size = if e.is_dir { e.dir_size } else { Some(e.size) };
            lines.push((
                "Size".into(),
                match size {
                    Some(s) => format!("{} bytes ({})", util::format_thousands(s), util::format_size_short(s)),
                    None => "(press Space or Ctrl+L to calculate)".into(),
                },
            ));
            if let Some(m) = &md {
                lines.push(("Modified".into(), fmt(m.modified().ok())));
                lines.push(("Accessed".into(), fmt(m.accessed().ok())));
                lines.push(("Created".into(), fmt(m.created().ok())));
            }
            #[cfg(unix)]
            if let Some(m) = &lmd {
                use std::os::unix::fs::MetadataExt;
                lines.push(("Permissions".into(), format!("{} ({:o})", e.attrs, m.mode() & 0o7777)));
                lines.push(("Owner (uid:gid)".into(), format!("{}:{}", m.uid(), m.gid())));
                lines.push(("Inode / links".into(), format!("{} / {}", m.ino(), m.nlink())));
            }
            #[cfg(windows)]
            {
                let _ = &lmd;
                lines.push(("Attributes".into(), e.attrs.clone()));
            }
        }
        self.dialog = Some(Dialog::Properties {
            title: "Properties".into(),
            lines,
        });
    }

    fn paste(&mut self, ctx: &egui::Context, text: Option<String>) {
        let _ = ctx;
        let use_files = match (&self.clipboard, &text) {
            (Some(c), Some(t)) => c.text.trim() == t.trim(),
            (Some(_), None) => true,
            _ => false,
        };
        if use_files {
            let Some(dest) = self.tab().loc.as_fs().map(Path::to_path_buf) else {
                return self.error("Can only paste into a normal directory.");
            };
            let clip = self.clipboard.take().unwrap();
            let kind = if clip.cut { OpKind::Move } else { OpKind::Copy };
            if !clip.cut {
                self.clipboard = Some(FileClip {
                    paths: clip.paths.clone(),
                    cut: false,
                    text: clip.text.clone(),
                });
            }
            self.start_op(OpRequest {
                kind,
                sources: clip.paths,
                dest,
            });
        } else if let Some(t) = text {
            self.clipboard = None;
            let line = t.replace(['\r', '\n'], " ");
            self.insert_cmd(&line);
        }
    }

    pub(crate) fn execute_cmdline(&mut self, keep_open: bool) {
        let cmd = self.cmd.trim().to_string();
        if cmd.is_empty() {
            return;
        }
        self.cmd_history.retain(|c| *c != cmd);
        self.cmd_history.insert(0, cmd.clone());
        self.cmd_history.truncate(100);
        self.cmd.clear();
        self.cmd_cursor = 0;
        let side = self.active;
        let cwd = self.cur_dir();
        let lower = cmd.to_lowercase();
        if lower == "cd" && !cfg!(windows) {
            return self.go(side, Location::Fs(util::home_dir()), None);
        }
        if lower == "cd.." || lower == "cd .." {
            return self.go_parent(side);
        }
        if let Some(rest) = cmd.strip_prefix("cd ").or_else(|| cmd.strip_prefix("cd\t")) {
            let rest = rest.trim().trim_matches('"').trim_matches('\'');
            let rest = rest.strip_prefix("/d ").unwrap_or(rest);
            let target = util::resolve_path(&cwd, rest);
            return self.go(side, Location::Fs(target), None);
        }
        if cfg!(windows) && cmd.len() == 2 && cmd.ends_with(':') {
            return self.go(side, Location::Fs(PathBuf::from(format!("{cmd}\\"))), None);
        }
        if let Err(e) = util::run_shell(&cmd, &cwd, keep_open, &self.settings.terminal) {
            self.error(format!("Cannot run \"{cmd}\": {e}"));
        }
    }

    pub(crate) fn start_op(&mut self, req: OpRequest) {
        let id = self.next_id();
        let ctx = self.ctx.clone();
        let h = ops::start(id, req, self.active, ctx);
        self.ops.push(h);
    }

    // ------------------------------------------------------------ dialog results

    pub(crate) fn handle_dialog_out(&mut self, ctx: &egui::Context, out: DlgOut) {
        let side = self.active;
        let sh = self.settings.show_hidden;
        match out {
            DlgOut::Keep | DlgOut::Close => {}
            DlgOut::Confirm(ConfirmAction::Delete { paths, trash }) => {
                self.start_op(OpRequest {
                    kind: OpKind::Delete { trash },
                    sources: paths,
                    dest: PathBuf::new(),
                });
            }
            DlgOut::Input { kind, value, check } => {
                let cwd = self.cur_dir();
                let value_t = value.trim().to_string();
                if value_t.is_empty() {
                    return;
                }
                match kind {
                    InputKind::CopyTo { sources, is_move } => {
                        let mut dest = util::resolve_path(&cwd, &value_t);
                        if value_t.ends_with(['/', '\\']) && !dest.exists() {
                            // explicit directory target
                            let _ = std::fs::create_dir_all(&dest);
                        }
                        // "dir/*.*" style targets from TC habits
                        if dest.file_name().map(|n| n == "*.*" || n == "*").unwrap_or(false) {
                            dest.pop();
                        }
                        self.start_op(OpRequest {
                            kind: if is_move { OpKind::Move } else { OpKind::Copy },
                            sources,
                            dest,
                        });
                    }
                    InputKind::ExtractTo { archive, inner, strip } => {
                        let dest = util::resolve_path(&cwd, &value_t);
                        self.start_op(OpRequest {
                            kind: OpKind::Extract { archive, inner, strip },
                            sources: vec![],
                            dest,
                        });
                    }
                    InputKind::CopySameDir { src } => {
                        let dest = util::resolve_path(&cwd, &value_t);
                        if dest == src {
                            return self.error("Source and target are the same.");
                        }
                        self.start_op(OpRequest {
                            kind: OpKind::Copy,
                            sources: vec![src],
                            dest,
                        });
                    }
                    InputKind::Mkdir => {
                        let p = util::resolve_path(&cwd, &value_t);
                        match std::fs::create_dir_all(&p) {
                            Ok(()) => {
                                let first = p
                                    .strip_prefix(&cwd)
                                    .ok()
                                    .and_then(|r| r.components().next())
                                    .map(|c| c.as_os_str().to_string_lossy().into_owned());
                                let _ = self.tab_mut().load(sh, first.as_deref());
                                self.reload(1 - side);
                            }
                            Err(e) => self.error(format!("Cannot create directory {}: {e}", p.display())),
                        }
                    }
                    InputKind::NewFile => {
                        let p = util::resolve_path(&cwd, &value_t);
                        if !p.exists() {
                            if let Err(e) = std::fs::File::create(&p) {
                                return self.error(format!("Cannot create {}: {e}", p.display()));
                            }
                        }
                        let name = util::file_name_string(&p);
                        let _ = self.tab_mut().load(sh, Some(&name));
                        if let Err(e) = util::open_in_editor(
                            &self.settings.editor,
                            &p,
                            self.settings.editor_in_terminal,
                            &self.settings.terminal,
                        ) {
                            self.error(format!("Cannot start editor: {e}"));
                        }
                    }
                    InputKind::SelectGroup { select, dirs } => {
                        self.last_select_mask = value_t.clone();
                        self.tab_mut().select_mask(&value_t, select, dirs);
                    }
                    InputKind::GoTo { side } => {
                        let p = util::resolve_path(&cwd, &value_t);
                        if p.is_file() {
                            let name = util::file_name_string(&p);
                            if let Some(parent) = p.parent() {
                                self.go(side, Location::Fs(parent.to_path_buf()), Some(name));
                            }
                        } else {
                            self.go(side, Location::Fs(p), None);
                        }
                    }
                    InputKind::PackTo { sources, base } => {
                        let mut dest = util::resolve_path(&cwd, &value_t);
                        if dest.extension().is_none() {
                            dest.set_extension("zip");
                        }
                        self.start_op(OpRequest {
                            kind: OpKind::Pack {
                                base,
                                move_files: check,
                            },
                            sources,
                            dest,
                        });
                    }
                    InputKind::UnpackTo { archives } => {
                        let dest = util::resolve_path(&cwd, &value_t);
                        self.start_op(OpRequest {
                            kind: OpKind::Unpack { separate_dirs: check },
                            sources: archives,
                            dest,
                        });
                    }
                    InputKind::ShowMask => {
                        let t = self.tab_mut();
                        t.show_filter = if value_t == "*.*" || value_t == "*" {
                            ShowFilter::All
                        } else {
                            ShowFilter::Custom(value_t)
                        };
                        let f = t.cursor_entry().map(|e| e.name.clone());
                        let c = t.cursor;
                        t.rebuild_view(f.as_deref(), c);
                    }
                }
            }
            DlgOut::Choose { kind, side, value } => match (kind, value) {
                (ChooserKind::Drive | ChooserKind::History | ChooserKind::Hotlist, ChooserValue::Path(p)) => {
                    self.active = side;
                    self.go(side, Location::Fs(p), None);
                }
                (ChooserKind::Hotlist, ChooserValue::AddHotlist) => {
                    let cur = self.cur_dir();
                    if !self.hotlist.contains(&cur) {
                        self.hotlist.push(cur.clone());
                        self.flash(format!("Added {} to the hotlist", cur.display()));
                    }
                }
                (ChooserKind::Hotlist, ChooserValue::RemoveHotlist) => {
                    let cur = self.cur_dir();
                    self.hotlist.retain(|p| *p != cur);
                }
                (ChooserKind::CmdHistory, ChooserValue::Text(t)) => {
                    self.cmd = t;
                    self.cmd_cursor = self.cmd.chars().count();
                }
                _ => {}
            },
            DlgOut::ChooserDelete { kind, value } => {
                match (kind, value) {
                    (ChooserKind::Hotlist, ChooserValue::Path(p)) => self.hotlist.retain(|x| *x != p),
                    (ChooserKind::History, ChooserValue::Path(p)) => self.panels[side].history.retain(|x| *x != p),
                    (ChooserKind::CmdHistory, ChooserValue::Text(t)) => self.cmd_history.retain(|x| *x != t),
                    _ => {}
                }
                // keep the chooser open (it removed the row itself)
            }
            DlgOut::FindGoTo(p) => {
                if let Some(parent) = p.parent() {
                    let name = util::file_name_string(&p);
                    self.go(side, Location::Fs(parent.to_path_buf()), Some(name));
                }
            }
            DlgOut::FindView(p) => {
                if p.is_file() {
                    let id = self.next_id();
                    self.viewers.push(Viewer::new(
                        id,
                        p.clone(),
                        vec![p],
                        self.settings.viewer_font_size,
                        self.settings.viewer_wrap,
                    ));
                }
            }
            DlgOut::FindFeed { base, items, masks } => {
                self.last_find_mask = masks;
                let title = format!("Search results: {} file(s) in {}", items.len(), base.display());
                self.go(
                    side,
                    Location::List {
                        title,
                        base,
                        items: Arc::new(items),
                    },
                    None,
                );
            }
            DlgOut::OptionsSave(s) => {
                let hidden_changed = s.show_hidden != self.settings.show_hidden;
                self.settings = *s;
                if hidden_changed {
                    for p in &mut self.panels {
                        for t in &mut p.tabs {
                            let _ = t.load(self.settings.show_hidden, None);
                        }
                    }
                }
            }
            DlgOut::RenamedClose => self.reload_all(),
        }
        let _ = ctx;
    }

    /// Commit an inline rename (Shift+F6).
    pub(crate) fn commit_rename(&mut self, r: InlineRename) {
        let new = r.text.trim().to_string();
        if new.is_empty() || new == r.orig {
            return;
        }
        let tab = self.panels[r.side].tab();
        let Some(old_path) = tab.entries.get(r.index).map(|e| e.path.clone()) else {
            return;
        };
        let is_list = matches!(tab.loc, Location::List { .. });
        let target = old_path.with_file_name(&new);
        let same_file = target.to_string_lossy().to_lowercase() == old_path.to_string_lossy().to_lowercase();
        if target.exists() && !same_file {
            return self.error(format!("\"{new}\" already exists."));
        }
        match std::fs::rename(&old_path, &target) {
            Ok(()) => {
                let sh = self.settings.show_hidden;
                let t = self.panels[r.side].tab_mut();
                let mut focus = Some(new.clone());
                if is_list {
                    if let Location::List { title, base, items } = t.loc.clone() {
                        let v: Vec<PathBuf> = items
                            .iter()
                            .map(|p| if *p == old_path { target.clone() } else { p.clone() })
                            .collect();
                        focus = target
                            .strip_prefix(&base)
                            .ok()
                            .map(|r| r.to_string_lossy().into_owned());
                        t.loc = Location::List {
                            title,
                            base,
                            items: Arc::new(v),
                        };
                    }
                }
                let _ = t.load(sh, focus.as_deref());
                self.reload(1 - r.side);
            }
            Err(err) => self.error(format!("Cannot rename: {err}")),
        }
    }
}

/// Letter or digit represented by a key (for Alt+letter quick search).
pub(crate) fn key_char(k: Key) -> Option<char> {
    let name = k.name();
    let mut it = name.chars();
    let c = it.next()?;
    if it.next().is_none() && c.is_ascii_alphanumeric() {
        return Some(c.to_ascii_lowercase());
    }
    match k {
        Key::Num0 => Some('0'),
        Key::Num1 => Some('1'),
        Key::Num2 => Some('2'),
        Key::Num3 => Some('3'),
        Key::Num4 => Some('4'),
        Key::Num5 => Some('5'),
        Key::Num6 => Some('6'),
        Key::Num7 => Some('7'),
        Key::Num8 => Some('8'),
        Key::Num9 => Some('9'),
        Key::Period => Some('.'),
        Key::Minus => Some('-'),
        _ => None,
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame_ui(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, &self.persisted());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        for op in &self.ops {
            op.cancel.store(true, Ordering::Relaxed);
            let _ = op.answer_tx.send(ops::Answer::Cancel);
        }
        ops::cleanup_temp();
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.hook_input(raw_input);
    }
}

#[cfg(test)]
mod tests;
