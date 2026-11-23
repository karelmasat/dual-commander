//! Small helpers: formatting, wildcard masks, natural sorting, launching programs.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

/// "1234567" -> "1,234,567"
pub fn format_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Compact size like Total Commander's status bar: "512 b", "12 k", "3.4 M", "1.20 G".
pub fn format_size_short(n: u64) -> String {
    const K: f64 = 1024.0;
    let f = n as f64;
    if n < 1024 {
        format!("{n} b")
    } else if f < K * K {
        format!("{:.0} k", (f / K).ceil())
    } else if f < K * K * K {
        format!("{:.1} M", f / (K * K))
    } else if f < K * K * K * K {
        format!("{:.2} G", f / (K * K * K))
    } else {
        format!("{:.2} T", f / (K * K * K * K))
    }
}

pub fn format_size(n: u64, dynamic: bool) -> String {
    if dynamic {
        format_size_short(n)
    } else {
        format_thousands(n)
    }
}

pub fn format_time(t: Option<SystemTime>, fmt: &str) -> String {
    match t {
        Some(t) => {
            let dt: chrono::DateTime<chrono::Local> = t.into();
            dt.format(fmt).to_string()
        }
        None => String::new(),
    }
}

/// Split "archive.tar.gz" into ("archive.tar", "gz"). Dot-files without another dot
/// (".bashrc") have no extension, like in Total Commander.
/// Shorten `text` from the front to "…tail" so that `width(result) <= max`, keeping
/// the end visible (for paths, the end is the interesting part). Returns `text`
/// unchanged if it already fits, and just "…" if not even one character fits.
pub fn elide_start(text: &str, max: f32, mut width: impl FnMut(&str) -> f32) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
    // Binary search for the fewest dropped characters that make "…" + rest fit.
    let (mut lo, mut hi) = (0, starts.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if width(&format!("…{}", &text[starts[mid]..])) <= max {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    match starts.get(lo) {
        Some(&i) => format!("…{}", &text[i..]),
        None => "…".to_string(),
    }
}

pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(0) | None => (name, ""),
        Some(i) if i == name.len() - 1 => (name, ""),
        Some(i) => (&name[..i], &name[i + 1..]),
    }
}

pub fn ext_lower(name: &str) -> String {
    split_ext(name).1.to_lowercase()
}

/// Case-insensitive wildcard match supporting `*` and `?`.
/// `*.*` matches every name (also names without extension), like on Windows.
pub fn wildcard_match(pattern: &str, name: &str) -> bool {
    if pattern == "*" || pattern == "*.*" {
        return true;
    }
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    // Iterative matcher with single backtrack point (classic glob algorithm).
    let (mut pi, mut ni) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    // "name.*" should also match "name" (no extension)
    if pi + 2 == p.len() && p[pi] == '.' && p[pi + 1] == '*' {
        return true;
    }
    pi == p.len()
}

/// Total Commander style mask list: `*.txt *.doc;*.rs | *.bak` (after `|` are exclusions).
/// A mask without wildcards and without a dot is treated as `*mask*`.
pub fn match_masks(masks: &str, name: &str) -> bool {
    let (inc, exc) = match masks.split_once('|') {
        Some((a, b)) => (a, b),
        None => (masks, ""),
    };
    let split = |s: &str| -> Vec<String> {
        s.split([';', ' ', ','])
            .map(|m| m.trim())
            .filter(|m| !m.is_empty())
            .map(|m| {
                if m.contains(['*', '?']) || m.contains('.') {
                    m.to_string()
                } else {
                    format!("*{m}*")
                }
            })
            .collect()
    };
    let inc = split(inc);
    let exc = split(exc);
    let included = inc.is_empty() || inc.iter().any(|m| wildcard_match(m, name));
    included && !exc.iter().any(|m| wildcard_match(m, name))
}

/// Case-insensitive "natural" comparison: "file2" < "file10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let mut na = String::new();
                    while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                        na.push(c);
                        ai.next();
                    }
                    let mut nb = String::new();
                    while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                        nb.push(c);
                        bi.next();
                    }
                    let ta = na.trim_start_matches('0');
                    let tb = nb.trim_start_matches('0');
                    let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                    if ord != Ordering::Equal {
                        return ord;
                    }
                } else {
                    let la = ca.to_lowercase().next().unwrap_or(ca);
                    let lb = cb.to_lowercase().next().unwrap_or(cb);
                    if la != lb {
                        return la.cmp(&lb);
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

/// Quote a path/name for the command line if needed.
pub fn quote_arg(s: &str) -> String {
    if s.is_empty() || s.contains([' ', '\t', '&', '(', ')', '\'', ';', '$', '|']) {
        if cfg!(windows) {
            format!("\"{s}\"")
        } else {
            format!("'{}'", s.replace('\'', "'\\''"))
        }
    } else {
        s.to_string()
    }
}

/// Very small shell-like splitter: whitespace separated, "double" and 'single' quotes.
pub fn split_command(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in cmd.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                has = true;
            }
            None if c.is_whitespace() => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            None => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }))
}

/// Expand `~` and make a path absolute relative to `base`.
pub fn resolve_path(base: &Path, input: &str) -> PathBuf {
    let input = input.trim();
    let p = if input == "~" {
        home_dir()
    } else if let Some(rest) = input.strip_prefix("~/").or_else(|| input.strip_prefix("~\\")) {
        home_dir().join(rest)
    } else {
        PathBuf::from(input)
    };
    let p = if p.is_absolute() || (cfg!(windows) && input.len() >= 2 && input.as_bytes()[1] == b':') {
        p
    } else {
        base.join(p)
    };
    normalize(&p)
}

/// Lexically remove `.` and `..` components.
pub fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    // "C:" -> "C:\"
    #[cfg(windows)]
    {
        let s = out.to_string_lossy().to_string();
        if s.len() == 2 && s.ends_with(':') {
            out = PathBuf::from(format!("{s}\\"));
        }
    }
    out
}

pub fn file_name_string(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// Spawn a process detached from us (output discarded).
pub fn spawn_detached(program: &str, args: &[String], cwd: &Path) -> std::io::Result<()> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().map(|_| ())
}

/// Run a command line through the system shell in `cwd`.
/// `keep_open` runs it inside a terminal window that stays open afterwards
/// (Total Commander's Shift+Enter).
pub fn run_shell(cmdline: &str, cwd: &Path, keep_open: bool, terminal: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        let _ = terminal;
        let mut cmd = Command::new("cmd");
        cmd.arg(if keep_open { "/K" } else { "/C" })
            .raw_arg(cmdline)
            .current_dir(cwd)
            .creation_flags(CREATE_NEW_CONSOLE);
        cmd.spawn().map(|_| ())
    }
    #[cfg(not(windows))]
    {
        if keep_open {
            let script = format!("{cmdline}; echo; printf 'Press Enter to close...'; read _dc_dummy");
            open_terminal(cwd, Some(&script), terminal)
        } else {
            spawn_detached("sh", &["-c".to_string(), cmdline.to_string()], cwd)
        }
    }
}

/// Open a terminal emulator in `cwd`, optionally running a shell script in it.
pub fn open_terminal(cwd: &Path, script: Option<&str>, terminal: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        let term = if terminal.trim().is_empty() {
            "cmd"
        } else {
            terminal.trim()
        };
        let mut cmd = Command::new(term);
        if let Some(s) = script {
            cmd.arg("/K").raw_arg(s);
        }
        cmd.current_dir(cwd).creation_flags(CREATE_NEW_CONSOLE);
        cmd.spawn().map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        let _ = terminal;
        let cd = format!("cd {}", quote_arg(&cwd.to_string_lossy()));
        let inner = match script {
            Some(s) => format!("{cd}; {s}"),
            None => cd,
        };
        // Escape for an AppleScript string literal.
        let inner = inner.replace('\\', "\\\\").replace('"', "\\\"");
        let apple = format!("tell application \"Terminal\"\n activate\n do script \"{inner}\"\nend tell");
        spawn_detached("osascript", &["-e".to_string(), apple], cwd)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut candidates: Vec<String> = Vec::new();
        if !terminal.trim().is_empty() {
            candidates.push(terminal.trim().to_string());
        }
        if let Ok(t) = std::env::var("TERMINAL") {
            candidates.push(t);
        }
        for t in [
            "x-terminal-emulator",
            "gnome-terminal",
            "ptyxis",
            "konsole",
            "xfce4-terminal",
            "mate-terminal",
            "tilix",
            "kitty",
            "alacritty",
            "wezterm",
            "foot",
            "xterm",
        ] {
            candidates.push(t.to_string());
        }
        let mut last_err = std::io::Error::new(std::io::ErrorKind::NotFound, "no terminal emulator found");
        for t in candidates {
            let mut parts = split_command(&t);
            if parts.is_empty() {
                continue;
            }
            let prog = parts.remove(0);
            if which(&prog).is_none() {
                continue;
            }
            let mut args = parts;
            if let Some(s) = script {
                let base = Path::new(&prog)
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                if base == "gnome-terminal" || base == "ptyxis" || base == "tilix" {
                    args.push("--".into());
                } else if base == "wezterm" {
                    args.push("start".into());
                    args.push("--".into());
                } else if base == "kitty" || base == "foot" {
                    // these take the command directly
                } else {
                    args.push("-e".into());
                }
                args.push("sh".into());
                args.push("-c".into());
                args.push(s.to_string());
            }
            match spawn_detached(&prog, &args, cwd) {
                Ok(()) => return Ok(()),
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }
}

/// Look up an executable in PATH.
pub fn which(prog: &str) -> Option<PathBuf> {
    let p = Path::new(prog);
    if p.is_absolute() {
        return p.exists().then(|| p.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(prog);
        if cand.is_file() {
            return Some(cand);
        }
        #[cfg(windows)]
        for ext in ["exe", "cmd", "bat", "com"] {
            let c = dir.join(format!("{prog}.{ext}"));
            if c.is_file() {
                return Some(c);
            }
        }
    }
    None
}

/// Best guess for a GUI text editor on this system.
pub fn default_editor() -> String {
    #[cfg(windows)]
    {
        "notepad.exe".to_string()
    }
    #[cfg(target_os = "macos")]
    {
        "open -t".to_string()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for e in [
            "gnome-text-editor",
            "gedit",
            "kate",
            "kwrite",
            "mousepad",
            "xed",
            "pluma",
            "featherpad",
            "code",
            "zed",
        ] {
            if which(e).is_some() {
                return e.to_string();
            }
        }
        "xdg-open".to_string()
    }
}

/// Open a file with an editor command line ("program --args"), path appended as last argument.
pub fn open_in_editor(editor: &str, file: &Path, in_terminal: bool, terminal: &str) -> std::io::Result<()> {
    let cwd = file.parent().map(Path::to_path_buf).unwrap_or_else(home_dir);
    let editor = if editor.trim().is_empty() {
        default_editor()
    } else {
        editor.to_string()
    };
    if in_terminal {
        let script = format!("{} {}", editor, quote_arg(&file.to_string_lossy()));
        return open_terminal(&cwd, Some(&script), terminal);
    }
    let mut parts = split_command(&editor);
    if parts.is_empty() {
        return Err(std::io::Error::other("no editor configured"));
    }
    let prog = parts.remove(0);
    parts.push(file.to_string_lossy().into_owned());
    spawn_detached(&prog, &parts, &cwd)
}

/// Open a file with the desktop's default application, or run it if it is a program.
pub fn launch(path: &Path) -> std::io::Result<()> {
    let cwd = path.parent().map(Path::to_path_buf).unwrap_or_else(home_dir);
    #[cfg(unix)]
    {
        if is_native_executable(path) {
            return spawn_detached(&path.to_string_lossy(), &[], &cwd);
        }
    }
    let _ = &cwd;
    open::that_detached(path)
}

/// Unix: file has an exec bit and is an ELF/Mach-O binary or a `#!` script.
#[cfg(unix)]
pub fn is_native_executable(path: &Path) -> bool {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    let Ok(md) = std::fs::metadata(path) else { return false };
    if !md.is_file() || md.permissions().mode() & 0o111 == 0 {
        return false;
    }
    let mut buf = [0u8; 4];
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    if f.read_exact(&mut buf).is_err() {
        return false;
    }
    &buf == b"\x7fELF" || buf[..2] == *b"#!" || buf == [0xcf, 0xfa, 0xed, 0xfe] || buf == [0xca, 0xfe, 0xba, 0xbe]
}

pub fn is_archive_name(name: &str) -> bool {
    matches!(
        ext_lower(name).as_str(),
        "zip" | "jar" | "apk" | "epub" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "cbz" | "whl" | "nupkg" | "vsix"
    )
}

pub fn is_image_name(name: &str) -> bool {
    matches!(
        ext_lower(name).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico" | "tif" | "tiff"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elide_start_keeps_the_end() {
        let w = |s: &str| s.chars().count() as f32; // one unit per character
        assert_eq!(elide_start("/home/user", 20.0, w), "/home/user");
        assert_eq!(elide_start("/home/user/projects/app", 10.0, w), "…jects/app");
        assert_eq!(w(&elide_start("/home/user/projects/app", 10.0, w)), 10.0);
        assert_eq!(elide_start("/äöü/ščř/日本", 5.0, w), "…ř/日本");
        assert_eq!(elide_start("abc", 0.5, w), "…");
        assert_eq!(elide_start("", 0.0, w), "");
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match("*.txt", "Readme.TXT"));
        assert!(wildcard_match("*.*", "Makefile"));
        assert!(wildcard_match("a?c", "abc"));
        assert!(!wildcard_match("a?c", "abbc"));
        assert!(wildcard_match("*b*", "abc"));
        assert!(wildcard_match("Makefile.*", "Makefile"));
        assert!(!wildcard_match("*.rs", "main.rsx"));
    }

    #[test]
    fn masks() {
        assert!(match_masks("*.txt *.rs", "main.rs"));
        assert!(match_masks("*.txt;*.rs", "a.txt"));
        assert!(!match_masks("*.* | *.bak", "x.bak"));
        assert!(match_masks("*.* | *.bak", "x.txt"));
        assert!(match_masks("read", "README.md"));
    }

    #[test]
    fn natural() {
        assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
        assert_eq!(natural_cmp("File", "file"), Ordering::Less);
        assert_eq!(natural_cmp("abc", "ABD"), Ordering::Less);
    }

    #[test]
    fn ext() {
        assert_eq!(split_ext("a.tar.gz"), ("a.tar", "gz"));
        assert_eq!(split_ext(".bashrc"), (".bashrc", ""));
        assert_eq!(split_ext("noext"), ("noext", ""));
    }

    #[test]
    fn sizes() {
        assert_eq!(format_thousands(1234567), "1,234,567");
        assert_eq!(format_thousands(12), "12");
        assert_eq!(format_size_short(100), "100 b");
    }

    #[test]
    fn split_cmd() {
        assert_eq!(split_command("open -t 'a b'"), vec!["open", "-t", "a b"]);
        assert_eq!(split_command("\"\""), vec![""]);
    }

    #[test]
    fn normalize_paths() {
        #[cfg(unix)]
        {
            assert_eq!(resolve_path(Path::new("/a/b"), ".."), PathBuf::from("/a"));
            assert_eq!(resolve_path(Path::new("/a/b"), "c/../d"), PathBuf::from("/a/b/d"));
            assert_eq!(resolve_path(Path::new("/a/b"), "/x"), PathBuf::from("/x"));
        }
    }
}
