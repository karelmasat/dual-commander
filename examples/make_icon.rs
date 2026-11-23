//! Writes the application icon as PNG files for the release packages.
//!
//!     make_icon <SIZE> <OUT.png>    one PNG of SIZE×SIZE pixels
//!     make_icon iconset <DIR>       a macOS AppIcon.iconset (16…1024 px),
//!                                   to be turned into .icns with `iconutil`
//!
//! Used by `.github/scripts/package.sh`.

use std::path::Path;

fn write_png(size: u32, out: &Path) -> Result<(), String> {
    let rgba = dual_commander::icon::rgba(size);
    image::save_buffer(out, &rgba, size, size, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("{}: {e}", out.display()))
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [cmd, dir] if cmd == "iconset" => {
            let dir = Path::new(dir);
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            for size in [16, 32, 128, 256, 512] {
                write_png(size, &dir.join(format!("icon_{size}x{size}.png")))?;
                write_png(size * 2, &dir.join(format!("icon_{size}x{size}@2x.png")))?;
            }
            Ok(())
        }
        [size, out] => {
            let size: u32 = size.parse().map_err(|_| format!("invalid size: {size}"))?;
            if size == 0 || size > 4096 {
                return Err(format!("size must be 1..=4096, got {size}"));
            }
            write_png(size, Path::new(out))
        }
        _ => Err("usage: make_icon <SIZE> <OUT.png> | make_icon iconset <DIR>".into()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("make_icon: {e}");
        std::process::exit(2);
    }
}
