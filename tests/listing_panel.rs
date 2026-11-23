//! Directory / archive listing, sorting and panel (tab) state.

mod common;

use common::*;
use dual_commander::config::SortMode;
use dual_commander::listing::{self, ArchiveIndex, ArchiveItem, Entry, Location};
use dual_commander::panel::{ShowFilter, Tab};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

fn entry(name: &str, is_dir: bool, size: u64, age_secs: u64) -> Entry {
    let mut e = Entry::up(PathBuf::from("/"));
    e.name = name.into();
    e.path = PathBuf::from(format!("/x/{name}"));
    e.is_up = false;
    e.is_dir = is_dir;
    e.size = size;
    e.mtime = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age_secs));
    e
}

fn names(v: &[Entry]) -> Vec<&str> {
    v.iter().map(|e| e.name.as_str()).collect()
}

/// alpha.txt (5 B), beta.txt (2 B), gamma.rs (11 B), docs/readme.md
fn sample_dir() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    tree(
        t.path(),
        &[
            ("alpha.txt", "aaaaa"),
            ("beta.txt", "bb"),
            ("gamma.rs", "fn main(){}"),
            ("docs/readme.md", "# hi"),
        ],
    );
    t
}

fn loaded_tab(dir: &Path, show_hidden: bool) -> Tab {
    let mut t = Tab::new(Location::Fs(dir.to_path_buf()));
    t.load(show_hidden, None).unwrap();
    t
}

fn index_of(t: &Tab, name: &str) -> usize {
    t.entries
        .iter()
        .position(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name} not in {:?}", names(&t.entries)))
}

// ------------------------------------------------------------------ listing

#[test]
fn read_dir_lists_files_with_sizes() {
    let d = sample_dir();
    let v = listing::read_dir(d.path()).unwrap();
    assert_eq!(v.len(), 4);
    let a = v.iter().find(|e| e.name == "alpha.txt").unwrap();
    assert_eq!(a.size, 5);
    assert!(!a.is_dir);
    assert_eq!(a.ext(), "txt");
    assert_eq!(a.stem(), "alpha");
    let docs = v.iter().find(|e| e.name == "docs").unwrap();
    assert!(docs.is_dir);
    assert_eq!(docs.ext(), "", "directories have no extension column");
}

#[cfg(unix)]
#[test]
fn dotfiles_are_hidden_on_unix() {
    let d = sample_dir();
    write(d.path(), ".hidden", "h");
    let v = listing::read_dir(d.path()).unwrap();
    assert!(v.iter().find(|e| e.name == ".hidden").unwrap().hidden);
    assert!(!v.iter().find(|e| e.name == "alpha.txt").unwrap().hidden);
}

#[cfg(unix)]
#[test]
fn unix_permissions_and_exec_bit() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let p = write(d.path(), "run.sh", "#!/bin/sh\n");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    write(d.path(), "data.txt", "x");
    let v = listing::read_dir(d.path()).unwrap();
    let run = v.iter().find(|e| e.name == "run.sh").unwrap();
    assert!(run.exec);
    assert_eq!(run.attrs, "rwxr-xr-x");
    assert!(!v.iter().find(|e| e.name == "data.txt").unwrap().exec);
}

#[cfg(unix)]
#[test]
fn symlink_to_directory_is_a_directory_link() {
    let d = sample_dir();
    std::os::unix::fs::symlink(d.path().join("docs"), d.path().join("link")).unwrap();
    let v = listing::read_dir(d.path()).unwrap();
    let l = v.iter().find(|e| e.name == "link").unwrap();
    assert!(l.is_link);
    assert!(l.is_dir);
}

#[test]
fn sort_puts_up_entry_then_dirs_first() {
    let mut v = vec![
        entry("b.txt", false, 1, 0),
        entry("zdir", true, 0, 0),
        entry("a.txt", false, 1, 0),
        entry("adir", true, 0, 0),
    ];
    v.push(Entry::up(PathBuf::from("/")));
    listing::sort_entries(&mut v, SortMode::Name, false);
    assert_eq!(names(&v), ["..", "adir", "zdir", "a.txt", "b.txt"]);
    // Reverse order keeps ".." and directories on top
    listing::sort_entries(&mut v, SortMode::Name, true);
    assert_eq!(names(&v), ["..", "zdir", "adir", "b.txt", "a.txt"]);
}

#[test]
fn sort_modes() {
    let mut v = vec![
        entry("small.rs", false, 10, 30),
        entry("big.txt", false, 1000, 20),
        entry("mid.c", false, 100, 10),
    ];
    listing::sort_entries(&mut v, SortMode::Size, false);
    assert_eq!(
        names(&v),
        ["big.txt", "mid.c", "small.rs"],
        "size: biggest first like TC"
    );
    listing::sort_entries(&mut v, SortMode::Date, false);
    assert_eq!(
        names(&v),
        ["mid.c", "big.txt", "small.rs"],
        "date: newest first like TC"
    );
    listing::sort_entries(&mut v, SortMode::Ext, false);
    assert_eq!(names(&v), ["mid.c", "small.rs", "big.txt"]);
}

#[test]
fn natural_name_sorting() {
    let mut v = vec![
        entry("file10", false, 0, 0),
        entry("file2", false, 0, 0),
        entry("File1", false, 0, 0),
    ];
    listing::sort_entries(&mut v, SortMode::Name, false);
    assert_eq!(names(&v), ["File1", "file2", "file10"]);
}

#[test]
fn dir_size_counts_recursively() {
    let d = tempfile::tempdir().unwrap();
    tree(d.path(), &[("a", "123"), ("sub/b", "45"), ("sub/deeper/c", "6")]);
    let (bytes, files, dirs) = listing::dir_size(d.path(), &|| false);
    assert_eq!((bytes, files, dirs), (6, 3, 2));
}

// ------------------------------------------------------------------ archives

#[test]
fn archive_children_synthesizes_directories() {
    let d = tempfile::tempdir().unwrap();
    let zip = d.path().join("t.zip");
    make_zip(&zip, &[("a.txt", "1"), ("dir/b.txt", "22"), ("dir/sub/c.txt", "333")]);
    let ix = listing::read_archive_index(&zip).unwrap();
    assert_eq!(ix.items.len(), 3);

    let root = listing::archive_children(&ix, "");
    let a = root.iter().find(|e| e.name == "a.txt").unwrap();
    assert!(!a.is_dir);
    assert_eq!(a.size, 1);
    let dir = root.iter().find(|e| e.name == "dir").unwrap();
    assert!(dir.is_dir);
    assert_eq!(dir.inner.as_deref(), Some("dir"));
    assert_eq!(dir.dir_size, Some(5), "dir size is the sum of contained files");

    let inside = listing::archive_children(&ix, "dir");
    let mut n: Vec<_> = inside.iter().map(|e| (e.name.clone(), e.is_dir)).collect();
    n.sort();
    assert_eq!(n, [("b.txt".to_string(), false), ("sub".to_string(), true)]);
    assert_eq!(
        listing::archive_children(&ix, "dir/sub")[0].inner.as_deref(),
        Some("dir/sub/c.txt")
    );
}

#[test]
fn archive_index_rejects_path_traversal_entries() {
    let ix = ArchiveIndex {
        archive: PathBuf::from("x.zip"),
        stamp: None,
        items: vec![ArchiveItem {
            path: "ok.txt".into(),
            is_dir: false,
            size: 1,
            mtime: None,
            mode: None,
        }],
    };
    assert_eq!(listing::archive_children(&ix, "").len(), 1);
    // read_archive_index must drop "../evil" entries
    let d = tempfile::tempdir().unwrap();
    let zip = d.path().join("evil.zip");
    make_zip(&zip, &[("../evil.txt", "x"), ("good.txt", "y")]);
    let ix = listing::read_archive_index(&zip).unwrap();
    assert_eq!(
        ix.items.iter().map(|i| i.path.as_str()).collect::<Vec<_>>(),
        ["good.txt"]
    );
}

#[test]
fn zip_time_converts_local_time() {
    use chrono::{Datelike, Timelike};
    let zt = zip::DateTime::from_date_and_time(2024, 5, 6, 7, 8, 10).unwrap();
    let t = listing::zip_time(Some(zt)).unwrap();
    let dt: chrono::DateTime<chrono::Local> = t.into();
    assert_eq!(
        (dt.year(), dt.month(), dt.day(), dt.hour(), dt.minute(), dt.second()),
        (2024, 5, 6, 7, 8, 10)
    );
    assert!(listing::zip_time(None).is_none());
}

// ------------------------------------------------------------------ tabs

#[test]
fn tab_load_adds_up_entry_sorted() {
    let d = sample_dir();
    let t = loaded_tab(d.path(), false);
    assert!(t.entries[0].is_up);
    assert_eq!(names(&t.entries), ["..", "docs", "alpha.txt", "beta.txt", "gamma.rs"]);
}

#[cfg(unix)]
#[test]
fn tab_hides_hidden_files_unless_enabled() {
    let d = sample_dir();
    write(d.path(), ".hidden", "h");
    assert!(!names(&loaded_tab(d.path(), false).entries).contains(&".hidden"));
    assert!(names(&loaded_tab(d.path(), true).entries).contains(&".hidden"));
}

#[test]
fn navigate_failure_keeps_the_current_directory() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.set_cursor(2);
    let before = names(&t.entries).iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let err = t.navigate(Location::Fs(d.path().join("missing")), None, false, true);
    assert!(err.is_err());
    assert!(t.loc.same_as(&Location::Fs(d.path().to_path_buf())));
    assert_eq!(names(&t.entries), before);
    assert_eq!(t.cursor, 2);
    assert!(t.back.is_empty(), "failed navigation must not be recorded in history");
}

#[test]
fn navigate_records_history_and_parent_focuses_previous_dir() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.navigate(Location::Fs(d.path().join("docs")), None, false, true)
        .unwrap();
    assert_eq!(names(&t.entries), ["..", "readme.md"]);
    assert_eq!(t.back.len(), 1);
    let (parent, focus) = t.parent_location().unwrap();
    assert!(parent.same_as(&Location::Fs(d.path().to_path_buf())));
    assert_eq!(focus, "docs");
    t.navigate(parent, Some(&focus), false, true).unwrap();
    assert_eq!(t.cursor_entry().unwrap().name, "docs");
}

#[test]
fn selection_survives_reload() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    let i = index_of(&t, "beta.txt");
    t.toggle_select(i);
    write(d.path(), "new.txt", "n");
    t.load(false, None).unwrap();
    assert!(t.entries[index_of(&t, "beta.txt")].selected);
    assert!(!t.entries[index_of(&t, "new.txt")].selected);
}

#[test]
fn up_entry_is_never_selected() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.toggle_select(0);
    t.select_all(true, true);
    assert!(!t.entries[0].selected);
    t.set_cursor(0);
    t.select_all(false, true);
    assert!(t.targets().is_empty(), "'..' is never an operation target");
}

#[test]
fn select_group_invert_and_restore() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.select_mask("*.txt", true, false);
    let sel = |t: &Tab| {
        t.entries
            .iter()
            .filter(|e| e.selected)
            .map(|e| e.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(sel(&t), ["alpha.txt", "beta.txt"]);
    t.invert_selection(false);
    assert_eq!(sel(&t), ["gamma.rs"], "Num* inverts files only by default");
    t.invert_selection(false);
    t.select_all(false, true); // saves the selection first
    assert!(sel(&t).is_empty());
    t.restore_selection();
    assert_eq!(sel(&t), ["alpha.txt", "beta.txt"]);
    t.select_mask("*.* | *.rs", false, true);
    assert!(sel(&t).is_empty());
}

#[test]
fn select_same_extension() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.set_cursor(index_of(&t, "alpha.txt"));
    t.select_same_ext(true);
    let sel: Vec<_> = t
        .entries
        .iter()
        .filter(|e| e.selected)
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(sel, ["alpha.txt", "beta.txt"]);
}

#[test]
fn targets_are_selection_or_cursor() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.set_cursor(index_of(&t, "gamma.rs"));
    assert_eq!(names(&t.targets()), ["gamma.rs"]);
    let a = index_of(&t, "alpha.txt");
    t.toggle_select(a);
    assert_eq!(names(&t.targets()), ["alpha.txt"], "selection wins over the cursor");
}

#[test]
fn select_range_and_cursor_clamping() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.select_range(1, 3, true);
    assert_eq!(t.entries.iter().filter(|e| e.selected).count(), 3);
    t.move_cursor(100);
    assert_eq!(t.cursor, t.entries.len() - 1);
    t.move_cursor(-100);
    assert_eq!(t.cursor, 0);
}

#[test]
fn quick_filter_and_show_filter() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.quick_filter = Some("ta".into());
    t.rebuild_view(None, 0);
    assert_eq!(names(&t.entries), ["..", "beta.txt"]);
    t.quick_filter = None;
    t.show_filter = ShowFilter::Custom("*.rs".into());
    t.rebuild_view(None, 0);
    assert_eq!(
        names(&t.entries),
        ["..", "docs", "gamma.rs"],
        "directories always pass the show filter"
    );
}

#[test]
fn quick_filter_keeps_selection_of_hidden_entries() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    let a = index_of(&t, "alpha.txt");
    t.toggle_select(a);
    t.quick_filter = Some("beta".into());
    t.rebuild_view(None, 0);
    t.quick_filter = None;
    t.rebuild_view(None, 0);
    assert!(t.entries[index_of(&t, "alpha.txt")].selected);
}

#[test]
fn quick_search_prefix_and_wraparound() {
    let d = tempfile::tempdir().unwrap();
    tree(d.path(), &[("alpha", ""), ("beta", ""), ("bravo", "")]);
    let t = loaded_tab(d.path(), false);
    let b = t.find_quick("b", 0, true).unwrap();
    assert_eq!(t.entries[b].name, "beta");
    let b2 = t.find_quick("b", b + 1, true).unwrap();
    assert_eq!(t.entries[b2].name, "bravo");
    let wrapped = t.find_quick("b", b2 + 1, true).unwrap();
    assert_eq!(t.entries[wrapped].name, "beta");
    assert_eq!(
        t.entries[t.find_quick("BR", 0, true).unwrap()].name,
        "bravo",
        "case-insensitive"
    );
    assert!(t.find_quick("x", 0, true).is_none());
}

#[test]
fn sort_toggle_reverses() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    t.set_cursor(index_of(&t, "beta.txt"));
    t.set_sort(SortMode::Name);
    assert!(t.sort_desc);
    assert_eq!(
        t.cursor_entry().unwrap().name,
        "beta.txt",
        "cursor stays on the same file"
    );
    t.set_sort(SortMode::Size);
    assert_eq!(t.sort, SortMode::Size);
    assert!(!t.sort_desc);
}

#[test]
fn stats_count_selection() {
    let d = sample_dir();
    let mut t = loaded_tab(d.path(), false);
    let a = index_of(&t, "alpha.txt");
    t.toggle_select(a);
    let (sf, tf, sd, td, sb, tb) = t.stats();
    assert_eq!((sf, tf, sd, td), (1, 3, 0, 1));
    assert_eq!(sb, 5);
    assert_eq!(tb, 5 + 2 + 11);
}

#[test]
fn browse_into_archive_and_back_out() {
    let d = tempfile::tempdir().unwrap();
    let zip = d.path().join("pack.zip");
    make_zip(&zip, &[("a.txt", "1"), ("dir/b.txt", "2")]);
    let mut t = loaded_tab(d.path(), false);
    t.navigate(
        Location::Archive {
            archive: zip.clone(),
            inner: String::new(),
        },
        None,
        false,
        true,
    )
    .unwrap();
    assert_eq!(names(&t.entries), ["..", "dir", "a.txt"]);
    t.navigate(
        Location::Archive {
            archive: zip.clone(),
            inner: "dir".into(),
        },
        None,
        false,
        true,
    )
    .unwrap();
    assert_eq!(names(&t.entries), ["..", "b.txt"]);
    let (up, focus) = t.parent_location().unwrap();
    assert!(up.same_as(&Location::Archive {
        archive: zip.clone(),
        inner: String::new()
    }));
    assert_eq!(focus, "dir");
    t.navigate(up, Some(&focus), false, true).unwrap();
    let (out, focus) = t.parent_location().unwrap();
    assert!(
        out.same_as(&Location::Fs(d.path().to_path_buf())),
        "'..' at the archive root leaves the archive"
    );
    assert_eq!(focus, "pack.zip");
}

#[test]
fn list_location_shows_relative_paths() {
    let d = sample_dir();
    let items = Arc::new(vec![d.path().join("docs/readme.md"), d.path().join("alpha.txt")]);
    let mut t = loaded_tab(d.path(), false);
    t.navigate(
        Location::List {
            title: "Results".into(),
            base: d.path().to_path_buf(),
            items,
        },
        None,
        false,
        true,
    )
    .unwrap();
    let mut n: Vec<_> = names(&t.entries).into_iter().map(|s| s.replace('\\', "/")).collect();
    n.sort();
    assert_eq!(n, ["..", "alpha.txt", "docs/readme.md"]);
    let (parent, _) = t.parent_location().unwrap();
    assert!(parent.same_as(&Location::Fs(d.path().to_path_buf())));
}

#[test]
fn location_fs_dir_and_display() {
    let zip = PathBuf::from("/data/x.zip");
    let loc = Location::Archive {
        archive: zip,
        inner: "a/b".into(),
    };
    assert_eq!(loc.fs_dir(), PathBuf::from("/data"));
    let sep = std::path::MAIN_SEPARATOR;
    assert!(loc.display().ends_with(&format!("x.zip{sep}a{sep}b")));
}
