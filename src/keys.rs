//! Keys and modifiers as the Total Commander key map sees them, translated from
//! GPUI keystrokes.
//!
//! GPUI names keys with strings ("f5", "pageup", "a"); the key map matches on
//! the [`Key`] enum instead. The numeric keypad matters in TC (Num+ selects a
//! group, Num- unselects, Num* inverts, Num/ restores the selection), so its
//! operator keys are separate variants:
//!
//! * Linux: GPUI reports keypad keys by their own names ("add", "subtract", ...).
//! * Windows and macOS: GPUI reports Num+ as "+", like the main keyboard, so the
//!   key-down handler asks the OS whether the keypad key is the one held down
//!   (Windows: `GetKeyState`, synchronised with the message being handled;
//!   macOS: `CGEventSourceKeyState`).

use gpui::Keystroke;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Escape,
    Tab,
    Backspace,
    Enter,
    Space,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    // Main keyboard punctuation
    Minus,
    Plus,
    Equals,
    Backslash,
    Slash,
    Star,
    Period,
    Comma,
    // Numeric keypad operators
    KpPlus,
    KpMinus,
    KpMultiply,
    KpDivide,
    // Digits (main keyboard, or the keypad with Num Lock on)
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    /// Any other key: the key map ignores it, its character (if any) is typed.
    Other,
}

const LETTERS: [Key; 26] = [
    Key::A,
    Key::B,
    Key::C,
    Key::D,
    Key::E,
    Key::F,
    Key::G,
    Key::H,
    Key::I,
    Key::J,
    Key::K,
    Key::L,
    Key::M,
    Key::N,
    Key::O,
    Key::P,
    Key::Q,
    Key::R,
    Key::S,
    Key::T,
    Key::U,
    Key::V,
    Key::W,
    Key::X,
    Key::Y,
    Key::Z,
];

const DIGITS: [Key; 10] = [
    Key::Num0,
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

const FKEYS: [Key; 12] = [
    Key::F1,
    Key::F2,
    Key::F3,
    Key::F4,
    Key::F5,
    Key::F6,
    Key::F7,
    Key::F8,
    Key::F9,
    Key::F10,
    Key::F11,
    Key::F12,
];

impl Key {
    /// The GPUI key name ("f5", "pageup", "a"; keypad operators as Linux names them).
    pub fn name(self) -> &'static str {
        const LETTER_NAMES: [&str; 26] = [
            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u",
            "v", "w", "x", "y", "z",
        ];
        const DIGIT_NAMES: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
        const F_NAMES: [&str; 12] = [
            "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
        ];
        if let Some(i) = LETTERS.iter().position(|k| *k == self) {
            return LETTER_NAMES[i];
        }
        if let Some(i) = DIGITS.iter().position(|k| *k == self) {
            return DIGIT_NAMES[i];
        }
        if let Some(i) = FKEYS.iter().position(|k| *k == self) {
            return F_NAMES[i];
        }
        match self {
            Key::ArrowDown => "down",
            Key::ArrowLeft => "left",
            Key::ArrowRight => "right",
            Key::ArrowUp => "up",
            Key::Escape => "escape",
            Key::Tab => "tab",
            Key::Backspace => "backspace",
            Key::Enter => "enter",
            Key::Space => "space",
            Key::Insert => "insert",
            Key::Delete => "delete",
            Key::Home => "home",
            Key::End => "end",
            Key::PageUp => "pageup",
            Key::PageDown => "pagedown",
            Key::Minus => "-",
            Key::Plus => "+",
            Key::Equals => "=",
            Key::Backslash => "\\",
            Key::Slash => "/",
            Key::Star => "*",
            Key::Period => ".",
            Key::Comma => ",",
            Key::KpPlus => "add",
            Key::KpMinus => "subtract",
            Key::KpMultiply => "multiply",
            Key::KpDivide => "divide",
            _ => "",
        }
    }

    /// Key for a GPUI key name (without the keypad check of [`from_keystroke`]).
    pub fn from_name(name: &str) -> Key {
        let lower = name.to_ascii_lowercase();
        let mut chars = lower.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if c.is_ascii_lowercase() {
                return LETTERS[(c as u8 - b'a') as usize];
            }
            if c.is_ascii_digit() {
                return DIGITS[(c as u8 - b'0') as usize];
            }
        }
        if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<usize>().ok()) {
            if (1..=12).contains(&n) {
                return FKEYS[n - 1];
            }
        }
        match lower.as_str() {
            "down" => Key::ArrowDown,
            "left" => Key::ArrowLeft,
            "right" => Key::ArrowRight,
            "up" => Key::ArrowUp,
            "escape" => Key::Escape,
            "tab" => Key::Tab,
            "backspace" => Key::Backspace,
            "enter" => Key::Enter,
            "space" => Key::Space,
            "insert" => Key::Insert,
            "delete" => Key::Delete,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "-" => Key::Minus,
            "+" => Key::Plus,
            "=" => Key::Equals,
            "\\" => Key::Backslash,
            "/" => Key::Slash,
            "*" => Key::Star,
            "." => Key::Period,
            "," => Key::Comma,
            "add" => Key::KpPlus,
            "subtract" => Key::KpMinus,
            "multiply" => Key::KpMultiply,
            "divide" => Key::KpDivide,
            _ => Key::Other,
        }
    }

    /// Letter or digit for Alt+letter quick search.
    pub fn char(self) -> Option<char> {
        let name = self.name();
        let mut it = name.chars();
        let c = it.next()?;
        if it.next().is_none() && (c.is_ascii_alphanumeric() || c == '.' || c == '-') {
            return Some(c);
        }
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    /// Command on macOS (Windows / Super key elsewhere).
    pub cmd: bool,
}

impl Modifiers {
    pub const NONE: Modifiers = Modifiers {
        alt: false,
        ctrl: false,
        shift: false,
        cmd: false,
    };
    pub const CTRL: Modifiers = Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    };
    pub const ALT: Modifiers = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    pub const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    pub const CMD: Modifiers = Modifiers {
        cmd: true,
        ..Modifiers::NONE
    };

    /// Ctrl, or Cmd on macOS (where Cmd works as Ctrl).
    pub fn command(self) -> bool {
        self.ctrl || (cfg!(target_os = "macos") && self.cmd)
    }

    pub fn from_gpui(m: &gpui::Modifiers) -> Modifiers {
        Modifiers {
            alt: m.alt,
            ctrl: m.control,
            shift: m.shift,
            cmd: m.platform,
        }
    }

    pub fn to_gpui(self) -> gpui::Modifiers {
        gpui::Modifiers {
            control: self.ctrl,
            alt: self.alt,
            shift: self.shift,
            platform: self.cmd,
            function: false,
        }
    }
}

/// One key press: the key, the modifiers, and the text it types (if any).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub mods: Modifiers,
    pub text: Option<String>,
}

/// Translate a GPUI keystroke (from a key-down event being handled right now).
pub fn from_keystroke(ks: &Keystroke) -> KeyPress {
    let mut key = Key::from_name(&ks.key);
    if let Some(kp) = keypad_operator(key) {
        if keypad_key_down(kp) {
            key = kp;
        }
    }
    KeyPress {
        key,
        mods: Modifiers::from_gpui(&ks.modifiers),
        text: ks.key_char.clone().filter(|t| !t.is_empty()),
    }
}

/// A GPUI keystroke for `key` (the tests type through GPUI's real dispatch).
pub fn keystroke(key: Key, mods: Modifiers, text: Option<&str>) -> Keystroke {
    Keystroke {
        modifiers: mods.to_gpui(),
        key: key.name().to_string(),
        key_char: text.map(str::to_string),
    }
}

/// The keypad key that GPUI may report as `key` on Windows and macOS.
fn keypad_operator(key: Key) -> Option<Key> {
    match key {
        Key::Plus => Some(Key::KpPlus),
        Key::Minus => Some(Key::KpMinus),
        Key::Star => Some(Key::KpMultiply),
        Key::Slash => Some(Key::KpDivide),
        _ => None,
    }
}

/// Is keypad key `kp` held down right now?
#[cfg(windows)]
fn keypad_key_down(kp: Key) -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetKeyState(virt_key: i32) -> i16;
    }
    let vk = match kp {
        Key::KpPlus => 0x6B,     // VK_ADD
        Key::KpMinus => 0x6D,    // VK_SUBTRACT
        Key::KpMultiply => 0x6A, // VK_MULTIPLY
        Key::KpDivide => 0x6F,   // VK_DIVIDE
        _ => return false,
    };
    // SAFETY: GetKeyState only reads the calling thread's keyboard state.
    unsafe { GetKeyState(vk) < 0 }
}

#[cfg(target_os = "macos")]
fn keypad_key_down(kp: Key) -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(state_id: i32, key: u16) -> bool;
    }
    const HID_SYSTEM_STATE: i32 = 1;
    let code = match kp {
        Key::KpPlus => 0x45,     // kVK_ANSI_KeypadPlus
        Key::KpMinus => 0x4E,    // kVK_ANSI_KeypadMinus
        Key::KpMultiply => 0x43, // kVK_ANSI_KeypadMultiply
        Key::KpDivide => 0x4B,   // kVK_ANSI_KeypadDivide
        _ => return false,
    };
    // SAFETY: a plain query of the keyboard state.
    unsafe { CGEventSourceKeyState(HID_SYSTEM_STATE, code) }
}

/// Linux: GPUI already names keypad keys ("add", ...).
#[cfg(not(any(windows, target_os = "macos")))]
fn keypad_key_down(_kp: Key) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for k in LETTERS.iter().chain(&DIGITS).chain(&FKEYS).chain(&[
            Key::ArrowDown,
            Key::PageUp,
            Key::Backslash,
            Key::KpPlus,
            Key::KpMinus,
            Key::KpMultiply,
            Key::KpDivide,
            Key::Plus,
            Key::Minus,
        ]) {
            assert_eq!(Key::from_name(k.name()), *k, "{k:?}");
        }
        assert_eq!(Key::from_name("F5"), Key::F5);
        assert_eq!(Key::from_name("f13"), Key::Other);
        assert_eq!(Key::from_name("["), Key::Other);
    }

    #[test]
    fn keypad_names_are_keypad_keys() {
        let ks = Keystroke {
            modifiers: gpui::Modifiers::default(),
            key: "add".into(),
            key_char: Some("+".into()),
        };
        let kp = from_keystroke(&ks);
        assert_eq!(kp.key, Key::KpPlus);
        assert_eq!(kp.text.as_deref(), Some("+"));
    }

    #[test]
    fn quick_search_chars() {
        assert_eq!(Key::G.char(), Some('g'));
        assert_eq!(Key::Num7.char(), Some('7'));
        assert_eq!(Key::Period.char(), Some('.'));
        assert_eq!(Key::F1.char(), None);
        assert_eq!(Key::KpPlus.char(), None);
    }
}
