//! Lister: a fast file viewer (F3).
//!
//! Text is never loaded or indexed as a whole: the view position is a byte
//! offset and only the visible lines are decoded each frame, so multi-gigabyte
//! files open instantly (they are memory-mapped). Modes: text, binary
//! (fixed width), hex and image.

use crate::theme::Colors;
use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

const MAX_LINE: usize = 4096;
const SMALL_FILE: u64 = 16 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Text,
    Binary,
    Hex,
    Image,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Mode::Text => "Text",
            Mode::Binary => "Binary",
            Mode::Hex => "Hex",
            Mode::Image => "Image",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enc {
    Utf8,
    Win1250,
    Win1252,
    Iso88592,
    Iso88591,
    Koi8r,
    Ibm866,
    Utf16Le,
    Utf16Be,
}

impl Enc {
    pub const ALL: [Enc; 9] = [
        Enc::Utf8,
        Enc::Win1250,
        Enc::Win1252,
        Enc::Iso88592,
        Enc::Iso88591,
        Enc::Koi8r,
        Enc::Ibm866,
        Enc::Utf16Le,
        Enc::Utf16Be,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Enc::Utf8 => "UTF-8",
            Enc::Win1250 => "Windows-1250 (Central European)",
            Enc::Win1252 => "Windows-1252 (Western)",
            Enc::Iso88592 => "ISO-8859-2 (Latin 2)",
            Enc::Iso88591 => "ISO-8859-1 (Latin 1)",
            Enc::Koi8r => "KOI8-R (Cyrillic)",
            Enc::Ibm866 => "IBM866 (DOS Cyrillic)",
            Enc::Utf16Le => "UTF-16 LE",
            Enc::Utf16Be => "UTF-16 BE",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Enc::Utf8 => "UTF-8",
            Enc::Win1250 => "CP1250",
            Enc::Win1252 => "CP1252",
            Enc::Iso88592 => "ISO-8859-2",
            Enc::Iso88591 => "ISO-8859-1",
            Enc::Koi8r => "KOI8-R",
            Enc::Ibm866 => "IBM866",
            Enc::Utf16Le => "UTF-16LE",
            Enc::Utf16Be => "UTF-16BE",
        }
    }

    fn encoding(self) -> &'static encoding_rs::Encoding {
        match self {
            Enc::Utf8 => encoding_rs::UTF_8,
            Enc::Win1250 => encoding_rs::WINDOWS_1250,
            Enc::Win1252 | Enc::Iso88591 => encoding_rs::WINDOWS_1252,
            Enc::Iso88592 => encoding_rs::ISO_8859_2,
            Enc::Koi8r => encoding_rs::KOI8_R,
            Enc::Ibm866 => encoding_rs::IBM866,
            Enc::Utf16Le => encoding_rs::UTF_16LE,
            Enc::Utf16Be => encoding_rs::UTF_16BE,
        }
    }

    fn single_byte(self) -> bool {
        !matches!(self, Enc::Utf8 | Enc::Utf16Le | Enc::Utf16Be)
    }
}

/// Legacy 8-bit encoding most likely used on this system.
fn default_legacy_encoding() -> Enc {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetACP() -> u32;
        }
        match unsafe { GetACP() } {
            1250 => Enc::Win1250,
            866 => Enc::Ibm866,
            _ => Enc::Win1252,
        }
    }
    #[cfg(not(windows))]
    {
        let lang = std::env::var("LC_ALL")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| std::env::var("LC_CTYPE").ok().filter(|s| !s.is_empty()))
            .or_else(|| std::env::var("LANG").ok())
            .unwrap_or_default()
            .to_lowercase();
        let cc = &lang.get(..2).unwrap_or("");
        match *cc {
            "cs" | "sk" | "pl" | "hu" | "sl" | "hr" | "ro" | "bs" | "sq" => Enc::Win1250,
            "ru" | "uk" | "be" | "bg" => Enc::Koi8r,
            _ => Enc::Win1252,
        }
    }
}

enum Data {
    Mem(Vec<u8>),
    Map(memmap2::Mmap),
}

impl Data {
    fn bytes(&self) -> &[u8] {
        match self {
            Data::Mem(v) => v,
            Data::Map(m) => m,
        }
    }
}

/// Decoded image (downscaled for the GPU) and its original size, or an error.
type Decoded = Result<(ColorImage, [u32; 2]), String>;

struct ImageState {
    rx: Option<Receiver<Decoded>>,
    tex: Option<TextureHandle>,
    orig: [u32; 2],
    error: Option<String>,
    /// 0 = fit to window
    zoom: f32,
}

pub struct Viewer {
    pub id: u64,
    pub path: PathBuf,
    pub siblings: Vec<PathBuf>,
    raw: Data,
    /// UTF-16 files converted to UTF-8 for the text modes.
    utf8: Option<Vec<u8>>,
    error: Option<String>,
    pub mode: Mode,
    pub wrap: bool,
    pub enc: Enc,
    top: usize,
    sub: usize,
    hscroll: usize,
    rows: usize,
    cols: usize,
    bpr: usize,
    pub font_size: f32,
    char_table: Vec<char>,
    pub find_open: bool,
    find_text: String,
    find_case: bool,
    find_hex: bool,
    find_focus: bool,
    last_match: Option<(usize, usize)>,
    sel_anchor: Option<usize>,
    sel_head: Option<usize>,
    status: String,
    image: Option<ImageState>,
    wheel_acc: f32,
    pub open: bool,
    size: u64,
}

impl Viewer {
    pub fn new(id: u64, path: PathBuf, siblings: Vec<PathBuf>, font_size: f32, wrap: bool) -> Viewer {
        let mut v = Viewer {
            id,
            path,
            siblings,
            raw: Data::Mem(Vec::new()),
            utf8: None,
            error: None,
            mode: Mode::Text,
            wrap,
            enc: Enc::Utf8,
            top: 0,
            sub: 0,
            hscroll: 0,
            rows: 1,
            cols: 80,
            bpr: 16,
            font_size,
            char_table: Vec::new(),
            find_open: false,
            find_text: String::new(),
            find_case: false,
            find_hex: false,
            find_focus: false,
            last_match: None,
            sel_anchor: None,
            sel_head: None,
            status: String::new(),
            image: None,
            wheel_acc: 0.0,
            open: true,
            size: 0,
        };
        v.load(None);
        v
    }

    pub fn title(&self) -> String {
        format!("Lister - [{}]", self.path.display())
    }

    /// (Re)load the file. `keep_mode`: keep the current mode instead of auto-detecting.
    fn load(&mut self, keep_mode: Option<Mode>) {
        self.top = 0;
        self.sub = 0;
        self.hscroll = 0;
        self.last_match = None;
        self.clear_selection();
        self.utf8 = None;
        self.error = None;
        self.image = None;
        self.status.clear();
        let name = crate::util::file_name_string(&self.path);
        let res = (|| -> std::io::Result<(Data, u64)> {
            let f = std::fs::File::open(&self.path)?;
            let len = f.metadata()?.len();
            if len == 0 {
                return Ok((Data::Mem(Vec::new()), 0));
            }
            if len <= SMALL_FILE {
                let mut v = Vec::with_capacity(len as usize);
                use std::io::Read;
                let mut f = f;
                f.read_to_end(&mut v)?;
                Ok((Data::Mem(v), len))
            } else {
                // SAFETY: the map is read-only. If another process truncates the
                // file while it is shown, reads could fault; this is the same
                // trade-off every mmap based viewer makes for instant opening.
                let m = unsafe { memmap2::Mmap::map(&f)? };
                Ok((Data::Map(m), len))
            }
        })();
        match res {
            Ok((d, len)) => {
                self.raw = d;
                self.size = len;
            }
            Err(e) => {
                self.raw = Data::Mem(Vec::new());
                self.size = 0;
                self.error = Some(format!("Cannot open {}: {e}", self.path.display()));
                return;
            }
        }

        // Detect encoding
        let head = &self.raw.bytes()[..self.raw.bytes().len().min(64 * 1024)];
        let (enc, binary) = detect(head);
        self.enc = enc;
        self.convert_utf16();
        self.rebuild_char_table();

        self.mode = match keep_mode {
            Some(m) => m,
            None if crate::util::is_image_name(&name) => Mode::Image,
            None if binary => Mode::Hex,
            None => Mode::Text,
        };
        if self.mode == Mode::Image {
            self.start_image();
        }
    }

    fn convert_utf16(&mut self) {
        self.utf8 = None;
        if matches!(self.enc, Enc::Utf16Le | Enc::Utf16Be) {
            let (s, _, _) = self.enc.encoding().decode(self.raw.bytes());
            self.utf8 = Some(s.into_owned().into_bytes());
        }
    }

    fn rebuild_char_table(&mut self) {
        let enc = if self.enc.single_byte() {
            self.enc.encoding()
        } else {
            encoding_rs::WINDOWS_1252
        };
        let mut t = Vec::with_capacity(256);
        for b in 0..=255u8 {
            let c = if b < 0x20 || b == 0x7f {
                '.'
            } else {
                let byte = [b];
                let (s, _) = enc.decode_without_bom_handling(&byte);
                s.chars().next().filter(|c| !c.is_control()).unwrap_or('.')
            };
            t.push(c);
        }
        self.char_table = t;
    }

    pub fn set_encoding(&mut self, enc: Enc) {
        if self.enc == enc {
            return;
        }
        let was_converted = self.utf8.is_some();
        self.enc = enc;
        self.convert_utf16();
        self.rebuild_char_table();
        if was_converted || self.utf8.is_some() {
            self.top = 0;
            self.sub = 0;
        }
        self.last_match = None;
        self.clear_selection();
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        let old = self.mode;
        self.mode = mode;
        self.sub = 0;
        self.clear_selection();
        match mode {
            Mode::Image => {
                if self.image.is_none() {
                    self.start_image();
                }
            }
            Mode::Text => {
                if old == Mode::Image || self.utf8.is_some() {
                    self.top = 0;
                } else {
                    let t = self.text();
                    self.top = line_start_containing(t, self.top);
                }
            }
            Mode::Binary | Mode::Hex => {
                if self.utf8.is_some() || old == Mode::Image {
                    self.top = 0;
                }
            }
        }
    }

    /// Switch to another file (Lister N / P).
    pub fn load_path(&mut self, p: PathBuf) {
        self.path = p;
        let keep = if self.mode == Mode::Image {
            None
        } else {
            Some(self.mode)
        };
        self.load(None);
        if let Some(m) = keep {
            if self.mode != Mode::Image && !(m == Mode::Text && self.mode == Mode::Hex) {
                self.mode = m;
            }
        }
    }

    fn sibling(&mut self, delta: isize) {
        if self.siblings.is_empty() {
            return;
        }
        let idx = self.siblings.iter().position(|p| *p == self.path);
        let n = self.siblings.len() as isize;
        let next = match idx {
            Some(i) => i as isize + delta,
            None => 0,
        };
        if next < 0 || next >= n {
            return;
        }
        let p = self.siblings[next as usize].clone();
        self.load_path(p);
    }

    fn text(&self) -> &[u8] {
        self.utf8.as_deref().unwrap_or_else(|| self.raw.bytes())
    }

    fn decode(&self, b: &[u8]) -> String {
        if self.enc.single_byte() {
            self.enc.encoding().decode_without_bom_handling(b).0.into_owned()
        } else {
            String::from_utf8_lossy(b).into_owned()
        }
    }

    fn line_chars(&self, start: usize, end: usize) -> Vec<char> {
        let t = self.text();
        let s = self.decode(&t[start..end]);
        expand_tabs(&s)
    }

    fn line_rows(&self, start: usize) -> usize {
        if !self.wrap {
            return 1;
        }
        let (end, _) = line_end(self.text(), start);
        let n = self.line_chars(start, end).len();
        n.div_ceil(self.cols.max(1)).max(1)
    }

    fn start_image(&mut self) {
        let (tx, rx) = channel();
        let path = self.path.clone();
        std::thread::spawn(move || {
            let r = (|| -> Result<(ColorImage, [u32; 2]), String> {
                let img = image::ImageReader::open(&path)
                    .map_err(|e| e.to_string())?
                    .with_guessed_format()
                    .map_err(|e| e.to_string())?
                    .decode()
                    .map_err(|e| e.to_string())?;
                let orig = [img.width(), img.height()];
                let max = 8192;
                let img = if img.width() > max || img.height() > max {
                    img.resize(max, max, image::imageops::FilterType::Triangle)
                } else {
                    img
                };
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                Ok((ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), orig))
            })();
            let _ = tx.send(r);
        });
        self.image = Some(ImageState {
            rx: Some(rx),
            tex: None,
            orig: [0, 0],
            error: None,
            zoom: 0.0,
        });
    }

    // ------------------------------------------------------------ scrolling

    fn total_len(&self) -> usize {
        match self.mode {
            Mode::Text => self.text().len(),
            _ => self.raw.bytes().len(),
        }
    }

    fn down(&mut self, n: usize) {
        for _ in 0..n {
            match self.mode {
                Mode::Text => {
                    if self.text_rows_until_eof(self.rows + 1) <= self.rows {
                        return;
                    }
                    let t = self.text();
                    if self.wrap && self.sub + 1 < self.line_rows(self.top) {
                        self.sub += 1;
                    } else {
                        let (_, next) = line_end(t, self.top);
                        if next >= t.len() || next == self.top {
                            return;
                        }
                        self.top = next;
                        self.sub = 0;
                    }
                }
                Mode::Binary | Mode::Hex => {
                    let len = self.raw.bytes().len();
                    if self.top + self.bpr * self.rows < len {
                        self.top += self.bpr;
                    } else {
                        return;
                    }
                }
                Mode::Image => return,
            }
        }
    }

    fn up(&mut self, n: usize) {
        for _ in 0..n {
            match self.mode {
                Mode::Text => {
                    if self.wrap && self.sub > 0 {
                        self.sub -= 1;
                    } else if self.top > 0 {
                        let t = self.text();
                        self.top = line_start_containing(t, self.top - 1);
                        self.sub = if self.wrap { self.line_rows(self.top) - 1 } else { 0 };
                    } else {
                        return;
                    }
                }
                Mode::Binary | Mode::Hex => {
                    if self.top >= self.bpr {
                        self.top -= self.bpr;
                    } else {
                        self.top = 0;
                        return;
                    }
                }
                Mode::Image => return,
            }
        }
    }

    /// Number of screen rows from the current top to EOF (capped at `limit`).
    fn text_rows_until_eof(&self, limit: usize) -> usize {
        let t = self.text();
        let mut count = 0;
        let mut s = self.top;
        let mut sub = self.sub;
        loop {
            let r = self.line_rows(s);
            count += r.saturating_sub(sub);
            sub = 0;
            if count >= limit {
                return count;
            }
            let (_, next) = line_end(t, s);
            if next >= t.len() || next == s {
                return count;
            }
            s = next;
        }
    }

    fn home(&mut self) {
        self.top = 0;
        self.sub = 0;
    }

    fn end(&mut self) {
        match self.mode {
            Mode::Text => {
                let t = self.text();
                let len = t.len();
                let last = if len > 0 && t[len - 1] == b'\n' {
                    line_start_containing(t, len - 1)
                } else {
                    line_start_containing(t, len)
                };
                self.top = last;
                self.sub = if self.wrap { self.line_rows(last) - 1 } else { 0 };
                self.up(self.rows.saturating_sub(1));
            }
            Mode::Binary | Mode::Hex => {
                let len = self.raw.bytes().len();
                let total_rows = len.div_ceil(self.bpr);
                self.top = total_rows.saturating_sub(self.rows) * self.bpr;
            }
            Mode::Image => {}
        }
    }

    fn goto_fraction(&mut self, f: f32) {
        let len = self.total_len();
        let pos = ((len as f64) * f.clamp(0.0, 1.0) as f64) as usize;
        match self.mode {
            Mode::Text => {
                let t = self.text();
                self.top = line_start_containing(t, pos.min(len));
                self.sub = 0;
                if self.text_rows_until_eof(self.rows) < self.rows {
                    self.end();
                }
            }
            Mode::Binary | Mode::Hex => {
                self.top = (pos / self.bpr) * self.bpr;
                let total_rows = len.div_ceil(self.bpr);
                self.top = self.top.min(total_rows.saturating_sub(self.rows) * self.bpr);
            }
            Mode::Image => {}
        }
    }

    // ------------------------------------------------------------ search

    fn build_regex(&self, in_text: bool) -> Result<regex::bytes::Regex, String> {
        let pat = if self.find_hex {
            let clean: String = self.find_text.chars().filter(|c| c.is_ascii_hexdigit()).collect();
            if clean.is_empty() || !clean.len().is_multiple_of(2) {
                return Err("Hex search needs pairs of hex digits, e.g. 4D 5A 90".into());
            }
            let mut p = String::from("(?s-u)");
            for i in (0..clean.len()).step_by(2) {
                p.push_str(&format!("\\x{}", &clean[i..i + 2]));
            }
            p
        } else if in_text && self.enc.single_byte() {
            let enc = self.enc.encoding();
            let mut p = String::from("(?s-u)");
            for c in self.find_text.chars() {
                let mut variants: Vec<char> = vec![c];
                if !self.find_case {
                    variants.extend(c.to_lowercase());
                    variants.extend(c.to_uppercase());
                }
                variants.sort();
                variants.dedup();
                let mut alts: Vec<String> = Vec::new();
                for v in variants {
                    let s = v.to_string();
                    let (bytes, _, bad) = enc.encode(&s);
                    if bad {
                        continue;
                    }
                    alts.push(bytes.iter().map(|b| format!("\\x{b:02X}")).collect());
                }
                if alts.is_empty() {
                    return Err(format!("'{c}' cannot be represented in {}", self.enc.short()));
                }
                p.push_str(&format!("(?:{})", alts.join("|")));
            }
            p
        } else {
            format!(
                "{}{}",
                if self.find_case { "" } else { "(?i)" },
                regex::escape(&self.find_text)
            )
        };
        regex::bytes::RegexBuilder::new(&pat)
            .size_limit(1 << 24)
            .build()
            .map_err(|e| e.to_string())
    }

    pub fn find(&mut self, backward: bool) {
        if self.find_text.is_empty() {
            self.find_open = true;
            self.find_focus = true;
            return;
        }
        if self.mode == Mode::Image {
            self.set_mode(Mode::Text);
        }
        let in_text = self.mode == Mode::Text;
        let re = match self.build_regex(in_text) {
            Ok(r) => r,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let buf: &[u8] = if in_text { self.text() } else { self.raw.bytes() };
        let len = buf.len();
        let found = if !backward {
            let start = match self.last_match {
                Some((s, _)) => s + 1,
                None => self.top,
            };
            if start > len {
                None
            } else {
                re.find_at(buf, start).map(|m| (m.start(), m.end()))
            }
        } else {
            let end = self.last_match.map(|m| m.0).unwrap_or(self.top);
            const W: usize = 1 << 20;
            const OV: usize = 4096;
            let mut hi = end;
            let mut res = None;
            loop {
                let lo = hi.saturating_sub(W);
                let se = (hi + OV).min(len);
                let mut best = None;
                for m in re.find_iter(&buf[lo..se]) {
                    let s = lo + m.start();
                    if s < end {
                        best = Some((s, lo + m.end()));
                    } else {
                        break;
                    }
                }
                if best.is_some() {
                    res = best;
                    break;
                }
                if lo == 0 {
                    break;
                }
                hi = lo;
            }
            res
        };
        match found {
            Some((s, e)) => {
                self.last_match = Some((s, e));
                self.status = format!("Found at offset {s}");
                self.scroll_to_offset(s);
            }
            None => {
                self.status = format!("\"{}\" not found", self.find_text);
            }
        }
    }

    fn scroll_to_offset(&mut self, off: usize) {
        match self.mode {
            Mode::Text => {
                let t = self.text();
                let ls = line_start_containing(t, off);
                let col = expand_tabs(&self.decode(&t[ls..off.max(ls)])).len();
                self.top = ls;
                self.sub = 0;
                if self.wrap {
                    self.sub = col / self.cols.max(1);
                } else if col < self.hscroll || col >= self.hscroll + self.cols.saturating_sub(4) {
                    self.hscroll = col.saturating_sub(self.cols / 3);
                }
                self.up(self.rows.min(9) / 3);
            }
            Mode::Binary | Mode::Hex => {
                self.top = (off / self.bpr) * self.bpr;
                self.up(self.rows.min(9) / 3);
            }
            Mode::Image => {}
        }
    }

    fn clear_selection(&mut self) {
        self.sel_anchor = None;
        self.sel_head = None;
    }

    fn selection_range(&self) -> Option<(usize, usize)> {
        let (a, b) = (self.sel_anchor?, self.sel_head?);
        if a == b {
            None
        } else {
            Some((a.min(b), a.max(b)))
        }
    }

    fn copy_selection(&mut self, ctx: &egui::Context) {
        let Some(text) = self.selected_text() else {
            return;
        };
        ctx.copy_text(text);
        let Some((a, b)) = self.selection_range() else {
            return;
        };
        self.status = format!("Copied {} byte(s)", b - a);
    }

    fn selected_text(&self) -> Option<String> {
        if self.mode != Mode::Text {
            return None;
        }
        let (a, b) = self.selection_range()?;
        let t = self.text();
        if a >= t.len() || b > t.len() {
            return None;
        }
        Some(self.decode(&t[a..b]))
    }

    fn line_col_to_byte_offset(&self, line: &str, col: usize) -> usize {
        let mut vis = 0usize;
        for (byte_idx, ch) in line.char_indices() {
            if col <= vis {
                return byte_idx;
            }
            if ch == '\t' {
                let w = 8 - vis % 8;
                if col < vis + w {
                    return byte_idx;
                }
                vis += w;
            } else {
                vis += 1;
            }
        }
        line.len()
    }

    fn line_visual_col(&self, line: &[u8]) -> usize {
        expand_tabs(&self.decode(line)).len()
    }

    fn text_offset_from_pos(&self, p: Pos2, r: Rect, cw: f32, rh: f32) -> Option<usize> {
        if self.mode != Mode::Text || !r.contains(p) {
            return None;
        }
        let row_target = ((p.y - r.min.y) / rh.max(1.0)).floor().max(0.0) as usize;
        let col_target = ((p.x - r.min.x) / cw.max(1.0)).floor().max(0.0) as usize;
        let t = self.text();
        let len = t.len();
        let mut s = self.top.min(len);
        let mut sub = self.sub;
        let mut row = 0usize;
        let cols = self.cols.max(1);
        while row < self.rows {
            let (end, next) = line_end(t, s);
            let chars = self.line_chars(s, end);
            let segments: Vec<(usize, usize)> = if self.wrap {
                let n = chars.len().div_ceil(cols).max(1);
                (sub..n)
                    .map(|k| (k * cols, ((k + 1) * cols).min(chars.len())))
                    .collect()
            } else {
                let a = self.hscroll.min(chars.len());
                vec![(a, (self.hscroll + cols).min(chars.len()))]
            };
            for (a, b) in segments {
                if row == row_target {
                    let logical_col = (a + col_target).min(b);
                    let line = self.decode(&t[s..end]);
                    let visual_byte = self.line_col_to_byte_offset(&line, logical_col);
                    let line_byte = if self.enc.single_byte() {
                        line[..visual_byte].chars().count()
                    } else {
                        visual_byte
                    };
                    return Some((s + line_byte).min(end));
                }
                row += 1;
                if row >= self.rows {
                    break;
                }
            }
            sub = 0;
            if next >= len || next == s {
                break;
            }
            s = next;
        }
        Some(len)
    }

    // ------------------------------------------------------------ keyboard

    /// Handle viewer keys (sets `open = false` on Esc).
    fn handle_keys(&mut self, ui: &Ui) {
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            if matches!(ev, egui::Event::Copy) {
                self.copy_selection(ui.ctx());
                continue;
            }
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = ev
            else {
                continue;
            };
            let ctrl = modifiers.ctrl || modifiers.mac_cmd;
            let shift = modifiers.shift;
            if self.find_open && self.find_focus {
                match key {
                    Key::Escape => {
                        self.find_open = false;
                        self.find_focus = false;
                    }
                    Key::Enter => {
                        self.last_match = None;
                        self.find(false);
                    }
                    Key::F3 => self.find(shift),
                    _ => {}
                }
                continue;
            }
            match key {
                Key::Escape => {
                    if self.find_open {
                        self.find_open = false;
                    } else {
                        self.open = false;
                    }
                }
                Key::ArrowDown => self.down(1),
                Key::ArrowUp => self.up(1),
                Key::PageDown | Key::Space => self.down(self.rows.saturating_sub(1).max(1)),
                Key::PageUp => self.up(self.rows.saturating_sub(1).max(1)),
                Key::Home => {
                    self.home();
                    if ctrl || self.mode != Mode::Text {
                        self.hscroll = 0;
                    }
                }
                Key::End => self.end(),
                Key::ArrowRight if self.mode == Mode::Text && !self.wrap => {
                    self.hscroll += if ctrl { 20 } else { 1 };
                }
                Key::ArrowLeft if self.mode == Mode::Text && !self.wrap => {
                    self.hscroll = self.hscroll.saturating_sub(if ctrl { 20 } else { 1 });
                }
                Key::Num1 if !ctrl => self.set_mode(Mode::Text),
                Key::Num2 if !ctrl => self.set_mode(Mode::Binary),
                Key::Num3 if !ctrl => self.set_mode(Mode::Hex),
                Key::Num4 if !ctrl => self.set_mode(Mode::Image),
                Key::W if !ctrl => {
                    self.wrap = !self.wrap;
                    self.sub = 0;
                }
                Key::N if !ctrl => self.sibling(1),
                Key::P if !ctrl => self.sibling(-1),
                Key::F7 => {
                    self.find_open = true;
                    self.find_focus = true;
                }
                Key::F if ctrl => {
                    self.find_open = true;
                    self.find_focus = true;
                }
                Key::F3 => self.find(shift),
                Key::F2 | Key::F5 => {
                    let m = self.mode;
                    self.load(Some(m));
                }
                Key::C if ctrl => self.copy_selection(ui.ctx()),
                Key::Plus | Key::Equals => self.zoom(1),
                Key::Minus => self.zoom(-1),
                _ => {}
            }
        }
    }

    fn zoom(&mut self, dir: i32) {
        if self.mode == Mode::Image {
            if let Some(img) = &mut self.image {
                if img.zoom == 0.0 {
                    img.zoom = 1.0;
                }
                img.zoom = (img.zoom * if dir > 0 { 1.25 } else { 0.8 }).clamp(0.05, 32.0);
            }
        } else {
            self.font_size = (self.font_size + dir as f32).clamp(8.0, 40.0);
        }
    }

    // ------------------------------------------------------------ UI

    /// Show the viewer in its own window (viewport).
    pub fn window_ui(&mut self, ui: &mut Ui, colors: &Colors) {
        if ui.input(|i| i.viewport().close_requested()) {
            self.open = false;
        }
        egui::Panel::top(egui::Id::unique(("viewer_menu", self.id))).show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| self.menu(ui));
        });
        if self.find_open {
            egui::Panel::top(egui::Id::unique(("viewer_find", self.id))).show(ui, |ui| self.find_bar(ui));
        }
        egui::Panel::bottom(egui::Id::unique(("viewer_status", self.id))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(self.status_text());
                if !self.status.is_empty() {
                    ui.separator();
                    ui.label(&self.status);
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            self.paint(ui, rect, colors, true);
        });
        self.handle_keys(ui);
    }

    /// Show inside a panel (Ctrl+Q quick view). Does not take keyboard input.
    pub fn embedded_ui(&mut self, ui: &mut Ui, rect: Rect, colors: &Colors) {
        let status_h = 18.0;
        let content = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.max.y - status_h));
        self.paint(ui, content, colors, false);
        let srect = Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - status_h), rect.max);
        ui.painter().rect_filled(srect, 0.0, colors.column_bg);
        ui.painter().text(
            srect.left_center() + Vec2::new(4.0, 0.0),
            Align2::LEFT_CENTER,
            format!(
                "{}  |  {}",
                crate::util::file_name_string(&self.path),
                self.status_text()
            ),
            FontId::proportional(12.0),
            colors.column_text,
        );
    }

    fn status_text(&self) -> String {
        let len = self.total_len().max(1);
        let pct = if self.mode == Mode::Image {
            0.0
        } else {
            self.top as f64 * 100.0 / len as f64
        };
        match self.mode {
            Mode::Image => {
                let dims = self
                    .image
                    .as_ref()
                    .map(|i| format!("{} x {}", i.orig[0], i.orig[1]))
                    .unwrap_or_default();
                format!("Image  {dims}  |  {} bytes", crate::util::format_thousands(self.size))
            }
            _ => format!(
                "{}  |  {}{}  |  {} bytes  |  {:.0}%",
                self.mode.label(),
                self.enc.short(),
                if self.wrap && self.mode == Mode::Text {
                    "  |  Wrap"
                } else {
                    ""
                },
                crate::util::format_thousands(self.size),
                pct
            ),
        }
    }

    fn menu(&mut self, ui: &mut Ui) {
        ui.menu_button("File", |ui| {
            if ui.add(egui::Button::new("Next file").shortcut_text("N")).clicked() {
                self.sibling(1);
            }
            if ui.add(egui::Button::new("Previous file").shortcut_text("P")).clicked() {
                self.sibling(-1);
            }
            if ui.add(egui::Button::new("Reload").shortcut_text("F2")).clicked() {
                let m = self.mode;
                self.load(Some(m));
            }
            ui.separator();
            if ui.add(egui::Button::new("Close").shortcut_text("Esc")).clicked() {
                self.open = false;
            }
        });
        ui.menu_button("Search", |ui| {
            if ui.add(egui::Button::new("Find...").shortcut_text("F7")).clicked() {
                self.find_open = true;
                self.find_focus = true;
            }
            if ui.add(egui::Button::new("Find next").shortcut_text("F3")).clicked() {
                self.find(false);
            }
            if ui
                .add(egui::Button::new("Find previous").shortcut_text("Shift+F3"))
                .clicked()
            {
                self.find(true);
            }
        });
        ui.menu_button("Options", |ui| {
            for (m, k) in [
                (Mode::Text, "1"),
                (Mode::Binary, "2"),
                (Mode::Hex, "3"),
                (Mode::Image, "4"),
            ] {
                if ui
                    .add(egui::Button::new(m.label()).selected(self.mode == m).shortcut_text(k))
                    .clicked()
                {
                    self.set_mode(m);
                }
            }
            ui.separator();
            if ui
                .add(egui::Button::new("Wrap lines").selected(self.wrap).shortcut_text("W"))
                .clicked()
            {
                self.wrap = !self.wrap;
                self.sub = 0;
            }
            if ui.add(egui::Button::new("Bigger font").shortcut_text("+")).clicked() {
                self.zoom(1);
            }
            if ui.add(egui::Button::new("Smaller font").shortcut_text("-")).clicked() {
                self.zoom(-1);
            }
        });
        ui.menu_button("Encoding", |ui| {
            for e in Enc::ALL {
                if ui.add(egui::Button::new(e.label()).selected(self.enc == e)).clicked() {
                    self.set_encoding(e);
                }
            }
        });
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Find:");
            let r = ui.add(egui::TextEdit::singleline(&mut self.find_text).desired_width(260.0));
            if self.find_focus && !r.has_focus() {
                r.request_focus();
            }
            if r.gained_focus() {
                self.find_focus = true;
            }
            if r.changed() {
                self.last_match = None;
            }
            ui.checkbox(&mut self.find_case, "Case sensitive");
            ui.checkbox(&mut self.find_hex, "Hex");
            if ui.button("Find next (F3)").clicked() {
                self.find(false);
            }
            if ui.button("Previous (Shift+F3)").clicked() {
                self.find(true);
            }
            if ui.button("Close").clicked() {
                self.find_open = false;
                self.find_focus = false;
            }
        });
    }

    fn paint(&mut self, ui: &mut Ui, rect: Rect, colors: &Colors, interactive: bool) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, colors.viewer_bg);
        let id = ui.scope_id().with(("viewer_area", self.id));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        if interactive && resp.clicked() {
            self.find_focus = false;
        }

        if let Some(err) = &self.error {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                err,
                FontId::proportional(14.0),
                colors.selected_text,
            );
            return;
        }

        if self.mode == Mode::Image {
            self.paint_image(ui, rect, colors);
            return;
        }

        let font = FontId::monospace(self.font_size);
        let (cw, rh) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        let rh = rh.max(1.0);
        let sb_w = 12.0;
        let text_rect = Rect::from_min_max(
            rect.min + Vec2::new(4.0, 2.0),
            Pos2::new(rect.max.x - sb_w - 2.0, rect.max.y),
        );
        self.rows = ((text_rect.height() / rh).floor() as usize).max(1);
        self.cols = ((text_rect.width() / cw.max(1.0)).floor() as usize).max(8);
        if interactive && self.mode == Mode::Text {
            if resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    if let Some(off) = self.text_offset_from_pos(p, text_rect, cw, rh) {
                        self.sel_anchor = Some(off);
                        self.sel_head = Some(off);
                    }
                } else {
                    self.clear_selection();
                }
            }
            if resp.drag_started() {
                if let Some(p) = resp.interact_pointer_pos() {
                    if let Some(off) = self.text_offset_from_pos(p, text_rect, cw, rh) {
                        self.sel_anchor = Some(off);
                        self.sel_head = Some(off);
                    }
                }
            }
            if resp.dragged() {
                if let Some(p) = resp.interact_pointer_pos() {
                    if let Some(off) = self.text_offset_from_pos(p, text_rect, cw, rh) {
                        if self.sel_anchor.is_none() {
                            self.sel_anchor = Some(off);
                        }
                        self.sel_head = Some(off);
                    }
                }
            }
        }
        let new_bpr = match self.mode {
            Mode::Hex => {
                let avail = self.cols;
                if avail >= 10 + 32 * 4 + 4 {
                    32
                } else if avail >= 10 + 16 * 4 + 2 {
                    16
                } else {
                    8
                }
            }
            Mode::Binary => self.cols.max(16),
            _ => self.bpr,
        };
        if new_bpr != self.bpr && matches!(self.mode, Mode::Hex | Mode::Binary) {
            self.bpr = new_bpr;
            self.top = (self.top / self.bpr) * self.bpr;
        }

        // Mouse wheel
        if resp.hovered() || resp.contains_pointer() {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            if dy != 0.0 {
                self.wheel_acc += dy;
                let steps = (self.wheel_acc / rh).trunc();
                if steps != 0.0 {
                    self.wheel_acc -= steps * rh;
                    if steps > 0.0 {
                        self.up(steps as usize);
                    } else {
                        self.down((-steps) as usize);
                    }
                }
            }
        }

        let hl = colors.highlight_bg;
        match self.mode {
            Mode::Text => self.paint_text(&painter, text_rect, &font, cw, rh, colors, hl),
            Mode::Binary => self.paint_binary(&painter, text_rect, &font, cw, rh, colors, hl),
            Mode::Hex => self.paint_hex(&painter, text_rect, &font, cw, rh, colors, hl),
            Mode::Image => {}
        }

        // Scrollbar
        let track = Rect::from_min_max(Pos2::new(rect.max.x - sb_w, rect.min.y), rect.max);
        painter.rect_filled(track, 0.0, colors.column_bg);
        let len = self.total_len().max(1) as f32;
        let frac = (self.top as f32 / len).clamp(0.0, 1.0);
        let thumb_h = 24.0f32.min(track.height());
        let ty = track.min.y + frac * (track.height() - thumb_h);
        let thumb = Rect::from_min_size(Pos2::new(track.min.x + 2.0, ty), Vec2::new(sb_w - 4.0, thumb_h));
        painter.rect_filled(thumb, CornerRadius::same(3), colors.border);
        let sb_resp = ui.interact(track, id.with("sb"), Sense::click_and_drag());
        if sb_resp.dragged() || sb_resp.clicked() {
            if let Some(p) = sb_resp.interact_pointer_pos() {
                let f = ((p.y - track.min.y - thumb_h / 2.0) / (track.height() - thumb_h).max(1.0)).clamp(0.0, 1.0);
                self.goto_fraction(f);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_text(
        &mut self,
        painter: &egui::Painter,
        r: Rect,
        font: &FontId,
        cw: f32,
        rh: f32,
        colors: &Colors,
        hl: Color32,
    ) {
        let t = self.text();
        let len = t.len();
        let mut s = self.top.min(len);
        let mut sub = self.sub;
        let mut row = 0usize;
        let cols = self.cols.max(1);
        while row < self.rows {
            let (end, next) = line_end(t, s);
            let chars = self.line_chars(s, end);
            // match columns on this line
            let mcols = self.last_match.and_then(|(ms, me)| {
                if me <= s || ms > end.max(s) {
                    return None;
                }
                let a = expand_tabs(&self.decode(&t[s..ms.max(s).min(end)])).len();
                let b = expand_tabs(&self.decode(&t[s..me.min(end).max(s)])).len().max(a + 1);
                Some((a, b))
            });
            let scols = self.selection_range().and_then(|(ss, se)| {
                if se <= s || ss >= end {
                    return None;
                }
                let a = self.line_visual_col(&t[s..ss.max(s).min(end)]);
                let b = self.line_visual_col(&t[s..se.min(end).max(s)]).max(a + 1);
                Some((a, b))
            });
            let segments: Vec<(usize, usize)> = if self.wrap {
                let n = chars.len().div_ceil(cols).max(1);
                (sub..n)
                    .map(|k| (k * cols, ((k + 1) * cols).min(chars.len())))
                    .collect()
            } else {
                let a = self.hscroll.min(chars.len());
                vec![(a, (self.hscroll + cols).min(chars.len()))]
            };
            for (a, b) in segments {
                if row >= self.rows {
                    break;
                }
                let y = r.min.y + row as f32 * rh;
                if let Some((sa, sb)) = scols {
                    let x0 = sa.max(a);
                    let x1 = sb.min(if self.wrap { b } else { self.hscroll + cols });
                    if x1 > x0 {
                        let rx = r.min.x + (x0 - a) as f32 * cw;
                        painter.rect_filled(
                            Rect::from_min_size(Pos2::new(rx, y), Vec2::new((x1 - x0) as f32 * cw, rh)),
                            0.0,
                            colors.cursor_bg.gamma_multiply(0.75),
                        );
                    }
                }
                if let Some((ma, mb)) = mcols {
                    let x0 = ma.max(a);
                    let x1 = mb.min(if self.wrap { b } else { self.hscroll + cols });
                    if x1 > x0 {
                        let rx = r.min.x + (x0 - a) as f32 * cw;
                        painter.rect_filled(
                            Rect::from_min_size(Pos2::new(rx, y), Vec2::new((x1 - x0) as f32 * cw, rh)),
                            0.0,
                            hl,
                        );
                    }
                }
                if b > a {
                    let s: String = chars[a..b].iter().collect();
                    painter.text(
                        Pos2::new(r.min.x, y),
                        Align2::LEFT_TOP,
                        s,
                        font.clone(),
                        colors.viewer_text,
                    );
                }
                row += 1;
            }
            sub = 0;
            if next >= len || next == s {
                break;
            }
            s = next;
        }
        if len == 0 {
            painter.text(r.min, Align2::LEFT_TOP, "(empty file)", font.clone(), colors.viewer_dim);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_binary(
        &mut self,
        painter: &egui::Painter,
        r: Rect,
        font: &FontId,
        cw: f32,
        rh: f32,
        colors: &Colors,
        hl: Color32,
    ) {
        let data = self.raw.bytes();
        let bpr = self.bpr;
        for row in 0..self.rows {
            let off = self.top + row * bpr;
            if off >= data.len() {
                break;
            }
            let end = (off + bpr).min(data.len());
            let y = r.min.y + row as f32 * rh;
            if let Some((ms, me)) = self.last_match {
                let a = ms.max(off);
                let b = me.min(end);
                if b > a {
                    let x = r.min.x + (a - off) as f32 * cw;
                    painter.rect_filled(
                        Rect::from_min_size(Pos2::new(x, y), Vec2::new((b - a) as f32 * cw, rh)),
                        0.0,
                        hl,
                    );
                }
            }
            let s: String = data[off..end].iter().map(|b| self.char_table[*b as usize]).collect();
            painter.text(
                Pos2::new(r.min.x, y),
                Align2::LEFT_TOP,
                s,
                font.clone(),
                colors.viewer_text,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_hex(
        &mut self,
        painter: &egui::Painter,
        r: Rect,
        font: &FontId,
        cw: f32,
        rh: f32,
        colors: &Colors,
        hl: Color32,
    ) {
        let data = self.raw.bytes();
        let bpr = self.bpr;
        let half = bpr / 2;
        let hex_col = |j: usize| 10 + j * 3 + if j >= half { 1 } else { 0 };
        let asc_col = |j: usize| 10 + bpr * 3 + 2 + j;
        for row in 0..self.rows {
            let off = self.top + row * bpr;
            if off >= data.len() && !(off == 0 && data.is_empty()) {
                break;
            }
            let end = (off + bpr).min(data.len());
            let y = r.min.y + row as f32 * rh;
            if let Some((ms, me)) = self.last_match {
                for i in ms.max(off)..me.min(end) {
                    let j = i - off;
                    for (c, w) in [(hex_col(j), 2.0), (asc_col(j), 1.0)] {
                        let x = r.min.x + c as f32 * cw;
                        painter.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w * cw, rh)), 0.0, hl);
                    }
                }
            }
            let mut line = format!("{off:08X}  ");
            for j in 0..bpr {
                if j == half {
                    line.push(' ');
                }
                if off + j < end {
                    line.push_str(&format!("{:02X} ", data[off + j]));
                } else {
                    line.push_str("   ");
                }
            }
            line.push(' ');
            for b in &data[off..end] {
                line.push(self.char_table[*b as usize]);
            }
            painter.text(
                Pos2::new(r.min.x, y),
                Align2::LEFT_TOP,
                &line[..10],
                font.clone(),
                colors.viewer_dim,
            );
            painter.text(
                Pos2::new(r.min.x + 10.0 * cw, y),
                Align2::LEFT_TOP,
                &line[10..],
                font.clone(),
                colors.viewer_text,
            );
            if data.is_empty() {
                break;
            }
        }
    }

    fn paint_image(&mut self, ui: &mut Ui, rect: Rect, colors: &Colors) {
        let painter = ui.painter_at(rect);
        let Some(img) = &mut self.image else { return };
        if let Some(rx) = &img.rx {
            if let Ok(res) = rx.try_recv() {
                match res {
                    Ok((ci, orig)) => {
                        img.tex = Some(ui.ctx().load_texture(
                            format!("viewer-image-{}", self.id),
                            ci,
                            TextureOptions::LINEAR,
                        ));
                        img.orig = orig;
                    }
                    Err(e) => img.error = Some(e),
                }
                img.rx = None;
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        if let Some(e) = &img.error {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                format!("Cannot show image: {e}\nPress 1 for text, 3 for hex."),
                FontId::proportional(14.0),
                colors.selected_text,
            );
            return;
        }
        let Some(tex) = &img.tex else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Loading image…",
                FontId::proportional(14.0),
                colors.viewer_dim,
            );
            return;
        };
        let ts = tex.size_vec2();
        let scale = if img.zoom == 0.0 {
            (rect.width() / ts.x).min(rect.height() / ts.y).min(1.0)
        } else {
            img.zoom * img.orig[0].max(1) as f32 / ts.x.max(1.0)
        };
        let size = ts * scale;
        let r = Rect::from_center_size(rect.center(), size);
        painter.image(
            tex.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, colors.border), StrokeKind::Outside);
        // wheel zoom
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        if dy != 0.0 && ui.rect_contains_pointer(rect) {
            self.wheel_acc += dy;
            if self.wheel_acc.abs() > 40.0 {
                let d = if self.wheel_acc > 0.0 { 1 } else { -1 };
                self.wheel_acc = 0.0;
                if let Some(img) = &mut self.image {
                    if img.zoom == 0.0 {
                        img.zoom = scale * ts.x / img.orig[0].max(1) as f32;
                    }
                }
                self.zoom(d);
            }
        }
    }
}

/// (encoding, looks binary)
fn detect(head: &[u8]) -> (Enc, bool) {
    if head.starts_with(&[0xFF, 0xFE]) {
        return (Enc::Utf16Le, false);
    }
    if head.starts_with(&[0xFE, 0xFF]) {
        return (Enc::Utf16Be, false);
    }
    if head.is_empty() {
        return (Enc::Utf8, false);
    }
    let sample = &head[..head.len().min(4096)];
    let zeros_odd = sample.iter().skip(1).step_by(2).filter(|b| **b == 0).count();
    let zeros_even = sample.iter().step_by(2).filter(|b| **b == 0).count();
    let half = sample.len() / 2;
    if half > 8 && zeros_odd * 10 > half * 4 && zeros_even * 20 < half {
        return (Enc::Utf16Le, false);
    }
    if half > 8 && zeros_even * 10 > half * 4 && zeros_odd * 20 < half {
        return (Enc::Utf16Be, false);
    }
    let binary = sample.contains(&0);
    let valid_utf8 = match std::str::from_utf8(head) {
        Ok(_) => true,
        // tolerate a multi-byte character cut at the end of the sample
        Err(e) => e.error_len().is_none() && e.valid_up_to() + 4 >= head.len(),
    };
    if valid_utf8 || binary {
        (Enc::Utf8, binary)
    } else {
        (default_legacy_encoding(), false)
    }
}

fn expand_tabs(s: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() {
        if c == '\t' {
            let n = 8 - out.len() % 8;
            out.extend(std::iter::repeat_n(' ', n));
        } else if c.is_control() {
            out.push('.');
        } else {
            out.push(c);
        }
    }
    out
}

/// End of the visual line starting at `start`: (content end, next line start).
/// Lines longer than MAX_LINE bytes are broken (at a UTF-8 boundary).
fn line_end(t: &[u8], start: usize) -> (usize, usize) {
    let len = t.len();
    if start >= len {
        return (len, len);
    }
    let lim = (start + MAX_LINE).min(len);
    match memchr::memchr(b'\n', &t[start..lim]) {
        Some(i) => {
            let nl = start + i;
            let end = if nl > start && t[nl - 1] == b'\r' { nl - 1 } else { nl };
            (end, nl + 1)
        }
        None if lim >= len => (len, len),
        None => {
            let mut b = lim;
            let mut k = 0;
            while k < 3 && b > start + 1 && (t[b] & 0xC0) == 0x80 {
                b -= 1;
                k += 1;
            }
            (b, b)
        }
    }
}

/// Start of the visual line containing byte `pos`.
fn line_start_containing(t: &[u8], pos: usize) -> usize {
    let pos = pos.min(t.len());
    if pos == 0 {
        return 0;
    }
    let begin = match memchr::memrchr(b'\n', &t[..pos]) {
        Some(i) => i + 1,
        None => 0,
    };
    let mut s = begin;
    loop {
        let (_, next) = line_end(t, s);
        if next > pos || next >= t.len() || next == s {
            return s;
        }
        s = next;
    }
}

/// Files a viewer can step through with N / P: the regular files of a directory listing.
pub fn siblings_of(paths: &[PathBuf], current: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = paths.to_vec();
    if !v.iter().any(|p| p == current) {
        v.push(current.to_path_buf());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let t = b"abc\r\ndef\n\nxyz";
        assert_eq!(line_end(t, 0), (3, 5));
        assert_eq!(line_end(t, 5), (8, 9));
        assert_eq!(line_end(t, 9), (9, 10));
        assert_eq!(line_end(t, 10), (13, 13));
        assert_eq!(line_start_containing(t, 0), 0);
        assert_eq!(line_start_containing(t, 4), 0);
        assert_eq!(line_start_containing(t, 5), 5);
        assert_eq!(line_start_containing(t, 9), 9);
        assert_eq!(line_start_containing(t, 12), 10);
        assert_eq!(line_start_containing(t, 13), 10);
    }

    #[test]
    fn long_lines_break() {
        let t = vec![b'x'; MAX_LINE * 2 + 10];
        assert_eq!(line_end(&t, 0), (MAX_LINE, MAX_LINE));
        assert_eq!(line_start_containing(&t, MAX_LINE + 5), MAX_LINE);
        assert_eq!(line_start_containing(&t, t.len()), MAX_LINE * 2);
    }

    #[test]
    fn detection() {
        assert_eq!(detect(b"hello").0, Enc::Utf8);
        assert!(detect(b"MZ\x90\x00\x03\x00").1);
        assert_eq!(detect(&[0xFF, 0xFE, b'a', 0]).0, Enc::Utf16Le);
        let le: Vec<u8> = "hello world, this is text"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(detect(&le).0, Enc::Utf16Le);
    }

    #[test]
    fn tabs() {
        assert_eq!(expand_tabs("a\tb").len(), 9);
    }

    // ---------------------------------------------------------------- Viewer

    fn viewer_for(content: &[u8], name: &str) -> (tempfile::TempDir, Viewer) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(name);
        std::fs::write(&p, content).unwrap();
        let mut v = Viewer::new(1, p, vec![], 14.0, false);
        v.rows = 10;
        v.cols = 80;
        (d, v)
    }

    fn numbered_lines(n: usize) -> Vec<u8> {
        (0..n).map(|i| format!("line {i}\n")).collect::<String>().into_bytes()
    }

    fn top_line(v: &Viewer) -> String {
        let t = v.text();
        let (e, _) = line_end(t, v.top);
        String::from_utf8_lossy(&t[v.top..e]).into_owned()
    }

    #[test]
    fn opens_text_in_text_mode() {
        let (_d, v) = viewer_for(b"hello\nworld\n", "a.txt");
        assert_eq!(v.mode, Mode::Text);
        assert_eq!(v.enc, Enc::Utf8);
        assert!(v.error.is_none());
        assert_eq!(top_line(&v), "hello");
    }

    #[test]
    fn opens_binary_in_hex_and_images_in_image_mode() {
        let (_d, v) = viewer_for(b"MZ\x90\x00\x03\x00\x00\x00", "prog.exe");
        assert_eq!(v.mode, Mode::Hex);
        let (_d, mut v) = viewer_for(b"not really a png", "pic.png");
        assert_eq!(v.mode, Mode::Image);
        v.set_mode(Mode::Text);
        assert_eq!(v.mode, Mode::Text);
        assert_eq!(top_line(&v), "not really a png");
    }

    #[test]
    fn missing_file_reports_error() {
        let v = Viewer::new(1, PathBuf::from("/definitely/not/here.txt"), vec![], 14.0, false);
        assert!(v.error.is_some());
    }

    #[test]
    fn utf16_is_converted_for_text_mode() {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend("hi\nthere".encode_utf16().flat_map(|u| u.to_le_bytes()));
        let (_d, v) = viewer_for(&bytes, "u16.txt");
        assert_eq!(v.enc, Enc::Utf16Le);
        assert_eq!(v.text(), b"hi\nthere");
        assert_eq!(
            v.raw.bytes().len(),
            bytes.len(),
            "hex/binary modes still see the raw bytes"
        );
    }

    #[test]
    fn legacy_encodings_decode_lines() {
        let bytes = encoding_rs::WINDOWS_1250.encode("Příliš žluťoučký kůň").0.into_owned();
        let (_d, mut v) = viewer_for(&bytes, "cz.txt");
        assert!(v.enc.single_byte(), "invalid UTF-8 falls back to an 8-bit encoding");
        v.set_encoding(Enc::Win1250);
        assert_eq!(top_line(&v), String::from_utf8_lossy(&bytes));
        assert_eq!(v.decode(&bytes), "Příliš žluťoučký kůň");
    }

    #[test]
    fn scrolling_by_lines_pages_and_ends() {
        let (_d, mut v) = viewer_for(&numbered_lines(100), "n.txt");
        v.down(5);
        assert_eq!(top_line(&v), "line 5");
        v.end();
        assert_eq!(top_line(&v), "line 90", "End shows the last full page");
        v.down(1);
        assert_eq!(top_line(&v), "line 90", "cannot scroll past the end");
        v.up(1);
        assert_eq!(top_line(&v), "line 89");
        v.home();
        assert_eq!(top_line(&v), "line 0");
        v.up(3);
        assert_eq!(top_line(&v), "line 0");
        v.goto_fraction(0.5);
        assert!(top_line(&v).starts_with("line 4") || top_line(&v).starts_with("line 5"));
    }

    #[test]
    fn wrapped_lines_scroll_by_screen_rows() {
        let (_d, mut v) = viewer_for(b"abcdefghijklmnopqrstuvwxy\nnext\n", "w.txt");
        v.wrap = true;
        v.cols = 10;
        v.rows = 2;
        assert_eq!(v.line_rows(0), 3);
        v.down(1);
        assert_eq!((v.top, v.sub), (0, 1));
        v.down(1);
        assert_eq!((v.top, v.sub), (0, 2));
        v.down(1);
        assert_eq!((v.top, v.sub), (0, 2), "last page reached");
        v.top = 26; // "next"
        v.sub = 0;
        v.up(1);
        assert_eq!(
            (v.top, v.sub),
            (0, 2),
            "scrolling up enters the last row of the previous line"
        );
    }

    #[test]
    fn hex_mode_scrolls_by_rows() {
        let (_d, mut v) = viewer_for(&[0u8; 100], "zeros.bin");
        assert_eq!(v.mode, Mode::Hex);
        v.bpr = 16;
        v.rows = 4;
        v.end();
        assert_eq!(v.top, 48);
        v.home();
        v.down(10);
        assert_eq!(v.top, 48);
    }

    #[test]
    fn search_forward_and_backward() {
        let (_d, mut v) = viewer_for(b"foo bar foo baz foo\n", "s.txt");
        v.find_text = "foo".into();
        v.find(false);
        assert_eq!(v.last_match, Some((0, 3)));
        v.find(false);
        assert_eq!(v.last_match, Some((8, 11)));
        v.find(false);
        assert_eq!(v.last_match, Some((16, 19)));
        v.find(false);
        assert_eq!(v.last_match, Some((16, 19)), "no further match keeps the last one");
        assert!(v.status.contains("not found"));
        v.find(true);
        assert_eq!(v.last_match, Some((8, 11)));
    }

    #[test]
    fn search_case_and_hex() {
        let (_d, mut v) = viewer_for(b"foo bar\n", "s.txt");
        v.find_text = "BAR".into();
        v.find(false);
        assert_eq!(v.last_match, Some((4, 7)), "case-insensitive by default");
        v.last_match = None;
        v.find_case = true;
        v.find(false);
        assert_eq!(v.last_match, None);
        v.find_case = false;
        v.find_hex = true;
        v.find_text = "62 61 72".into();
        v.find(false);
        assert_eq!(v.last_match, Some((4, 7)));
        v.find_text = "6".into();
        v.last_match = None;
        v.find(false);
        assert!(v.status.contains("pairs"), "odd number of hex digits is rejected");
    }

    #[test]
    fn search_in_single_byte_encoding_ignores_case() {
        let bytes = encoding_rs::WINDOWS_1250.encode("Příliš žluťoučký kůň").0.into_owned();
        let (_d, mut v) = viewer_for(&bytes, "cz.txt");
        v.set_encoding(Enc::Win1250);
        v.find_text = "ŽLUŤOUČKÝ".into();
        v.find(false);
        assert_eq!(v.last_match, Some((7, 16)));
    }

    #[test]
    fn large_files_are_memory_mapped() {
        let content = numbered_lines(1_400_000);
        assert!(content.len() as u64 > SMALL_FILE);
        let (_d, mut v) = viewer_for(&content, "big.txt");
        assert!(matches!(v.raw, Data::Map(_)));
        v.end();
        assert_eq!(top_line(&v), "line 1399990");
        v.home();
        v.find_text = "line 1234567\n".into();
        v.find(false);
        let expected = String::from_utf8_lossy(&content).find("line 1234567\n").unwrap();
        assert_eq!(v.last_match.map(|m| m.0), Some(expected));
        assert_eq!(top_line(&v), "line 1234564", "match is shown with some context above");
    }

    #[test]
    fn next_and_previous_file() {
        let d = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = ["a.txt", "b.txt", "c.txt"]
            .iter()
            .map(|n| {
                let p = d.path().join(n);
                std::fs::write(&p, n).unwrap();
                p
            })
            .collect();
        let mut v = Viewer::new(1, paths[1].clone(), paths.clone(), 14.0, false);
        v.sibling(1);
        assert_eq!(v.path, paths[2]);
        assert_eq!(v.text(), b"c.txt");
        v.sibling(1);
        assert_eq!(v.path, paths[2], "no wrap-around past the last file");
        v.sibling(-2);
        assert_eq!(v.path, paths[0]);
    }

    #[test]
    fn selected_text_returns_decoded_slice() {
        let (_d, mut v) = viewer_for(b"hello world\n", "a.txt");
        v.sel_anchor = Some(6);
        v.sel_head = Some(11);
        assert_eq!(v.selection_range(), Some((6, 11)));
        assert_eq!(v.selected_text().as_deref(), Some("world"));
        v.sel_head = Some(6);
        assert_eq!(v.selected_text(), None, "empty selection is ignored");
    }

    #[test]
    fn selected_text_uses_active_encoding() {
        let bytes = encoding_rs::WINDOWS_1250.encode("Příliš žluťoučký kůň").0.into_owned();
        let (_d, mut v) = viewer_for(&bytes, "cz.txt");
        v.set_encoding(Enc::Win1250);
        v.sel_anchor = Some(7);
        v.sel_head = Some(16);
        assert_eq!(v.selected_text().as_deref(), Some("žluťoučký"));
    }

    #[test]
    fn pointer_position_maps_to_text_offset() {
        let (_d, mut v) = viewer_for(b"abcd\nefgh\n", "p.txt");
        v.wrap = false;
        v.rows = 10;
        v.cols = 80;
        let r = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(800.0, 200.0));
        assert_eq!(
            v.text_offset_from_pos(Pos2::new(2.2, 0.1), r, 1.0, 1.0),
            Some(2),
            "first row uses horizontal position"
        );
        assert_eq!(
            v.text_offset_from_pos(Pos2::new(1.0, 1.1), r, 1.0, 1.0),
            Some(6),
            "second row maps after newline"
        );
    }

    #[test]
    fn status_line_describes_mode() {
        let (_d, v) = viewer_for(b"abc\n", "a.txt");
        let s = v.status_text();
        assert!(s.contains("Text") && s.contains("UTF-8"), "{s}");
    }
}
