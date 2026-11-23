//! Multi-Rename tool (Ctrl+M) with Total Commander style placeholders:
//! `[N]` name, `[N2-5]` chars 2..5, `[N3]` 3rd char, `[N2-]` from 2nd char,
//! `[E]` extension, `[C]` counter, `[P]` parent dir, `[G]` grandparent dir,
//! `[Y] [M] [D] [h] [m] [s]` file date/time, `[U] [L] [F] [n]` case of the following text.

use crate::util;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CaseMode {
    Unchanged,
    Lower,
    Upper,
    FirstUpper,
    Title,
}

impl CaseMode {
    pub const ALL: [CaseMode; 5] = [
        CaseMode::Unchanged,
        CaseMode::Lower,
        CaseMode::Upper,
        CaseMode::FirstUpper,
        CaseMode::Title,
    ];
    pub fn label(self) -> &'static str {
        match self {
            CaseMode::Unchanged => "Unchanged",
            CaseMode::Lower => "lowercase",
            CaseMode::Upper => "UPPERCASE",
            CaseMode::FirstUpper => "First letter uppercase",
            CaseMode::Title => "First Of Each Word Uppercase",
        }
    }
}

pub struct MultiRename {
    pub dir: PathBuf,
    pub files: Vec<PathBuf>,
    pub mask: String,
    pub ext_mask: String,
    pub search: String,
    pub replace: String,
    pub regex: bool,
    pub case: CaseMode,
    pub counter_start: i64,
    pub counter_step: i64,
    pub counter_digits: usize,
    pub preview: Vec<(String, String)>,
    pub error: Option<String>,
    pub message: Option<String>,
    /// Last executed renames (new path, old path) for Undo.
    pub undo: Vec<(PathBuf, PathBuf)>,
    dirty: bool,
}

impl MultiRename {
    pub fn new(dir: PathBuf, files: Vec<PathBuf>) -> Self {
        let mut m = MultiRename {
            dir,
            files,
            mask: "[N]".into(),
            ext_mask: "[E]".into(),
            search: String::new(),
            replace: String::new(),
            regex: false,
            case: CaseMode::Unchanged,
            counter_start: 1,
            counter_step: 1,
            counter_digits: 1,
            preview: Vec::new(),
            error: None,
            message: None,
            undo: Vec::new(),
            dirty: true,
        };
        m.update_preview();
        m
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn update_preview(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.error = None;
        let re = if self.regex && !self.search.is_empty() {
            match regex::Regex::new(&self.search) {
                Ok(r) => Some(r),
                Err(e) => {
                    self.error = Some(format!("Regular expression: {e}"));
                    None
                }
            }
        } else {
            None
        };
        let mut out = Vec::with_capacity(self.files.len());
        for (i, f) in self.files.iter().enumerate() {
            let old = util::file_name_string(f);
            let counter = self.counter_start + self.counter_step * i as i64;
            let new = self.new_name(f, &old, counter, re.as_ref());
            out.push((old, new));
        }
        self.preview = out;
    }

    fn new_name(&self, path: &Path, old: &str, counter: i64, re: Option<&regex::Regex>) -> String {
        let is_dir = path.is_dir();
        let (stem, ext) = if is_dir { (old, "") } else { util::split_ext(old) };
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let ctx = MaskCtx {
            stem,
            ext,
            counter,
            digits: self.counter_digits,
            path,
            mtime,
        };
        let name = apply_mask(&self.mask, &ctx);
        let ext_new = apply_mask(&self.ext_mask, &ctx);
        let mut full = if ext_new.is_empty() {
            name
        } else {
            format!("{name}.{ext_new}")
        };
        if !self.search.is_empty() {
            full = match re {
                Some(r) => r.replace_all(&full, self.replace.as_str()).into_owned(),
                None if !self.regex => full.replace(&self.search, &self.replace),
                None => full,
            };
        }
        let (s, e) = if is_dir {
            (full.as_str(), "")
        } else {
            util::split_ext(&full)
        };
        let s = apply_case(s, self.case);
        let e = match self.case {
            CaseMode::Upper => e.to_uppercase(),
            CaseMode::Lower | CaseMode::FirstUpper | CaseMode::Title => e.to_lowercase(),
            CaseMode::Unchanged => e.to_string(),
        };
        if e.is_empty() {
            s
        } else {
            format!("{s}.{e}")
        }
    }

    /// Execute the renames. Two phases (via temporary names) so that swaps and
    /// chains like a->b, b->c work.
    pub fn execute(&mut self) {
        self.dirty = true;
        self.update_preview();
        if self.error.is_some() {
            return;
        }
        let mut errors = Vec::new();
        let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (f, (old, new)) in self.files.iter().zip(self.preview.iter()) {
            if old == new {
                continue;
            }
            if new.is_empty()
                || new.contains(['/', '\0'])
                || (cfg!(windows) && new.contains(['\\', ':', '*', '?', '"', '<', '>', '|']))
            {
                errors.push(format!("Invalid name: {new}"));
                continue;
            }
            let target = f.with_file_name(new);
            if !seen.insert(target.clone()) {
                errors.push(format!("Duplicate target name: {new}"));
                continue;
            }
            plan.push((f.clone(), target));
        }
        let sources: std::collections::HashSet<PathBuf> = plan.iter().map(|p| p.0.clone()).collect();
        // Phase 1: move to temporary names
        let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new(); // (orig, tmp, target)
        for (i, (src, dst)) in plan.into_iter().enumerate() {
            // Case-only renames on case-insensitive file systems point to the same file.
            let same_file = src.to_string_lossy().to_lowercase() == dst.to_string_lossy().to_lowercase();
            if dst.exists() && !sources.contains(&dst) && !same_file {
                errors.push(format!("Target exists: {}", dst.display()));
                continue;
            }
            let tmp = src.with_file_name(format!(".dc-rename-{}-{i}.tmp", std::process::id()));
            match std::fs::rename(&src, &tmp) {
                Ok(()) => staged.push((src, tmp, dst)),
                Err(e) => errors.push(format!("{}: {e}", src.display())),
            }
        }
        // Phase 2: to the final names
        let mut done = Vec::new();
        for (orig, tmp, dst) in staged {
            if dst.exists() {
                errors.push(format!("Target exists: {}", dst.display()));
                let _ = std::fs::rename(&tmp, &orig);
                continue;
            }
            match std::fs::rename(&tmp, &dst) {
                Ok(()) => done.push((dst, orig)),
                Err(e) => {
                    errors.push(format!("{}: {e}", dst.display()));
                    let _ = std::fs::rename(&tmp, &orig);
                }
            }
        }
        // Update our file list to the new names
        for (new, old) in &done {
            if let Some(f) = self.files.iter_mut().find(|f| *f == old) {
                *f = new.clone();
            }
        }
        self.message = Some(if errors.is_empty() {
            format!("{} file(s) renamed.", done.len())
        } else {
            format!(
                "{} file(s) renamed, {} error(s):\n{}",
                done.len(),
                errors.len(),
                errors.join("\n")
            )
        });
        self.undo = done;
        self.dirty = true;
        self.update_preview();
    }

    pub fn undo_last(&mut self) {
        let mut errors = Vec::new();
        let mut n = 0;
        for (new, old) in std::mem::take(&mut self.undo).into_iter().rev() {
            match std::fs::rename(&new, &old) {
                Ok(()) => {
                    n += 1;
                    if let Some(f) = self.files.iter_mut().find(|f| **f == new) {
                        *f = old.clone();
                    }
                }
                Err(e) => errors.push(format!("{}: {e}", new.display())),
            }
        }
        self.message = Some(if errors.is_empty() {
            format!("{n} rename(s) undone.")
        } else {
            errors.join("\n")
        });
        self.dirty = true;
        self.update_preview();
    }
}

struct MaskCtx<'a> {
    stem: &'a str,
    ext: &'a str,
    counter: i64,
    digits: usize,
    path: &'a Path,
    mtime: Option<SystemTime>,
}

fn char_range(s: &str, spec: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let parse = |x: &str| x.trim().parse::<usize>().ok();
    let (a, b) = if let Some((x, y)) = spec.split_once('-') {
        let a = parse(x).unwrap_or(1).max(1);
        let b = if y.trim().is_empty() { n } else { parse(y).unwrap_or(n) };
        (a, b)
    } else if let Some((x, len)) = spec.split_once(',') {
        let a = parse(x).unwrap_or(1).max(1);
        (a, a + parse(len).unwrap_or(0).saturating_sub(1))
    } else {
        let a = parse(spec).unwrap_or(1).max(1);
        (a, a)
    };
    if a > n || b < a {
        return String::new();
    }
    chars[a - 1..b.min(n)].iter().collect()
}

fn apply_mask(mask: &str, c: &MaskCtx) -> String {
    use chrono::{Datelike, Timelike};
    let dt: Option<chrono::DateTime<chrono::Local>> = c.mtime.map(Into::into);
    let mut out = String::new();
    let mut case_mode: Option<char> = None;
    let push = |out: &mut String, s: &str, mode: Option<char>| match mode {
        Some('U') => out.push_str(&s.to_uppercase()),
        Some('L') => out.push_str(&s.to_lowercase()),
        Some('F') => out.push_str(&apply_case(s, CaseMode::FirstUpper)),
        _ => out.push_str(s),
    };
    let mut rest = mask;
    while let Some(i) = rest.find('[') {
        push(&mut out, &rest[..i], case_mode);
        let after = &rest[i + 1..];
        let Some(j) = after.find(']') else {
            push(&mut out, &rest[i..], case_mode);
            rest = "";
            break;
        };
        let tok = &after[..j];
        rest = &after[j + 1..];
        let (kind, spec) = tok.split_at(tok.chars().next().map(|c| c.len_utf8()).unwrap_or(0));
        let val: Option<String> = match kind {
            "N" if spec.is_empty() => Some(c.stem.to_string()),
            "N" => Some(char_range(c.stem, spec)),
            "E" if spec.is_empty() => Some(c.ext.to_string()),
            "E" => Some(char_range(c.ext, spec)),
            "C" => {
                let digits = spec.parse::<usize>().unwrap_or(c.digits);
                Some(format!("{:0width$}", c.counter, width = digits))
            }
            "P" => Some(c.path.parent().map(util::file_name_string).unwrap_or_default()),
            "G" => Some(
                c.path
                    .parent()
                    .and_then(|p| p.parent())
                    .map(util::file_name_string)
                    .unwrap_or_default(),
            ),
            "Y" => dt.map(|d| format!("{:04}", d.year())),
            "M" => dt.map(|d| format!("{:02}", d.month())),
            "D" => dt.map(|d| format!("{:02}", d.day())),
            "h" => dt.map(|d| format!("{:02}", d.hour())),
            "m" => dt.map(|d| format!("{:02}", d.minute())),
            "s" => dt.map(|d| format!("{:02}", d.second())),
            "U" | "L" | "F" if spec.is_empty() => {
                case_mode = kind.chars().next();
                Some(String::new())
            }
            "n" if spec.is_empty() => {
                case_mode = None;
                Some(String::new())
            }
            _ => None,
        };
        match val {
            Some(v) => push(&mut out, &v, case_mode),
            None => push(&mut out, &format!("[{tok}]"), case_mode),
        }
    }
    push(&mut out, rest, case_mode);
    out
}

fn apply_case(s: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Unchanged => s.to_string(),
        CaseMode::Lower => s.to_lowercase(),
        CaseMode::Upper => s.to_uppercase(),
        CaseMode::FirstUpper => {
            let lower = s.to_lowercase();
            let mut c = lower.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect(),
                None => String::new(),
            }
        }
        CaseMode::Title => {
            let mut out = String::with_capacity(s.len());
            let mut start = true;
            for ch in s.chars() {
                if start && ch.is_alphanumeric() {
                    out.extend(ch.to_uppercase());
                    start = false;
                } else {
                    out.extend(ch.to_lowercase());
                }
                if ch.is_whitespace() || ch == '_' || ch == '-' || ch == '.' {
                    start = true;
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx<'a>(stem: &'a str, ext: &'a str, p: &'a Path) -> MaskCtx<'a> {
        MaskCtx {
            stem,
            ext,
            counter: 7,
            digits: 3,
            path: p,
            mtime: None,
        }
    }

    #[test]
    fn masks() {
        let p = Path::new("/a/b/photo.jpg");
        assert_eq!(apply_mask("[N]", &ctx("photo", "jpg", p)), "photo");
        assert_eq!(apply_mask("[N2-4]", &ctx("photo", "jpg", p)), "hot");
        assert_eq!(apply_mask("[N1]", &ctx("photo", "jpg", p)), "p");
        assert_eq!(apply_mask("[N3-]", &ctx("photo", "jpg", p)), "oto");
        assert_eq!(apply_mask("img_[C]", &ctx("photo", "jpg", p)), "img_007");
        assert_eq!(apply_mask("[P]-[N]", &ctx("photo", "jpg", p)), "b-photo");
        assert_eq!(apply_mask("[U][N]", &ctx("photo", "jpg", p)), "PHOTO");
        assert_eq!(apply_mask("[X]", &ctx("photo", "jpg", p)), "[X]");
        assert_eq!(apply_mask("[E]", &ctx("photo", "jpg", p)), "jpg");
    }

    #[test]
    fn cases() {
        assert_eq!(apply_case("hello WORLD", CaseMode::FirstUpper), "Hello world");
        assert_eq!(apply_case("hello world", CaseMode::Title), "Hello World");
    }
}
