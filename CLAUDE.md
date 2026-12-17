# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Dual Commander: a cross-platform (Linux/Windows/macOS) Total Commander-style dual-pane file manager in Rust, built on **egui/eframe 0.37 with the glow (OpenGL) backend**. The central requirement is **Total Commander keyboard behaviour**. `README.md` holds the user-facing feature list, the shortcut table and the list of known differences from TC.

## Commands

```sh
cargo build                      # debug build (dependencies are built with opt-level 2, see Cargo.toml)
cargo build --release
cargo run -- [LEFT_DIR] [RIGHT_DIR]
cargo test                       # whole suite (unit + integration tests)
cargo test --lib app::tests      # keyboard / UI tests only
cargo test --test file_ops       # one integration test file (tests/file_ops.rs)
cargo test f5_copies             # tests whose name contains "f5_copies"
cargo clippy --all-targets
cargo fmt
# Cross-platform compile checks (no linker needed; the targets are installed):
cargo check --target x86_64-pc-windows-gnu
cargo check --target x86_64-apple-darwin
.github/scripts/package.sh linux # release package into dist/ (as CI does)
docker run --rm -v "$PWD":/repo -w /repo rhysd/actionlint:latest   # lint workflow changes
```

Platform-specific code is selected with `#[cfg(windows)]`, `#[cfg(unix)]` and `#[cfg(target_os = "macos")]` (in `drives.rs`, `listing.rs`, `util.rs`, `viewer.rs`, `ops.rs`, `app.rs`, `app_ui.rs` and the macOS-only `native_menu.rs`), so a change that touches those must pass `cargo check` for the other targets too.

## Testing (mandatory)

**Every new feature or bug fix must come with tests in the same change, and `cargo test` must pass before the work is finished.** A project Stop hook (`.claude/settings.json` → `.claude/hooks/run-tests.sh`) enforces this:
- It runs `cargo test` whenever `src/`, `tests/` or `Cargo.*` changed since the last green run.
- If tests fail, the hook blocks finishing and feeds the failure output back to Claude. After 3 failed attempts in a row it stops blocking and only warns the user.
- Don't weaken or delete tests to get the hook green. Fix the code, or fix the test if it encoded the wrong behaviour.

Where tests go:
- **Keyboard shortcuts and other UI behaviour → `src/app/tests.rs`.**
  - The harness (`harness()` / `H`) builds the real `App` around temp directories (`left/` and `right/`). It runs full frames headlessly through `App::hook_input` and `egui::Context::run_ui`, the same path the real app's `raw_input_hook` uses.
  - Use `press(key, mods)` and `key_text(key, physical_key, mods, text)` to imitate exactly what egui-winit sends. Pass `physical_key: Some(Key::Plus)` to mean the numpad.
  - Other helpers: `type_text`, `answer_input` (fill in and confirm the open input dialog), `wait_ops` (wait for background file operations), `click` / `row_pos` for the mouse.
  - Every new shortcut or `Action` needs a test here.
- **Pure logic → integration tests in `tests/`**, written against the library crate (`dual_commander::…`):
  - `listing_panel.rs`: listing, sorting, tab state.
  - `file_ops.rs`: background operations, answering their questions through `answer_tx`.
  - `search_rename.rs`: Find Files and Multi-Rename.
  - `cli.rs`: command-line flags of the real binary. The release smoke test depends on the exact `--version` output.
  - Shared helpers live in `tests/common/mod.rs`.
- **Module internals → `#[cfg(test)] mod tests` inside the module**, as in `viewer.rs` (private scroll and search state), `util.rs` and `multirename.rs`.
- Platform-specific behaviour (hidden dotfiles, permissions, symlinks) goes behind `#[cfg(unix)]` / `#[cfg(windows)]` so the suite passes on every OS.
- Tests must not touch the user's real files or trash. Use `tempfile::tempdir()`. The app harness sets `delete_to_trash = false`.

## CI and releases

`.github/workflows/ci.yml` runs on GitHub Actions:
- **Pull requests to `master`:** `cargo fmt --check`, then `cargo clippy --all-targets -- -D warnings` and `cargo test` on Linux, Windows and macOS. Keep clippy clean for all three targets (the cross `cargo clippy --target …` commands work locally).
- **Pushes to `master`:** the same checks, then `.github/scripts/package.sh <linux|windows|macos>` builds the three packages and uploads them as artifacts.
- **Releases:** if `version` in `Cargo.toml` has no `v<version>` tag yet, the push also creates a GitHub release with the packages. `release-notes.sh` writes the notes from the commit messages since the previous tag.
  - **Changing the version publishes a release.** Don't bump it unless the user asks for a release.
  - Bump `Cargo.lock` along with it (`cargo build`).
- **Packaging details:**
  - Linux packages are built on `ubuntu-22.04`, so they need glibc 2.35 or newer.
  - macOS gets a universal `.app`, ad-hoc signed and not notarized.
  - Every package is smoke-tested with `--version`.
  - The icon comes from `src/icon.rs`, exported by `examples/make_icon.rs`.

## egui 0.37 API notes

The egui API changed a lot after 0.31. Check the real sources in `~/.cargo/registry/src/*/egui-0.37.*` and don't rely on older examples:
- `eframe::App::ui(&mut self, ui: &mut egui::Ui, frame)` replaces `update`.
- Panels: `egui::Panel::top/bottom/left/right(id).show(ui, ..)` and `egui::CentralPanel::default().show(ui, ..)`.
- Menus: `egui::MenuBar::new().ui(ui, ..)`. To close a menu: `ui.close()`.
- Dialogs use `egui::Modal`.
- Ids: `Id::unique(..)`, because `Id::new` is deprecated.
- Dropped files arrive as `RawInput::dropped_files: Vec<DroppedFileHandle>`. `egui::DroppedFile` is a trait: call `.path()` on it; there is no struct with fields.
- Painter calls take `CornerRadius` and `StrokeKind`. Text measurement: `ui.fonts_mut(|f| ..)`.
- `RawInput` has no `modifiers` field. Modifier state arrives as `Event::ModifiersChanged` (and is reset by `Event::WindowFocused(false)`). `App::hook_input` tracks it, and the test harness sends `ModifiersChanged` at the start of every frame.
- Every `FullOutput` from a headless `Context::run_ui` must have `textures_delta.clear()` called on it, or epaint panics when it is dropped (debug builds).
- Don't use `Response::double_clicked()` for panel rows. egui's click counter ignores position for triple clicks, so a quick click on one row followed by a double-click on another counts as a triple click. The panel list detects a double-click itself (`App::last_click`: same side and row within `max_double_click_delay`).
- egui 0.37 and sysinfo 0.40 need Rust 1.95 (`rust-version` in Cargo.toml). sysinfo's `Disks::new_with_refreshed_list()` returns a `Result`.

## Architecture

The crate is a library (`src/lib.rs`) plus a thin binary (`src/main.rs`, window setup only). This lets the integration tests in `tests/` use the modules. `App::new` (eframe) and `App::with_state` (tests) both build the app.

### Keyboard routing (the most important mechanism)
TC-style keys can't go through normal egui focus handling. egui would steal Tab for focus traversal, and typed letters have to reach the command line. The routing works like this:
- `App::raw_input_hook` → `App::hook_input` (`app.rs`). In **panel mode** (`App::panel_mode()`: no dialog, no inline rename, no foreground file operation), every `Key`/`Text`/`Copy`/`Cut`/`Paste` event is removed from egui's input and pushed onto `key_queue`. In any other mode, events go to egui widgets as usual.
- `process_keys` drains the queue at the start of each frame. A `Key` event that `handle_key` consumes also swallows the `Text` event right after it (for example, Space or Num+ must not type a character). If a key opens a dialog partway through the queue, the remaining events go into `reinject`, and the next frame's hook puts them back in front of egui's input.
- `handle_key` is the TC key map. It turns key + modifiers into an `Action`. Cursor movement, command-line editing and quick search are handled directly. On macOS, Cmd works as Ctrl.
- egui-winit quirks you have to handle:
  - Ctrl+C and Ctrl+X arrive as `Event::Copy` and `Event::Cut`, not as `Key` events.
  - On Windows, Shift+Del arrives as `Event::Cut`.
  - Ctrl+V arrives only as `Event::Paste(text)`, and only when the clipboard holds text. That's why copying files also puts their paths on the system clipboard.
  - Numpad + is recognisable through `physical_key == Some(Key::Plus)`. Numpad −, * and / look the same as the main-keyboard keys (see the README's differences section).
  - The command line is a custom-drawn field (`App::cmd`, `cmd_cursor`), not an egui `TextEdit`.

### Actions and dialogs
- Menus, function-key buttons, context menus and keys all go through `App::action(ctx, Action)` (`app.rs`). Add new features as an `Action` variant and dispatch them from there.
- The main menu is described once, as data, in `App::menu_model` (`menu.rs`). Add menu entries there, not in drawing code:
  - Linux and Windows: `App::menu_bar` draws it as an egui menu bar inside the window.
  - macOS: `native_menu.rs` puts it into the system menu bar with `muda`. About and Quit move to the application menu (`menu::macos_menus`). Clicks arrive over a channel and go through `App::menu_clicked`, which ignores them while a dialog is open. The native items have no key equivalents: macOS would match them before `hook_input`, bypassing the TC key map.
  - The tests have no native menu (it needs NSApp on the main thread), so on macOS they draw the in-window menu too.
- Dialogs (`dialogs.rs`) never touch `App` directly:
  1. `App::dialog_ui` takes `self.dialog` out of the app.
  2. `dialogs::show` returns a `DlgOut`.
  3. `App::handle_dialog_out` carries out the result.

  Input dialogs carry an `InputKind` that says what to do with the entered value.
- `app_ui.rs` contains only drawing and mouse handling (`impl App` continues there). Panel lists are painted by hand with virtual rows, not with egui widgets.

### Panel data model (`panel.rs`, `listing.rs`)
- `Location` is one of three kinds:
  - `Fs(path)`: a real directory.
  - `Archive { archive, inner }`: inside a zip; `inner` uses `/` separators.
  - `List { base, items }`: search results ("feed to listbox") or the Ctrl+B branch view.
- `Location::fs_dir()` gives the nearest real directory.
- Each `Panel` has `tabs`. Each `Tab` has two lists:
  - `all`: everything read from disk, with hidden files already filtered out.
  - `entries`: what is shown, after the quick filter, the show filter and sorting.

  Selection and computed directory sizes live on `Entry` and are copied back from `entries` to `all` (`sync_to_all`) before every reload or rebuild. Use `Tab::load` / `rebuild_view` / `navigate`; don't edit `entries` structurally. The `..` entry is `Entry::is_up` and is never selected.
- `Tab::targets()` gives the selected entries, or the entry under the cursor if nothing is selected. This is TC's rule for which files an operation applies to.

### Background work
All background jobs send progress back through shared state and call `ctx.request_repaint()`:
- `ops.rs`: file operations run on a thread. Progress goes into `Arc<Mutex<Progress>>`. When the worker needs to ask something (overwrite? error?), it sets `Progress::question` and blocks until an `Answer` arrives over an mpsc channel. `App::poll` picks up finished operations, reloads both panels and clears the source selection.
- `search.rs` (Find files) and `SizeJob` (directory sizes for Space and Ctrl+L) follow the same pattern.
- `drives.rs` refreshes the drive list every 3 seconds on its own thread, so a hung network mount never blocks the UI.
- Auto-refresh compares each panel directory's mtime with `Tab::stamp` about once per second.

### Lister (`viewer.rs`)
- Each Lister runs in its own OS window via `ctx.show_viewport_immediate` (`App::viewers_ui`). The same `Viewer` is drawn inside a panel for Ctrl+Q quick view (`embedded_ui`).
- Files over 16 MB are memory-mapped. Text is **never indexed**: the view position is a byte offset (`top`, plus `sub` for wrapped rows), and only the visible lines are decoded each frame. `line_end` / `line_start_containing` force a break in lines longer than `MAX_LINE` bytes, so scrolling up stays consistent.
- UTF-16 files are converted to a UTF-8 buffer (`utf8`) for text mode only; binary and hex modes always show the raw bytes.
- Search uses `regex::bytes`. For single-byte encodings, the pattern is built from the encoded bytes, with case variants as alternations.

### Persistence
- `config::Persisted` holds settings, the panels' tabs, the hotlist and history. It is saved through eframe's storage under `STORAGE_KEY` (in `App::save`). If you change its shape, keep `#[serde(default)]` working, or change the key.
