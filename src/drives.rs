//! Drive list: drive letters on Windows, mounted volumes on Linux / macOS.
//! Refreshed periodically on a background thread so a slow network mount can
//! never block the UI.

use crate::notify::Notifier;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    CdRom,
    Home,
    Root,
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// Short label for the drive button ("c", "/", "~", "USB_STICK").
    pub label: String,
    /// Mount point / drive root.
    pub path: PathBuf,
    /// Volume name, if known.
    pub volume: String,
    pub total: u64,
    pub free: u64,
    pub kind: DriveKind,
}

pub type SharedDrives = Arc<Mutex<Vec<Drive>>>;

/// Start the background refresher and return the shared list.
pub fn start_monitor(notifier: Notifier) -> SharedDrives {
    let shared: SharedDrives = Arc::new(Mutex::new(list_drives()));
    let s = shared.clone();
    std::thread::Builder::new()
        .name("drive-monitor".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(3));
            let fresh = list_drives();
            let changed = {
                let mut g = s.lock().unwrap();
                let changed = g.len() != fresh.len()
                    || g.iter()
                        .zip(fresh.iter())
                        .any(|(a, b)| a.path != b.path || a.free / (1 << 20) != b.free / (1 << 20));
                *g = fresh;
                changed
            };
            if changed {
                notifier.notify();
            }
        })
        .ok();
    shared
}

/// The drive that contains `path` (longest matching mount point).
pub fn drive_for_path<'a>(drives: &'a [Drive], path: &Path) -> Option<&'a Drive> {
    let p = path.to_string_lossy().to_lowercase();
    drives
        .iter()
        .filter(|d| d.kind != DriveKind::Home)
        .filter(|d| {
            let m = d.path.to_string_lossy().to_lowercase();
            if cfg!(windows) {
                p.starts_with(&m)
            } else {
                m == "/" || p == m || p.starts_with(&format!("{}/", m.trim_end_matches('/')))
            }
        })
        .max_by_key(|d| d.path.as_os_str().len())
}

#[cfg(windows)]
pub fn list_drives() -> Vec<Drive> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let disks = sysinfo::Disks::new_with_refreshed_list().ok();
    let disk_list: &[sysinfo::Disk] = disks.as_deref().unwrap_or(&[]);
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let t = unsafe { GetDriveTypeW(wide.as_ptr()) };
        let kind = match t {
            2 => DriveKind::Removable,
            4 => DriveKind::Network,
            5 => DriveKind::CdRom,
            _ => DriveKind::Fixed,
        };
        let info = disk_list
            .iter()
            .find(|d| d.mount_point().to_string_lossy().eq_ignore_ascii_case(&root));
        out.push(Drive {
            label: letter.to_ascii_lowercase().to_string(),
            path: PathBuf::from(&root),
            volume: info
                .map(|d| d.name().to_string_lossy().into_owned())
                .unwrap_or_default(),
            total: info.map(|d| d.total_space()).unwrap_or(0),
            free: info.map(|d| d.available_space()).unwrap_or(0),
            kind,
        });
    }
    out
}

#[cfg(not(windows))]
pub fn list_drives() -> Vec<Drive> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok();
    let disk_list: &[sysinfo::Disk] = disks.as_deref().unwrap_or(&[]);
    let home = crate::util::home_dir();
    let mut out: Vec<Drive> = Vec::new();

    let skip_fs = [
        "squashfs",
        "tmpfs",
        "devtmpfs",
        "overlay",
        "efivarfs",
        "autofs",
        "proc",
        "sysfs",
        "devfs",
        "nullfs",
        "ramfs",
        "cgroup",
        "cgroup2",
        "fuse.portal",
        "fuse.gvfsd-fuse",
        "nsfs",
        "tracefs",
    ];
    let skip_prefix = [
        "/snap",
        "/var/snap",
        "/var/lib/docker",
        "/var/lib/containers",
        "/sys",
        "/proc",
        "/dev",
        "/boot",
        "/run/user",
        "/run/snapd",
        "/run/credentials",
        "/System/Volumes",
        "/private/var/vm",
        "/run/qemu",
    ];

    let mut root: Option<Drive> = None;
    for d in disk_list {
        let mp = d.mount_point().to_path_buf();
        let mps = mp.to_string_lossy().to_string();
        let fs = d.file_system().to_string_lossy().to_lowercase();
        if skip_fs.iter().any(|s| fs == *s) {
            continue;
        }
        if mps != "/"
            && skip_prefix
                .iter()
                .any(|p| mps == *p || mps.starts_with(&format!("{p}/")))
        {
            continue;
        }
        if out.iter().any(|x| x.path == mp) {
            continue;
        }
        let kind = if mps == "/" {
            DriveKind::Root
        } else if d.is_removable()
            || mps.starts_with("/media")
            || mps.starts_with("/run/media")
            || mps.starts_with("/Volumes")
        {
            DriveKind::Removable
        } else if fs.starts_with("nfs") || fs.starts_with("cifs") || fs.starts_with("smb") || fs.contains("sshfs") {
            DriveKind::Network
        } else {
            DriveKind::Fixed
        };
        let label = if mps == "/" {
            "/".to_string()
        } else {
            let n = crate::util::file_name_string(&mp);
            if n.chars().count() > 14 {
                format!("{}…", n.chars().take(13).collect::<String>())
            } else {
                n
            }
        };
        let drive = Drive {
            label,
            path: mp,
            volume: d.name().to_string_lossy().into_owned(),
            total: d.total_space(),
            free: d.available_space(),
            kind,
        };
        if kind == DriveKind::Root {
            root = Some(drive);
        } else {
            out.push(drive);
        }
    }
    out.sort_by(|a, b| crate::util::natural_cmp(&a.label, &b.label));

    let root = root.unwrap_or(Drive {
        label: "/".into(),
        path: PathBuf::from("/"),
        volume: String::new(),
        total: 0,
        free: 0,
        kind: DriveKind::Root,
    });
    let home_drive = drive_for_path(&out, &home).unwrap_or(&root);
    let home_entry = Drive {
        label: "~".into(),
        path: home.clone(),
        volume: "home".into(),
        total: home_drive.total,
        free: home_drive.free,
        kind: DriveKind::Home,
    };
    let mut list = vec![root, home_entry];
    list.extend(out);
    list
}
