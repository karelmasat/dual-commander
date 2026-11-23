//! The application icon (two blue panes with a yellow folder), generated in code
//! so there are no binary assets to maintain. The design is drawn on a 64×64 grid
//! and scaled with nearest-neighbour sampling, so every size has crisp edges.
//!
//! Used for the window icon (`main.rs`) and, through `examples/make_icon.rs`, for
//! the icons of the release packages (macOS `.icns`, Linux `.png`).

/// Size of the design grid.
const GRID: u32 = 64;

/// Colour of design-grid cell (`x`, `y`), both in `0..GRID`.
fn cell(x: u32, y: u32) -> [u8; 4] {
    const FRAME: [u8; 4] = [20, 40, 90, 255];
    const TITLE: [u8; 4] = [0, 84, 168, 255];
    const PANE: [u8; 4] = [245, 247, 250, 255];
    const FOLDER: [u8; 4] = [222, 170, 40, 255];
    const LINE: [u8; 4] = [120, 125, 135, 255];

    let border = x < 3 || y < 3 || x >= GRID - 3 || y >= GRID - 3;
    let divider = (31..=32).contains(&x);
    if border || divider {
        return FRAME;
    }
    if y < 12 {
        return TITLE;
    }
    // Folder in the left pane (with a tab on its top-left).
    if (22..44).contains(&y) && (8..27).contains(&x) && !(y < 26 && x > 16) {
        return FOLDER;
    }
    // File lines in the right pane, each one a little shorter.
    for (i, top) in [22u32, 30, 38, 46].into_iter().enumerate() {
        if (top..top + 3).contains(&y) && (37..57 - i as u32 * 3).contains(&x) {
            return LINE;
        }
    }
    PANE
}

/// The icon as `size`×`size` RGBA pixels (row-major, 4 bytes per pixel).
pub fn rgba(size: u32) -> Vec<u8> {
    assert!(size > 0, "icon size must be positive");
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            out.extend_from_slice(&cell(x * GRID / size, y * GRID / size));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(img: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        img[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn has_the_requested_size_and_is_opaque() {
        for size in [16, 32, 64, 256, 1024] {
            let img = rgba(size);
            assert_eq!(img.len(), (size * size * 4) as usize);
            assert!(img.chunks(4).all(|p| p[3] == 255), "size {size}");
        }
    }

    #[test]
    fn larger_sizes_scale_the_same_design() {
        let small = rgba(64);
        let big = rgba(1024);
        for (x, y) in [(0, 0), (10, 30), (20, 23), (40, 23), (45, 47), (60, 60), (31, 50)] {
            let s = pixel(&small, 64, x, y);
            // Centre of the corresponding 16×16 block.
            let b = pixel(&big, 1024, x * 16 + 8, y * 16 + 8);
            assert_eq!(s, b, "grid cell ({x}, {y})");
        }
        assert_eq!(pixel(&small, 64, 10, 30), [222, 170, 40, 255], "folder");
        assert_eq!(pixel(&small, 64, 5, 5), [0, 84, 168, 255], "title bar");
    }
}
