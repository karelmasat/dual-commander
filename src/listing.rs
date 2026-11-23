//! What a panel shows: a real directory, the inside of a zip archive, or a
//! flat list of files (search results / branch view).

use crate::config::SortMode;
use crate::util;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub enum Location {
    /// A directory in the file system.
    Fs(PathBuf),
    /// Inside a zip archive. `inner` uses `/` separators, no leading/trailing slash; "" = root.
    Archive { archive: PathBuf, inner: String },
    /// Flat list of files ("Feed to listbox" from search, Ctrl+B branch view).
    List {
        title: String,
        base: PathBuf,
        items: Arc<Vec<PathBuf>>,
    },
}

impl Location {
    pub fn display(&self) -> String {
        match self {
            Location::Fs(p) => p.to_string_lossy().into_owned(),
            Location::Archive { archive, inner } => {
                let sep = std::path::MAIN_SEPARATOR;
                if inner.is_empty() {
                    format!("{}{sep}", archive.to_string_lossy())
                } else {
                    format!(
                        "{}{sep}{}",
                        archive.to_string_lossy(),
                        inner.replace('/', &sep.to_string())
                    )
                }
            }
            Location::List { title, .. } => title.clone(),
        }
    }

    /// The nearest real directory (for the command line, new files, etc.).
    pub fn fs_dir(&self) -> PathBuf {
        match self {
            Location::Fs(p) => p.clone(),
            Location::Archive { archive, .. } => archive.parent().map(Path::to_path_buf).unwrap_or_else(util::home_dir),
            Location::List { base, .. } => base.clone(),
        }
    }

    pub fn as_fs(&self) -> Option<&Path> {
        match self {
            Location::Fs(p) => Some(p),
            _ => None,
        }
    }

    pub fn is_fs(&self) -> bool {
        matches!(self, Location::Fs(_))
    }

    pub fn same_as(&self, other: &Location) -> bool {
        match (self, other) {
            (Location::Fs(a), Location::Fs(b)) => a == b,
            (Location::Archive { archive: a, inner: i }, Location::Archive { archive: b, inner: j }) => {
                a == b && i == j
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    /// Name shown in the panel (relative path for list locations).
    pub name: String,
    /// Full path in the file system (for archive entries: the archive file itself).
    pub path: PathBuf,
    /// Path inside the archive (archive locations only).
    pub inner: Option<String>,
    pub is_dir: bool,
    pub is_up: bool,
    pub is_link: bool,
    pub size: u64,
    /// Directory size computed with Space / Ctrl+L.
    pub dir_size: Option<u64>,
    pub mtime: Option<SystemTime>,
    pub attrs: String,
    pub hidden: bool,
    pub exec: bool,
    pub selected: bool,
}

impl Entry {
    pub fn up(path: PathBuf) -> Self {
        Entry {
            name: "..".into(),
            path,
            inner: None,
            is_dir: true,
            is_up: true,
            is_link: false,
            size: 0,
            dir_size: None,
            mtime: None,
            attrs: String::new(),
            hidden: false,
            exec: false,
            selected: false,
        }
    }

    pub fn ext(&self) -> &str {
        if self.is_dir {
            ""
        } else {
            util::split_ext(&self.name).1
        }
    }

    /// Name without extension for files (full view shows ext in a separate column).
    pub fn stem(&self) -> &str {
        if self.is_dir {
            &self.name
        } else {
            util::split_ext(&self.name).0
        }
    }

    pub fn total_size(&self) -> u64 {
        if self.is_dir {
            self.dir_size.unwrap_or(0)
        } else {
            self.size
        }
    }

    pub fn from_path(path: &Path, display_name: String) -> Option<Entry> {
        let lmd = fs::symlink_metadata(path).ok()?;
        let is_link = lmd.file_type().is_symlink();
        let md = if is_link {
            fs::metadata(path).unwrap_or(lmd)
        } else {
            lmd
        };
        let name_only = util::file_name_string(path);
        Some(Entry {
            hidden: is_hidden(&name_only, &md),
            exec: is_exec(&name_only, &md),
            attrs: attr_string(&md),
            name: display_name,
            path: path.to_path_buf(),
            inner: None,
            is_dir: md.is_dir(),
            is_up: false,
            is_link,
            size: if md.is_dir() { 0 } else { md.len() },
            dir_size: None,
            mtime: md.modified().ok(),
            selected: false,
        })
    }
}

#[cfg(unix)]
fn is_hidden(name: &str, _md: &fs::Metadata) -> bool {
    name.starts_with('.')
}

#[cfg(windows)]
fn is_hidden(_name: &str, md: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    md.file_attributes() & (HIDDEN | SYSTEM) != 0
}

#[cfg(unix)]
fn is_exec(_name: &str, md: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    md.is_file() && md.permissions().mode() & 0o111 != 0
}

#[cfg(windows)]
fn is_exec(name: &str, md: &fs::Metadata) -> bool {
    md.is_file()
        && matches!(
            util::ext_lower(name).as_str(),
            "exe" | "com" | "bat" | "cmd" | "msi" | "ps1"
        )
}

#[cfg(unix)]
pub fn attr_string(md: &fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;
    let mode = md.permissions().mode();
    let mut s = String::with_capacity(9);
    for (i, c) in ['r', 'w', 'x', 'r', 'w', 'x', 'r', 'w', 'x'].iter().enumerate() {
        let bit = 1 << (8 - i);
        s.push(if mode & bit != 0 { *c } else { '-' });
    }
    s
}

#[cfg(windows)]
pub fn attr_string(md: &fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    let a = md.file_attributes();
    let mut s = String::with_capacity(4);
    s.push(if a & 0x1 != 0 { 'r' } else { '-' });
    s.push(if a & 0x20 != 0 { 'a' } else { '-' });
    s.push(if a & 0x2 != 0 { 'h' } else { '-' });
    s.push(if a & 0x4 != 0 { 's' } else { '-' });
    s
}

/// Read a directory. Entries that vanish while reading are skipped.
pub fn read_dir(path: &Path) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for de in fs::read_dir(path)? {
        let Ok(de) = de else { continue };
        let name = de.file_name().to_string_lossy().into_owned();
        let full = de.path();
        let Ok(ft) = de.file_type() else { continue };
        let is_link = ft.is_symlink();
        let md = if is_link {
            match fs::metadata(&full) {
                Ok(m) => m,
                Err(_) => match de.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                },
            }
        } else {
            match de.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            }
        };
        out.push(Entry {
            hidden: is_hidden(&name, &md),
            exec: is_exec(&name, &md),
            attrs: attr_string(&md),
            is_dir: md.is_dir(),
            size: if md.is_dir() { 0 } else { md.len() },
            mtime: md.modified().ok(),
            name,
            path: full,
            inner: None,
            is_up: false,
            is_link,
            dir_size: None,
            selected: false,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Zip archives

#[derive(Clone, Debug)]
pub struct ArchiveItem {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: Option<SystemTime>,
    pub mode: Option<u32>,
}

#[derive(Debug)]
pub struct ArchiveIndex {
    pub archive: PathBuf,
    pub stamp: Option<SystemTime>,
    pub items: Vec<ArchiveItem>,
}

pub fn zip_time(dt: Option<zip::DateTime>) -> Option<SystemTime> {
    use chrono::TimeZone;
    let dt = dt?;
    let nd = chrono::NaiveDate::from_ymd_opt(dt.year() as i32, dt.month() as u32, dt.day() as u32)?.and_hms_opt(
        dt.hour() as u32,
        dt.minute() as u32,
        dt.second().min(59) as u32,
    )?;
    let local = chrono::Local.from_local_datetime(&nd).earliest()?;
    Some(local.into())
}

pub fn read_archive_index(archive: &Path) -> Result<ArchiveIndex, String> {
    let f = fs::File::open(archive).map_err(|e| e.to_string())?;
    let stamp = f.metadata().ok().and_then(|m| m.modified().ok());
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
    let mut items = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let Ok(file) = zip.by_index(i) else { continue };
        let Ok(name) = file.name() else { continue };
        let name = name.replace('\\', "/");
        let path = name.trim_matches('/').to_string();
        if path.is_empty() || path.split('/').any(|c| c == "..") {
            continue;
        }
        items.push(ArchiveItem {
            is_dir: file.is_dir(),
            size: file.size(),
            mtime: zip_time(file.last_modified()),
            mode: file.unix_mode(),
            path,
        });
    }
    Ok(ArchiveIndex {
        archive: archive.to_path_buf(),
        stamp,
        items,
    })
}

/// Children of `inner` inside the archive (directories are synthesized when
/// only their files are stored).
pub fn archive_children(index: &ArchiveIndex, inner: &str) -> Vec<Entry> {
    let prefix = if inner.is_empty() {
        String::new()
    } else {
        format!("{inner}/")
    };
    let mut map: BTreeMap<String, Entry> = BTreeMap::new();
    for it in &index.items {
        let Some(rest) = it.path.strip_prefix(&prefix) else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        let (first, deeper) = match rest.split_once('/') {
            Some((a, _)) => (a, true),
            None => (rest, false),
        };
        let is_dir = deeper || it.is_dir;
        let full_inner = format!("{prefix}{first}");
        let e = map.entry(first.to_string()).or_insert_with(|| Entry {
            name: first.to_string(),
            path: index.archive.clone(),
            inner: Some(full_inner),
            is_dir,
            is_up: false,
            is_link: false,
            size: 0,
            dir_size: None,
            mtime: None,
            attrs: String::new(),
            hidden: false,
            exec: false,
            selected: false,
        });
        if is_dir {
            e.is_dir = true;
            if !deeper {
                e.mtime = it.mtime;
            }
            e.dir_size = Some(e.dir_size.unwrap_or(0) + if it.is_dir { 0 } else { it.size });
        } else {
            e.size = it.size;
            e.mtime = it.mtime;
            #[cfg(unix)]
            if let Some(m) = it.mode {
                let mut s = String::new();
                for (i, c) in ['r', 'w', 'x', 'r', 'w', 'x', 'r', 'w', 'x'].iter().enumerate() {
                    s.push(if m & (1 << (8 - i)) != 0 { *c } else { '-' });
                }
                e.attrs = s;
            }
        }
    }
    map.into_values().collect()
}

// ---------------------------------------------------------------------------
// Sorting

pub fn sort_entries(v: &mut [Entry], mode: SortMode, desc: bool) {
    if mode == SortMode::Unsorted {
        if desc {
            v.reverse();
        }
        return;
    }
    v.sort_by(|a, b| {
        // ".." first, then directories, then files
        match (a.is_up, b.is_up) {
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        match (a.is_dir, b.is_dir) {
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let name = || util::natural_cmp(&a.name, &b.name);
        let ord = if a.is_dir {
            // Directories: by name, except date sort (like TC)
            match mode {
                SortMode::Date => a.mtime.cmp(&b.mtime).reverse().then_with(name),
                SortMode::Size if a.dir_size.is_some() || b.dir_size.is_some() => a
                    .dir_size
                    .unwrap_or(0)
                    .cmp(&b.dir_size.unwrap_or(0))
                    .reverse()
                    .then_with(name),
                _ => name(),
            }
        } else {
            match mode {
                SortMode::Name => name(),
                SortMode::Ext => util::natural_cmp(a.ext(), b.ext()).then_with(name),
                // TC sorts newest / biggest first by default
                SortMode::Date => a.mtime.cmp(&b.mtime).reverse().then_with(name),
                SortMode::Size => a.size.cmp(&b.size).reverse().then_with(name),
                SortMode::Unsorted => Ordering::Equal,
            }
        };
        if desc {
            ord.reverse()
        } else {
            ord
        }
    });
}

/// Recursively compute the size of a directory: (bytes, files, dirs).
pub fn dir_size(path: &Path, cancel: &dyn Fn() -> bool) -> (u64, u64, u64) {
    let (mut bytes, mut files, mut dirs) = (0u64, 0u64, 0u64);
    let mut stack = vec![path.to_path_buf()];
    while let Some(d) = stack.pop() {
        if cancel() {
            break;
        }
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for de in rd.flatten() {
            let Ok(ft) = de.file_type() else { continue };
            if ft.is_dir() {
                dirs += 1;
                stack.push(de.path());
            } else {
                files += 1;
                if let Ok(md) = de.metadata() {
                    bytes += md.len();
                }
            }
        }
    }
    (bytes, files, dirs)
}
