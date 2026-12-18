//! Find files (Alt+F7) and the Multi-Rename tool (Ctrl+M).

mod common;

use common::*;
use dual_commander::multirename::{CaseMode, MultiRename};
use dual_commander::notify::Notifier;
use dual_commander::search::{self, FindParams};
use std::path::{Path, PathBuf};

fn find(start: &Path, masks: &str, text: &str, case: bool, subdirs: bool) -> Vec<String> {
    let job = search::start(
        FindParams {
            start: start.to_path_buf(),
            masks: masks.into(),
            text: text.into(),
            case_sensitive: case,
            subdirs,
            find_dirs: true,
        },
        Notifier::noop(),
    )
    .unwrap();
    wait_until(20, "search to finish", || job.shared.lock().unwrap().done);
    let mut v: Vec<String> = job
        .shared
        .lock()
        .unwrap()
        .results
        .iter()
        .map(|p| p.strip_prefix(start).unwrap().to_string_lossy().replace('\\', "/"))
        .collect();
    v.sort();
    v
}

fn search_tree() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    tree(
        t.path(),
        &[
            ("notes.txt", "Hello World"),
            ("todo.txt", "nothing here"),
            ("main.rs", "fn main() { println!(\"hello\"); }"),
            ("old.bak", "Hello"),
            ("src/lib.rs", "pub fn hello() {}"),
            ("src/deep/readme.txt", "HELLO again"),
        ],
    );
    t
}

// ------------------------------------------------------------------ find files

#[test]
fn find_by_mask_recursively() {
    let t = search_tree();
    assert_eq!(
        find(t.path(), "*.txt", "", false, true),
        ["notes.txt", "src/deep/readme.txt", "todo.txt"]
    );
    assert_eq!(
        find(t.path(), "*.txt", "", false, false),
        ["notes.txt", "todo.txt"],
        "no subdirectories"
    );
}

#[test]
fn find_multiple_masks_and_exclusions() {
    let t = search_tree();
    assert_eq!(
        find(t.path(), "*.rs *.bak", "", false, true),
        ["main.rs", "old.bak", "src/lib.rs"]
    );
    assert_eq!(
        find(t.path(), "*.* | *.bak *.rs", "", false, false),
        ["notes.txt", "src", "todo.txt"]
    );
}

#[test]
fn find_text_case_insensitive_and_sensitive() {
    let t = search_tree();
    assert_eq!(
        find(t.path(), "*", "hello", false, true),
        ["main.rs", "notes.txt", "old.bak", "src/deep/readme.txt", "src/lib.rs"]
    );
    assert_eq!(find(t.path(), "*", "Hello", true, true), ["notes.txt", "old.bak"]);
    assert!(find(t.path(), "*", "absent text", false, true).is_empty());
}

#[test]
fn find_matches_directories_by_name() {
    let t = search_tree();
    assert_eq!(find(t.path(), "deep", "", false, true), ["src/deep"]);
}

#[test]
fn find_text_across_chunk_boundary() {
    let t = tempfile::tempdir().unwrap();
    // The needle straddles the first read (1 MiB chunk + 4 KiB overlap buffer).
    let mut content = "x".repeat((1 << 20) + 4096 - 3);
    content.push_str("NEEDLE");
    write(t.path(), "big.txt", &content);
    assert_eq!(find(t.path(), "*", "needle", false, false), ["big.txt"]);
}

#[test]
fn find_can_be_stopped() {
    let t = search_tree();
    let job = search::start(
        FindParams {
            start: t.path().into(),
            masks: "*".into(),
            text: String::new(),
            case_sensitive: false,
            subdirs: true,
            find_dirs: true,
        },
        Notifier::noop(),
    )
    .unwrap();
    job.stop();
    wait_until(20, "stopped search", || job.shared.lock().unwrap().done);
}

// ------------------------------------------------------------------ multi-rename

fn files(dir: &Path, names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(|n| write(dir, n, n)).collect()
}

fn previews(m: &MultiRename) -> Vec<String> {
    m.preview.iter().map(|(_, n)| n.clone()).collect()
}

#[test]
fn rename_preview_with_mask_and_counter() {
    let t = tempfile::tempdir().unwrap();
    let f = files(t.path(), &["photo.JPG", "scan.png"]);
    let mut m = MultiRename::new(t.path().into(), f);
    m.mask = "img_[C]_[N]".into();
    m.counter_digits = 3;
    m.mark_dirty();
    m.update_preview();
    assert_eq!(previews(&m), ["img_001_photo.JPG", "img_002_scan.png"]);

    m.case = CaseMode::Lower;
    m.mark_dirty();
    m.update_preview();
    assert_eq!(previews(&m), ["img_001_photo.jpg", "img_002_scan.png"]);
}

#[test]
fn rename_search_replace_plain_and_regex() {
    let t = tempfile::tempdir().unwrap();
    let f = files(t.path(), &["2024-01-05 report.txt"]);
    let mut m = MultiRename::new(t.path().into(), f);
    m.search = " ".into();
    m.replace = "_".into();
    m.mark_dirty();
    m.update_preview();
    assert_eq!(previews(&m), ["2024-01-05_report.txt"]);

    m.regex = true;
    m.search = r"(\d{4})-(\d{2})-(\d{2}) (.*)".into();
    m.replace = "$4 $3.$2.$1".into();
    m.mark_dirty();
    m.update_preview();
    assert_eq!(previews(&m), ["report.txt 05.01.2024"]);

    m.search = "(unclosed".into();
    m.mark_dirty();
    m.update_preview();
    assert!(m.error.is_some(), "invalid regex is reported");
}

#[test]
fn rename_execute_and_undo() {
    let t = tempfile::tempdir().unwrap();
    let f = files(t.path(), &["a.txt", "b.txt"]);
    let mut m = MultiRename::new(t.path().into(), f);
    m.mask = "new_[N]".into();
    m.mark_dirty();
    m.execute();
    assert_eq!(ls(t.path()), ["new_a.txt", "new_b.txt"]);
    assert_eq!(
        read(&t.path().join("new_a.txt")),
        "a.txt",
        "content moves with the name"
    );
    m.undo_last();
    assert_eq!(ls(t.path()), ["a.txt", "b.txt"]);
}

#[test]
fn rename_can_swap_names() {
    let t = tempfile::tempdir().unwrap();
    let f = files(t.path(), &["1.txt", "2.txt"]);
    let mut m = MultiRename::new(t.path().into(), f);
    // 1.txt -> 2.txt and 2.txt -> 1.txt at the same time
    m.mask = "[C]".into();
    m.counter_start = 2;
    m.counter_step = -1;
    m.mark_dirty();
    m.execute();
    assert_eq!(ls(t.path()), ["1.txt", "2.txt"]);
    assert_eq!(read(&t.path().join("2.txt")), "1.txt");
    assert_eq!(read(&t.path().join("1.txt")), "2.txt");
}

#[test]
fn rename_refuses_to_overwrite_other_files() {
    let t = tempfile::tempdir().unwrap();
    let f = files(t.path(), &["a.txt"]);
    write(t.path(), "taken.txt", "do not touch");
    let mut m = MultiRename::new(t.path().into(), f);
    m.mask = "taken".into();
    m.mark_dirty();
    m.execute();
    assert!(m.message.as_deref().unwrap_or("").contains("Target exists"));
    assert_eq!(read(&t.path().join("taken.txt")), "do not touch");
    assert!(t.path().join("a.txt").exists());
}

#[test]
fn rename_rejects_duplicate_targets() {
    let t = tempfile::tempdir().unwrap();
    let f = files(t.path(), &["a.txt", "b.txt"]);
    let mut m = MultiRename::new(t.path().into(), f);
    m.mask = "same".into();
    m.mark_dirty();
    m.execute();
    assert!(m.message.as_deref().unwrap_or("").contains("Duplicate"));
    assert_eq!(ls(t.path()).len(), 2);
}
