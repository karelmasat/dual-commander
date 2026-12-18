//! Build script: on Linux, let the linker find libxkbcommon when only the
//! runtime library is installed.
//!
//! GPUI's Linux backend links `xkbcommon` and `xkbcommon-x11`. Distributions put
//! the unversioned `libxkbcommon.so` link only into their development packages
//! (`libxkbcommon-dev`); the runtime packages, installed on every desktop, have
//! `libxkbcommon.so.0`. When the unversioned file is missing, this script creates
//! it in `OUT_DIR`, pointing at the runtime library. The binary then needs the
//! same `libxkbcommon.so.0` at run time as it would after a normal link.

#[cfg(unix)]
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(unix)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        link_runtime_libs(&["xkbcommon", "xkbcommon-x11"]);
    }
}

#[cfg(unix)]
fn link_runtime_libs(libs: &[&str]) {
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("link");
    let dirs = lib_dirs();
    let mut added = false;
    for lib in libs {
        let dev = format!("lib{lib}.so");
        if dirs.iter().any(|d| d.join(&dev).exists()) {
            continue;
        }
        let Some(runtime) = dirs.iter().map(|d| d.join(format!("{dev}.0"))).find(|p| p.exists()) else {
            continue;
        };
        if std::fs::create_dir_all(&out).is_err() {
            return;
        }
        let link = out.join(&dev);
        let _ = std::fs::remove_file(&link);
        if std::os::unix::fs::symlink(&runtime, &link).is_ok() {
            added = true;
        }
    }
    if added {
        println!("cargo:rustc-link-search=native={}", out.display());
    }
}

/// Library directories of the target (Debian/Ubuntu multiarch first).
#[cfg(unix)]
fn lib_dirs() -> Vec<PathBuf> {
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let triplet = format!("{arch}-linux-{env}");
    [
        format!("/usr/lib/{triplet}"),
        format!("/lib/{triplet}"),
        "/usr/lib64".into(),
        "/lib64".into(),
        "/usr/lib".into(),
        "/lib".into(),
    ]
    .into_iter()
    .map(PathBuf::from)
    .filter(|d| d.is_dir())
    .collect()
}
