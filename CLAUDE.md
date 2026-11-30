# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

LumeView is a minimalist image viewer and basic editor (Rust, eframe/egui 0.31 with the `glow` backend). The shipped target is 64-bit Windows; Linux code paths exist but are not release-validated. Single crate, two binaries: `lumeview` (the app, `src/main.rs`, a thin entry point) and `lumeview-setup` (the EXE installer, `src/bin/lumeview-setup.rs`, gated behind the `installer` feature).

## Commands

```sh
cargo build --release --bin lumeview
cargo test --bin lumeview                       # all unit tests (they live in #[cfg(test)] modules inside src/)
cargo test --bin lumeview <name_substring>      # single test, e.g. `cargo test --bin lumeview filename_safety`
cargo clippy --all-targets -- -D warnings       # warnings are errors (CI runs this)
cargo fmt --check
```

- Always pass `--bin lumeview`: the setup binary needs `--features installer` and the `LUMEVIEW_INSTALLER_PAYLOAD` env var (set by `installer/build.ps1`).
- Some tests are `#[ignore]` benchmarks that need `LUMEVIEW_BENCH_DIR` / `LUMEVIEW_BENCH_JPEG`.
- Test fixtures are in `tests/fixtures/` and are loaded through `CARGO_MANIFEST_DIR`.
- `build.rs` embeds the `.ico` resources on Windows only and needs `windres` (GNU) or `rc.exe` (MSVC).
- Windows packaging: `powershell -File installer/build.ps1` (EXE installer; put the ImageMagick and jpegtran distributions under `tools/` first) and `msix/build.ps1` (Store MSIX).

## External tools

JPEG/PNG/WebP/GIF/BMP/TIFF/ICO decode natively through the `image` crate. Everything else (AVIF, JPEG XL, other formats through ImageMagick, batch conversion) and lossless JPEG crop/rotate (jpegtran) shell out to external executables. `backend::tool(name)` resolves them from `LUMEVIEW_<NAME>` env vars, then `tools/` beside the executable, then PATH. `backend::command()` wraps `Command` so that no console window appears on Windows. Native-format navigation must keep working when these tools are missing.

## Architecture

Module map (`src/`):

- `main.rs`: entry point only (window options, `eframe::run_native`).
- `app/`: the `eframe::App`. `mod.rs` (`App`, frame loop, `App::fail`), `state.rs` (state structs), `settings.rs` (`Settings`, persistence), `messages.rs` (`Message` and the handlers that apply job results), `input/` (`mod.rs`: keyboard dispatch, `App::perform`; `paint.rs`: pointer input of the paint tools), `actions/` (navigation, files, editing, view), `ui/` (menus, toolbar, canvas, status bar, widgets), `dialogs/` (one file per dialog).
- `jobs.rs`: background work (`Jobs`, `Reporter`). `publish.rs`: atomic file writes. `error.rs`: `Error`/`Result`.
- `shortcuts.rs`: key registry. `i18n/`: language, `t()`, `translations.json`. `platform/`: all OS-specific code.
- `loader.rs`: foreground and speculative (prefetch) decode workers, 256 MB cache keyed by path, size, mtime and revision; a navigation supersedes pending requests and stale results never replace the selected file; `Preload` (started in `main`) decodes the command-line file while the window opens. `pixels.rs`: whole-image pixel passes split into row bands on every core (RGBA expansion, EXIF orientation, ICC transform, display thumbnail, egui texture pixels); put new full-image passes there. `tiles.rs`: lazy 512 px original-pixel tiles for zoomed large images.
- `backend.rs`: disk I/O (load native or via ImageMagick, export and encoding per `Format`, JPEG info, lossless crop/rotate with `FileUndo`), plus `tool(name)` and `command()` for external executables. `model.rs`: pure, unit-tested viewer math and file logic (`Crop`, `Fit`, pan/zoom, natural-sort folder listing, filename validation).
- Editing: `editor/` (Paint panel: `mod.rs` state and tool shortcuts, `panel.rs` UI, `brush.rs` brush gestures, `selection.rs` Select tool and floating selection), `paint.rs` (CPU kernels), `remove.rs`, `heal_preview.rs`, `text_layer.rs`, `effects.rs`, `canvas_size.rs` (Canvas Size dialog state and the anchored resize), `panorama.rs`, `batch.rs`, `view_rotation.rs`.
- Metadata: `generation.rs` (AI text from PNG/EXIF), `ai_webp.rs`, `save_metadata.rs`, `jxl_metadata.rs` (write back), `image_details.rs`, `information_panel.rs` (display).
- Other: `comic.rs` (CBZ pages extracted to a temp dir), `save_guard.rs` (window closes only after pending writes succeed), `save_dialog.rs` (in-app Save As logic), `animation.rs`, `preferences.rs`, `ui_fonts.rs` (the bundled Japanese font `assets/fonts/lumeview-japanese.ttf`, a subset whose glyph coverage of the Japanese column is tested, plus system CJK fallbacks), `icons.rs`, `dialog_art.rs`.
- `bin/lumeview-setup.rs`: the EXE installer.

## Conventions that aren't obvious

- **No OS `cfg` outside `src/platform/`** (exceptions: `src/bin/` and `#[cfg(unix)]` tests). `unix.rs` and `windows/` implement the same functions and constants, re-exported as `platform::…`; callers never branch on the OS. It holds the color dialog, native Save dialog, printing, Pause key, locale, fonts, console hiding, no-clobber rename, file-drop detection and dialog parenting. Create file dialogs with `platform::file_dialog()`, never `rfd::FileDialog::new()`. On Linux: Save uses the in-app `Dialog::SaveAs`; fonts come from `fc-match` (`platform/fontconfig.rs`, also the CJK fallback in `ui_fonts.rs`); locale from `LC_ALL`/`LC_MESSAGES`/`LANG`; `parent_window.rs` parents the portal dialogs to the main window. On Windows, the Shell Save dialog (`windows/save_dialog.rs`) takes its filter order from `save_filter.rs`, which is also compiled for the tests on every OS.
- **Printing:** `platform::print` reports a `PrintProgress` through its callback. On Linux it goes through the XDG Print portal (`print_portal.rs`: one-page PDF built in Rust, sent with `ashpd`). On Windows a worker writes a PNG snapshot and returns `PrintProgress::FinishOnUiThread`, and the UI thread opens the Shell print dialog (handled in `App::on_printed`).
- **Background work** goes through `jobs::Jobs<Message>`: `spawn(work)` runs a closure on a thread and delivers its `Message`; `sender()` gives a `Reporter` for jobs that report several times. Each send requests a repaint and the UI thread drains with `Jobs::drain` each frame. Never call `std::thread::spawn` plus a channel by hand. Generation counters (e.g. `animation_generation`) discard stale results after navigation.
- **Repainting:** the window paints only on input, job/loader results and time-based changes. For something that changes on screen later, call `app::repaint_when_due(ctx, delay)` (or add it to `App::schedule_repaint`), never a periodic `request_repaint_after` poll; a viewport command such as the title also triggers a frame, so send it only when it changes.
- **Writing files:** `publish::stage_in(dir, suffix)` creates a temp file beside the destination, then `publish(staged, dest, Collision)` or `publish_numbered(…)` moves it into place and applies permissions through `platform::apply_published_mode` (staged files are 0600 on Unix). Do not call `persist` directly. `Collision::Replace` overwrites; `Collision::Refuse` fails and leaves an existing file alone.
- **Errors:** core modules return `error::Result<T>` (`backend::Result` is the same type). `Error::user_message()` is the text for the dialog, translated for the calling thread, so call it on the UI thread. In the app layer report with `App::fail(error)`, which opens the error dialog. Use `Error::Message`/`Detailed` for user-facing text (English source), `Error::Other` for non-I/O failures.
- **English is the source language for UI strings.** Write UI text in English and wrap it in `i18n::t("…")`; it is also the key. `src/i18n/translations.json` maps each English text to `pt`, `es`, `fr`, `de`, `it` and `ja` (English needs no entry column). Threads other than the UI thread translate to English. Run-time assembled text (`Export …`, `Image saved: …`, `Converting …`, `Manual zoom…`) goes through templates in `i18n/mod.rs` that look up their fixed part in the same table; trailing `...`/`…` are stripped before lookup. To add a string: write it with `t()` (or in `Error::Message`/`Detailed`), add the entry with all six translations to `translations.json` (texts identical in every language go in `SAME_IN_EVERY_LANGUAGE` in the i18n tests), add its expected output to `tests/fixtures/i18n_golden.json`, and run the tests. `every_ui_string_has_all_languages` scans `src/` for call sites and fails on a missing or empty entry; `golden_translations_unchanged` fails on any unintended change, so update the golden file only for a deliberate translation change.
- **Shortcuts:** `shortcuts.rs` is the registry: `Action`, `SHORTCUTS` (default key plus the label shown for remappable entries), the F1 list (`HELP` for registry-backed rows, `HELP_ONLY` for rows with no action), menu labels (`shortcuts::label`) and dispatch (`action_for`, run by `App::perform` in `app/input/mod.rs`). Remaps are persisted in `Settings.shortcuts`, keyed by the default key string, so the identity remap equals the defaults; invalid maps fall back to defaults. When you add or change a shortcut, update the registry and the README tables.
- **Settings persistence:** `Settings` and `ToolbarButtons` (`app/settings.rs`) use `#[serde(default)]` and persist through eframe storage, so new fields need sensible defaults and old saved JSON must still deserialize. The test `current_release_settings_round_trip` loads `tests/fixtures/settings_v0_38_11.json` and must keep passing.
- **Dialogs:** one file per dialog in `app/dialogs/`; `Dialog` enum and the shared frame live in `dialogs/mod.rs`. A dialog's render returns `Outcome::{Keep, Close}`. `show_dialogs` takes the dialog out of `feedback.dialog` while it renders and puts it back on `Keep`; on `Close`, anything the dialog stored in `feedback.dialog` meanwhile (a follow-up dialog) stays.
- **Comments:** only document the code as it is (`///`, `//!`) or explain an unavoidable non-obvious step. No history ("previously", "for now", "now"), no references to discussions, tickets, plans, tasks or tools, and no comments that merely restate the code. Write them in English.
- **Line endings:** LF only, enforced by `.gitattributes`.
- **`app_id` is `LumeView`:** eframe derives the settings directory from it (`~/.local/share/lumeview` on Linux), so changing it silently resets users' settings. It must also match `packaging/linux/LumeView.desktop`.
- **CI:** `.github/workflows/ci.yml` runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and the tests on Linux; on Windows it runs `cargo clippy --bin lumeview -- -D warnings` and builds the tests (`cargo test --bin lumeview --no-run`) without running them. Keep all of them clean; `src/platform/windows/` is compiled only by the Windows job.
- **Linux releases are automated:** `.github/workflows/release.yml` builds the PKGBUILD in an Arch container and publishes a release on tags `vX.Y.Z-linux.N` (or manually with an existing tag). `sync-upstream.yml` runs daily and only announces upstream: for each new flavw/LumeView release it pushes the tag `upstream-vX` at the upstream commit, writes a job summary with the release and compare links and fails once to notify the owner; upstream is never merged automatically. To integrate a release by hand, merge its tag (`git merge vX.Y.Z` from the `upstream` remote), port the changes into this structure, and push the `upstream-vX.Y.Z` marker tag at the upstream commit so the job does not announce it. Upstream writes UI text in Portuguese: port each new literal as English source text with the Portuguese as its `pt` translation.
- **Linux packaging:** `packaging/arch/PKGBUILD` (`lumeview-git`) installs the binary, the `.desktop` file (MIME types mirror `model::supported` and `EXTRA_EXTENSIONS`) and hicolor icons extracted from `assets/lumeview.ico`.
- **Release bumps** (commits titled `Release X.Y.Z: …`) update the version in `Cargo.toml` (plus `Cargo.lock`), `installer/STORE-INSTALLER.md`, `installer/install.ps1` (`DisplayVersion`) and `msix/AppxManifest.xml` (`X.Y.Z.0`). Update `README.md` when features or shortcuts change.
- Dialog artwork in `assets/dialogs/` is documented in `assets/dialogs/README.md` (generation prompts and display sizes); textures are decoded lazily on first open.
