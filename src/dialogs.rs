//! Modal dialogs. Each dialog renders itself and returns a [`DlgOut`] that the
//! application then executes (so dialogs never need mutable access to the app).

use crate::config::Settings;
use crate::multirename::{CaseMode, MultiRename};
use crate::search::{self, FindJob, FindParams};
use crate::util;
use eframe::egui::{self, Key, RichText};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    Delete { paths: Vec<PathBuf>, trash: bool },
}

#[derive(Clone, Debug)]
pub enum InputKind {
    CopyTo {
        sources: Vec<PathBuf>,
        is_move: bool,
    },
    ExtractTo {
        archive: PathBuf,
        inner: Vec<String>,
        strip: String,
    },
    CopySameDir {
        src: PathBuf,
    },
    Mkdir,
    NewFile,
    SelectGroup {
        select: bool,
        dirs: bool,
    },
    GoTo {
        side: usize,
    },
    PackTo {
        sources: Vec<PathBuf>,
        base: PathBuf,
    },
    UnpackTo {
        archives: Vec<PathBuf>,
    },
    ShowMask,
}

pub struct InputDialog {
    pub title: String,
    pub label: String,
    pub value: String,
    pub kind: InputKind,
    /// Character range to pre-select (default: all).
    pub select: Option<(usize, usize)>,
    pub check: Option<(String, bool)>,
    focused: bool,
}

impl InputDialog {
    pub fn new(title: &str, label: &str, value: String, kind: InputKind) -> Self {
        InputDialog {
            title: title.into(),
            label: label.into(),
            value,
            kind,
            select: None,
            check: None,
            focused: false,
        }
    }
    pub fn with_check(mut self, label: &str, v: bool) -> Self {
        self.check = Some((label.into(), v));
        self
    }
    pub fn with_select(mut self, a: usize, b: usize) -> Self {
        self.select = Some((a, b));
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChooserKind {
    Drive,
    History,
    Hotlist,
    CmdHistory,
}

#[derive(Clone, Debug)]
pub enum ChooserValue {
    Path(PathBuf),
    Text(String),
    AddHotlist,
    RemoveHotlist,
}

#[derive(Clone, Debug)]
pub struct ChooserItem {
    pub label: String,
    pub detail: String,
    pub value: ChooserValue,
    /// Keyboard accelerator (drive letter).
    pub key: Option<char>,
}

pub struct Chooser {
    pub title: String,
    pub items: Vec<ChooserItem>,
    pub selected: usize,
    pub kind: ChooserKind,
    pub side: usize,
    scroll_to: bool,
}

impl Chooser {
    pub fn new(title: &str, items: Vec<ChooserItem>, selected: usize, kind: ChooserKind, side: usize) -> Self {
        Chooser {
            title: title.into(),
            items,
            selected,
            kind,
            side,
            scroll_to: true,
        }
    }
}

pub struct FindDialog {
    pub masks: String,
    pub dir: String,
    pub text: String,
    pub case: bool,
    pub subdirs: bool,
    pub job: Option<FindJob>,
    pub results: Vec<PathBuf>,
    pub selected: usize,
    pub error: Option<String>,
    focused: bool,
}

impl FindDialog {
    pub fn new(dir: PathBuf, masks: String) -> Self {
        FindDialog {
            masks,
            dir: dir.to_string_lossy().into_owned(),
            text: String::new(),
            case: false,
            subdirs: true,
            job: None,
            results: Vec::new(),
            selected: 0,
            error: None,
            focused: false,
        }
    }
}

pub enum Dialog {
    Message {
        title: String,
        text: String,
    },
    Confirm {
        title: String,
        text: String,
        action: ConfirmAction,
    },
    Input(InputDialog),
    Chooser(Chooser),
    Find(FindDialog),
    MultiRename(MultiRename),
    Properties {
        title: String,
        lines: Vec<(String, String)>,
    },
    Options(Box<Settings>),
    Help,
}

pub enum DlgOut {
    /// Keep the dialog open.
    Keep,
    Close,
    Confirm(ConfirmAction),
    Input {
        kind: InputKind,
        value: String,
        check: bool,
    },
    Choose {
        kind: ChooserKind,
        side: usize,
        value: ChooserValue,
    },
    ChooserDelete {
        kind: ChooserKind,
        value: ChooserValue,
    },
    FindGoTo(PathBuf),
    FindView(PathBuf),
    FindFeed {
        base: PathBuf,
        items: Vec<PathBuf>,
        masks: String,
    },
    OptionsSave(Box<Settings>),
    /// Multi-rename finished (panel must be reloaded).
    RenamedClose,
}

fn modal_frame(ctx: &egui::Context, id: &str, title: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(width);
        ui.heading(title);
        ui.add_space(6.0);
        add(ui);
    });
}

fn key(ctx: &egui::Context, k: Key) -> bool {
    ctx.input(|i| i.key_pressed(k))
}

pub fn show(dialog: &mut Dialog, ctx: &egui::Context) -> DlgOut {
    match dialog {
        Dialog::Message { title, text } => {
            let mut out = DlgOut::Keep;
            modal_frame(ctx, "dlg_msg", title, 460.0, |ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    ui.label(text.as_str());
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("  OK  ").clicked() {
                        out = DlgOut::Close;
                    }
                });
            });
            if key(ctx, Key::Enter) || key(ctx, Key::Escape) {
                out = DlgOut::Close;
            }
            out
        }
        Dialog::Confirm { title, text, action } => {
            let mut out = DlgOut::Keep;
            modal_frame(ctx, "dlg_confirm", title, 460.0, |ui| {
                ui.label(text.as_str());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("  Yes  ").clicked() {
                        out = DlgOut::Confirm(action.clone());
                    }
                    if ui.button("  No  ").clicked() {
                        out = DlgOut::Close;
                    }
                });
                ui.small("Enter / Y: yes     Esc / N: no");
            });
            if key(ctx, Key::Escape) || key(ctx, Key::N) {
                out = DlgOut::Close;
            } else if key(ctx, Key::Enter) || key(ctx, Key::Y) {
                out = DlgOut::Confirm(action.clone());
            }
            out
        }
        Dialog::Input(d) => show_input(d, ctx),
        Dialog::Chooser(c) => show_chooser(c, ctx),
        Dialog::Find(f) => show_find(f, ctx),
        Dialog::MultiRename(m) => show_multirename(m, ctx),
        Dialog::Properties { title, lines } => {
            let mut out = DlgOut::Keep;
            modal_frame(ctx, "dlg_props", title, 520.0, |ui| {
                egui::Grid::new("props_grid")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for (k, v) in lines.iter() {
                            ui.label(RichText::new(k).strong());
                            ui.add(egui::Label::new(v.as_str()).wrap());
                            ui.end_row();
                        }
                    });
                ui.add_space(8.0);
                if ui.button("  OK  ").clicked() {
                    out = DlgOut::Close;
                }
            });
            if key(ctx, Key::Enter) || key(ctx, Key::Escape) {
                out = DlgOut::Close;
            }
            out
        }
        Dialog::Options(s) => show_options(s, ctx),
        Dialog::Help => show_help(ctx),
    }
}

fn show_input(d: &mut InputDialog, ctx: &egui::Context) -> DlgOut {
    let mut out = DlgOut::Keep;
    let id = egui::Id::unique("dlg_input_text");
    let title = d.title.clone();
    modal_frame(ctx, "dlg_input", &title, 520.0, |ui| {
        ui.label(d.label.as_str());
        let resp = ui.add(
            egui::TextEdit::singleline(&mut d.value)
                .id(id)
                .desired_width(f32::INFINITY),
        );
        if !d.focused {
            d.focused = true;
            resp.request_focus();
            if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), id) {
                let n = d.value.chars().count();
                let (a, b) = d.select.unwrap_or((0, n));
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(a.min(n)),
                    egui::text::CCursor::new(b.min(n)),
                )));
                st.store(ui.ctx(), id);
            }
        }
        if let Some((label, v)) = &mut d.check {
            ui.checkbox(v, label.as_str());
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("  OK  ").clicked() {
                out = DlgOut::Input {
                    kind: d.kind.clone(),
                    value: d.value.clone(),
                    check: d.check.as_ref().map(|c| c.1).unwrap_or(false),
                };
            }
            if ui.button("Cancel").clicked() {
                out = DlgOut::Close;
            }
        });
    });
    // Select the requested range once the state exists (first frame creates it).
    if d.focused && d.select.is_some() {
        if let Some(mut st) = egui::text_edit::TextEditState::load(ctx, id) {
            let n = d.value.chars().count();
            let (a, b) = d.select.take().unwrap();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(a.min(n)),
                egui::text::CCursor::new(b.min(n)),
            )));
            st.store(ctx, id);
        }
    }
    if key(ctx, Key::Escape) {
        out = DlgOut::Close;
    } else if key(ctx, Key::Enter) {
        out = DlgOut::Input {
            kind: d.kind.clone(),
            value: d.value.clone(),
            check: d.check.as_ref().map(|c| c.1).unwrap_or(false),
        };
    }
    out
}

fn show_chooser(c: &mut Chooser, ctx: &egui::Context) -> DlgOut {
    let mut out = DlgOut::Keep;
    let n = c.items.len();
    // keyboard
    let events = ctx.input(|i| i.events.clone());
    for ev in events {
        match ev {
            egui::Event::Key { key, pressed: true, .. } => match key {
                Key::ArrowDown if n > 0 => {
                    c.selected = (c.selected + 1).min(n - 1);
                    c.scroll_to = true;
                }
                Key::ArrowUp => {
                    c.selected = c.selected.saturating_sub(1);
                    c.scroll_to = true;
                }
                Key::Home => {
                    c.selected = 0;
                    c.scroll_to = true;
                }
                Key::End if n > 0 => {
                    c.selected = n - 1;
                    c.scroll_to = true;
                }
                Key::PageDown if n > 0 => {
                    c.selected = (c.selected + 10).min(n - 1);
                    c.scroll_to = true;
                }
                Key::PageUp => {
                    c.selected = c.selected.saturating_sub(10);
                    c.scroll_to = true;
                }
                Key::Enter => {
                    if let Some(it) = c.items.get(c.selected) {
                        out = DlgOut::Choose {
                            kind: c.kind,
                            side: c.side,
                            value: it.value.clone(),
                        };
                    }
                }
                Key::Escape => out = DlgOut::Close,
                Key::Delete => {
                    if let Some(it) = c.items.get(c.selected) {
                        if matches!(
                            c.kind,
                            ChooserKind::Hotlist | ChooserKind::History | ChooserKind::CmdHistory
                        ) && matches!(it.value, ChooserValue::Path(_) | ChooserValue::Text(_))
                        {
                            let v = it.value.clone();
                            c.items.remove(c.selected);
                            if c.selected >= c.items.len() {
                                c.selected = c.items.len().saturating_sub(1);
                            }
                            out = DlgOut::ChooserDelete { kind: c.kind, value: v };
                        }
                    }
                }
                _ => {}
            },
            egui::Event::Text(t) => {
                let ch = t.chars().next().map(|c| c.to_ascii_lowercase());
                if let Some(ch) = ch {
                    if let Some(i) = c.items.iter().position(|it| it.key == Some(ch)) {
                        out = DlgOut::Choose {
                            kind: c.kind,
                            side: c.side,
                            value: c.items[i].value.clone(),
                        };
                    }
                }
            }
            _ => {}
        }
    }
    let title = c.title.clone();
    modal_frame(ctx, "dlg_chooser", &title, 460.0, |ui| {
        egui::ScrollArea::vertical()
            .max_height(380.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (i, it) in c.items.iter().enumerate() {
                    let text = if it.detail.is_empty() {
                        RichText::new(&it.label)
                    } else {
                        RichText::new(format!("{}    {}", it.label, it.detail))
                    };
                    let r = ui.add(
                        egui::Button::selectable(i == c.selected, text).min_size(egui::vec2(ui.available_width(), 0.0)),
                    );
                    if i == c.selected && c.scroll_to {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        out = DlgOut::Choose {
                            kind: c.kind,
                            side: c.side,
                            value: it.value.clone(),
                        };
                    }
                }
                if c.items.is_empty() {
                    ui.label("(empty)");
                }
            });
        c.scroll_to = false;
        ui.add_space(4.0);
        ui.small(match c.kind {
            ChooserKind::Drive => "Enter / letter: choose drive    Esc: cancel",
            _ => "Enter: choose    Del: remove entry    Esc: cancel",
        });
    });
    out
}

fn show_find(f: &mut FindDialog, ctx: &egui::Context) -> DlgOut {
    let mut out = DlgOut::Keep;
    // Pull new results from the worker
    let mut running = false;
    let mut status = String::new();
    if let Some(job) = &f.job {
        let g = job.shared.lock().unwrap();
        if g.results.len() > f.results.len() {
            f.results.extend_from_slice(&g.results[f.results.len()..]);
        }
        running = !g.done;
        status = if running {
            format!("Searching: {}", g.current)
        } else {
            format!(
                "Search finished: {} file(s) found, {} folder(s) searched",
                f.results.len(),
                g.scanned_dirs
            )
        };
    }
    if running {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    let ids = [
        egui::Id::unique("find_masks"),
        egui::Id::unique("find_dir"),
        egui::Id::unique("find_text"),
    ];
    let text_focused = ctx.memory(|m| m.focused()).map(|id| ids.contains(&id)).unwrap_or(false);
    let mut start = false;

    let n = f.results.len();
    let events = ctx.input(|i| i.events.clone());
    for ev in events {
        if let egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = ev
        {
            match key {
                Key::ArrowDown if n > 0 => f.selected = (f.selected + 1).min(n - 1),
                Key::ArrowUp => f.selected = f.selected.saturating_sub(1),
                Key::PageDown if n > 0 => f.selected = (f.selected + 15).min(n - 1),
                Key::PageUp => f.selected = f.selected.saturating_sub(15),
                Key::Enter => {
                    if text_focused || n == 0 {
                        start = true;
                    } else if let Some(p) = f.results.get(f.selected) {
                        out = DlgOut::FindGoTo(p.clone());
                    }
                }
                Key::F3 => {
                    if let Some(p) = f.results.get(f.selected) {
                        out = DlgOut::FindView(p.clone());
                    }
                }
                Key::Escape => {
                    if running {
                        if let Some(j) = &f.job {
                            j.stop();
                        }
                    } else {
                        out = DlgOut::Close;
                    }
                }
                _ => {
                    let _ = modifiers;
                }
            }
        }
    }

    modal_frame(ctx, "dlg_find", "Find Files", 640.0, |ui| {
        egui::Grid::new("find_grid")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("Search for:");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut f.masks)
                        .id(ids[0])
                        .desired_width(f32::INFINITY)
                        .hint_text("*.txt *.doc | *.bak"),
                );
                if !f.focused {
                    f.focused = true;
                    r.request_focus();
                }
                ui.end_row();
                ui.label("Search in:");
                ui.add(
                    egui::TextEdit::singleline(&mut f.dir)
                        .id(ids[1])
                        .desired_width(f32::INFINITY),
                );
                ui.end_row();
                ui.label("Find text:");
                ui.add(
                    egui::TextEdit::singleline(&mut f.text)
                        .id(ids[2])
                        .desired_width(f32::INFINITY)
                        .hint_text("(optional) text contained in files"),
                );
                ui.end_row();
            });
        ui.horizontal(|ui| {
            ui.checkbox(&mut f.subdirs, "Search subdirectories");
            ui.checkbox(&mut f.case, "Case sensitive");
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(!running, egui::Button::new("Start search")).clicked() {
                start = true;
            }
            if ui.add_enabled(running, egui::Button::new("Stop")).clicked() {
                if let Some(j) = &f.job {
                    j.stop();
                }
            }
            if ui.add_enabled(n > 0, egui::Button::new("Go to file")).clicked() {
                if let Some(p) = f.results.get(f.selected) {
                    out = DlgOut::FindGoTo(p.clone());
                }
            }
            if ui.add_enabled(n > 0, egui::Button::new("View (F3)")).clicked() {
                if let Some(p) = f.results.get(f.selected) {
                    out = DlgOut::FindView(p.clone());
                }
            }
            if ui
                .add_enabled(n > 0 && !running, egui::Button::new("Feed to listbox"))
                .clicked()
            {
                out = DlgOut::FindFeed {
                    base: PathBuf::from(&f.dir),
                    items: f.results.clone(),
                    masks: f.masks.clone(),
                };
            }
            if ui.button("Close").clicked() {
                out = DlgOut::Close;
            }
        });
        if let Some(e) = &f.error {
            ui.colored_label(egui::Color32::RED, e);
        }
        ui.separator();
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        let base = PathBuf::from(&f.dir);
        egui::ScrollArea::vertical()
            .id_salt("find_results")
            .max_height(300.0)
            .auto_shrink([false, false])
            .show_rows(ui, row_h, n, |ui, range| {
                for i in range {
                    let p = &f.results[i];
                    let disp = p
                        .strip_prefix(&base)
                        .map(|r| r.to_string_lossy().into_owned())
                        .unwrap_or_else(|_| p.to_string_lossy().into_owned());
                    let r = ui.add(
                        egui::Button::selectable(i == f.selected, disp).min_size(egui::vec2(ui.available_width(), 0.0)),
                    );
                    if r.clicked() {
                        f.selected = i;
                    }
                    if r.double_clicked() {
                        out = DlgOut::FindGoTo(p.clone());
                    }
                }
            });
        ui.small(if status.is_empty() {
            "Enter: start search / go to file    F3: view    Esc: close".to_string()
        } else {
            status.clone()
        });
    });

    if start {
        f.results.clear();
        f.selected = 0;
        f.error = None;
        let dir = PathBuf::from(f.dir.trim());
        if !dir.is_dir() {
            f.error = Some(format!("Not a directory: {}", dir.display()));
        } else {
            let params = FindParams {
                start: dir,
                masks: f.masks.clone(),
                text: f.text.clone(),
                case_sensitive: f.case,
                subdirs: f.subdirs,
                find_dirs: true,
            };
            match search::start(params, ctx.clone()) {
                Ok(j) => f.job = Some(j),
                Err(e) => f.error = Some(e),
            }
            ctx.memory_mut(|m| {
                for id in ids {
                    m.surrender_focus(id);
                }
            });
        }
    }
    out
}

fn show_multirename(m: &mut MultiRename, ctx: &egui::Context) -> DlgOut {
    let mut out = DlgOut::Keep;
    modal_frame(ctx, "dlg_mrt", "Multi-Rename Tool", 760.0, |ui| {
        let mut changed = false;
        ui.columns(2, |cols| {
            egui::Grid::new("mrt_grid1").num_columns(2).spacing([8.0, 6.0]).show(&mut cols[0], |ui| {
                ui.label("Rename mask:");
                changed |= ui.text_edit_singleline(&mut m.mask).changed();
                ui.end_row();
                ui.label("Extension:");
                changed |= ui.text_edit_singleline(&mut m.ext_mask).changed();
                ui.end_row();
                ui.label("");
                ui.small("[N] name  [N2-5] range  [E] ext  [C] counter\n[P] parent  [Y][M][D] [h][m][s] date/time\n[U] [L] [F] case of following text");
                ui.end_row();
            });
            egui::Grid::new("mrt_grid2").num_columns(2).spacing([8.0, 6.0]).show(&mut cols[1], |ui| {
                ui.label("Search for:");
                changed |= ui.text_edit_singleline(&mut m.search).changed();
                ui.end_row();
                ui.label("Replace with:");
                changed |= ui.text_edit_singleline(&mut m.replace).changed();
                ui.end_row();
                ui.label("");
                changed |= ui.checkbox(&mut m.regex, "Regular expressions").changed();
                ui.end_row();
                ui.label("Case:");
                egui::ComboBox::from_id_salt("mrt_case").selected_text(m.case.label()).show_ui(ui, |ui| {
                    for c in CaseMode::ALL {
                        changed |= ui.selectable_value(&mut m.case, c, c.label()).changed();
                    }
                });
                ui.end_row();
                ui.label("Counter:");
                ui.horizontal(|ui| {
                    ui.label("start");
                    changed |= ui.add(egui::DragValue::new(&mut m.counter_start)).changed();
                    ui.label("step");
                    changed |= ui.add(egui::DragValue::new(&mut m.counter_step)).changed();
                    ui.label("digits");
                    changed |= ui.add(egui::DragValue::new(&mut m.counter_digits).range(1..=10)).changed();
                });
                ui.end_row();
            });
        });
        if changed {
            m.mark_dirty();
        }
        m.update_preview();
        if let Some(e) = &m.error {
            ui.colored_label(egui::Color32::RED, e);
        }
        ui.separator();
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        egui::ScrollArea::vertical()
            .id_salt("mrt_preview")
            .max_height(320.0)
            .auto_shrink([false, false])
            .show_rows(ui, row_h, m.preview.len(), |ui, range| {
                egui::Grid::new("mrt_preview_grid")
                    .num_columns(2)
                    .striped(true)
                    .min_col_width(340.0)
                    .show(ui, |ui| {
                        for i in range {
                            let (o, n) = &m.preview[i];
                            ui.label(o.as_str());
                            if o != n {
                                ui.label(RichText::new(n.as_str()).strong());
                            } else {
                                ui.label(n.as_str());
                            }
                            ui.end_row();
                        }
                    });
            });
        if let Some(msg) = &m.message {
            ui.label(msg.as_str());
        }
        ui.horizontal(|ui| {
            if ui.button("Start!").clicked() {
                m.execute();
            }
            if ui.add_enabled(!m.undo.is_empty(), egui::Button::new("Undo")).clicked() {
                m.undo_last();
            }
            if ui.button("Close").clicked() {
                out = DlgOut::RenamedClose;
            }
        });
    });
    if key(ctx, Key::Escape) {
        out = DlgOut::RenamedClose;
    }
    out
}

fn show_options(s: &mut Settings, ctx: &egui::Context) -> DlgOut {
    let mut out = DlgOut::Keep;
    modal_frame(ctx, "dlg_options", "Options", 600.0, |ui| {
        egui::Grid::new("opt_grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Display:");
                ui.vertical(|ui| {
                    ui.checkbox(&mut s.show_hidden, "Show hidden / system files");
                    ui.checkbox(&mut s.dark_mode, "Dark mode");
                    ui.checkbox(&mut s.dynamic_sizes, "Show file sizes as k / M / G");
                    ui.checkbox(&mut s.show_drive_buttons, "Show drive button bars");
                    ui.checkbox(&mut s.show_command_line, "Show command line");
                    ui.checkbox(&mut s.show_function_keys, "Show function key buttons");
                });
                ui.end_row();
                ui.label("Font size:");
                ui.add(egui::Slider::new(&mut s.font_size, 9.0..=24.0).step_by(1.0));
                ui.end_row();
                ui.label("Date format:");
                ui.add(egui::TextEdit::singleline(&mut s.date_format).hint_text("%d.%m.%Y %H:%M"));
                ui.end_row();
                ui.label("Quick search:");
                ui.vertical(|ui| {
                    ui.radio_value(
                        &mut s.quick_search_letters,
                        false,
                        "Alt+letters (letters go to the command line)",
                    );
                    ui.radio_value(&mut s.quick_search_letters, true, "Letters only");
                });
                ui.end_row();
                ui.label("Selection:");
                ui.checkbox(&mut s.select_dirs_with_files, "Num + / Num * also select directories");
                ui.end_row();
                ui.label("Delete:");
                ui.vertical(|ui| {
                    ui.checkbox(
                        &mut s.delete_to_trash,
                        "F8 / Del moves to trash (Shift+F8 deletes permanently)",
                    );
                    ui.checkbox(&mut s.confirm_delete, "Confirm before deleting");
                });
                ui.end_row();
                ui.label("Editor (F4):");
                ui.vertical(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut s.editor).desired_width(360.0));
                    ui.checkbox(&mut s.editor_in_terminal, "Run editor in a terminal (vim, nano, ...)");
                });
                ui.end_row();
                ui.label("Terminal:");
                ui.add(
                    egui::TextEdit::singleline(&mut s.terminal)
                        .desired_width(360.0)
                        .hint_text("auto-detect"),
                );
                ui.end_row();
                ui.label("Lister:");
                ui.horizontal(|ui| {
                    ui.label("font size");
                    ui.add(egui::DragValue::new(&mut s.viewer_font_size).range(8.0..=40.0));
                    ui.checkbox(&mut s.viewer_wrap, "Wrap lines");
                });
                ui.end_row();
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("  OK  ").clicked() {
                out = DlgOut::OptionsSave(Box::new(s.clone()));
            }
            if ui.button("Cancel").clicked() {
                out = DlgOut::Close;
            }
            if ui.button("Defaults").clicked() {
                *s = Settings::default();
            }
        });
    });
    if key(ctx, Key::Escape) {
        out = DlgOut::Close;
    }
    out
}

pub const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        "Function keys",
        &[
            ("F1", "Help (this window)"),
            ("F2 / Ctrl+R", "Reread source panel"),
            ("F3", "View file (Lister); on a directory: compute its size"),
            ("Shift+F3", "View only the file under cursor"),
            ("F4", "Edit file"),
            ("Shift+F4", "Create new text file and edit it"),
            ("F5", "Copy (from an archive: extract)"),
            ("Shift+F5", "Copy within the same directory"),
            ("F6", "Move / rename"),
            ("Shift+F6", "Rename in place"),
            ("F7", "Create directory"),
            ("F8 / Del", "Delete (to trash, configurable)"),
            ("Shift+F8 / Shift+Del", "Delete permanently"),
            ("Alt+F1 / Alt+F2", "Change drive of left / right panel"),
            ("Alt+F4", "Exit"),
            ("Alt+F5 / Alt+Shift+F5", "Pack into zip / pack and move"),
            ("Alt+F7", "Find files"),
            ("Alt+F8", "Command line history"),
            ("Alt+F9", "Unpack archive(s)"),
            ("Shift+F2", "Compare directories (select differing files)"),
        ],
    ),
    (
        "Navigation",
        &[
            ("Tab", "Switch between panels"),
            ("Enter", "Open directory / archive / file; run command line"),
            (
                "Shift+Enter",
                "Run command line (or file) in a terminal and keep it open",
            ),
            ("Backspace / Ctrl+PgUp", "Parent directory"),
            ("Ctrl+PgDn", "Open directory or archive under cursor"),
            ("Ctrl+\\", "Root directory"),
            (
                "Ctrl+Left / Ctrl+Right",
                "Show directory under cursor in the left / right panel",
            ),
            ("Alt+Left / Alt+Right", "Back / forward in directory history"),
            ("Alt+Down", "Directory history list"),
            ("Ctrl+D", "Directory hotlist (bookmarks)"),
            ("Ctrl+U", "Swap panels (Ctrl+Shift+U: with tabs)"),
            ("Alt+letters", "Quick search (configurable: letters only)"),
            ("Ctrl+S", "Quick filter"),
            ("Ctrl+B", "Branch view: all files in subdirectories"),
            ("Ctrl+Q", "Quick view panel"),
        ],
    ),
    (
        "Selection",
        &[
            (
                "Insert / Space",
                "Select file and move down (Space on a directory computes its size)",
            ),
            ("Shift+Up / Down / PgUp / PgDn / Home / End", "Select while moving"),
            ("Num +  /  Num -", "Select / unselect group by mask"),
            ("Num *", "Invert selection"),
            ("Num /  (menu)", "Restore previous selection"),
            ("Ctrl+A / Ctrl+Num +", "Select all"),
            ("Ctrl+Num -", "Unselect all"),
            (
                "Alt+Num + / Alt+Num -",
                "Select / unselect files with the same extension",
            ),
            ("Ctrl+L", "Calculate occupied space"),
            ("Alt+Shift+Enter", "Calculate sizes of all directories"),
        ],
    ),
    (
        "View & sort",
        &[
            ("Ctrl+F1 / Ctrl+F2", "Brief / full view"),
            ("Ctrl+F3..F6", "Sort by name / extension / date / size (again: reverse)"),
            ("Ctrl+F7", "Unsorted"),
            ("Ctrl+F10 / F11 / F12", "Show all files / programs / custom mask"),
            ("Ctrl+H", "Toggle hidden files"),
        ],
    ),
    (
        "Tabs, clipboard, command line",
        &[
            ("Ctrl+T", "New tab"),
            ("Ctrl+W", "Close tab (Ctrl+Shift+W: close all other tabs)"),
            ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous tab"),
            (
                "Ctrl+Up / Ctrl+Shift+Up",
                "Open directory under cursor in a new tab (other panel)",
            ),
            ("Ctrl+C / Ctrl+X / Ctrl+V", "Copy / cut / paste files"),
            (
                "Ctrl+Enter / Ctrl+Shift+Enter",
                "Copy name / full path to the command line",
            ),
            ("Ctrl+P", "Copy current path to the command line"),
            ("Alt+Enter", "Properties"),
            ("Ctrl+M", "Multi-Rename tool"),
        ],
    ),
    (
        "Lister (F3)",
        &[
            ("1 / 2 / 3 / 4", "Text / binary / hex / image mode"),
            ("W", "Toggle line wrap"),
            ("F7 / Ctrl+F", "Find"),
            ("F3 / Shift+F3", "Find next / previous"),
            ("N / P", "Next / previous file"),
            ("+ / -", "Bigger / smaller font (zoom for images)"),
            ("Esc", "Close"),
        ],
    ),
];

fn show_help(ctx: &egui::Context) -> DlgOut {
    let mut out = DlgOut::Keep;
    modal_frame(ctx, "dlg_help", "Keyboard shortcuts", 720.0, |ui| {
        egui::ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
            for (section, items) in HELP {
                ui.add_space(4.0);
                ui.label(RichText::new(*section).strong().size(15.0));
                egui::Grid::new(*section)
                    .num_columns(2)
                    .spacing([16.0, 3.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for (k, d) in *items {
                            ui.monospace(*k);
                            ui.label(*d);
                            ui.end_row();
                        }
                    });
            }
        });
        ui.add_space(6.0);
        if ui.button("  OK  ").clicked() {
            out = DlgOut::Close;
        }
    });
    if key(ctx, Key::Escape) || key(ctx, Key::Enter) || key(ctx, Key::F1) {
        out = DlgOut::Close;
    }
    out
}

pub fn drive_items(drives: &[crate::drives::Drive]) -> Vec<ChooserItem> {
    drives
        .iter()
        .map(|d| ChooserItem {
            label: if cfg!(windows) {
                format!("[{}]", d.label)
            } else {
                d.label.clone()
            },
            detail: format!(
                "{}  {}{}",
                d.path.display(),
                if d.volume.is_empty() {
                    String::new()
                } else {
                    format!("[{}]  ", d.volume)
                },
                if d.total > 0 {
                    format!(
                        "{} free of {}",
                        util::format_size_short(d.free),
                        util::format_size_short(d.total)
                    )
                } else {
                    String::new()
                }
            ),
            value: ChooserValue::Path(d.path.clone()),
            key: if cfg!(windows) { d.label.chars().next() } else { None },
        })
        .collect()
}
