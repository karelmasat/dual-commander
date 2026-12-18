//! Views of the modal dialogs. Their state and behaviour live in `dialogs.rs`;
//! clicks become [`DlgMsg`]s for [`Dialog::msg`].

use crate::app::App;
use crate::dialogs::{Dialog, DlgMsg, HELP};
use crate::text_field::TextField;
use crate::widgets::{self as wd, FieldLook};
use gpui::prelude::*;
use gpui::{
    div, px, uniform_list, AnyElement, ClickEvent, Context, Div, MouseButton, MouseDownEvent, Stateful, Window,
};
use std::ops::Range;

impl App {
    /// A click in the open dialog.
    pub(crate) fn dialog_msg(&mut self, m: DlgMsg, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.dialog.as_mut() {
            let notifier = self.notifier.clone();
            let out = d.msg(m, &notifier);
            self.apply_dialog_out(cx, out);
        }
        self.after_event(window, cx);
    }

    fn on_msg(m: DlgMsg, cx: &mut Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static {
        let view = cx.weak_entity();
        move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
            let _ = view.update(cx, |app, cx| app.dialog_msg(m.clone(), window, cx));
        }
    }

    fn dlg_button(
        &self,
        id: &'static str,
        label: &str,
        m: DlgMsg,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let b = wd::button(id, label.to_string(), &self.colors, enabled);
        if enabled {
            b.on_click(Self::on_msg(m, cx))
        } else {
            b
        }
    }

    fn dlg_check(
        &self,
        id: (&'static str, usize),
        label: &str,
        on: bool,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        wd::checkbox(id, label.to_string(), on, focused, &self.colors).on_click(Self::on_msg(DlgMsg::Toggle(id.1), cx))
    }

    /// Text field `idx` of the open dialog.
    fn dlg_field(
        &self,
        idx: usize,
        f: &TextField,
        focused: bool,
        placeholder: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let fs = self.settings.font_size;
        let look = FieldLook::new(f, focused, &self.colors, wd::ui_font(), fs).placeholder(placeholder);
        let look2 = look.clone();
        let geo = self.geo.clone();
        wd::field_box(("dlg-field", idx), look, &self.colors, move |b, look, window, _| {
            let mut g = geo.borrow_mut();
            g.fields.insert(idx, b);
            if look.focused {
                g.caret = Some(wd::field_caret_bounds(window, look, b));
            }
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, ev: &MouseDownEvent, window, cx| {
                let b = app.geo.borrow().fields.get(&idx).copied();
                if let Some(b) = b {
                    let at = wd::field_index_at(window, &look2, b, f32::from(ev.position.x));
                    app.dialog_msg(
                        DlgMsg::FieldClick {
                            field: idx,
                            at,
                            extend: ev.modifiers.shift,
                        },
                        window,
                        cx,
                    );
                }
                cx.stop_propagation();
            }),
        )
    }

    fn buttons(&self) -> Div {
        div().flex().flex_row().gap(px(8.0)).pt(px(6.0))
    }

    /// A label column + content row (dialog grids).
    fn grid_row(&self, label: &str, width: f32, content: impl IntoElement) -> Div {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(div().w(px(width)).flex_shrink_0().child(label.to_string()))
            .child(div().flex_1().min_w(px(0.0)).child(content))
    }

    pub(crate) fn dialog_view(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.colors;
        let fs = self.settings.font_size;
        let row_h = wd::row_height(fs);
        let d = self.dialog.as_ref()?;
        let focus = d.focused_field();
        let el = match d {
            Dialog::Message { title, text } => wd::modal(
                &c,
                460.0,
                title.clone(),
                fs,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("msg-text")
                            .max_h(px(360.0))
                            .overflow_y_scroll()
                            .children(text.lines().map(|l| div().min_h(px(fs)).child(l.to_string()))),
                    )
                    .child(self.buttons().child(self.dlg_button("ok", "OK", DlgMsg::Ok, true, cx))),
            )
            .into_any_element(),
            Dialog::Confirm { title, text, .. } => wd::modal(
                &c,
                460.0,
                title.clone(),
                fs,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(text.clone())
                    .child(
                        self.buttons()
                            .child(self.dlg_button("yes", "Yes", DlgMsg::Ok, true, cx))
                            .child(self.dlg_button("no", "No", DlgMsg::Cancel, true, cx)),
                    )
                    .child(wd::hint("Enter / Y: yes     Esc / N: no", &c, fs)),
            )
            .into_any_element(),
            Dialog::Input(d) => {
                let check = d.check.clone();
                wd::modal(
                    &c,
                    520.0,
                    d.title.clone(),
                    fs,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(d.label.clone())
                        .child(self.dlg_field(0, &d.value, d.focus == 0, "", cx))
                        .children(
                            check.map(|(label, on)| self.dlg_check(("input-check", 0), &label, on, d.focus == 1, cx)),
                        )
                        .child(
                            self.buttons()
                                .child(self.dlg_button("ok", "OK", DlgMsg::Ok, true, cx))
                                .child(self.dlg_button("cancel", "Cancel", DlgMsg::Cancel, true, cx)),
                        ),
                )
                .into_any_element()
            }
            Dialog::Chooser(ch) => {
                let n = ch.items.len();
                let height = (n.max(1) as f32 * (row_h + 2.0)).min(380.0);
                let hint = match ch.kind {
                    crate::dialogs::ChooserKind::Drive => "Enter / letter: choose drive    Esc: cancel",
                    _ => "Enter: choose    Del: remove entry    Esc: cancel",
                };
                let list = uniform_list(
                    "chooser",
                    n,
                    cx.processor(move |app: &mut App, range: Range<usize>, _, cx| {
                        let Some(Dialog::Chooser(ch)) = &app.dialog else {
                            return vec![];
                        };
                        let c = app.colors;
                        range
                            .filter_map(|i| {
                                let it = ch.items.get(i)?;
                                let text = if it.detail.is_empty() {
                                    it.label.clone()
                                } else {
                                    format!("{}    {}", it.label, it.detail)
                                };
                                Some(
                                    list_row(("chooser-row", i), text, i == ch.selected, &c, row_h).on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |app, ev: &MouseDownEvent, w, cx| {
                                            app.dialog_msg(DlgMsg::Row(i, ev.click_count >= 2), w, cx)
                                        }),
                                    ),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&ch.scroll)
                .h(px(height));
                wd::modal(
                    &c,
                    460.0,
                    ch.title.clone(),
                    fs,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(list)
                        .when(n == 0, |d| d.child("(empty)"))
                        .child(wd::hint(hint, &c, fs)),
                )
                .into_any_element()
            }
            Dialog::Find(f) => {
                let n = f.results.len();
                let running = f.running;
                let base = std::path::PathBuf::from(&f.dir.text);
                let list = uniform_list(
                    "find-results",
                    n,
                    cx.processor(move |app: &mut App, range: Range<usize>, _, cx| {
                        let Some(Dialog::Find(f)) = &app.dialog else {
                            return vec![];
                        };
                        let c = app.colors;
                        range
                            .filter_map(|i| {
                                let p = f.results.get(i)?;
                                let disp = p
                                    .strip_prefix(&base)
                                    .map(|r| r.to_string_lossy().into_owned())
                                    .unwrap_or_else(|_| p.to_string_lossy().into_owned());
                                Some(
                                    list_row(("find-row", i), disp, i == f.selected, &c, row_h).on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |app, ev: &MouseDownEvent, w, cx| {
                                            app.dialog_msg(DlgMsg::Row(i, ev.click_count >= 2), w, cx)
                                        }),
                                    ),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&f.scroll)
                .h(px(300.0));
                let status = if f.status.is_empty() {
                    "Enter: start search / go to file    F3: view    Esc: close".to_string()
                } else {
                    f.status.clone()
                };
                wd::modal(
                    &c,
                    640.0,
                    "Find Files",
                    fs,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(self.grid_row(
                            "Search for:",
                            90.0,
                            self.dlg_field(0, &f.masks, focus == Some(0), "*.txt *.doc | *.bak", cx),
                        ))
                        .child(self.grid_row("Search in:", 90.0, self.dlg_field(1, &f.dir, focus == Some(1), "", cx)))
                        .child(self.grid_row(
                            "Find text:",
                            90.0,
                            self.dlg_field(2, &f.text, focus == Some(2), "(optional) text contained in files", cx),
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(16.0))
                                .child(self.dlg_check(("find-check", 0), "Search subdirectories", f.subdirs, false, cx))
                                .child(self.dlg_check(("find-check", 1), "Case sensitive", f.case, false, cx)),
                        )
                        .child(
                            self.buttons()
                                .flex_wrap()
                                .child(self.dlg_button("start", "Start search", DlgMsg::FindStart, !running, cx))
                                .child(self.dlg_button("stop", "Stop", DlgMsg::FindStop, running, cx))
                                .child(self.dlg_button("goto", "Go to file", DlgMsg::FindGoTo, n > 0, cx))
                                .child(self.dlg_button("view", "View (F3)", DlgMsg::FindView, n > 0, cx))
                                .child(self.dlg_button(
                                    "feed",
                                    "Feed to listbox",
                                    DlgMsg::FindFeed,
                                    n > 0 && !running,
                                    cx,
                                ))
                                .child(self.dlg_button("close", "Close", DlgMsg::Cancel, true, cx)),
                        )
                        .children(f.error.clone().map(|e| div().text_color(c.error).child(e)))
                        .child(
                            div()
                                .border_1()
                                .border_color(if focus.is_none() { c.accent } else { c.border })
                                .bg(c.panel_bg)
                                .child(list),
                        )
                        .child(wd::hint(status, &c, fs)),
                )
                .into_any_element()
            }
            Dialog::MultiRename(m) => {
                let mr = &m.mr;
                let n = mr.preview.len();
                let case_label = format!("{} ▾", mr.case.label());
                let list = uniform_list(
                    "mrt-preview",
                    n,
                    cx.processor(move |app: &mut App, range: Range<usize>, _, _| {
                        let Some(Dialog::MultiRename(m)) = &app.dialog else {
                            return vec![];
                        };
                        let c = app.colors;
                        range
                            .filter_map(|i| {
                                let (o, n) = m.mr.preview.get(i)?;
                                let changed = o != n;
                                Some(
                                    div()
                                        .h(px(row_h))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .px(px(4.0))
                                        .when(i % 2 == 1, |d| d.bg(c.column_bg))
                                        .child(
                                            div()
                                                .w(gpui::relative(0.5))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .child(o.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .when(changed, |d| d.font_weight(gpui::FontWeight::BOLD))
                                                .child(n.clone()),
                                        ),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&m.scroll)
                .h(px(320.0));
                let f = &m.fields;
                let fo = |i| focus == Some(i);
                let left = div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(self.grid_row("Rename mask:", 100.0, self.dlg_field(0, &f[0], fo(0), "", cx)))
                    .child(self.grid_row("Extension:", 100.0, self.dlg_field(1, &f[1], fo(1), "", cx)))
                    .child(wd::hint(
                        "[N] name  [N2-5] range  [E] ext  [C] counter\n[P] parent  [Y][M][D] [h][m][s] date/time\n[U] [L] [F] case of following text",
                        &c,
                        fs,
                    ));
                let right = div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(self.grid_row("Search for:", 100.0, self.dlg_field(2, &f[2], fo(2), "", cx)))
                    .child(self.grid_row("Replace with:", 100.0, self.dlg_field(3, &f[3], fo(3), "", cx)))
                    .child(self.grid_row(
                        "",
                        100.0,
                        self.dlg_check(("mrt-check", 0), "Regular expressions", mr.regex, false, cx),
                    ))
                    .child(self.grid_row(
                        "Case:",
                        100.0,
                        wd::small_button("mrt-case", case_label, &c, false).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|app, ev: &MouseDownEvent, w, cx| {
                                app.dialog_msg(DlgMsg::MrtCase(ev.position), w, cx)
                            }),
                        ),
                    ))
                    .child(
                        self.grid_row(
                            "Counter:",
                            100.0,
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child("start")
                                .child(div().w(px(60.0)).child(self.dlg_field(4, &f[4], fo(4), "", cx)))
                                .child("step")
                                .child(div().w(px(50.0)).child(self.dlg_field(5, &f[5], fo(5), "", cx)))
                                .child("digits")
                                .child(div().w(px(40.0)).child(self.dlg_field(6, &f[6], fo(6), "", cx))),
                        ),
                    );
                wd::modal(
                    &c,
                    760.0,
                    "Multi-Rename Tool",
                    fs,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(div().flex().flex_row().gap(px(16.0)).child(left).child(right))
                        .children(mr.error.clone().map(|e| div().text_color(c.error).child(e)))
                        .child(div().border_1().border_color(c.border).bg(c.panel_bg).child(list))
                        .children(mr.message.clone().map(|m| div().child(m)))
                        .child(
                            self.buttons()
                                .child(self.dlg_button("mrt-start", "Start!", DlgMsg::MrtStart, true, cx))
                                .child(self.dlg_button("mrt-undo", "Undo", DlgMsg::MrtUndo, !mr.undo.is_empty(), cx))
                                .child(self.dlg_button("mrt-close", "Close", DlgMsg::Cancel, true, cx)),
                        )
                        .child(wd::hint("Tab: next field    Esc: close", &c, fs)),
                )
                .into_any_element()
            }
            Dialog::Properties { title, lines } => wd::modal(
                &c,
                520.0,
                title.clone(),
                fs,
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .children(lines.iter().enumerate().map(|(i, (k, v))| {
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(16.0))
                                    .px(px(4.0))
                                    .py(px(2.0))
                                    .when(i % 2 == 1, |d| d.bg(c.column_bg))
                                    .child(
                                        div()
                                            .w(px(130.0))
                                            .flex_shrink_0()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child(k.clone()),
                                    )
                                    .child(div().flex_1().min_w(px(0.0)).child(v.clone()))
                            })),
                    )
                    .child(self.buttons().child(self.dlg_button("ok", "OK", DlgMsg::Ok, true, cx))),
            )
            .into_any_element(),
            Dialog::Options(o) => {
                let s = &o.s;
                let toggles = o.toggles();
                let check = |app: &App, i: usize, cx: &mut Context<App>| {
                    app.dlg_check(("opt", i), toggles[i].0, toggles[i].1, false, cx)
                };
                let stepper = |app: &App, id: usize, value: f32, cx: &mut Context<App>| {
                    let c = app.colors;
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            wd::small_button(("step-", id * 2), "−", &c, false)
                                .on_click(Self::on_msg(DlgMsg::Step(id, -1), cx)),
                        )
                        .child(div().w(px(28.0)).flex().justify_center().child(format!("{value:.0}")))
                        .child(
                            wd::small_button(("step+", id * 2 + 1), "+", &c, false)
                                .on_click(Self::on_msg(DlgMsg::Step(id, 1), cx)),
                        )
                };
                let w = 110.0;
                wd::modal(
                    &c,
                    620.0,
                    "Options",
                    fs,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            self.grid_row(
                                "Display:",
                                w,
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(check(self, 0, cx))
                                    .child(check(self, 1, cx))
                                    .child(check(self, 2, cx))
                                    .child(check(self, 3, cx))
                                    .child(check(self, 4, cx))
                                    .child(check(self, 5, cx)),
                            ),
                        )
                        .child(self.grid_row("Font size:", w, stepper(self, 0, s.font_size, cx)))
                        .child(self.grid_row(
                            "Date format:",
                            w,
                            self.dlg_field(0, &o.fields[0], focus == Some(0), "%d.%m.%Y %H:%M", cx),
                        ))
                        .child(
                            self.grid_row(
                                "Quick search:",
                                w,
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        wd::radio(
                                            "qs-alt",
                                            "Alt+letters (letters go to the command line)",
                                            !s.quick_search_letters,
                                            &c,
                                        )
                                        .on_click(Self::on_msg(DlgMsg::QuickLetters(false), cx)),
                                    )
                                    .child(
                                        wd::radio("qs-letters", "Letters only", s.quick_search_letters, &c)
                                            .on_click(Self::on_msg(DlgMsg::QuickLetters(true), cx)),
                                    ),
                            ),
                        )
                        .child(self.grid_row("Selection:", w, check(self, 6, cx)))
                        .child(
                            self.grid_row(
                                "Delete:",
                                w,
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(check(self, 7, cx))
                                    .child(check(self, 8, cx)),
                            ),
                        )
                        .child(
                            self.grid_row(
                                "Editor (F4):",
                                w,
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(self.dlg_field(1, &o.fields[1], focus == Some(1), "", cx))
                                    .child(check(self, 9, cx)),
                            ),
                        )
                        .child(self.grid_row(
                            "Terminal:",
                            w,
                            self.dlg_field(2, &o.fields[2], focus == Some(2), "auto-detect", cx),
                        ))
                        .child(
                            self.grid_row(
                                "Lister:",
                                w,
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child("font size")
                                    .child(stepper(self, 1, s.viewer_font_size, cx))
                                    .child(check(self, 10, cx)),
                            ),
                        )
                        .child(
                            self.buttons()
                                .child(self.dlg_button("ok", "OK", DlgMsg::Ok, true, cx))
                                .child(self.dlg_button("cancel", "Cancel", DlgMsg::Cancel, true, cx))
                                .child(self.dlg_button("defaults", "Defaults", DlgMsg::Defaults, true, cx)),
                        )
                        .child(wd::hint("Tab: next text field    Enter: OK    Esc: cancel", &c, fs)),
                )
                .into_any_element()
            }
            Dialog::Help => wd::modal(
                &c,
                720.0,
                "Keyboard shortcuts",
                fs,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("help-text")
                            .max_h(px(480.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .children(HELP.iter().map(|(section, items)| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .pt(px(6.0))
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_size(px(fs + 1.0))
                                            .child(*section),
                                    )
                                    .children(items.iter().enumerate().map(|(i, (k, d))| {
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(px(16.0))
                                            .px(px(4.0))
                                            .when(i % 2 == 1, |d| d.bg(c.column_bg))
                                            .child(
                                                div()
                                                    .w(px(280.0))
                                                    .flex_shrink_0()
                                                    .font_family(wd::mono_font().family)
                                                    .child(*k),
                                            )
                                            .child(div().flex_1().child(*d))
                                    }))
                            })),
                    )
                    .child(self.buttons().child(self.dlg_button("ok", "OK", DlgMsg::Ok, true, cx))),
            )
            .into_any_element(),
        };
        Some(el)
    }
}

/// A selectable row of a dialog list.
fn list_row(
    id: (&'static str, usize),
    text: String,
    selected: bool,
    c: &crate::theme::Colors,
    row_h: f32,
) -> Stateful<Div> {
    let hover = c.widget_hover;
    div()
        .id(id)
        .h(px(row_h))
        .flex()
        .items_center()
        .px(px(4.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .cursor_pointer()
        .when(selected, |d| d.bg(c.accent).text_color(c.accent_text))
        .when(!selected, |d| d.hover(move |s| s.bg(hover)))
        .child(text)
}
