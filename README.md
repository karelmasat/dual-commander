# Dual Commander

A fast, cross-platform (Linux, Windows, macOS) dual-pane file manager written in
Rust, modelled on **Total Commander**: two file panels, a drive bar above each
panel, a command line, a function-key bar, a fast built-in file viewer (Lister)
and, above all, the **Total Commander keyboard shortcuts**.

The GUI uses [egui](https://github.com/emilk/egui) / eframe with the OpenGL
(glow) backend, so the result is a single native executable with no runtime
dependencies.

## Features

* **Dual panels** with full view (Name / Ext / Size / Date / Attr) and brief
  (multi-column) view, folder **tabs**, sorting by name / extension / date / size,
  natural ("file2 < file10") ordering, hidden-file toggle, auto-refresh when the
  directory changes on disk.
* **Drive bar** for each panel: drive letters on Windows (fixed / removable /
  network / CD), mounted volumes on Linux (`/`, `~`, `/media/...`, `/mnt/...`) and
  macOS (`/Volumes/...`) with free space. Drives are refreshed on a background
  thread, so a hung network mount never freezes the UI.
* **File operations** on a background thread with progress, speed, cancel,
  "Background" mode and Total Commander style questions (*Overwrite / Overwrite
  All / Overwrite All Older / Skip / Skip All / Cancel*, *Retry* on errors).
  Copy, move (rename when on the same file system), delete to trash or
  permanently, create directories, inline rename.
* **Lister (F3)** — opens multi-gigabyte files instantly: large files are
  memory-mapped and only the visible lines are decoded each frame (no
  indexing). Text / binary / hex / image modes, line wrap, encodings (UTF-8,
  UTF-16 LE/BE, Windows-1250/1252, ISO-8859-1/2, KOI8-R, IBM866) with
  auto-detection, forward/backward search (case-insensitive, hex), next/previous
  file. Each Lister opens in its own window.
* **Quick view panel** (Ctrl+Q), **quick search** (Alt+letters), **quick filter**
  (Ctrl+S), show filters (Ctrl+F10/F11/F12).
* **Zip archives**: browse inside like a directory (Enter / Ctrl+PgDn), view and
  extract files (F5), pack (Alt+F5) and unpack (Alt+F9).
* **Find files** (Alt+F7) by masks (`*.txt *.md | *.bak`) and text inside files,
  with *Go to file*, *View* and *Feed to listbox*.
* **Multi-Rename tool** (Ctrl+M) with TC placeholders (`[N]`, `[N2-5]`, `[E]`,
  `[C]`, `[P]`, `[Y][M][D]`, `[U]`, ...), search & replace (optionally regex),
  case conversion, counter, live preview and undo.
* Directory hotlist (Ctrl+D), directory history (Alt+Down, Alt+Left/Right),
  compare directories (Shift+F2), branch view (Ctrl+B), occupied space (Ctrl+L,
  Space on a directory), file properties (Alt+Enter), file clipboard
  (Ctrl+C / Ctrl+X / Ctrl+V), drag & drop between panels and from other apps.
* Command line: typed letters go to the command line like in TC; `cd <dir>`
  changes the panel directory; Enter runs a command, Shift+Enter runs it in a
  terminal window that stays open.
* Light (classic TC) and dark theme, adjustable font size, persistent state
  (panel paths, tabs, sorting, hotlist, history, window size).

## Download

Ready-made builds are on the GitHub **Releases** page:

* **Windows**: `dual-commander-<version>-windows-x86_64.exe`. No installation needed; just run it.
* **macOS** (Intel and Apple Silicon, 10.13+): `dual-commander-<version>-macos-universal.zip`.
  Unzip it and move *Dual Commander* to *Applications*. The app is not notarized by
  Apple, so the first time, right-click it and choose *Open* (or use *System Settings →
  Privacy & Security → Open Anyway*).
* **Linux** (x86_64, glibc 2.35+: Ubuntu 22.04, Debian 12, Fedora 36 or newer):
  `dual-commander-<version>-linux-x86_64.tar.gz`. Unpack it and run `./dual-commander`. To
  add it to the application menu, copy `dual-commander` to `~/.local/bin/`,
  `dual-commander.desktop` to `~/.local/share/applications/` and `dual-commander.png`
  to `~/.local/share/icons/hicolor/256x256/apps/`.

Builds of every commit to `master` are attached to its run on the *Actions* tab
(section *Artifacts*).

## Building

You need a Rust toolchain, 1.95 or newer (egui 0.37 requires it): <https://rustup.rs>.
Distribution packages are often older; install with rustup if `rustc --version`
is below 1.95.

```sh
cargo build --release
./target/release/dual-commander            # Linux / macOS
target\release\dual-commander.exe          # Windows
```

Optional start directories: `dual-commander [LEFT_DIR] [RIGHT_DIR]`.

Run the test suite with `cargo test`. It includes headless end-to-end tests of
the keyboard shortcuts (`src/app/tests.rs`) and integration tests for listing,
file operations, search and multi-rename (`tests/`).

### CI and releases

GitHub Actions (`.github/workflows/ci.yml`):

* **Every pull request to `master`**: `cargo fmt --check`, then `cargo clippy` (warnings
  are errors) and `cargo test` on Linux, Windows and macOS.
* **Every push to `master`**: the same checks, then the three packages are built
  (`.github/scripts/package.sh`) and attached to the run as artifacts.
* **Release**: when a push to `master` contains a `version` in `Cargo.toml` that has
  no release yet, the workflow creates the tag `v<version>` and a GitHub release
  with the three packages. The release notes list the commit messages since the
  previous release.

To publish a new version:

1. In a pull request, change `version` in `Cargo.toml` (for example `0.1.0` → `0.2.0`)
   and run `cargo build` so that `Cargo.lock` picks up the new version.
2. Merge the pull request into `master`. The release `v0.2.0` appears on the
   *Releases* page once the builds finish.

A version with a suffix, such as `0.2.0-beta.1`, is published as a *pre-release*.
Its notes list the commits since the previous tag, while a stable version's
notes go back to the previous stable release.

To build a package locally, run `.github/scripts/package.sh linux` (or `macos` on a
Mac, or `windows` in Git Bash). The result goes to `dist/`.

Platform notes:

* **Linux**: works on X11 and Wayland. No `-dev` packages are needed to build;
  at runtime the usual desktop libraries (libGL/EGL, libxkbcommon, libX11 or
  libwayland) are loaded dynamically.
* **Windows**: builds with the MSVC toolchain out of the box. Release builds
  are GUI-subsystem executables (no console window).
* **macOS**: `cargo build --release`; Cmd works like Ctrl for all shortcuts.
  Use the Fn key (or enable "Use F1, F2, etc. keys as standard function keys")
  for F-keys. The menu is in the macOS menu bar at the top of the screen, with
  About and Quit in the application menu. Its items show no shortcut keys:
  macOS would act on a menu shortcut before the Total Commander key handling
  sees the key. The standard Cmd+Q (quit) and Cmd+H (hide) of the application
  menu take precedence over Ctrl+Q and Ctrl+H, so use the Control key for those
  two.

## Keyboard shortcuts

Press **F1** in the application for the complete list. The most important ones:

| Key | Action |
| --- | --- |
| F3 / Shift+F3 | View (Lister) / view only the file under cursor |
| F4 / Shift+F4 | Edit / create new file and edit |
| F5 / Shift+F5 | Copy / copy within the same directory |
| F6 / Shift+F6 | Move or rename / rename in place |
| F7 | New folder |
| F8, Del / Shift+F8, Shift+Del | Delete to trash / delete permanently |
| Alt+F1 / Alt+F2 | Change drive of the left / right panel |
| Alt+F5 / Alt+F9 | Pack into zip / unpack |
| Alt+F7 | Find files |
| Alt+F8 | Command line history |
| Shift+F2 | Compare directories |
| Tab | Switch panels |
| Enter | Open directory / archive / file, run the command line |
| Backspace, Ctrl+PgUp | Parent directory |
| Ctrl+PgDn | Open directory / archive under cursor |
| Ctrl+\\ | Root directory |
| Ctrl+Left / Ctrl+Right | Show directory under cursor in the left / right panel |
| Alt+Left / Alt+Right / Alt+Down | History back / forward / list |
| Ctrl+D | Directory hotlist |
| Ctrl+U | Swap panels |
| Insert, Space | Select (Space on a directory also computes its size) |
| Shift+arrows / PgUp / PgDn / Home / End | Select while moving |
| Num+ / Num- / Num* / Num/ | Select group / unselect group / invert / restore |
| Ctrl+A, Ctrl+Num+ / Ctrl+Num- | Select all / unselect all |
| Alt+Num+ / Alt+Num- | Select / unselect same extension |
| Alt+letters | Quick search |
| Ctrl+S | Quick filter |
| Ctrl+F1 / Ctrl+F2 | Brief / full view |
| Ctrl+F3 … Ctrl+F7 | Sort by name / ext / date / size / unsorted |
| Ctrl+F10 / F11 / F12 | Show all / programs / custom mask |
| Ctrl+H | Toggle hidden files |
| Ctrl+Q | Quick view panel |
| Ctrl+B | Branch view (all files in subdirectories) |
| Ctrl+L | Calculate occupied space |
| Ctrl+M | Multi-Rename tool |
| Ctrl+T / Ctrl+W / Ctrl+Tab | New tab / close tab / next tab |
| Ctrl+Up | Open directory under cursor in a new tab |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut / paste files |
| Ctrl+Enter / Ctrl+Shift+Enter / Ctrl+P | Name / full path / current path to the command line |
| Alt+Enter | Properties |
| Ctrl+R, F2 | Reread |
| Alt+F4 | Exit |

Lister: `1` text, `2` binary, `3` hex, `4` image, `W` wrap, `F7` find,
`F3`/`Shift+F3` find next/previous, `N`/`P` next/previous file, `+`/`-` font
size or zoom, `Esc` close.

### Differences from Total Commander

* Numpad `-` and `/` cannot be told apart from the main keyboard keys by the
  GUI toolkit; `-` (with an empty command line) unselects a group, `/` restores
  the selection only on Windows (on Unix it starts an absolute path in the
  command line). Restore selection is also in the *Mark* menu.
* Archives: zip only; adding files into an existing archive with F5 is not
  supported (use Alt+F5).
* FTP, plugins, the separate directory tree and the button bar are not
  implemented.

## Project layout

| File | Purpose |
| --- | --- |
| `src/main.rs` | Entry point, command-line flags, window options |
| `src/app.rs` | Application state, TC key map, all actions |
| `src/app_ui.rs` | Drawing: menu, drive bars, panels, command line, progress |
| `src/menu.rs`, `src/native_menu.rs` | Main menu contents; the macOS menu bar |
| `src/panel.rs` | Panel / tab state: cursor, selection, history, filters |
| `src/listing.rs` | Directory, zip-archive and list sources, sorting |
| `src/ops.rs` | Background copy / move / delete / pack / unpack |
| `src/viewer.rs` | Lister: memory-mapped text / binary / hex / image viewer |
| `src/dialogs.rs` | Modal dialogs and the F1 help |
| `src/search.rs` | Find files |
| `src/multirename.rs` | Multi-Rename tool |
| `src/drives.rs` | Drive / mount point list |
| `src/config.rs`, `src/theme.rs`, `src/util.rs` | Settings, colours, helpers |
| `src/icon.rs`, `examples/make_icon.rs` | Generated application icon; PNG / macOS iconset export for packaging |
| `.github/workflows/ci.yml`, `.github/scripts/` | CI, packaging and releases |

## License

MIT, see [LICENSE](LICENSE).
