//! Drawing the main window: menu, drive bars, the two file panels, command
//! line, function key bar, progress windows and Lister windows.

use crate::app::{Action, App, DragFiles};
use crate::config::{SortMode, ViewMode};
use crate::dialogs::{self, DlgOut};
use crate::drives::{self, DriveKind};
use crate::listing::{Entry, Location};
use crate::ops::{Answer, OpKind};
use crate::panel::ShowFilter;
use crate::theme::{self, Colors};
use crate::util;
use crate::viewer::Viewer;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Layout, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, TextStyle, Ui, UiBuilder,
};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Column x-offsets for the full view: [icon, name, ext, size, date, attr, end].
struct Cols {
    x: [f32; 7],
}

impl Cols {
    fn new(left: f32, width: f32, ch: f32) -> Cols {
        let icon = 20.0;
        let attr = if width > 560.0 { ch * 10.5 } else { 0.0 };
        let date = if width > 400.0 { ch * 17.5 } else { 0.0 };
        let size = if width > 280.0 { ch * 12.0 } else { 0.0 };
        let ext = if width > 220.0 { ch * 6.0 } else { 0.0 };
        let name = (width - icon - ext - size - date - attr).max(40.0);
        let mut x = [0.0; 7];
        x[0] = left;
        x[1] = x[0] + icon;
        x[2] = x[1] + name;
        x[3] = x[2] + ext;
        x[4] = x[3] + size;
        x[5] = x[4] + date;
        x[6] = x[5] + attr;
        Cols { x }
    }
    fn range(&self, i: usize) -> (f32, f32) {
        (self.x[i], self.x[i + 1])
    }
}

impl App {
    pub(crate) fn apply_style(&mut self, ctx: &egui::Context) {
        let key = (self.settings.dark_mode, self.settings.font_size);
        if self.applied_style == Some(key) {
            return;
        }
        self.applied_style = Some(key);
        self.colors = theme::colors(self.settings.dark_mode);
        ctx.set_theme(if self.settings.dark_mode {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
        let fs = self.settings.font_size;
        ctx.all_styles_mut(|s| {
            s.text_styles.insert(TextStyle::Body, FontId::proportional(fs));
            s.text_styles.insert(TextStyle::Button, FontId::proportional(fs));
            s.text_styles.insert(TextStyle::Monospace, FontId::monospace(fs));
            s.text_styles
                .insert(TextStyle::Small, FontId::proportional((fs * 0.8).round()));
            s.text_styles
                .insert(TextStyle::Heading, FontId::proportional((fs * 1.3).round()));
            s.spacing.button_padding = vec2(6.0, 2.0);
            s.spacing.item_spacing = vec2(6.0, 4.0);
        });
    }

    pub(crate) fn frame_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.now = ctx.input(|i| i.time);
        self.apply_style(&ctx);
        self.process_keys(&ctx);
        self.poll(&ctx);

        egui::Panel::top("menu_bar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| self.menu_bar(ui));
        });
        if self.settings.show_function_keys {
            egui::Panel::bottom("fkeys").show(ui, |ui| self.fkey_bar(ui));
        }
        if self.settings.show_command_line {
            egui::Panel::bottom("cmdline").show(ui, |ui| self.cmdline_ui(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(2))
            .show(ui, |ui| self.panels_ui(ui));

        self.dialog_ui(&ctx);
        self.ops_ui(&ctx);
        self.viewers_ui(&ctx);
        self.drag_ui(&ctx);
        self.dropped_files(&ctx);
        ctx.request_repaint_after(Duration::from_millis(1000));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_size_jobs();
        // Finished operations
        let mut finished = Vec::new();
        for (i, op) in self.ops.iter().enumerate() {
            if op.progress.lock().unwrap().finished {
                finished.push(i);
            }
        }
        for i in finished.into_iter().rev() {
            let op = self.ops.remove(i);
            let p = op.progress.lock().unwrap();
            let cancelled = p.cancelled;
            let errors = p.errors.clone();
            drop(p);
            if !cancelled && errors.is_empty() && !matches!(op.kind, OpKind::Extract { .. } | OpKind::Unpack { .. }) {
                let s = op.source_side;
                self.panels[s].tab_mut().select_all(false, true);
            }
            self.reload_all();
            if !errors.is_empty() {
                let n = errors.len();
                let shown: Vec<String> = errors.into_iter().take(30).collect();
                self.info(
                    &format!("{} finished with errors", op.title),
                    format!(
                        "{n} problem(s):\n\n{}{}",
                        shown.join("\n"),
                        if n > 30 { "\n…" } else { "" }
                    ),
                );
            } else if cancelled {
                self.flash(format!("{} cancelled", op.title));
            }
        }
        // Auto refresh when the directory changes on disk
        if self.now - self.last_poll > 1.0 {
            self.last_poll = self.now;
            for side in 0..2 {
                let t = self.panels[side].tab();
                let stamp = match &t.loc {
                    Location::Fs(p) => std::fs::metadata(p).and_then(|m| m.modified()).ok(),
                    Location::Archive { archive, .. } => std::fs::metadata(archive).and_then(|m| m.modified()).ok(),
                    Location::List { .. } => None,
                };
                let gone = match &t.loc {
                    Location::Fs(p) => !p.is_dir(),
                    Location::Archive { archive, .. } => !archive.is_file(),
                    Location::List { .. } => false,
                };
                if gone || (stamp.is_some() && stamp != t.stamp) {
                    if self.rename.as_ref().map(|r| r.side == side).unwrap_or(false) {
                        continue;
                    }
                    self.reload(side);
                }
            }
        }
        // Quick view follows the cursor of the active panel
        if self.quick_view {
            let t = self.tab();
            let target = t
                .cursor_entry()
                .filter(|e| !e.is_dir && e.inner.is_none())
                .map(|e| e.path.clone());
            match (&mut self.qv, target) {
                (Some(v), Some(p)) if v.path == p => {}
                (_, Some(p)) => {
                    let mut v = Viewer::new(0, p, vec![], self.settings.viewer_font_size, true);
                    if v.mode == crate::viewer::Mode::Hex {
                        v.wrap = false;
                    }
                    self.qv = Some(v);
                }
                (_, None) => self.qv = None,
            }
        }
        if let Some((_, until)) = &self.status {
            if self.now > *until {
                self.status = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
    }

    // ------------------------------------------------------------ menu

    fn menu_bar(&mut self, ui: &mut Ui) {
        let act: std::cell::Cell<Option<Action>> = std::cell::Cell::new(None);
        let item = |ui: &mut Ui, label: &str, key: &str, a: Action| {
            if ui.add(egui::Button::new(label).shortcut_text(key)).clicked() {
                act.set(Some(a));
                ui.close();
            }
        };
        let sel = |ui: &mut Ui, label: &str, key: &str, on: bool, a: Action| {
            if ui
                .add(egui::Button::new(label).selected(on).shortcut_text(key))
                .clicked()
            {
                act.set(Some(a));
                ui.close();
            }
        };
        let s = &self.settings;
        let t = self.tab();
        let (view, sort, desc, show) = (t.view, t.sort, t.sort_desc, t.show_filter.clone());
        let hidden = s.show_hidden;
        let dark = s.dark_mode;
        let qv = self.quick_view;
        ui.menu_button("Files", |ui| {
            item(ui, "View", "F3", Action::View);
            item(ui, "Edit", "F4", Action::Edit);
            item(ui, "Edit new file…", "Shift+F4", Action::EditNew);
            ui.separator();
            item(ui, "Copy…", "F5", Action::Copy);
            item(ui, "Move / rename…", "F6", Action::Move);
            item(ui, "Rename in place", "Shift+F6", Action::RenameInline);
            item(ui, "New folder…", "F7", Action::Mkdir);
            item(ui, "Delete", "F8", Action::Delete);
            item(ui, "Delete permanently", "Shift+F8", Action::DeletePermanent);
            ui.separator();
            item(ui, "Pack (zip)…", "Alt+F5", Action::Pack);
            item(ui, "Unpack…", "Alt+F9", Action::Unpack);
            item(ui, "Multi-Rename tool…", "Ctrl+M", Action::MultiRename);
            item(ui, "Properties…", "Alt+Enter", Action::Properties);
            item(ui, "Calculate occupied space", "Ctrl+L", Action::CalcSpace);
            ui.separator();
            item(ui, "Quit", "Alt+F4", Action::Quit);
        });
        ui.menu_button("Mark", |ui| {
            item(ui, "Select group…", "Num +", Action::SelectGroup);
            item(ui, "Unselect group…", "Num -", Action::UnselectGroup);
            item(ui, "Select all", "Ctrl+A", Action::SelectAll);
            item(ui, "Unselect all", "Ctrl+Num -", Action::UnselectAll);
            item(ui, "Invert selection", "Num *", Action::InvertSel);
            item(ui, "Restore selection", "Num /", Action::RestoreSel);
            item(ui, "Select same extension", "Alt+Num +", Action::SelectSameExt);
            ui.separator();
            item(ui, "Compare directories", "Shift+F2", Action::CompareDirs);
            ui.separator();
            item(ui, "Copy names to clipboard", "", Action::CopyNames);
            item(ui, "Copy names with path to clipboard", "", Action::CopyFullNames);
        });
        ui.menu_button("Commands", |ui| {
            item(ui, "Find files…", "Alt+F7", Action::Find);
            item(ui, "Directory hotlist", "Ctrl+D", Action::Hotlist);
            item(ui, "Directory history", "Alt+Down", Action::HistList);
            item(ui, "Go to directory…", "", Action::GoToPath);
            ui.separator();
            item(ui, "Swap panels", "Ctrl+U", Action::Swap);
            item(ui, "Target = source", "", Action::TargetEqualsSource);
            item(ui, "Branch view (all files)", "Ctrl+B", Action::BranchView);
            ui.separator();
            item(ui, "Open terminal here", "", Action::Terminal);
            item(ui, "Command line history", "Alt+F8", Action::CmdHistory);
        });
        ui.menu_button("Show", |ui| {
            sel(ui, "Brief", "Ctrl+F1", view == ViewMode::Brief, Action::ViewBrief);
            sel(ui, "Full", "Ctrl+F2", view == ViewMode::Full, Action::ViewFull);
            sel(ui, "Quick view panel", "Ctrl+Q", qv, Action::QuickView);
            ui.separator();
            let arrow = |m: SortMode| {
                if sort == m {
                    if desc {
                        " ↓"
                    } else {
                        " ↑"
                    }
                } else {
                    ""
                }
            };
            sel(
                ui,
                &format!("Sort by name{}", arrow(SortMode::Name)),
                "Ctrl+F3",
                sort == SortMode::Name,
                Action::SortName,
            );
            sel(
                ui,
                &format!("Sort by extension{}", arrow(SortMode::Ext)),
                "Ctrl+F4",
                sort == SortMode::Ext,
                Action::SortExt,
            );
            sel(
                ui,
                &format!("Sort by date{}", arrow(SortMode::Date)),
                "Ctrl+F5",
                sort == SortMode::Date,
                Action::SortDate,
            );
            sel(
                ui,
                &format!("Sort by size{}", arrow(SortMode::Size)),
                "Ctrl+F6",
                sort == SortMode::Size,
                Action::SortSize,
            );
            sel(ui, "Unsorted", "Ctrl+F7", sort == SortMode::Unsorted, Action::Unsorted);
            ui.separator();
            sel(ui, "All files", "Ctrl+F10", show == ShowFilter::All, Action::ShowAll);
            sel(
                ui,
                "Programs",
                "Ctrl+F11",
                show == ShowFilter::Programs,
                Action::ShowPrograms,
            );
            sel(
                ui,
                "Custom mask…",
                "Ctrl+F12",
                matches!(show, ShowFilter::Custom(_)),
                Action::ShowCustom,
            );
            sel(ui, "Hidden files", "Ctrl+H", hidden, Action::ToggleHidden);
            ui.separator();
            sel(ui, "Reread", "Ctrl+R", false, Action::Reread);
        });
        ui.menu_button("Tabs", |ui| {
            item(ui, "New tab", "Ctrl+T", Action::NewTab);
            item(ui, "Close tab", "Ctrl+W", Action::CloseTab);
            item(ui, "Close all other tabs", "Ctrl+Shift+W", Action::CloseOtherTabs);
            item(ui, "Next tab", "Ctrl+Tab", Action::NextTab);
            item(ui, "Previous tab", "Ctrl+Shift+Tab", Action::PrevTab);
            item(ui, "Open folder in new tab", "Ctrl+Up", Action::OpenInNewTab);
        });
        ui.menu_button("Configuration", |ui| {
            item(ui, "Options…", "", Action::Options);
            sel(ui, "Dark mode", "", dark, Action::ToggleDark);
            item(ui, "Bigger font", "", Action::FontBigger);
            item(ui, "Smaller font", "", Action::FontSmaller);
        });
        ui.menu_button("Help", |ui| {
            item(ui, "Keyboard shortcuts", "F1", Action::Help);
            if ui.button("About").clicked() {
                self.info(
                    "About Dual Commander",
                    format!(
                        "Dual Commander {}\n\nA fast dual-pane file manager with Total Commander keyboard shortcuts.\nWritten in Rust with egui.",
                        env!("CARGO_PKG_VERSION")
                    ),
                );
                ui.close();
            }
        });
        if let Some(a) = act.get() {
            let ctx = ui.ctx().clone();
            self.action(&ctx, a);
        }
    }

    // ------------------------------------------------------------ bottom bars

    fn fkey_bar(&mut self, ui: &mut Ui) {
        let mut act = None;
        ui.horizontal(|ui| {
            let keys: [(&str, &str, Action); 7] = [
                ("F3", "View", Action::View),
                ("F4", "Edit", Action::Edit),
                ("F5", "Copy", Action::Copy),
                ("F6", "Move", Action::Move),
                ("F7", "NewFolder", Action::Mkdir),
                ("F8", "Delete", Action::Delete),
                ("Alt+F4", "Exit", Action::Quit),
            ];
            let w = ((ui.available_width() - 6.0 * ui.spacing().item_spacing.x) / 7.0).max(60.0);
            for (k, label, a) in keys {
                let text = RichText::new(format!("{k} {label}"));
                if ui.add_sized([w, 22.0], egui::Button::new(text)).clicked() {
                    act = Some(a);
                }
            }
        });
        if let Some(a) = act {
            let ctx = ui.ctx().clone();
            self.action(&ctx, a);
        }
    }

    fn cmdline_ui(&mut self, ui: &mut Ui) {
        let c = self.colors;
        ui.horizontal(|ui| {
            let dir = self.tab().loc.fs_dir();
            let prompt = format!("{}>", dir.display());
            let body = TextStyle::Body.resolve(ui.style());
            let weak = ui.visuals().weak_text_color();
            let max = ui.available_width() * 0.35;
            let prompt = ui.fonts_mut(|f| {
                crate::util::elide_start(&prompt, max, |s| f.layout_no_wrap(s.to_string(), body.clone(), weak).size().x)
            });
            ui.label(RichText::new(prompt).color(weak));
            let font = TextStyle::Monospace.resolve(ui.style());
            let h = ui.fonts_mut(|f| f.row_height(&font)) + 6.0;
            // The field takes the rest of the line, leaving room for the status text and
            // background-operation buttons when there are any.
            let extra = self.status.is_some() || self.ops.iter().any(|o| o.background);
            let w = if extra { ui.available_width() * 0.6 } else { ui.available_width() - 4.0 };
            let (rect, resp) = ui.allocate_exact_size(vec2(w.max(40.0), h), Sense::click());
            self.cmd_rect = rect;
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 2.0, c.panel_bg);
            p.rect_stroke(rect, 2.0, Stroke::new(1.0, c.border), StrokeKind::Inside);
            let text_pos = rect.left_center() + vec2(4.0, 0.0);
            let g = p.layout_no_wrap(self.cmd.clone(), font.clone(), c.text);
            p.galley(pos2(text_pos.x, rect.center().y - g.size().y / 2.0), g.clone(), c.text);
            // caret
            let before: String = self.cmd.chars().take(self.cmd_cursor).collect();
            let cx = text_pos.x + p.layout_no_wrap(before, font.clone(), c.text).size().x;
            let blink = (self.now * 2.0) as i64 % 2 == 0 || !self.panel_mode();
            if self.panel_mode() && blink {
                p.vline(cx, (rect.min.y + 3.0)..=(rect.max.y - 3.0), Stroke::new(1.5, c.text));
            }
            ui.ctx().request_repaint_after(Duration::from_millis(500));
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    // place caret
                    let mut best = self.cmd.chars().count();
                    for i in 0..=self.cmd.chars().count() {
                        let s: String = self.cmd.chars().take(i).collect();
                        let w = ui.fonts_mut(|f| f.layout_no_wrap(s, font.clone(), c.text).size().x);
                        if text_pos.x + w >= pos.x {
                            best = i;
                            break;
                        }
                    }
                    self.cmd_cursor = best;
                }
            }
            resp.on_hover_text("Type to enter a command. Enter: run   Shift+Enter: run in terminal   Esc: clear   Ctrl+E / Alt+F8: history");
            // status / background operations
            for op in &mut self.ops {
                if op.background {
                    let p = op.progress.lock().unwrap();
                    let pct = if p.total_bytes > 0 { p.done_bytes as f64 * 100.0 / p.total_bytes as f64 } else { 0.0 };
                    drop(p);
                    if ui.small_button(format!("{} {:.0}%", op.title, pct)).on_hover_text("Show progress").clicked() {
                        op.background = false;
                    }
                }
            }
            if let Some((msg, _)) = &self.status {
                ui.label(RichText::new(msg).italics());
            }
        });
    }

    // ------------------------------------------------------------ panels

    fn panels_ui(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let gap = 6.0;
        let split_x = full.min.x + full.width() * self.split;
        let left = Rect::from_min_max(full.min, pos2(split_x - gap / 2.0, full.max.y));
        let right = Rect::from_min_max(pos2(split_x + gap / 2.0, full.min.y), full.max);
        let sp = Rect::from_min_max(
            pos2(split_x - gap / 2.0, full.min.y),
            pos2(split_x + gap / 2.0, full.max.y),
        );
        let r = ui.interact(sp, Id::unique("splitter"), Sense::click_and_drag());
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if r.dragged() {
            if let Some(p) = r.interact_pointer_pos() {
                self.split = ((p.x - full.min.x) / full.width()).clamp(0.15, 0.85);
            }
        }
        if r.double_clicked() {
            self.split = 0.5;
        }
        for side in 0..2 {
            let rect = if side == 0 { left } else { right };
            ui.scope_builder(
                UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)),
                |ui| {
                    ui.set_clip_rect(rect);
                    self.panel_ui(ui, side, rect);
                },
            );
        }
    }

    fn panel_ui(&mut self, ui: &mut Ui, side: usize, rect: Rect) {
        let c = self.colors;
        let is_active = side == self.active;
        let drives = self.drives.lock().unwrap().clone();
        let cur_dir = self.panels[side].tab().loc.fs_dir();
        let cur_drive = drives::drive_for_path(&drives, &cur_dir).cloned();
        let mut nav: Option<Location> = None;
        let mut activate = false;
        let mut act: Option<Action> = None;

        // --- drive buttons
        if self.settings.show_drive_buttons {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for d in &drives {
                    let selected = match d.kind {
                        DriveKind::Home => cur_dir == d.path,
                        _ => {
                            cur_drive.as_ref().map(|x| x.path == d.path).unwrap_or(false) && cur_dir != util::home_dir()
                        }
                    };
                    let icon = match d.kind {
                        DriveKind::Removable => "⏏",
                        DriveKind::Network => "🖧",
                        DriveKind::CdRom => "💿",
                        DriveKind::Home => "🏠",
                        _ => "🖴",
                    };
                    let label = if cfg!(windows) {
                        format!("{icon}{}", d.label)
                    } else {
                        format!("{icon} {}", d.label)
                    };
                    let b = ui.add(egui::Button::new(RichText::new(label).small()).selected(selected));
                    let b = b.on_hover_text(format!(
                        "{}{}\n{} free of {}",
                        d.path.display(),
                        if d.volume.is_empty() {
                            String::new()
                        } else {
                            format!("  [{}]", d.volume)
                        },
                        util::format_size_short(d.free),
                        util::format_size_short(d.total)
                    ));
                    if b.clicked() {
                        nav = Some(Location::Fs(d.path.clone()));
                        activate = true;
                    }
                }
            });
        }

        // --- drive info row
        ui.horizontal(|ui| {
            let label = cur_drive
                .as_ref()
                .map(|d| d.label.clone())
                .unwrap_or_else(|| "?".into());
            egui::ComboBox::from_id_salt(("drive_combo", side))
                .selected_text(label)
                .width(64.0)
                .show_ui(ui, |ui| {
                    for d in &drives {
                        if ui
                            .selectable_label(false, format!("{}   {}", d.label, d.path.display()))
                            .clicked()
                        {
                            nav = Some(Location::Fs(d.path.clone()));
                            activate = true;
                        }
                    }
                });
            if let Some(d) = &cur_drive {
                let vol = if d.volume.is_empty() {
                    String::new()
                } else {
                    format!("[{}]  ", d.volume)
                };
                ui.label(
                    RichText::new(format!(
                        "{vol}{} of {} free",
                        util::format_size_short(d.free),
                        util::format_size_short(d.total)
                    ))
                    .small(),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .small_button("..")
                    .on_hover_text("Parent directory (Backspace)")
                    .clicked()
                {
                    activate = true;
                    act = Some(Action::Parent);
                }
                if ui
                    .small_button(std::path::MAIN_SEPARATOR.to_string())
                    .on_hover_text("Root directory (Ctrl+\\)")
                    .clicked()
                {
                    activate = true;
                    act = Some(Action::Root);
                }
                if ui
                    .small_button("★")
                    .on_hover_text("Directory hotlist (Ctrl+D)")
                    .clicked()
                {
                    activate = true;
                    act = Some(Action::Hotlist);
                }
            });
        });

        // --- tabs
        let ntabs = self.panels[side].tabs.len();
        if ntabs > 1 {
            let mut switch = None;
            let mut close = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, t) in self.panels[side].tabs.iter().enumerate() {
                    let mut title = t.title();
                    if title.chars().count() > 20 {
                        title = format!("{}…", title.chars().take(19).collect::<String>());
                    }
                    let r = ui.add(egui::Button::selectable(
                        i == self.panels[side].active,
                        RichText::new(title).small(),
                    ));
                    if r.clicked() {
                        switch = Some(i);
                    }
                    if r.middle_clicked() || r.double_clicked() {
                        close = Some(i);
                    }
                    r.on_hover_text(t.loc.display());
                }
            });
            let sh = self.settings.show_hidden;
            let p = &mut self.panels[side];
            if let Some(i) = close {
                if p.tabs.len() > 1 {
                    p.tabs.remove(i);
                    p.active = p.active.min(p.tabs.len() - 1);
                }
            } else if let Some(i) = switch {
                p.active = i;
                let _ = p.tab_mut().load(sh, None);
                activate = true;
            }
        }

        // --- path header
        let row_font = FontId::proportional(self.settings.font_size);
        let row_h = ui.fonts_mut(|f| f.row_height(&row_font)) + 4.0;
        let width = ui.available_width();
        let (hrect, hresp) = ui.allocate_exact_size(vec2(width, row_h + 2.0), Sense::click());
        {
            let t = self.panels[side].tab();
            let (bg, fg) = if is_active {
                (c.header_active_bg, c.header_active_text)
            } else {
                (c.header_inactive_bg, c.header_inactive_text)
            };
            ui.painter().rect_filled(hrect, CornerRadius::same(2), bg);
            let mut text = t.loc.display();
            if !matches!(t.loc, Location::List { .. }) {
                if !text.ends_with(std::path::MAIN_SEPARATOR) {
                    text.push(std::path::MAIN_SEPARATOR);
                }
                text.push_str(match &t.show_filter {
                    ShowFilter::All => "*.*",
                    ShowFilter::Programs => "<programs>",
                    ShowFilter::Custom(m) => m.as_str(),
                });
            }
            if let Some(q) = &t.quick_filter {
                text.push_str(&format!("   [filter: {q}]"));
            }
            let max = hrect.width() - 10.0;
            let text = ui.fonts_mut(|f| {
                crate::util::elide_start(&text, max, |s| {
                    f.layout_no_wrap(s.to_string(), row_font.clone(), fg).size().x
                })
            });
            self.header_text[side] = text.clone();
            let p = ui.painter_at(hrect.shrink2(vec2(4.0, 0.0)));
            p.text(
                pos2(hrect.min.x + 5.0, hrect.center().y),
                Align2::LEFT_CENTER,
                text,
                row_font.clone(),
                fg,
            );
        }
        if hresp.clicked() {
            activate = true;
        }
        if hresp.double_clicked() {
            activate = true;
            act = Some(Action::GoToPath);
        }
        if hresp.secondary_clicked() {
            activate = true;
            act = Some(Action::HistList);
        }
        hresp.on_hover_text("Double-click: enter a path   Right-click: history");

        let ch = ui.fonts_mut(|f| f.glyph_width(&row_font, '0'));
        let status_h = row_h + 2.0;
        let quick_h = if self.quick.as_ref().map(|q| q.side == side).unwrap_or(false) {
            row_h + 6.0
        } else {
            0.0
        };
        let view = self.panels[side].tab().view;

        // --- quick view replaces the inactive panel
        if self.quick_view && !is_active {
            let avail = ui.available_rect_before_wrap();
            let r = Rect::from_min_max(avail.min, pos2(avail.max.x, rect.max.y));
            ui.allocate_rect(r, Sense::hover());
            if let Some(v) = &mut self.qv {
                v.embedded_ui(ui, r, &c);
            } else {
                ui.painter().rect_filled(r, 0.0, c.viewer_bg);
                let t = self.tab();
                let msg = match t.cursor_entry() {
                    Some(e) if e.is_dir => format!(
                        "{}\n\n{}",
                        e.name,
                        e.dir_size
                            .map(|s| format!("{} bytes", util::format_thousands(s)))
                            .unwrap_or_else(|| "Directory (Space: calculate size)".into())
                    ),
                    _ => "Quick view (Ctrl+Q to close)".into(),
                };
                ui.painter()
                    .text(r.center(), Align2::CENTER_CENTER, msg, row_font.clone(), c.viewer_dim);
            }
            self.apply_panel_events(ui, side, nav, activate, act);
            return;
        }

        // --- column headers (full view)
        let cols = Cols::new(rect.min.x, width - 12.0, ch);
        let mut sort_click: Option<SortMode> = None;
        if view == ViewMode::Full {
            let (crect, _) = ui.allocate_exact_size(vec2(width, row_h), Sense::hover());
            ui.painter().rect_filled(crect, 0.0, c.column_bg);
            let t = self.panels[side].tab();
            let heads = [
                ("Name", SortMode::Name, 1),
                ("Ext", SortMode::Ext, 2),
                ("Size", SortMode::Size, 3),
                ("Date", SortMode::Date, 4),
                ("Attr", SortMode::Unsorted, 5),
            ];
            for (label, mode, ci) in heads {
                let (x0, x1) = cols.range(ci);
                if x1 - x0 < 4.0 {
                    continue;
                }
                let r = Rect::from_min_max(
                    pos2(if ci == 1 { cols.x[0] } else { x0 }, crect.min.y),
                    pos2(x1, crect.max.y),
                );
                let resp = ui.interact(r, Id::unique(("colhead", side, ci)), Sense::click());
                let arrow = if t.sort == mode && ci != 5 {
                    if t.sort_desc {
                        " ↓"
                    } else {
                        " ↑"
                    }
                } else {
                    ""
                };
                let p = ui.painter_at(r);
                let align = if ci == 3 {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::LEFT_CENTER
                };
                let x = if ci == 3 { x1 - 6.0 } else { r.min.x + 4.0 };
                p.text(
                    pos2(x, r.center().y),
                    align,
                    format!("{label}{arrow}"),
                    FontId::proportional(self.settings.font_size - 1.0),
                    c.column_text,
                );
                p.vline(x1 - 1.0, r.y_range(), Stroke::new(1.0, c.border));
                if resp.clicked() && ci != 5 {
                    sort_click = Some(mode);
                }
            }
        }

        if let Some(mode) = sort_click {
            self.panels[side].tab_mut().set_sort(mode);
            activate = true;
        }

        // --- file list
        let avail = ui.available_rect_before_wrap();
        let list = Rect::from_min_max(
            avail.min,
            pos2(avail.max.x, (rect.max.y - status_h - quick_h).max(avail.min.y + row_h)),
        );
        ui.allocate_rect(list, Sense::hover());
        self.list_rects[side] = list;
        let list_resp = ui.interact(list, Id::unique(("filelist", side)), Sense::click_and_drag());
        self.draw_list(ui, side, list, row_h, ch, &cols, &list_resp);

        // mouse
        let hit = |app: &App, pos: Pos2| -> Option<usize> { app.hit_test(side, list, row_h, pos) };
        if list_resp.clicked() || list_resp.secondary_clicked() {
            activate = true;
        }
        if let Some(pos) = list_resp.interact_pointer_pos() {
            let mods = ui.input(|i| i.modifiers);
            if list_resp.clicked() {
                if let Some(i) = hit(self, pos) {
                    // Own double-click detection: two clicks on the same row in time.
                    // (egui's click count turns a quick click on another row followed by a
                    // double-click into a "triple click" and loses the double-click.)
                    let now = ui.input(|inp| inp.time);
                    let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
                    let double = matches!(self.last_click, Some((s, r, t)) if s == side && r == i && now - t < delay);
                    self.last_click = if double { None } else { Some((side, i, now)) };
                    let t = self.panels[side].tab_mut();
                    if double {
                        act = Some(Action::Enter);
                    } else if mods.ctrl || mods.command {
                        t.toggle_select(i);
                    } else if mods.shift {
                        let c0 = t.cursor;
                        t.select_range(c0, i, true);
                    }
                    t.cursor = i;
                }
            }
            if list_resp.secondary_clicked() {
                if let Some(i) = hit(self, pos) {
                    self.panels[side].tab_mut().cursor = i;
                }
            }
            if list_resp.drag_started() {
                if let Some(i) = hit(self, pos) {
                    let t = self.panels[side].tab();
                    let e = &t.entries[i];
                    if !e.is_up && e.inner.is_none() {
                        let paths: Vec<PathBuf> = if e.selected {
                            t.entries
                                .iter()
                                .filter(|x| x.selected)
                                .map(|x| x.path.clone())
                                .collect()
                        } else {
                            vec![e.path.clone()]
                        };
                        self.drag = Some(DragFiles { side, paths });
                    }
                }
            }
        }
        list_resp.context_menu(|ui| {
            let mut item = |ui: &mut Ui, label: &str, key: &str, a: Action| {
                if ui.add(egui::Button::new(label).shortcut_text(key)).clicked() {
                    act = Some(a);
                    ui.close();
                }
            };
            item(ui, "Open", "Enter", Action::Enter);
            item(ui, "View", "F3", Action::View);
            item(ui, "Edit", "F4", Action::Edit);
            ui.separator();
            item(ui, "Copy…", "F5", Action::Copy);
            item(ui, "Move…", "F6", Action::Move);
            item(ui, "Rename", "Shift+F6", Action::RenameInline);
            item(ui, "Delete", "F8", Action::Delete);
            ui.separator();
            item(ui, "Copy to clipboard", "Ctrl+C", Action::CopyClipboard);
            item(ui, "Cut to clipboard", "Ctrl+X", Action::CutClipboard);
            item(ui, "Paste", "Ctrl+V", Action::PasteClipboard);
            item(ui, "Copy full path", "", Action::CopyFullNames);
            ui.separator();
            item(ui, "Pack…", "Alt+F5", Action::Pack);
            item(ui, "Open terminal here", "", Action::Terminal);
            item(ui, "Properties", "Alt+Enter", Action::Properties);
        });

        // --- quick search box
        if quick_h > 0.0 {
            if let Some(q) = &self.quick {
                let (qr, _) = ui.allocate_exact_size(vec2(width, quick_h), Sense::hover());
                let box_r = Rect::from_min_size(qr.min + vec2(4.0, 2.0), vec2((width * 0.6).max(160.0), row_h + 2.0));
                ui.painter().rect_filled(box_r, 2.0, c.panel_bg);
                ui.painter()
                    .rect_stroke(box_r, 2.0, Stroke::new(1.5, c.header_active_bg), StrokeKind::Inside);
                let label = if q.filter { "Filter:" } else { "Search:" };
                ui.painter().text(
                    box_r.left_center() + vec2(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    format!("{label} {}▏", q.text),
                    row_font.clone(),
                    c.text,
                );
            }
        }

        // --- status line
        let (srect, _) = ui.allocate_exact_size(vec2(width, status_h), Sense::hover());
        let t = self.panels[side].tab();
        let (sf, tf, sd, td, sb, tb) = t.stats();
        let text = if let Some(e) = &t.error {
            e.clone()
        } else {
            format!(
                "{} / {} in {} / {} file(s), {} / {} dir(s)",
                util::format_size_short(sb),
                util::format_size_short(tb),
                sf,
                tf,
                sd,
                td
            )
        };
        ui.painter().rect_filled(srect, 0.0, c.column_bg);
        ui.painter_at(srect).text(
            srect.left_center() + vec2(4.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(self.settings.font_size - 1.0),
            c.column_text,
        );

        // Inline rename (Shift+F6)
        self.inline_rename_ui(ui, side, list, row_h, &cols);

        self.apply_panel_events(ui, side, nav, activate, act);
    }

    fn apply_panel_events(&mut self, ui: &Ui, side: usize, nav: Option<Location>, activate: bool, act: Option<Action>) {
        if activate && self.active != side {
            self.active = side;
            self.quick = None;
        }
        if let Some(loc) = nav {
            self.go(side, loc, None);
        }
        if let Some(a) = act {
            let ctx = ui.ctx().clone();
            self.action(&ctx, a);
        }
    }

    fn hit_test(&self, side: usize, list: Rect, row_h: f32, pos: Pos2) -> Option<usize> {
        let t = self.panels[side].tab();
        if !list.contains(pos) {
            return None;
        }
        let row = ((pos.y - list.min.y) / row_h).floor() as usize;
        let idx = match t.view {
            ViewMode::Full => t.scroll + row,
            ViewMode::Brief => {
                let ncols = t.page_cols.max(1);
                let col_w = (list.width() - 2.0) / ncols as f32;
                let col = ((pos.x - list.min.x) / col_w).floor() as usize;
                (t.scroll + col) * t.page_rows.max(1) + row.min(t.page_rows.max(1) - 1)
            }
        };
        (idx < t.entries.len()).then_some(idx)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_list(
        &mut self,
        ui: &mut Ui,
        side: usize,
        list: Rect,
        row_h: f32,
        ch: f32,
        cols: &Cols,
        resp: &egui::Response,
    ) {
        let c = self.colors;
        let is_active = side == self.active;
        let font = FontId::proportional(self.settings.font_size);
        let dyn_sizes = self.settings.dynamic_sizes;
        let date_fmt = self.settings.date_format.clone();
        let drop_hover = self.drag.as_ref().map(|d| d.side != side).unwrap_or(false) && resp.contains_pointer();
        let rename_idx = self.rename.as_ref().filter(|r| r.side == side).map(|r| r.index);
        let painter = ui.painter_at(list);
        painter.rect_filled(list, 0.0, c.panel_bg);
        if drop_hover {
            painter.rect_stroke(
                list.shrink(1.0),
                0.0,
                Stroke::new(2.0, c.drop_target),
                StrokeKind::Inside,
            );
        }
        let t = self.panels[side].tab_mut();
        let n = t.entries.len();
        let rows = ((list.height() / row_h).floor() as usize).max(1);
        t.page_rows = rows;

        // Mouse wheel
        if resp.contains_pointer() {
            let dy = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
            if dy != 0.0 {
                t.wheel_acc += dy;
                let step = row_h;
                let steps = (t.wheel_acc / step).trunc();
                if steps != 0.0 {
                    t.wheel_acc -= steps * step;
                    let delta = -steps as isize;
                    let max_scroll = match t.view {
                        ViewMode::Full => n.saturating_sub(rows),
                        ViewMode::Brief => n.div_ceil(rows).saturating_sub(t.page_cols.max(1)),
                    };
                    t.scroll = (t.scroll as isize + delta).clamp(0, max_scroll as isize) as usize;
                }
            }
        }

        match t.view {
            ViewMode::Full => {
                t.page_cols = 1;
                if t.ensure_visible {
                    if t.cursor < t.scroll {
                        t.scroll = t.cursor;
                    } else if t.cursor >= t.scroll + rows {
                        t.scroll = t.cursor + 1 - rows;
                    }
                    t.ensure_visible = false;
                }
                t.scroll = t.scroll.min(n.saturating_sub(rows));
                for row in 0..rows {
                    let i = t.scroll + row;
                    if i >= n {
                        break;
                    }
                    let e = &t.entries[i];
                    let y = list.min.y + row as f32 * row_h;
                    let r = Rect::from_min_size(pos2(list.min.x, y), vec2(list.width() - 10.0, row_h));
                    let is_cursor = i == t.cursor;
                    let color = row_color(e, is_cursor && is_active, &c);
                    if is_cursor {
                        if is_active {
                            painter.rect_filled(r, 0.0, c.cursor_bg);
                        } else {
                            painter.rect_stroke(
                                r.shrink(0.5),
                                0.0,
                                Stroke::new(1.0, c.cursor_inactive),
                                StrokeKind::Inside,
                            );
                        }
                    }
                    draw_icon(
                        &painter,
                        Rect::from_min_size(pos2(cols.x[0] + 2.0, y), vec2(16.0, row_h)),
                        e,
                        &c,
                    );
                    if Some(i) == rename_idx {
                        continue;
                    }
                    let cell = |ci: usize| {
                        let (a, b) = cols.range(ci);
                        Rect::from_min_max(pos2(a, y), pos2(b - 4.0, y + row_h))
                    };
                    let name = if e.is_dir {
                        e.name.clone()
                    } else if cols.x[3] - cols.x[2] > 1.0 {
                        e.stem().to_string()
                    } else {
                        e.name.clone()
                    };
                    painter.with_clip_rect(cell(1)).text(
                        pos2(cols.x[1] + 2.0, y + row_h / 2.0),
                        Align2::LEFT_CENTER,
                        name,
                        font.clone(),
                        color,
                    );
                    if cols.x[3] - cols.x[2] > 1.0 {
                        painter.with_clip_rect(cell(2)).text(
                            pos2(cols.x[2] + 2.0, y + row_h / 2.0),
                            Align2::LEFT_CENTER,
                            e.ext(),
                            font.clone(),
                            color,
                        );
                    }
                    if cols.x[4] - cols.x[3] > 1.0 {
                        let size = if e.is_dir {
                            match e.dir_size {
                                Some(s) => util::format_size(s, dyn_sizes),
                                None => "<DIR>".into(),
                            }
                        } else {
                            util::format_size(e.size, dyn_sizes)
                        };
                        painter.with_clip_rect(cell(3)).text(
                            pos2(cols.x[4] - 8.0, y + row_h / 2.0),
                            Align2::RIGHT_CENTER,
                            size,
                            font.clone(),
                            color,
                        );
                    }
                    if cols.x[5] - cols.x[4] > 1.0 && !e.is_up {
                        painter.with_clip_rect(cell(4)).text(
                            pos2(cols.x[4] + 4.0, y + row_h / 2.0),
                            Align2::LEFT_CENTER,
                            util::format_time(e.mtime, &date_fmt),
                            font.clone(),
                            color,
                        );
                    }
                    if cols.x[6] - cols.x[5] > 1.0 {
                        painter.with_clip_rect(cell(5)).text(
                            pos2(cols.x[5] + 4.0, y + row_h / 2.0),
                            Align2::LEFT_CENTER,
                            &e.attrs,
                            FontId::monospace(self.settings.font_size - 2.0),
                            color,
                        );
                    }
                }
                if let Some(s) = draw_scrollbar(ui, &painter, side, list, n, rows, t.scroll, &c) {
                    t.scroll = s;
                }
            }
            ViewMode::Brief => {
                let longest = t
                    .entries
                    .iter()
                    .map(|e| e.name.chars().count())
                    .max()
                    .unwrap_or(8)
                    .clamp(8, 40) as f32;
                let col_w_target = 22.0 + longest * ch * 0.95;
                let ncols = ((list.width() / col_w_target).floor() as usize).clamp(1, 12);
                t.page_cols = ncols;
                let col_w = (list.width() - 2.0) / ncols as f32;
                let total_cols = n.div_ceil(rows);
                if t.ensure_visible {
                    let cc = t.cursor / rows;
                    if cc < t.scroll {
                        t.scroll = cc;
                    } else if cc >= t.scroll + ncols {
                        t.scroll = cc + 1 - ncols;
                    }
                    t.ensure_visible = false;
                }
                t.scroll = t.scroll.min(total_cols.saturating_sub(ncols));
                for col in 0..ncols {
                    for row in 0..rows {
                        let i = (t.scroll + col) * rows + row;
                        if i >= n {
                            break;
                        }
                        let e = &t.entries[i];
                        let x = list.min.x + col as f32 * col_w;
                        let y = list.min.y + row as f32 * row_h;
                        let r = Rect::from_min_size(pos2(x, y), vec2(col_w - 2.0, row_h));
                        let is_cursor = i == t.cursor;
                        if is_cursor {
                            if is_active {
                                painter.rect_filled(r, 0.0, c.cursor_bg);
                            } else {
                                painter.rect_stroke(
                                    r.shrink(0.5),
                                    0.0,
                                    Stroke::new(1.0, c.cursor_inactive),
                                    StrokeKind::Inside,
                                );
                            }
                        }
                        draw_icon(
                            &painter,
                            Rect::from_min_size(pos2(x + 2.0, y), vec2(16.0, row_h)),
                            e,
                            &c,
                        );
                        if Some(i) == rename_idx {
                            continue;
                        }
                        let color = row_color(e, is_cursor && is_active, &c);
                        painter.with_clip_rect(r.shrink2(vec2(2.0, 0.0))).text(
                            pos2(x + 22.0, y + row_h / 2.0),
                            Align2::LEFT_CENTER,
                            &e.name,
                            font.clone(),
                            color,
                        );
                    }
                    if col > 0 {
                        let x = list.min.x + col as f32 * col_w - 1.0;
                        painter.vline(x, list.y_range(), Stroke::new(1.0, c.column_bg));
                    }
                }
            }
        }
        if n <= 1 && t.entries.first().map(|e| e.is_up).unwrap_or(true) {
            let msg = if t.quick_filter.is_some() || t.show_filter != ShowFilter::All {
                "(no matching files)"
            } else {
                "(empty)"
            };
            painter.text(
                pos2(list.center().x, list.min.y + row_h * 2.5),
                Align2::CENTER_CENTER,
                msg,
                font.clone(),
                c.text_dim,
            );
        }
        if !is_active {
            // subtle dim of the inactive panel border
            painter.rect_stroke(list, 0.0, Stroke::new(1.0, c.border), StrokeKind::Inside);
        } else {
            painter.rect_stroke(
                list,
                0.0,
                Stroke::new(1.0, c.header_active_bg.gamma_multiply(0.6)),
                StrokeKind::Inside,
            );
        }
    }

    fn inline_rename_ui(&mut self, ui: &mut Ui, side: usize, list: Rect, row_h: f32, cols: &Cols) {
        let Some(mut r) = self.rename.take() else { return };
        if r.side != side {
            self.rename = Some(r);
            return;
        }
        let t = self.panels[side].tab_mut();
        if r.index >= t.entries.len() {
            return;
        }
        // keep the row visible
        let rows = t.page_rows.max(1);
        let (x0, x1, y) = match t.view {
            ViewMode::Full => {
                if r.index < t.scroll || r.index >= t.scroll + rows {
                    t.scroll = r.index.saturating_sub(rows / 2);
                }
                (
                    cols.x[1],
                    cols.x[5].max(cols.x[3]),
                    list.min.y + (r.index - t.scroll) as f32 * row_h,
                )
            }
            ViewMode::Brief => {
                let ncols = t.page_cols.max(1);
                let col = r.index / rows;
                if col < t.scroll || col >= t.scroll + ncols {
                    t.scroll = col;
                }
                let col_w = (list.width() - 2.0) / ncols as f32;
                let x = list.min.x + (col - t.scroll) as f32 * col_w + 20.0;
                (x, x + col_w - 22.0, list.min.y + (r.index % rows) as f32 * row_h)
            }
        };
        let rect = Rect::from_min_max(pos2(x0, y), pos2(x1.min(list.max.x - 12.0), y + row_h));
        let id = Id::unique(("inline_rename", side));
        let resp = ui.put(
            rect,
            egui::TextEdit::singleline(&mut r.text).id(id).margin(vec2(2.0, 0.0)),
        );
        if !r.started {
            r.started = true;
            resp.request_focus();
            // select the name without extension, like Total Commander
            let is_dir = t.entries[r.index].is_dir;
            let n = r.text.chars().count();
            let stem = if is_dir {
                n
            } else {
                util::split_ext(&r.text).0.chars().count()
            };
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(stem),
            )));
            st.store(ui.ctx(), id);
            self.rename = Some(r);
            return;
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc {
            return; // cancelled
        }
        if enter {
            self.commit_rename(r);
            return;
        }
        if resp.lost_focus() {
            return; // clicked elsewhere: cancel
        }
        self.rename = Some(r);
    }

    // ------------------------------------------------------------ dialogs

    fn dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.dialog.take() else { return };
        let out = dialogs::show(&mut d, ctx);
        match out {
            DlgOut::Keep => self.dialog = Some(d),
            DlgOut::ChooserDelete { .. } => {
                self.dialog = Some(d);
                self.handle_dialog_out(ctx, out);
            }
            other => self.handle_dialog_out(ctx, other),
        }
    }

    fn ops_ui(&mut self, ctx: &egui::Context) {
        for op in &mut self.ops {
            let p = op.progress.lock().unwrap();
            let question = p.question.clone();
            if op.background && question.is_none() {
                continue;
            }
            if question.is_some() {
                op.background = false;
            }
            let total = if p.total_bytes > 0 {
                p.done_bytes as f32 / p.total_bytes as f32
            } else if p.total_files > 0 {
                p.done_files as f32 / p.total_files as f32
            } else {
                0.0
            };
            let file = if p.file_bytes > 0 {
                p.file_done as f32 / p.file_bytes as f32
            } else {
                0.0
            };
            let current = p.current.clone();
            let target = p.target.clone();
            let scanning = p.scanning;
            let (df, tf, db, tb) = (p.done_files, p.total_files, p.done_bytes, p.total_bytes);
            drop(p);
            let elapsed = op.started.elapsed().as_secs_f64().max(0.1);
            let speed = db as f64 / elapsed;
            egui::Modal::new(Id::unique(("op", op.id))).show(ctx, |ui| {
                ui.set_width(560.0);
                ui.heading(&op.title);
                ui.add_space(4.0);
                if let Some(q) = &question {
                    ui.label(RichText::new(&q.title).strong());
                    ui.add(egui::Label::new(RichText::new(&q.text).monospace()).wrap());
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for a in &q.answers {
                            if ui.button(a.label()).clicked() {
                                let _ = op.answer_tx.send(*a);
                            }
                        }
                    });
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        let _ = op.answer_tx.send(Answer::Cancel);
                    }
                    return;
                }
                if scanning {
                    ui.label("Counting files…");
                } else {
                    ui.add(egui::Label::new(format!("From: {current}")).truncate());
                    if !target.is_empty() {
                        ui.add(egui::Label::new(format!("To:   {target}")).truncate());
                    }
                }
                ui.add(egui::ProgressBar::new(file.clamp(0.0, 1.0)).desired_height(10.0));
                ui.add(egui::ProgressBar::new(total.clamp(0.0, 1.0)).show_percentage());
                ui.label(format!(
                    "{df} / {tf} file(s),  {} / {},  {}/s",
                    util::format_size_short(db),
                    util::format_size_short(tb),
                    util::format_size_short(speed as u64)
                ));
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        op.cancel.store(true, Ordering::Relaxed);
                    }
                    if ui
                        .button("Background")
                        .on_hover_text("Continue in background; progress is shown next to the command line")
                        .clicked()
                    {
                        op.background = true;
                    }
                });
            });
            ctx.request_repaint_after(Duration::from_millis(100));
            break; // one modal at a time
        }
    }

    fn viewers_ui(&mut self, ctx: &egui::Context) {
        let colors = self.colors;
        for v in &mut self.viewers {
            let vid = egui::ViewportId::from_hash_of(("lister", v.id));
            let builder = egui::ViewportBuilder::default()
                .with_title(v.title())
                .with_inner_size([960.0, 720.0])
                .with_min_inner_size([320.0, 200.0]);
            ctx.show_viewport_immediate(vid, builder, |ui, _class| {
                v.window_ui(ui, &colors);
            });
        }
        let before = self.viewers.len();
        self.viewers.retain(|v| v.open);
        if self.viewers.len() != before {
            // remember the user's last Lister settings
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
    }

    fn drag_ui(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.drag else { return };
        let (pos, released, shift) =
            ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_released(), i.modifiers.shift));
        if let Some(p) = pos {
            egui::Area::new(Id::unique("drag_tip"))
                .fixed_pos(p + vec2(14.0, 10.0))
                .order(egui::Order::Tooltip)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(format!(
                            "{} {} item(s)",
                            if shift { "Move" } else { "Copy" },
                            d.paths.len()
                        ));
                    });
                });
        }
        if released {
            let d = self.drag.take().unwrap();
            let Some(p) = pos else { return };
            let target_side = 1 - d.side;
            if !self.list_rects[target_side].contains(p) {
                return;
            }
            let t = self.panels[target_side].tab();
            let Some(base) = t.loc.as_fs().map(|p| p.to_path_buf()) else {
                return self.error("Can only drop files into a normal directory.");
            };
            let row_h = self.list_rects[target_side].height() / t.page_rows.max(1) as f32;
            let dest = match self
                .hit_test(target_side, self.list_rects[target_side], row_h, p)
                .and_then(|i| t.entries.get(i))
            {
                Some(e) if e.is_dir && !e.is_up => e.path.clone(),
                _ => base,
            };
            let mut s = dest.to_string_lossy().into_owned();
            if !s.ends_with(std::path::MAIN_SEPARATOR) {
                s.push(std::path::MAIN_SEPARATOR);
            }
            let is_move = shift;
            let what = format!("{} item(s)", d.paths.len());
            self.active = d.side;
            self.dialog = Some(crate::dialogs::Dialog::Input(crate::dialogs::InputDialog::new(
                if is_move { "Move" } else { "Copy" },
                &format!("{} {what} to:", if is_move { "Move" } else { "Copy" }),
                s,
                crate::dialogs::InputKind::CopyTo {
                    sources: d.paths,
                    is_move,
                },
            )));
        } else {
            ctx.request_repaint();
        }
    }

    /// Files dropped onto the window from another application.
    fn dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if files.is_empty() {
            return;
        }
        let pos = ctx.input(|i| i.pointer.hover_pos());
        let side = pos
            .and_then(|p| (0..2).find(|s| self.list_rects[*s].contains(p)))
            .unwrap_or(self.active);
        let Some(dest) = self.panels[side].tab().loc.as_fs().map(|p| p.to_path_buf()) else {
            return;
        };
        self.active = side;
        let mut s = dest.to_string_lossy().into_owned();
        if !s.ends_with(std::path::MAIN_SEPARATOR) {
            s.push(std::path::MAIN_SEPARATOR);
        }
        self.dialog = Some(crate::dialogs::Dialog::Input(crate::dialogs::InputDialog::new(
            "Copy",
            &format!("Copy {} dropped item(s) to:", files.len()),
            s,
            crate::dialogs::InputKind::CopyTo {
                sources: files,
                is_move: false,
            },
        )));
    }
}

fn row_color(e: &Entry, cursor_active: bool, c: &Colors) -> Color32 {
    if cursor_active {
        if e.selected {
            c.cursor_selected_text
        } else {
            c.cursor_text
        }
    } else if e.selected {
        c.selected_text
    } else if e.hidden {
        c.text_dim
    } else {
        c.text
    }
}

fn draw_icon(p: &egui::Painter, r: Rect, e: &Entry, c: &Colors) {
    let cy = r.center().y;
    let x = r.min.x;
    if e.is_up {
        let col = c.dir_icon;
        let a = pos2(x + 8.0, cy - 5.0);
        p.line_segment([a, pos2(x + 8.0, cy + 5.0)], Stroke::new(1.6, col));
        p.line_segment([a, pos2(x + 4.0, cy - 1.0)], Stroke::new(1.6, col));
        p.line_segment([a, pos2(x + 12.0, cy - 1.0)], Stroke::new(1.6, col));
        return;
    }
    if e.is_dir {
        let body = Rect::from_min_max(pos2(x + 1.0, cy - 4.5), pos2(x + 15.0, cy + 5.5));
        let tab = Rect::from_min_max(pos2(x + 1.0, cy - 6.5), pos2(x + 7.0, cy - 3.5));
        p.rect_filled(tab, CornerRadius::same(1), c.dir_icon);
        p.rect_filled(body, CornerRadius::same(1), c.dir_icon);
    } else {
        let col = if util::is_archive_name(&e.name) {
            c.archive_icon
        } else if util::is_image_name(&e.name) {
            c.image_icon
        } else if e.exec {
            c.exe_icon
        } else {
            c.file_icon
        };
        let page = Rect::from_min_max(pos2(x + 3.0, cy - 6.5), pos2(x + 13.0, cy + 6.5));
        p.rect_stroke(page, CornerRadius::same(1), Stroke::new(1.2, col), StrokeKind::Inside);
        p.line_segment(
            [pos2(x + 5.0, cy - 2.5), pos2(x + 11.0, cy - 2.5)],
            Stroke::new(1.0, col),
        );
        p.line_segment(
            [pos2(x + 5.0, cy + 0.5), pos2(x + 11.0, cy + 0.5)],
            Stroke::new(1.0, col),
        );
        p.line_segment(
            [pos2(x + 5.0, cy + 3.5), pos2(x + 9.0, cy + 3.5)],
            Stroke::new(1.0, col),
        );
    }
    if e.is_link {
        let a = pos2(x, cy + 6.0);
        p.line_segment([a, pos2(x + 5.0, cy + 1.0)], Stroke::new(1.4, c.link_icon));
        p.line_segment(
            [pos2(x + 5.0, cy + 1.0), pos2(x + 2.0, cy + 1.0)],
            Stroke::new(1.4, c.link_icon),
        );
        p.line_segment(
            [pos2(x + 5.0, cy + 1.0), pos2(x + 5.0, cy + 4.0)],
            Stroke::new(1.4, c.link_icon),
        );
    }
}

/// Simple scrollbar for the full view. Returns a new scroll offset when dragged.
#[allow(clippy::too_many_arguments)]
fn draw_scrollbar(
    ui: &Ui,
    p: &egui::Painter,
    side: usize,
    list: Rect,
    n: usize,
    rows: usize,
    scroll: usize,
    c: &Colors,
) -> Option<usize> {
    if n <= rows {
        return None;
    }
    let track = Rect::from_min_max(
        pos2(list.max.x - 9.0, list.min.y + 1.0),
        pos2(list.max.x - 1.0, list.max.y - 1.0),
    );
    p.rect_filled(track, 3.0, c.column_bg);
    let frac_h = (rows as f32 / n as f32).clamp(0.05, 1.0);
    let thumb_h = (track.height() * frac_h).max(16.0);
    let max_scroll = (n - rows) as f32;
    let ty = track.min.y + (scroll as f32 / max_scroll) * (track.height() - thumb_h);
    let thumb = Rect::from_min_size(pos2(track.min.x + 1.0, ty), vec2(track.width() - 2.0, thumb_h));
    p.rect_filled(thumb, 3.0, c.border);
    let resp = ui.interact(track, Id::unique(("scrollbar", side)), Sense::click_and_drag());
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let f = ((pos.y - track.min.y - thumb_h / 2.0) / (track.height() - thumb_h).max(1.0)).clamp(0.0, 1.0);
            return Some((f * max_scroll).round() as usize);
        }
    }
    None
}
