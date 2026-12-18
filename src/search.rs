//! Find files (Alt+F7): name masks, optional text inside files, runs on a
//! background thread and streams results to the dialog.

use crate::notify::Notifier;
use crate::util;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct FindShared {
    pub results: Vec<PathBuf>,
    pub current: String,
    pub scanned_dirs: u64,
    pub done: bool,
}

pub struct FindJob {
    pub shared: Arc<Mutex<FindShared>>,
    pub cancel: Arc<AtomicBool>,
}

impl FindJob {
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for FindJob {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Clone)]
pub struct FindParams {
    pub start: PathBuf,
    pub masks: String,
    pub text: String,
    pub case_sensitive: bool,
    pub subdirs: bool,
    pub find_dirs: bool,
}

pub fn start(params: FindParams, notifier: Notifier) -> Result<FindJob, String> {
    let re = if params.text.is_empty() {
        None
    } else {
        let pat = format!(
            "{}{}",
            if params.case_sensitive { "" } else { "(?i)" },
            regex::escape(&params.text)
        );
        Some(regex::bytes::Regex::new(&pat).map_err(|e| e.to_string())?)
    };
    let shared = Arc::new(Mutex::new(FindShared::default()));
    let cancel = Arc::new(AtomicBool::new(false));
    let (sh, ca) = (shared.clone(), cancel.clone());
    std::thread::Builder::new()
        .name("find-files".into())
        .spawn(move || {
            run(&params, re.as_ref(), &sh, &ca, &notifier);
            sh.lock().unwrap().done = true;
            notifier.notify();
        })
        .map_err(|e| e.to_string())?;
    Ok(FindJob { shared, cancel })
}

fn run(
    p: &FindParams,
    re: Option<&regex::bytes::Regex>,
    sh: &Arc<Mutex<FindShared>>,
    cancel: &AtomicBool,
    notifier: &Notifier,
) {
    let masks = if p.masks.trim().is_empty() {
        "*".to_string()
    } else {
        p.masks.clone()
    };
    let mut stack = vec![p.start.clone()];
    let mut last = std::time::Instant::now();
    let mut pending: Vec<PathBuf> = Vec::new();
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        #[cfg(target_os = "linux")]
        if dir != p.start && (dir == Path::new("/proc") || dir == Path::new("/sys") || dir == Path::new("/dev")) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs = Vec::new();
        for de in rd.flatten() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let Ok(ft) = de.file_type() else { continue };
            let name = de.file_name().to_string_lossy().into_owned();
            let path = de.path();
            let is_dir = ft.is_dir();
            if is_dir && p.subdirs {
                subdirs.push(path.clone());
            }
            if !util::match_masks(&masks, &name) {
                continue;
            }
            if is_dir {
                if p.find_dirs && re.is_none() {
                    pending.push(path);
                }
                continue;
            }
            if let Some(re) = re {
                if !file_contains(&path, re, cancel) {
                    continue;
                }
            }
            pending.push(path);
        }
        subdirs.sort();
        subdirs.reverse();
        stack.extend(subdirs);
        if last.elapsed().as_millis() > 100 || stack.is_empty() {
            last = std::time::Instant::now();
            let mut g = sh.lock().unwrap();
            g.results.append(&mut pending);
            g.current = dir.to_string_lossy().into_owned();
            g.scanned_dirs += 1;
            drop(g);
            notifier.notify();
        } else {
            sh.lock().unwrap().scanned_dirs += 1;
        }
    }
    sh.lock().unwrap().results.append(&mut pending);
}

fn file_contains(path: &Path, re: &regex::bytes::Regex, cancel: &AtomicBool) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    const CHUNK: usize = 1 << 20;
    const OVERLAP: usize = 4096;
    let mut buf = vec![0u8; CHUNK + OVERLAP];
    let mut keep = 0usize;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let n = match f.read(&mut buf[keep..]) {
            Ok(0) => return false,
            Ok(n) => n,
            Err(_) => return false,
        };
        let total = keep + n;
        if re.is_match(&buf[..total]) {
            return true;
        }
        keep = total.min(OVERLAP);
        buf.copy_within(total - keep..total, 0);
    }
}
