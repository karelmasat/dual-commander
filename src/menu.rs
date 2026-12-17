//! The main menu, described once as data (`App::menu_model`).
//!
//! On Linux and Windows it is drawn as an egui menu bar inside the window
//! (`App::menu_bar`). On macOS it goes into the system menu bar at the top of the
//! screen (`native_menu.rs`), laid out by `macos_menus`.

use crate::app::{Action, App};
use crate::config::{SortMode, ViewMode};
use crate::panel::ShowFilter;

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub title: &'static str,
    pub items: Vec<MenuItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuItem {
    Separator,
    Item {
        label: String,
        /// The TC shortcut shown next to the label in the in-window menu ("" for none).
        shortcut: &'static str,
        action: Action,
        /// `Some(on)` for an item that shows whether something is on (a check mark).
        checked: Option<bool>,
    },
}

fn item(label: &str, shortcut: &'static str, action: Action) -> MenuItem {
    MenuItem::Item {
        label: label.into(),
        shortcut,
        action,
        checked: None,
    }
}

fn check(label: &str, shortcut: &'static str, on: bool, action: Action) -> MenuItem {
    MenuItem::Item {
        label: label.into(),
        shortcut,
        action,
        checked: Some(on),
    }
}

impl App {
    /// The main menu for the current state: check marks and the sort direction.
    pub(crate) fn menu_model(&self) -> Vec<Menu> {
        use MenuItem::Separator;
        let t = self.tab();
        let (view, sort, desc) = (t.view, t.sort, t.sort_desc);
        let show = &t.show_filter;
        let sort_item = |label: &str, key: &'static str, mode: SortMode, a: Action| {
            let arrow = match (sort == mode, desc) {
                (false, _) => "",
                (true, false) => " ↑",
                (true, true) => " ↓",
            };
            check(&format!("{label}{arrow}"), key, sort == mode, a)
        };
        vec![
            Menu {
                title: "Files",
                items: vec![
                    item("View", "F3", Action::View),
                    item("Edit", "F4", Action::Edit),
                    item("Edit new file…", "Shift+F4", Action::EditNew),
                    Separator,
                    item("Copy…", "F5", Action::Copy),
                    item("Move / rename…", "F6", Action::Move),
                    item("Rename in place", "Shift+F6", Action::RenameInline),
                    item("New folder…", "F7", Action::Mkdir),
                    item("Delete", "F8", Action::Delete),
                    item("Delete permanently", "Shift+F8", Action::DeletePermanent),
                    Separator,
                    item("Pack (zip)…", "Alt+F5", Action::Pack),
                    item("Unpack…", "Alt+F9", Action::Unpack),
                    item("Multi-Rename tool…", "Ctrl+M", Action::MultiRename),
                    item("Properties…", "Alt+Enter", Action::Properties),
                    item("Calculate occupied space", "Ctrl+L", Action::CalcSpace),
                    Separator,
                    item("Quit", "Alt+F4", Action::Quit),
                ],
            },
            Menu {
                title: "Mark",
                items: vec![
                    item("Select group…", "Num +", Action::SelectGroup),
                    item("Unselect group…", "Num -", Action::UnselectGroup),
                    item("Select all", "Ctrl+A", Action::SelectAll),
                    item("Unselect all", "Ctrl+Num -", Action::UnselectAll),
                    item("Invert selection", "Num *", Action::InvertSel),
                    item("Restore selection", "Num /", Action::RestoreSel),
                    item("Select same extension", "Alt+Num +", Action::SelectSameExt),
                    Separator,
                    item("Compare directories", "Shift+F2", Action::CompareDirs),
                    Separator,
                    item("Copy names to clipboard", "", Action::CopyNames),
                    item("Copy names with path to clipboard", "", Action::CopyFullNames),
                ],
            },
            Menu {
                title: "Commands",
                items: vec![
                    item("Find files…", "Alt+F7", Action::Find),
                    item("Directory hotlist", "Ctrl+D", Action::Hotlist),
                    item("Directory history", "Alt+Down", Action::HistList),
                    item("Go to directory…", "", Action::GoToPath),
                    Separator,
                    item("Swap panels", "Ctrl+U", Action::Swap),
                    item("Target = source", "", Action::TargetEqualsSource),
                    item("Branch view (all files)", "Ctrl+B", Action::BranchView),
                    Separator,
                    item("Open terminal here", "", Action::Terminal),
                    item("Command line history", "Alt+F8", Action::CmdHistory),
                ],
            },
            Menu {
                title: "Show",
                items: vec![
                    check("Brief", "Ctrl+F1", view == ViewMode::Brief, Action::ViewBrief),
                    check("Full", "Ctrl+F2", view == ViewMode::Full, Action::ViewFull),
                    check("Quick view panel", "Ctrl+Q", self.quick_view, Action::QuickView),
                    Separator,
                    sort_item("Sort by name", "Ctrl+F3", SortMode::Name, Action::SortName),
                    sort_item("Sort by extension", "Ctrl+F4", SortMode::Ext, Action::SortExt),
                    sort_item("Sort by date", "Ctrl+F5", SortMode::Date, Action::SortDate),
                    sort_item("Sort by size", "Ctrl+F6", SortMode::Size, Action::SortSize),
                    check("Unsorted", "Ctrl+F7", sort == SortMode::Unsorted, Action::Unsorted),
                    Separator,
                    check("All files", "Ctrl+F10", *show == ShowFilter::All, Action::ShowAll),
                    check(
                        "Programs",
                        "Ctrl+F11",
                        *show == ShowFilter::Programs,
                        Action::ShowPrograms,
                    ),
                    check(
                        "Custom mask…",
                        "Ctrl+F12",
                        matches!(show, ShowFilter::Custom(_)),
                        Action::ShowCustom,
                    ),
                    check(
                        "Hidden files",
                        "Ctrl+H",
                        self.settings.show_hidden,
                        Action::ToggleHidden,
                    ),
                    Separator,
                    item("Reread", "Ctrl+R", Action::Reread),
                ],
            },
            Menu {
                title: "Tabs",
                items: vec![
                    item("New tab", "Ctrl+T", Action::NewTab),
                    item("Close tab", "Ctrl+W", Action::CloseTab),
                    item("Close all other tabs", "Ctrl+Shift+W", Action::CloseOtherTabs),
                    item("Next tab", "Ctrl+Tab", Action::NextTab),
                    item("Previous tab", "Ctrl+Shift+Tab", Action::PrevTab),
                    item("Open folder in new tab", "Ctrl+Up", Action::OpenInNewTab),
                ],
            },
            Menu {
                title: "Configuration",
                items: vec![
                    item("Options…", "", Action::Options),
                    check("Dark mode", "", self.settings.dark_mode, Action::ToggleDark),
                    item("Bigger font", "", Action::FontBigger),
                    item("Smaller font", "", Action::FontSmaller),
                ],
            },
            Menu {
                title: "Help",
                items: vec![
                    item("Keyboard shortcuts", "F1", Action::Help),
                    item("About", "", Action::About),
                ],
            },
        ]
    }

    /// A click on a main menu item. The menu only acts while the panels take
    /// commands: a native menu (macOS) stays clickable while a dialog is open, and
    /// opening another dialog would throw that one away.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn menu_clicked(&mut self, ctx: &eframe::egui::Context, a: Action) {
        if self.panel_mode() {
            self.action(ctx, a);
        }
    }
}

/// The menus as macOS shows them after the application menu (the one named after
/// the app): without About and Quit, which macOS puts in the application menu, and
/// without the separators that leaves at the start, at the end or next to each other.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn macos_menus(menus: Vec<Menu>) -> Vec<Menu> {
    menus
        .into_iter()
        .map(|m| {
            let mut items: Vec<MenuItem> = Vec::with_capacity(m.items.len());
            for it in m.items {
                match &it {
                    MenuItem::Item {
                        action: Action::About | Action::Quit,
                        ..
                    } => continue,
                    MenuItem::Separator if matches!(items.last(), None | Some(MenuItem::Separator)) => continue,
                    _ => items.push(it),
                }
            }
            if matches!(items.last(), Some(MenuItem::Separator)) {
                items.pop();
            }
            Menu { title: m.title, items }
        })
        .filter(|m| !m.items.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(label: &str, action: Action) -> MenuItem {
        item(label, "", action)
    }

    #[test]
    fn macos_menus_drop_dangling_separators_and_empty_menus() {
        let menu = |title, items| Menu { title, items };
        let (about, quit, help) = (
            plain("About", Action::About),
            plain("Quit", Action::Quit),
            plain("Keys", Action::Help),
        );
        let sep = MenuItem::Separator;
        let out = macos_menus(vec![
            menu("A", vec![about.clone(), sep.clone(), quit.clone()]),
            menu(
                "B",
                vec![
                    sep.clone(),
                    help.clone(),
                    sep.clone(),
                    about.clone(),
                    sep.clone(),
                    help.clone(),
                    sep.clone(),
                    quit,
                ],
            ),
        ]);
        assert_eq!(out, vec![menu("B", vec![help.clone(), sep, help])]);
    }
}
