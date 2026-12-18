//! Background file operations: copy, move, delete, pack, unpack, extract,
//! including the interactive overwrite / error questions.

mod common;

use common::*;
use dual_commander::notify::Notifier;
use dual_commander::ops::{self, Answer, OpKind, OpRequest, Question};
use std::fs;
use std::path::{Path, PathBuf};

struct Outcome {
    errors: Vec<String>,
    cancelled: bool,
    questions: Vec<Question>,
}

/// Run an operation to completion, answering every question with `answer`.
fn run(req: OpRequest, mut answer: impl FnMut(&Question) -> Answer) -> Outcome {
    let h = ops::start(1, req, 0, Notifier::noop());
    let mut questions = Vec::new();
    let start = std::time::Instant::now();
    loop {
        let (finished, q) = {
            let p = h.progress.lock().unwrap();
            (p.finished, p.question.clone())
        };
        if finished {
            break;
        }
        if let Some(q) = q {
            let a = answer(&q);
            questions.push(q);
            h.answer_tx.send(a).unwrap();
            // wait until the worker has taken the answer
            wait_until(20, "worker to take the answer", || {
                let p = h.progress.lock().unwrap();
                p.question.is_none() || p.finished
            });
        }
        assert!(start.elapsed().as_secs() < 30, "operation timed out");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let p = h.progress.lock().unwrap();
    Outcome {
        errors: p.errors.clone(),
        cancelled: p.cancelled,
        questions,
    }
}

fn no_questions(q: &Question) -> Answer {
    panic!("unexpected question: {} / {}", q.title, q.text)
}

fn req(kind: OpKind, sources: Vec<PathBuf>, dest: &Path) -> OpRequest {
    OpRequest {
        kind,
        sources,
        dest: dest.to_path_buf(),
    }
}

fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dst = t.path().join("dst");
    tree(&src, &[("a.txt", "hello"), ("dir/x.txt", "x"), ("dir/sub/y.txt", "yy")]);
    fs::create_dir_all(&dst).unwrap();
    (t, src, dst)
}

#[test]
fn copy_file_into_directory_preserves_content_and_mtime() {
    let (_t, src, dst) = setup();
    let a = src.join("a.txt");
    let mtime = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(&a)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    let o = run(req(OpKind::Copy, vec![a.clone()], &dst), no_questions);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(read(&dst.join("a.txt")), "hello");
    assert!(a.exists(), "copy keeps the source");
    let copied = fs::metadata(dst.join("a.txt")).unwrap().modified().unwrap();
    assert_eq!(copied, mtime, "modification time is preserved");
}

#[test]
fn copy_directory_recursively() {
    let (_t, src, dst) = setup();
    let o = run(req(OpKind::Copy, vec![src.join("dir")], &dst), no_questions);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(read(&dst.join("dir/x.txt")), "x");
    assert_eq!(read(&dst.join("dir/sub/y.txt")), "yy");
}

#[test]
fn copy_single_file_to_new_name() {
    let (_t, src, dst) = setup();
    let target = dst.join("renamed.txt");
    run(req(OpKind::Copy, vec![src.join("a.txt")], &target), no_questions);
    assert_eq!(read(&target), "hello");
    assert_eq!(ls(&dst), ["renamed.txt"]);
}

#[test]
fn copy_multiple_into_missing_directory_creates_it() {
    let (_t, src, dst) = setup();
    let target = dst.join("new/deeper");
    let o = run(
        req(OpKind::Copy, vec![src.join("a.txt"), src.join("dir")], &target),
        no_questions,
    );
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(ls(&target), ["a.txt", "dir"]);
}

#[test]
fn move_files_and_directories() {
    let (_t, src, dst) = setup();
    let o = run(
        req(OpKind::Move, vec![src.join("a.txt"), src.join("dir")], &dst),
        no_questions,
    );
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(ls(&dst), ["a.txt", "dir"]);
    assert_eq!(read(&dst.join("dir/sub/y.txt")), "yy");
    assert!(ls(&src).is_empty(), "sources are gone after a move");
}

#[test]
fn move_directory_merges_into_existing_target() {
    let (_t, src, dst) = setup();
    write(&dst, "dir/existing.txt", "keep");
    let o = run(req(OpKind::Move, vec![src.join("dir")], &dst), no_questions);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(ls(&dst.join("dir")), ["existing.txt", "sub", "x.txt"]);
    assert!(!src.join("dir").exists());
}

#[test]
fn overwrite_question_skip_keeps_target() {
    let (_t, src, dst) = setup();
    write(&dst, "a.txt", "old");
    let o = run(req(OpKind::Copy, vec![src.join("a.txt")], &dst), |_| Answer::Skip);
    assert_eq!(o.questions.len(), 1);
    assert_eq!(o.questions[0].title, "Overwrite?");
    assert!(o.questions[0].answers.contains(&Answer::OverwriteAll));
    assert_eq!(read(&dst.join("a.txt")), "old");
    assert!(!o.cancelled);
}

#[test]
fn overwrite_question_overwrite_replaces_target() {
    let (_t, src, dst) = setup();
    write(&dst, "a.txt", "old");
    run(req(OpKind::Copy, vec![src.join("a.txt")], &dst), |_| Answer::Overwrite);
    assert_eq!(read(&dst.join("a.txt")), "hello");
}

#[test]
fn overwrite_all_asks_only_once() {
    let (_t, src, dst) = setup();
    write(&dst, "dir/x.txt", "old x");
    write(&dst, "dir/sub/y.txt", "old y");
    let o = run(req(OpKind::Copy, vec![src.join("dir")], &dst), |_| Answer::OverwriteAll);
    assert_eq!(o.questions.len(), 1);
    assert_eq!(read(&dst.join("dir/x.txt")), "x");
    assert_eq!(read(&dst.join("dir/sub/y.txt")), "yy");
}

#[test]
fn cancel_from_question_cancels_operation() {
    let (_t, src, dst) = setup();
    write(&dst, "a.txt", "old");
    let o = run(
        req(OpKind::Copy, vec![src.join("a.txt"), src.join("dir")], &dst),
        |_| Answer::Cancel,
    );
    assert!(o.cancelled);
    assert_eq!(read(&dst.join("a.txt")), "old");
    assert!(!dst.join("dir").exists(), "nothing after the cancelled item is copied");
}

#[test]
fn copying_directory_into_itself_is_an_error() {
    let (_t, src, _dst) = setup();
    let dir = src.join("dir");
    let o = run(req(OpKind::Copy, vec![dir.clone()], &dir.join("sub")), |_| Answer::Skip);
    assert_eq!(o.questions.len(), 1);
    assert_eq!(o.questions[0].title, "Error");
    assert!(o.questions[0].text.contains("into itself"));
    assert!(!o.errors.is_empty());
    assert!(!dir.join("sub/dir").exists());
}

#[test]
fn copy_onto_itself_is_rejected() {
    let (_t, src, _dst) = setup();
    let a = src.join("a.txt");
    let o = run(req(OpKind::Copy, vec![a.clone()], &a), |_| Answer::Skip);
    assert!(o.questions[0].text.contains("onto itself"));
    assert_eq!(read(&a), "hello");
}

#[test]
fn delete_permanently_removes_trees() {
    let (_t, src, _dst) = setup();
    let o = run(
        req(
            OpKind::Delete { trash: false },
            vec![src.join("dir"), src.join("a.txt")],
            Path::new(""),
        ),
        no_questions,
    );
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert!(ls(&src).is_empty());
}

#[cfg(unix)]
#[test]
fn delete_removes_symlink_not_target() {
    let (_t, src, dst) = setup();
    let link = dst.join("link");
    std::os::unix::fs::symlink(src.join("dir"), &link).unwrap();
    run(
        req(OpKind::Delete { trash: false }, vec![link.clone()], Path::new("")),
        no_questions,
    );
    assert!(fs::symlink_metadata(&link).is_err());
    assert!(src.join("dir/x.txt").exists(), "the link target must survive");
}

#[cfg(unix)]
#[test]
fn copy_preserves_permissions_and_symlinks() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, src, dst) = setup();
    let script = write(&src, "run.sh", "#!/bin/sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o750)).unwrap();
    std::os::unix::fs::symlink("a.txt", src.join("lnk")).unwrap();
    run(req(OpKind::Copy, vec![script, src.join("lnk")], &dst), no_questions);
    assert_eq!(
        fs::metadata(dst.join("run.sh")).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(fs::read_link(dst.join("lnk")).unwrap(), PathBuf::from("a.txt"));
}

#[test]
fn pack_and_unpack_roundtrip() {
    let (t, src, dst) = setup();
    let zip = t.path().join("out.zip");
    let o = run(
        req(
            OpKind::Pack {
                base: src.clone(),
                move_files: false,
            },
            vec![src.join("a.txt"), src.join("dir")],
            &zip,
        ),
        no_questions,
    );
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert!(zip.is_file());
    assert!(src.join("a.txt").exists(), "pack without move keeps the originals");

    let o = run(
        req(OpKind::Unpack { separate_dirs: false }, vec![zip.clone()], &dst),
        no_questions,
    );
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(read(&dst.join("a.txt")), "hello");
    assert_eq!(read(&dst.join("dir/sub/y.txt")), "yy");

    let other = t.path().join("other");
    run(
        req(OpKind::Unpack { separate_dirs: true }, vec![zip], &other),
        no_questions,
    );
    assert_eq!(
        read(&other.join("out/dir/x.txt")),
        "x",
        "separate_dirs unpacks into <archive name>/"
    );
}

#[test]
fn pack_and_move_deletes_originals() {
    let (t, src, _dst) = setup();
    let zip = t.path().join("moved.zip");
    run(
        req(
            OpKind::Pack {
                base: src.clone(),
                move_files: true,
            },
            vec![src.join("dir")],
            &zip,
        ),
        no_questions,
    );
    assert!(!src.join("dir").exists());
    let ix = dual_commander::listing::read_archive_index(&zip).unwrap();
    assert!(ix.items.iter().any(|i| i.path == "dir/sub/y.txt"));
}

#[test]
fn pack_over_existing_archive_asks() {
    let (t, src, _dst) = setup();
    let zip = t.path().join("exists.zip");
    fs::write(&zip, "not a zip").unwrap();
    let o = run(
        req(
            OpKind::Pack {
                base: src.clone(),
                move_files: false,
            },
            vec![src.join("a.txt")],
            &zip,
        ),
        |_| Answer::Cancel,
    );
    assert_eq!(o.questions[0].title, "Archive exists");
    assert_eq!(read(&zip), "not a zip");
}

#[test]
fn extract_subset_strips_panel_directory() {
    let (t, _src, dst) = setup();
    let zip = t.path().join("t.zip");
    make_zip(&zip, &[("a.txt", "1"), ("dir/b.txt", "2"), ("dir/sub/c.txt", "3")]);
    let kind = OpKind::Extract {
        archive: zip,
        inner: vec!["dir/sub".into()],
        strip: "dir".into(),
    };
    let o = run(req(kind, vec![], &dst), no_questions);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(read(&dst.join("sub/c.txt")), "3");
    assert_eq!(ls(&dst), ["sub"], "only the selected entry is extracted");
}

#[test]
fn unpack_never_writes_outside_target() {
    let (t, _src, dst) = setup();
    let zip = t.path().join("evil.zip");
    make_zip(&zip, &[("../escaped.txt", "x"), ("ok.txt", "y")]);
    run(
        req(OpKind::Unpack { separate_dirs: false }, vec![zip], &dst),
        no_questions,
    );
    assert!(!t.path().join("escaped.txt").exists());
    assert_eq!(ls(&dst), ["ok.txt"]);
}

#[test]
fn extract_single_file_to_temp() {
    let t = tempfile::tempdir().unwrap();
    let zip = t.path().join("t.zip");
    make_zip(&zip, &[("dir/note.txt", "inside")]);
    let p = ops::extract_to_temp(&zip, "dir/note.txt").unwrap();
    assert_eq!(read(&p), "inside");
    assert!(ops::extract_to_temp(&zip, "missing.txt").is_err());
}
