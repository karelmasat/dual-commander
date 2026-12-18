//! Colours for the file panels (Total Commander-like light theme and a dark
//! theme) and for the widgets around them (menus, dialogs, buttons).

use gpui::{Hsla, Rgba};

/// An opaque colour from 8-bit RGB components.
pub fn rgb(r: u8, g: u8, b: u8) -> Hsla {
    rgba(r, g, b, 255)
}

/// A colour from 8-bit RGBA components.
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Hsla {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    }
    .into()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub dark: bool,
    pub panel_bg: Hsla,
    pub text: Hsla,
    pub text_dim: Hsla,
    pub selected_text: Hsla,
    pub cursor_bg: Hsla,
    pub cursor_text: Hsla,
    pub cursor_selected_text: Hsla,
    pub cursor_inactive: Hsla,
    pub header_active_bg: Hsla,
    pub header_active_text: Hsla,
    pub header_inactive_bg: Hsla,
    pub header_inactive_text: Hsla,
    pub column_bg: Hsla,
    pub column_text: Hsla,
    pub border: Hsla,
    pub dir_icon: Hsla,
    pub file_icon: Hsla,
    pub exe_icon: Hsla,
    pub archive_icon: Hsla,
    pub image_icon: Hsla,
    pub link_icon: Hsla,
    pub viewer_bg: Hsla,
    pub viewer_text: Hsla,
    pub viewer_dim: Hsla,
    pub highlight_bg: Hsla,
    pub drop_target: Hsla,
    /// Text selection in text fields and the Lister.
    pub selection_bg: Hsla,
    // ---- widgets
    /// Window background around the panels, menu bar, bottom bars.
    pub window_bg: Hsla,
    /// Buttons, text fields.
    pub widget_bg: Hsla,
    pub widget_hover: Hsla,
    pub widget_border: Hsla,
    /// Dialogs, menus, tooltips.
    pub popup_bg: Hsla,
    /// Darkens the window behind a modal dialog.
    pub modal_shade: Hsla,
    /// Highlighted menu / list item.
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub error: Hsla,
}

pub fn colors(dark: bool) -> Colors {
    if dark {
        Colors {
            dark,
            panel_bg: rgb(30, 31, 34),
            text: rgb(220, 220, 220),
            text_dim: rgb(130, 130, 135),
            selected_text: rgb(255, 110, 90),
            cursor_bg: rgb(40, 82, 140),
            cursor_text: rgb(255, 255, 255),
            cursor_selected_text: rgb(255, 200, 120),
            cursor_inactive: rgb(90, 90, 100),
            header_active_bg: rgb(40, 82, 140),
            header_active_text: rgb(255, 255, 255),
            header_inactive_bg: rgb(52, 53, 58),
            header_inactive_text: rgb(180, 180, 180),
            column_bg: rgb(44, 45, 50),
            column_text: rgb(200, 200, 200),
            border: rgb(70, 70, 76),
            dir_icon: rgb(230, 190, 80),
            file_icon: rgb(170, 175, 185),
            exe_icon: rgb(110, 200, 120),
            archive_icon: rgb(190, 140, 230),
            image_icon: rgb(100, 170, 240),
            link_icon: rgb(90, 200, 200),
            viewer_bg: rgb(24, 24, 27),
            viewer_text: rgb(220, 220, 220),
            viewer_dim: rgb(120, 120, 130),
            highlight_bg: rgb(160, 120, 20),
            drop_target: rgb(80, 150, 80),
            selection_bg: rgba(40, 82, 140, 200),
            window_bg: rgb(39, 40, 44),
            widget_bg: rgb(55, 56, 62),
            widget_hover: rgb(72, 74, 82),
            widget_border: rgb(80, 80, 88),
            popup_bg: rgb(44, 45, 50),
            modal_shade: rgba(0, 0, 0, 110),
            accent: rgb(40, 82, 140),
            accent_text: rgb(255, 255, 255),
            error: rgb(255, 110, 90),
        }
    } else {
        Colors {
            dark,
            panel_bg: rgb(255, 255, 255),
            text: rgb(0, 0, 0),
            text_dim: rgb(130, 130, 130),
            selected_text: rgb(220, 0, 0),
            cursor_bg: rgb(0, 84, 168),
            cursor_text: rgb(255, 255, 255),
            cursor_selected_text: rgb(255, 230, 80),
            cursor_inactive: rgb(120, 120, 120),
            header_active_bg: rgb(0, 84, 168),
            header_active_text: rgb(255, 255, 255),
            header_inactive_bg: rgb(214, 214, 214),
            header_inactive_text: rgb(0, 0, 0),
            column_bg: rgb(236, 236, 236),
            column_text: rgb(0, 0, 0),
            border: rgb(170, 170, 170),
            dir_icon: rgb(222, 170, 40),
            file_icon: rgb(120, 125, 135),
            exe_icon: rgb(30, 150, 50),
            archive_icon: rgb(140, 70, 190),
            image_icon: rgb(30, 120, 210),
            link_icon: rgb(0, 150, 150),
            viewer_bg: rgb(255, 255, 255),
            viewer_text: rgb(0, 0, 0),
            viewer_dim: rgb(120, 120, 120),
            highlight_bg: rgb(255, 220, 60),
            drop_target: rgb(120, 200, 120),
            selection_bg: rgba(0, 84, 168, 90),
            window_bg: rgb(240, 240, 240),
            widget_bg: rgb(225, 225, 225),
            widget_hover: rgb(205, 215, 230),
            widget_border: rgb(175, 175, 175),
            popup_bg: rgb(250, 250, 250),
            modal_shade: rgba(0, 0, 0, 60),
            accent: rgb(0, 84, 168),
            accent_text: rgb(255, 255, 255),
            error: rgb(200, 0, 0),
        }
    }
}
