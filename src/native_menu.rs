//! macOS: the main menu in the system menu bar at the top of the screen.
//!
//! The menu is built with `muda` from the same description as the in-window menu
//! (`App::menu_model`, laid out by `menu::macos_menus`) and replaces winit's
//! default menu. The application menu holds About, Services, Hide, Hide Others,
//! Show All and Quit, as in other Mac apps.
//!
//! The app's own items have no key equivalents. macOS matches key equivalents
//! before the key reaches the window, so they would bypass the Total Commander
//! key map (`App::hook_input`): dialogs, quick search, the command line and the
//! Num keys. The only key equivalents are the standard ones of the application
//! menu (⌘H, ⌥⌘H, ⌘Q), which winit's default menu has as well.

use crate::app::Action;
use crate::menu::{Menu, MenuItem};
use eframe::egui;
use muda::{CheckMenuItem, MenuId, PredefinedMenuItem, Submenu};
use std::collections::HashMap;
use std::sync::{mpsc, Arc};

const APP_NAME: &str = "Dual Commander";

enum Native {
    Separator,
    Plain(muda::MenuItem),
    Check(CheckMenuItem),
}

impl Native {
    fn set_enabled(&self, on: bool) {
        match self {
            Native::Separator => {}
            Native::Plain(i) => i.set_enabled(on),
            Native::Check(i) => i.set_enabled(on),
        }
    }

    fn show(&self, item: &MenuItem) {
        match (self, item) {
            (Native::Plain(i), MenuItem::Item { label, .. }) => i.set_text(label),
            (Native::Check(i), MenuItem::Item { label, checked, .. }) => {
                i.set_text(label);
                i.set_checked(checked.unwrap_or(false));
            }
            _ => {}
        }
    }
}

pub struct NativeMenu {
    /// The menu bar. Dropping it destroys the native menus.
    _bar: muda::Menu,
    about: muda::MenuItem,
    /// The native items of each menu after the application menu, in the order of `shown`.
    items: Vec<Vec<Native>>,
    /// What the native items show now.
    shown: Vec<Menu>,
    actions: HashMap<MenuId, Action>,
    clicks: mpsc::Receiver<MenuId>,
    enabled: bool,
    /// Check marks must be set again: macOS flips one itself when it is clicked.
    stale: bool,
}

impl NativeMenu {
    /// Replace winit's default menu with ours. Call on the main thread once the
    /// application has finished launching (`App::new` runs then).
    pub fn install(ctx: &egui::Context, menus: Vec<Menu>) -> Result<Self, muda::Error> {
        let bar = muda::Menu::new();
        let mut actions = HashMap::new();

        let app_menu = Submenu::new(APP_NAME, true);
        let about = muda::MenuItem::new(format!("About {APP_NAME}"), true, None);
        actions.insert(about.id().clone(), Action::About);
        app_menu.append_items(&[
            &about,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some(&format!("Hide {APP_NAME}"))),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            // Quits through NSApp's terminate:, like winit's default menu; eframe
            // saves the app state on the way out.
            &PredefinedMenuItem::quit(Some(&format!("Quit {APP_NAME}"))),
        ])?;
        bar.append(&app_menu)?;

        let shown = crate::menu::macos_menus(menus);
        let mut items = Vec::with_capacity(shown.len());
        let mut help_menu = None;
        for menu in &shown {
            let sub = Submenu::new(menu.title, true);
            let mut natives = Vec::with_capacity(menu.items.len());
            for it in &menu.items {
                let native = match it {
                    MenuItem::Separator => {
                        sub.append(&PredefinedMenuItem::separator())?;
                        Native::Separator
                    }
                    MenuItem::Item {
                        label, action, checked, ..
                    } => match checked {
                        None => {
                            let i = muda::MenuItem::new(label, true, None);
                            sub.append(&i)?;
                            actions.insert(i.id().clone(), *action);
                            Native::Plain(i)
                        }
                        Some(on) => {
                            let i = CheckMenuItem::new(label, true, *on, None);
                            sub.append(&i)?;
                            actions.insert(i.id().clone(), *action);
                            Native::Check(i)
                        }
                    },
                };
                natives.push(native);
            }
            bar.append(&sub)?;
            if menu.title == "Help" {
                help_menu = Some(sub);
            }
            items.push(natives);
        }

        let (tx, clicks) = mpsc::channel();
        let ctx = ctx.clone();
        muda::MenuEvent::set_event_handler(Some(Arc::new(move |e: muda::MenuEvent| {
            let _ = tx.send(e.id);
            ctx.request_repaint();
        })));
        bar.init_for_nsapp();
        // macOS adds its search field to the Help menu. This looks the menu up in
        // NSApp's main menu, so it only works after `init_for_nsapp`.
        if let Some(help) = help_menu {
            help.set_as_help_menu_for_nsapp();
        }

        Ok(NativeMenu {
            _bar: bar,
            about,
            items,
            shown,
            actions,
            clicks,
            enabled: true,
            stale: false,
        })
    }

    /// The actions of the items clicked since the last call.
    pub fn clicked(&mut self) -> Vec<Action> {
        let ids: Vec<MenuId> = self.clicks.try_iter().collect();
        if !ids.is_empty() {
            self.stale = true;
        }
        ids.iter().filter_map(|id| self.actions.get(id).copied()).collect()
    }

    /// Bring labels and check marks up to date with `menus` (the current
    /// `App::menu_model`), and enable the items only when the menu can act.
    pub fn sync(&mut self, menus: Vec<Menu>, enabled: bool) {
        let menus = crate::menu::macos_menus(menus);
        for ((natives, old), new) in self.items.iter().zip(&self.shown).zip(&menus) {
            for ((native, old), new) in natives.iter().zip(&old.items).zip(&new.items) {
                if self.stale || old != new {
                    native.show(new);
                }
            }
        }
        self.shown = menus;
        self.stale = false;
        if enabled != self.enabled {
            self.enabled = enabled;
            self.about.set_enabled(enabled);
            for native in self.items.iter().flatten() {
                native.set_enabled(enabled);
            }
        }
    }
}
