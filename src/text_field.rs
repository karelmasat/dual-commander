//! A single-line text field's state and editing: dialog inputs, inline rename
//! (Shift+F6) and the Lister's find field.
//!
//! Fields are plain data owned by their dialog; the window that shows them
//! feeds them keys ([`TextField::key`]) and typed text from GPUI's input handler
//! (the `*_utf16` methods, which use UTF-16 offsets as the platforms' IMEs do).
//! Offsets in the API are byte offsets into `text`, always on char boundaries.

use crate::keys::{Key, KeyPress};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextField {
    pub text: String,
    /// The fixed end of the selection.
    pub anchor: usize,
    /// The caret (moving end of the selection).
    pub head: usize,
    /// IME composition in progress (shown underlined).
    pub marked: Option<Range<usize>>,
}

/// What a key did to a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldKey {
    /// Not a field key: the dialog (or the window) may use it.
    Ignored,
    Handled,
    /// Ctrl+C: put this text on the clipboard.
    Copy(String),
    /// Ctrl+X: the selection was removed; put it on the clipboard.
    Cut(String),
    /// Ctrl+V: insert the clipboard text.
    Paste,
}

impl TextField {
    /// A field with `text` and the caret at its end.
    pub fn new(text: impl Into<String>) -> TextField {
        let text = text.into();
        let n = text.len();
        TextField {
            text,
            anchor: n,
            head: n,
            marked: None,
        }
    }

    /// Replace the whole text; the caret goes to the end.
    pub fn set(&mut self, text: impl Into<String>) {
        *self = TextField::new(text);
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn has_selection(&self) -> bool {
        self.anchor != self.head
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.head = self.text.len();
    }

    /// Select characters `a..b` (char indices, clamped to the text).
    pub fn select_chars(&mut self, a: usize, b: usize) {
        self.anchor = self.char_to_byte(a);
        self.head = self.char_to_byte(b);
    }

    /// Caret position in characters.
    pub fn caret_chars(&self) -> usize {
        self.text[..self.head].chars().count()
    }

    fn char_to_byte(&self, c: usize) -> usize {
        self.text
            .char_indices()
            .nth(c)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len())
    }

    fn prev(&self, i: usize) -> usize {
        self.text[..i].char_indices().next_back().map(|(j, _)| j).unwrap_or(0)
    }

    fn next(&self, i: usize) -> usize {
        self.text[i..].chars().next().map(|c| i + c.len_utf8()).unwrap_or(i)
    }

    fn prev_word(&self, i: usize) -> usize {
        let mut j = i;
        while j > 0 && !is_word(self.text[..j].chars().next_back().unwrap_or(' ')) {
            j = self.prev(j);
        }
        while j > 0 && is_word(self.text[..j].chars().next_back().unwrap_or(' ')) {
            j = self.prev(j);
        }
        j
    }

    fn next_word(&self, i: usize) -> usize {
        let mut j = i;
        while j < self.text.len() && !is_word(self.text[j..].chars().next().unwrap_or(' ')) {
            j = self.next(j);
        }
        while j < self.text.len() && is_word(self.text[j..].chars().next().unwrap_or(' ')) {
            j = self.next(j);
        }
        j
    }

    fn move_to(&mut self, i: usize, extend: bool) {
        self.head = i;
        if !extend {
            self.anchor = i;
        }
    }

    /// Put the caret at byte offset `i` (a mouse click), optionally extending the selection.
    pub fn click(&mut self, i: usize, extend: bool) {
        let i = i.min(self.text.len());
        let i = if self.text.is_char_boundary(i) { i } else { self.prev(i) };
        self.marked = None;
        self.move_to(i, extend);
    }

    /// Replace the selection (or the IME composition) with `s`.
    pub fn insert(&mut self, s: &str) {
        let r = self.marked.take().unwrap_or_else(|| self.selection());
        self.text.replace_range(r.clone(), s);
        let caret = r.start + s.len();
        self.anchor = caret;
        self.head = caret;
    }

    pub fn backspace(&mut self, word: bool) {
        if !self.has_selection() {
            self.anchor = if word {
                self.prev_word(self.head)
            } else {
                self.prev(self.head)
            };
        }
        self.insert("");
    }

    pub fn delete(&mut self, word: bool) {
        if !self.has_selection() {
            self.anchor = if word {
                self.next_word(self.head)
            } else {
                self.next(self.head)
            };
        }
        self.insert("");
    }

    /// Editing keys. Everything else is [`FieldKey::Ignored`] (typed characters
    /// arrive separately, through the input handler).
    pub fn key(&mut self, k: &KeyPress) -> FieldKey {
        let m = k.mods;
        let ctrl = m.command();
        // Word movement: Ctrl (Alt on macOS).
        let word = if cfg!(target_os = "macos") { m.alt } else { m.ctrl };
        let line = cfg!(target_os = "macos") && m.cmd;
        let shift = m.shift;
        match k.key {
            Key::ArrowLeft if line => self.move_to(0, shift),
            Key::ArrowRight if line => self.move_to(self.text.len(), shift),
            Key::ArrowLeft => {
                if self.has_selection() && !shift {
                    let s = self.selection().start;
                    self.move_to(s, false);
                } else {
                    let i = if word {
                        self.prev_word(self.head)
                    } else {
                        self.prev(self.head)
                    };
                    self.move_to(i, shift);
                }
            }
            Key::ArrowRight => {
                if self.has_selection() && !shift {
                    let e = self.selection().end;
                    self.move_to(e, false);
                } else {
                    let i = if word {
                        self.next_word(self.head)
                    } else {
                        self.next(self.head)
                    };
                    self.move_to(i, shift);
                }
            }
            Key::Home => self.move_to(0, shift),
            Key::End => self.move_to(self.text.len(), shift),
            Key::Backspace => self.backspace(word),
            Key::Delete if shift && !ctrl && self.has_selection() => {
                let s = self.selected_text().to_string();
                self.insert("");
                return FieldKey::Cut(s);
            }
            Key::Delete => self.delete(word),
            Key::A if ctrl => self.select_all(),
            Key::C | Key::Insert if ctrl => return FieldKey::Copy(self.selected_text().to_string()),
            Key::X if ctrl => {
                let s = self.selected_text().to_string();
                self.insert("");
                return FieldKey::Cut(s);
            }
            Key::V if ctrl => return FieldKey::Paste,
            Key::Insert if shift => return FieldKey::Paste,
            _ => return FieldKey::Ignored,
        }
        self.marked = None;
        FieldKey::Handled
    }

    // ------------------------------------------------------------ UTF-16 (input handler)

    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())].encode_utf16().count()
    }

    pub fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (i, c) in self.text.char_indices() {
            if units >= offset {
                return i;
            }
            units += c.len_utf16();
        }
        self.text.len()
    }

    pub fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end)
    }

    pub fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end)
    }

    pub fn len_utf16(&self) -> usize {
        self.text.encode_utf16().count()
    }

    /// Input handler: replace `range` (UTF-16; default: composition or selection) with `s`.
    pub fn replace_utf16(&mut self, range: Option<Range<usize>>, s: &str) {
        if let Some(r) = range {
            let r = self.range_from_utf16(&r);
            self.anchor = r.start;
            self.head = r.end;
            self.marked = None;
        }
        self.insert(s);
    }

    /// Input handler: replace `range` with an IME composition `s`, selecting `sel`
    /// (UTF-16, relative to `s`).
    pub fn replace_and_mark_utf16(&mut self, range: Option<Range<usize>>, s: &str, sel: Option<Range<usize>>) {
        let r = match range {
            Some(r) => self.range_from_utf16(&r),
            None => self.marked.clone().unwrap_or_else(|| self.selection()),
        };
        self.text.replace_range(r.clone(), s);
        self.marked = (!s.is_empty()).then(|| r.start..r.start + s.len());
        let start16 = self.offset_to_utf16(r.start);
        let len16 = s.encode_utf16().count();
        match sel {
            Some(sel) => {
                self.anchor = self.offset_from_utf16(start16 + sel.start.min(len16));
                self.head = self.offset_from_utf16(start16 + sel.end.min(len16));
            }
            None => {
                self.anchor = r.start + s.len();
                self.head = self.anchor;
            }
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Modifiers;

    fn press(f: &mut TextField, key: Key, mods: Modifiers) -> FieldKey {
        f.key(&KeyPress { key, mods, text: None })
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut f = TextField::new("hello.txt");
        f.select_chars(0, 5);
        assert_eq!(f.selected_text(), "hello");
        f.insert("bye");
        assert_eq!(f.text, "bye.txt");
        assert_eq!(f.caret_chars(), 3);
    }

    #[test]
    fn caret_keys_and_deletion() {
        let mut f = TextField::new("abc");
        press(&mut f, Key::ArrowLeft, Modifiers::NONE);
        press(&mut f, Key::Backspace, Modifiers::NONE);
        assert_eq!(f.text, "ac");
        press(&mut f, Key::Home, Modifiers::NONE);
        press(&mut f, Key::Delete, Modifiers::NONE);
        assert_eq!(f.text, "c");
        press(&mut f, Key::End, Modifiers::SHIFT);
        assert_eq!(f.selected_text(), "c");
        press(&mut f, Key::A, Modifiers::CTRL);
        assert_eq!(f.selection(), 0..1);
    }

    #[test]
    fn shift_arrows_select_and_plain_arrows_collapse() {
        let mut f = TextField::new("abcd");
        press(&mut f, Key::ArrowLeft, Modifiers::SHIFT);
        press(&mut f, Key::ArrowLeft, Modifiers::SHIFT);
        assert_eq!(f.selected_text(), "cd");
        press(&mut f, Key::ArrowLeft, Modifiers::NONE);
        assert_eq!((f.anchor, f.head), (2, 2));
    }

    #[test]
    fn clipboard_keys() {
        let mut f = TextField::new("abc");
        f.select_all();
        assert_eq!(press(&mut f, Key::C, Modifiers::CTRL), FieldKey::Copy("abc".into()));
        assert_eq!(press(&mut f, Key::X, Modifiers::CTRL), FieldKey::Cut("abc".into()));
        assert_eq!(f.text, "");
        assert_eq!(press(&mut f, Key::V, Modifiers::CTRL), FieldKey::Paste);
        assert_eq!(press(&mut f, Key::Enter, Modifiers::NONE), FieldKey::Ignored);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn ctrl_moves_and_deletes_words() {
        let mut f = TextField::new("one two three");
        press(&mut f, Key::ArrowLeft, Modifiers::CTRL);
        assert_eq!(f.head, 8);
        press(&mut f, Key::Backspace, Modifiers::CTRL);
        assert_eq!(f.text, "one three");
    }

    #[test]
    fn multibyte_text_and_utf16_offsets() {
        let mut f = TextField::new("žluť😀");
        press(&mut f, Key::Backspace, Modifiers::NONE);
        assert_eq!(f.text, "žluť");
        assert_eq!(f.len_utf16(), 4);
        f.replace_utf16(Some(1..3), "XY");
        assert_eq!(f.text, "žXYť");
        assert_eq!(f.offset_to_utf16(f.head), 3);
    }

    #[test]
    fn ime_composition_is_replaced_on_commit() {
        let mut f = TextField::new("a");
        f.replace_and_mark_utf16(None, "ˇ", None);
        assert_eq!(f.text, "aˇ");
        assert!(f.marked.is_some());
        f.replace_utf16(None, "č");
        assert_eq!(f.text, "ač");
        assert!(f.marked.is_none());
    }
}
