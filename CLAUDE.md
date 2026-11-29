# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

LumeView is a minimalist image viewer and basic editor (Rust, eframe/egui 0.31 with the `glow` backend). The shipped target is 64-bit Windows; Linux code paths exist but are not release-validated. Single crate, two binaries: `lumeview` (the app, `src/main.rs`) and `lumeview-setup` (the EXE installer, `src/bin/lumeview-setup.rs`, gated behind the `installer` feature).

## Commands

```sh
cargo build --release --bin lumeview
cargo test --bin lumeview                       # all unit tests (they live in #[cfg(test)] modules inside src/)
cargo test --bin lumeview <name_substring>      # single test, e.g. `cargo test --bin lumeview filename_safety`
cargo clippy --bin lumeview -- -D warnings      # warnings are errors
```

- Always pass `--bin lumeview`: the setup binary needs `--features installer` and the `LUMEVIEW_INSTALLER_PAYLOAD` env var (set by `installer/build.ps1`).
- Some tests are `#[ignore]` benchmarks that need `LUMEVIEW_BENCH_DIR` / `LUMEVIEW_BENCH_JPEG`.
- Test fixtures are in `tests/fixtures/` and are loaded through `CARGO_MANIFEST_DIR`.
- `build.rs` embeds the `.ico` resources on Windows only and needs `windres` (GNU) or `rc.exe` (MSVC).
- Windows packaging: `powershell -File installer/build.ps1` (EXE installer; put the ImageMagick and jpegtran distributions under `tools/` first) and `msix/build.ps1` (Store MSIX).

## External tools

JPEG/PNG/WebP/GIF/BMP/TIFF/ICO decode natively through the `image` crate. Everything else (AVIF, JPEG XL, other formats through ImageMagick, batch conversion) and lossless JPEG crop/rotate (jpegtran) shell out to external executables. `backend::tool(name)` resolves them from `LUMEVIEW_<NAME>` env vars, then `tools/` beside the executable, then PATH. `backend::command()` wraps `Command` so that no console window appears on Windows. Native-format navigation must keep working when these tools are missing.

## Architecture

- **`main.rs`** (~3.8k lines) holds the `App` struct (an `eframe::App`), the `Settings` struct, the `Dialog` enum, and nearly all UI and input handling. Feature modules expose mostly pure logic and are called from here.
- **Concurrency pattern:** long work runs on `std::thread::spawn` and reports back through one `mpsc` channel of `Message` variants (`Painted`, `Saved`, `Batch*`, `Lossless`, …), followed by `ctx.request_repaint()`. The UI thread drains `rx` each frame. Generation counters (e.g. `animation_generation`) discard stale results after navigation.
- **`loader.rs`** runs separate foreground and speculative (prefetch) decode workers with a 256 MB cache budget. Cache keys include path, size, mtime and revision. A navigation supersedes pending requests, and stale results must never replace the selected file.
- **`tiles.rs`** prepares 512 px original-pixel tiles lazily, off the UI thread, for zoomed views of large images.
- **`backend.rs`** handles disk I/O: load (native or through ImageMagick), export and encoding options per `Format`, JPEG info parsing, lossless crop/rotate with `FileUndo`. Core modules return `crate::error::Result<T>` (re-exported as `backend::Result`) with the `Error` enum of `error.rs`; `Error::user_message()` is the text the error dialog shows, translated in the language of the calling thread, so call it on the UI thread.
- **`model.rs`** is pure, unit-tested viewer math and file logic: `Crop`, `Fit` zoom modes, pan/zoom/scale, wheel actions, folder listing with natural sort, filename validation.
- **Editing:** `editor.rs` holds the Paint dialog UI state and tools. `paint.rs` holds the CPU kernels (brush, fill, heal, clone, shapes), which touch only affected pixels. `remove.rs`, `heal_preview.rs` and `text_layer.rs` hold the Remove tool, the healing preview and floating text.
- **Metadata:** `generation.rs` reads AI-generation text (PNG tEXt/zTXt/iTXt, EXIF UserComment) without decoding pixels. `ai_webp.rs`, `save_metadata.rs` and `jxl_metadata.rs` write metadata back on export or save. `image_details.rs` and `information_panel.rs` display it.
- **`comic.rs`** extracts CBZ archives to a temp dir and exposes pages as file paths, so CBZ pages go through the normal loader.
- **`save_guard.rs`** tracks pending disk writes so that the window closes only after every write succeeds.

## Conventions that aren't obvious

- **Portuguese is the source language for UI strings.** Write UI text in Portuguese and wrap it in `i18n::t("…")`. `src/i18n/translations.json` maps each Portuguese text to its `en`, `es`, `fr` and `it` versions; a new user-facing string needs an entry there (`every_ui_string_has_all_languages` scans the call sites, including `Error::Message("…")` and `Error::Detailed { message: "…", … }`). Text assembled at run time (`Exportar …`, `Recorte salvo: …`, `Zoom manual…`, the lossless-crop size label) goes through the templates in `src/i18n/mod.rs`, which look up their fixed part in the same table. Trailing `...`/`…` are stripped before lookup. `tests/fixtures/i18n_golden.json` records the expected output of every string in every language (`golden_translations_unchanged`); update it together with any deliberate translation change.
- **Shortcuts:** `shortcuts.rs` is the registry: `Action`, `SHORTCUTS` (default key, plus the Portuguese label that the settings dialog shows for remappable entries), the F1 list (`HELP` + `HELP_ONLY`), menu labels (`shortcuts::label`) and key dispatch (`action_for`, run by `App::perform` in `app/input.rs`). User overrides are persisted in `Settings.shortcuts`, keyed by the default key string, and invalid maps fall back to defaults. If you add or change a shortcut, update the registry and the README tables.
- **Settings persistence:** `Settings` and `ToolbarButtons` use `#[serde(default)]` and persist through eframe storage, so new fields must have sensible defaults and old saved JSON must still deserialize. `settings_tests` in `main.rs` covers this.
- **Comments:** only document the code as it is (`///`, `//!`) or explain an unavoidable non-obvious step. No history ("previously", "for now", "now"), no references to discussions, tickets, plans, tasks or tools, and no comments that merely restate the code. Write them in English.
- **Line endings:** LF only, enforced by `.gitattributes`.
- **Writing files:** writes go to a `tempfile` and are then persisted over the destination. On Unix tempfile creates 0600 files, so every publish site wraps `persist` in `backend::replaced_permissions` / `backend::publish_permissions`. Keep that for any new site.
- **Platform code:** operating-system specific behavior (color dialog, native Save dialog, printing, Pause key, locale, fonts, console hiding, no-clobber rename, file-drop detection, dialog parenting) sits in `src/platform/`: `unix.rs` and `windows/` implement the same functions and constants, re-exported as `platform::…`, and callers contain no `cfg`. On Linux: Save uses the in-app `Dialog::SaveAs`; fonts come from `fc-match` (`platform::fontconfig`, also used for the CJK fallback that `ui_fonts.rs` adds to egui); locale comes from `LC_ALL`/`LC_MESSAGES`/`LANG`; printing goes through the XDG Print portal (`platform/print_portal.rs`: one-page PDF built in Rust, sent with `ashpd`); on Windows a worker writes a PNG snapshot and the UI thread opens the Shell print dialog for it (`PrintProgress::FinishOnUiThread`). System dialogs are parented to the main window: create file dialogs with `platform::file_dialog()`, never `rfd::FileDialog::new()` directly.
- **`app_id` is `LumeView`:** eframe derives the settings directory from it (`~/.local/share/lumeview` on Linux), so changing it silently resets users' settings. It must also match `packaging/linux/LumeView.desktop`.
- **Linux releases are automated:** `.github/workflows/release.yml` builds the PKGBUILD in an Arch container and publishes a release on tags `vX.Y.Z-linux.N`. `sync-upstream.yml` runs daily and only announces upstream: for each new flavw/LumeView release it pushes the tag `upstream-vX` at the upstream commit, writes a job summary with the release and compare links and fails once to notify the owner; upstream is never merged automatically.
- **Linux packaging:** `packaging/arch/PKGBUILD` (`lumeview-git`) installs the binary, the `.desktop` file (MIME types mirror `model::supported` and `EXTRA_EXTENSIONS`) and hicolor icons extracted from `assets/lumeview.ico`.
- `cargo clippy --bin lumeview --all-targets -- -D warnings` is clean on Linux; keep it that way (CI runs it).
- **Release bumps** (commits titled `Release X.Y.Z: …`) update the version in `Cargo.toml` (plus `Cargo.lock`), `installer/STORE-INSTALLER.md`, `installer/install.ps1` (`DisplayVersion`) and `msix/AppxManifest.xml` (`X.Y.Z.0`). Update `README.md` when features or shortcuts change.
- Dialog artwork in `assets/dialogs/` is documented in `assets/dialogs/README.md` (generation prompts and display sizes); textures are decoded lazily on first open.
