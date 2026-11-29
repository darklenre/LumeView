# Clean Architecture Refactor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Restructure LumeView into small cohesive modules with explicit boundaries (app state, dialogs, input, platform, I/O, i18n, errors) without changing user-visible behavior.

**Architecture:** `main.rs` (3.9k lines, `App` with 69 fields) becomes an `app/` module tree whose state is grouped into sub-structs and whose UI is split into menus, canvas, input and one file per dialog. Cross-cutting duplication moves into reusable modules (`jobs`, `publish`, `error`, `shortcuts`, `i18n`), and every `cfg(windows)` branch moves behind a `platform/` interface with `unix.rs` and `windows.rs` implementations. Domain modules (`model`, `paint`, `loader`, `tiles`, `generation`, `comic`, …) keep their place and API except where a task says otherwise.

**Tech Stack:** Rust 2021, eframe/egui 0.31 (glow), image 0.25, rfd 0.15 (xdg-portal), ashpd 0.11, arboard 3, tempfile 3, serde/serde_json, windows/windows-sys (Windows only).

**Spec:** the requirements below (agreed with the owner: the fork is independent of flavw/LumeView; all six phases approved).

## Global Constraints

- Behavior unchanged: same UI, texts, shortcuts, file formats, saved-settings compatibility.
- After every task: `cargo test --bin lumeview` green and `cargo clippy --bin lumeview --all-targets -- -D warnings` clean on Linux; from Task 1 on, the Windows CI job (`cargo clippy` + `cargo test --no-run` on `windows-latest`) green.
- Comments only as documentation of the code as it is (`///`, `//!`) or to explain an unavoidable non-obvious step. No history ("previously", "for now", "now"), no references to discussions, tickets or tools. English.
- No new crates except where a task names one. `raw-window-handle`, `ashpd`, `pollster` are already direct dependencies.
- Line endings: LF everywhere after Task 1 (`.gitattributes`); never commit CRLF afterwards.
- Commits authored as `darklenre <19916282+darklenre@users.noreply.github.com>` (repo-local git config), no `Co-Authored-By` trailer. One commit per task; message says what and why.
- Saved settings key `"settings"` in eframe storage and the `Settings` JSON field names must not change.
- Shortcut remap keys stored in `Settings.shortcuts` are the default-shortcut strings (e.g. `"Ctrl+S"`); keep them as the identity of each remappable action.

## Review Focus

1. **Settings saved by the current release must load identically.** Task 9 adds `app::settings::tests::current_release_settings_round_trip` with a JSON fixture captured from the current `Settings` serialization (all fields non-default), asserting every field survives and re-serializes to the same JSON.
2. **User shortcut remaps keep working after the registry change.** Task 15 adds `shortcuts::tests::existing_remaps_apply`: a map `{"Ctrl+S": "Alt+S", "E": "Shift+E"}` remaps to `Action::Save` / `Action::ExportJpeg`, and the old `X`/JPEG migrations still pass.
3. **Every translation produced today is produced after the table migration.** Task 16 generates `tests/fixtures/i18n_golden.json` (source text × language → output of today's `t()`) *before* migrating and adds `i18n::tests::golden_translations_unchanged`.
4. **Write semantics: overwrite vs no-clobber, permissions, numbered names.** Task 3 tests that `Collision::Refuse` never replaces an existing file, `Collision::Replace` keeps the replaced file's mode, a new file gets `0o666 & !umask`, and `publish_numbered` yields `x_rotate.jpg`, `x_rotate1.jpg`, … without gaps.
5. **Windows still compiles and links its native paths (save dialog, color dialog, printing, Pause key).** Task 1 adds the `windows-latest` CI job that every later task must keep green; Task 7 and Task 8 must not leave Windows-only items unused (clippy `-D warnings` on Windows catches it).

---

## File Structure (target)

```
src/main.rs                 mod declarations + fn main
src/app/mod.rs              App (composed state), App::new, eframe::App (update, save)
src/app/state.rs            Document, Edits, ViewState, Chrome, Slideshow, AnimationState, Feedback, Background
src/app/settings.rs         Settings, Theme, ToolbarButtons, SettingsPage, persistence + migrations
src/app/messages.rs         Message enum + App::handle_messages
src/app/input.rs            keyboard/mouse handling → Action dispatch, paint input
src/app/actions/navigation.rs  open, load, install, navigate, source_path, display_name
src/app/actions/view.rs        zoom, fit, rotate view, fullscreen, alignment
src/app/actions/editing.rs     crop/selection, effects, undo/redo, paint commit, lossless ops
src/app/actions/files.rs       rename, move/copy, delete, export, save, batch, clipboard, print
src/app/ui/menus.rs, toolbar.rs, status_bar.rs, canvas.rs
src/app/dialogs/mod.rs      Dialog enum + dispatcher + shared widgets (dialog_header, dialog_file, item)
src/app/dialogs/{about,batch,confirmations,dependencies,effect,go_to,help,information,manual_ratio,panorama,rename,resize,save_as,save_original,search,settings}.rs
src/jobs.rs                 background work → message channel
src/publish.rs              staged temp file → final path (collision policy, permissions, numbered names)
src/error.rs                Error enum, Result alias, user_message()
src/shortcuts.rs            Action enum + SHORTCUTS registry (replaces keymap.rs)
src/i18n/mod.rs, src/i18n/translations.json   one table keyed by source text
src/platform/mod.rs         interface (re-exports the active implementation)
src/platform/unix.rs, src/platform/windows.rs
src/platform/fontconfig.rs  (unix) fc-match lookup
src/platform/print_portal.rs (unix) moved from src/print.rs
src/platform/parent_window.rs (unix) moved from src/parent_window.rs
```

Domain modules not listed keep their path.

---

### Task 1: Line endings, rustfmt and Windows CI

**Files:**
- Create: `.gitattributes`, `rustfmt.toml`, `.github/workflows/ci.yml`
- Modify: every text file (renormalize + `cargo fmt`), `CLAUDE.md` (remove the CRLF/`Cargo.lock` notes, add "LF only")

**Interfaces:** Produces the CI jobs later tasks rely on.

- [ ] **Step 1:** `.gitattributes`: `* text=auto eol=lf`; `*.png *.webp *.ico *.jpg *.cbz *.gif binary`. Run `git add --renormalize .` and commit alone ("Normalize line endings to LF").
- [ ] **Step 2:** `rustfmt.toml`: `edition = "2021"`, `max_width = 110`, `use_small_heuristics = "Max"`. Run `cargo fmt`; commit alone ("Apply rustfmt").
- [ ] **Step 3:** `ci.yml` on push/PR: job `linux` (archlinux container as in `release.yml`: `cargo fmt --check`, clippy `--all-targets -D warnings`, `cargo test --locked --bin lumeview`); job `windows` (`windows-latest`, `ilammy/msvc-dev-cmd@v1`, `cargo clippy --bin lumeview -- -D warnings`, `cargo test --bin lumeview --no-run`).
- [ ] **Step 4:** Push a branch, confirm both jobs green with `gh run watch`. If Windows clippy reports pre-existing lints, fix them in this task.
- [ ] **Step 5:** Commit CI + CLAUDE.md.

### Task 2: Comment cleanup

**Files:** Modify: `src/parent_window.rs:1-4`, any comment found by the audit command.

- [ ] **Step 1:** Audit: `grep -rnE "//|^\s*#" src .github packaging | grep -iE "previous|for now|until|no longer|was |earlier|now |workaround|temporar|todo|fork"`. Expected matches to fix: `parent_window.rs` module doc ("Linux only for now: Windows keeps its previous, unparented dialogs" → state what the module does and on which platforms it is active).
- [ ] **Step 2:** Rewrite each hit to describe current behavior only; delete comments that restate code.
- [ ] **Step 3:** Add to CLAUDE.md "Conventions": the comment rule from Global Constraints. Tests + clippy; commit.

### Task 3: `publish` — staged writes

**Files:**
- Create: `src/publish.rs`
- Modify: `src/backend.rs` (export_new, rotation, lossless crop copy, FileUndo restore, lossless_crop), `src/ai_webp.rs`, `src/batch.rs` (move fallback, export_resized_original), `src/image_details.rs` (save_original), `src/save_metadata.rs`; delete `backend::replaced_permissions` / `publish_permissions`.

**Interfaces — Produces:**
- `pub enum Collision { Replace, Refuse }`
- `pub fn stage_in(dir: &Path, suffix: &str) -> crate::Result<tempfile::NamedTempFile>` (prefix `.lumeview-`)
- `pub fn publish(staged: tempfile::NamedTempFile, dest: &Path, collision: Collision) -> crate::Result<()>` — `sync_all`, persist (Replace) or persist_noclobber (Refuse), then mode: replaced file's permissions, else `0o666 & !umask` (Unix only).
- `pub fn publish_numbered(staged: tempfile::NamedTempFile, dir: &Path, stem: &str, tag: &str, ext: &str) -> crate::Result<PathBuf>` — first free of `{stem}_{tag}.{ext}`, `{stem}_{tag}1.{ext}`, …
- Until Task 17 `crate::Result<T>` is `std::result::Result<T, String>` declared in `src/error.rs` (`pub type Result<T> = std::result::Result<T, String>;`).

- [ ] **Step 1: Failing tests** in `publish::tests`: `refuse_keeps_existing_file` (dest contains "old", publish "new" with Refuse → Err, dest still "old"); `replace_keeps_replaced_mode` (dest 0o640 → after Replace 0o640); `new_file_gets_umask_mode` (mode ≠ 0o600 and has 0o600 bits); `numbered_names_have_no_gaps` (three publishes → `a_rotate.jpg`, `a_rotate1.jpg`, `a_rotate2.jpg`).
- [ ] **Step 2:** `cargo test --bin lumeview publish` → FAIL (module missing).
- [ ] **Step 3:** Implement; move the existing permission test from `backend.rs` here.
- [ ] **Step 4:** Migrate every listed call site; `grep -n "persist" src/*.rs` afterwards may only match `publish.rs`, `comic.rs` (private temp dir) and `print_portal`/snapshot temp files.
- [ ] **Step 5:** Full tests + clippy; commit.

### Task 4: `jobs` — background work

**Files:** Create `src/jobs.rs`; Modify `src/main.rs` (18 `std::thread::spawn` sites).

**Interfaces — Produces:**
- `pub struct Jobs<M> { tx: mpsc::Sender<M>, rx: mpsc::Receiver<M>, ctx: egui::Context }`
- `impl<M: Send + 'static> Jobs<M> { pub fn new(ctx: egui::Context) -> Self; pub fn spawn(&self, work: impl FnOnce() -> M + Send + 'static); pub fn sender(&self) -> Reporter<M>; pub fn drain(&self) -> impl Iterator<Item = M> + '_ }`
- `pub struct Reporter<M>` (Clone): `pub fn send(&self, message: M)` — sends and requests a repaint; used by work that reports progress (batch).

- [ ] **Step 1: Failing tests:** `spawned_work_is_delivered` (spawn returns 7, `drain` after join yields `[7]`); `reporter_delivers_in_order` (send 1,2,3 from a thread → drained `[1,2,3]`). Use `egui::Context::default()`.
- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3:** Implement; replace `App.tx`/`App.rx` with `jobs: Jobs<Message>` and every spawn site with `self.jobs.spawn(...)` / `Reporter`. `loader.rs` and `tiles.rs` keep their own workers.
- [ ] **Step 4:** `grep -c "thread::spawn" src/main.rs` → 0. Tests + clippy; GUI smoke (open, export, batch progress); commit.

### Task 5: fontconfig lookup

**Files:** Create `src/platform/fontconfig.rs` (unix, wired through a minimal `src/platform/mod.rs` that Task 6 extends); Modify `src/text_layer.rs` (`unix_fonts`), `src/ui_fonts.rs` (`cjk_fonts`, `parse_match`).

**Interfaces — Produces:**
- `pub struct FontMatch { pub family: String, pub path: PathBuf, pub index: u32, pub langs: Vec<String> }`
- `pub fn best_match(pattern: &str) -> Option<FontMatch>` — one `fc-match -f "%{family[0]}\n%{file}\n%{index}\n%{lang}"` call; only `.ttf/.otf/.ttc` that exist.
- `fn parse(output: &str) -> Option<FontMatch>` (private, tested)

- [ ] **Step 1: Failing tests:** `parse_reads_all_fields` (4-line text → fields; `langs` split on `|`); `parse_rejects_unloadable_extensions` (`.pcf` → None). Move `ui_fonts::tests::match_must_cover_the_language` here as `FontMatch::covers("ja")`.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement and use from both callers (keep DejaVu fallback in `text_layer`). **Step 4:** Tests + clippy; GUI check: text tool lists Noto fonts, CJK prompt renders. Commit.

### Task 6: `platform` interface (except printing)

**Files:** Create `src/platform/{mod,unix,windows}.rs`; move `src/parent_window.rs` → `src/platform/parent_window.rs`. Modify `i18n.rs` (system_language), `text_layer.rs` (fonts), `ui_fonts.rs`, `backend.rs` (`command`), `batch.rs` (move), `preferences.rs` (color), `save_dialog.rs` (native dialog), `main.rs` (Pause key, file-drop detection).

**Interfaces — Produces (`crate::platform`, same signatures in both impls):**
- `pub fn system_locale() -> Option<String>`
- `pub fn text_fonts() -> Vec<(String, PathBuf)>`
- `pub fn fallback_ui_fonts() -> Vec<(PathBuf, u32)>` (empty on Windows)
- `pub fn hide_console(command: &mut std::process::Command)`
- `pub fn move_file_no_clobber(source: &Path, target: &Path) -> crate::Result<()>`
- `pub fn pick_color(initial: [u8; 3]) -> Option<Option<[u8; 3]>>` — `None` = no native dialog (caller shows egui picker); `Some(choice)` = native dialog result
- `pub fn native_save_dialog(path: Option<&Path>, format: Format, quality: u8) -> Option<crate::Result<Option<save_dialog::Choice>>>` — `None` = use the in-app dialog
- `pub fn pause_key_down() -> bool` (false on Unix)
- `pub fn supports_file_drop(window: &impl HasWindowHandle) -> bool`
- `pub fn remember_parent(source: &(impl HasWindowHandle + HasDisplayHandle))`, `pub fn file_dialog() -> rfd::FileDialog`
- `pub const NAME: &str` ("windows" / "unix") for diagnostics.

- [ ] **Step 1:** Keep `language_for_locale` in `i18n` with its tests; `system_language()` becomes `platform::system_locale().map(|l| language_for_locale(&l)).unwrap_or(English)`.
- [ ] **Step 2:** Move each `cfg` branch into the two impls; callers call `platform::…` with no `cfg`.
- [ ] **Step 3:** Verify: `grep -rn "cfg(windows)\|cfg(not(windows))\|cfg!(windows)" src | grep -v "^src/platform/"` returns only `mod` declarations in `platform/mod.rs`'s users if any (target: none outside `platform/`).
- [ ] **Step 4:** Linux tests + clippy; push, Windows CI green; commit.

### Task 7: Printing behind `platform`

**Files:** Move `src/print.rs` → `src/platform/print_portal.rs`; Modify `src/platform/{mod,unix,windows}.rs`, `src/backend.rs` (`print_image`, `open_print_dialog` → `platform/windows.rs`), `src/main.rs` (print_image, `Message::Print`/`Printed`, `print_snapshots`).

**Interfaces — Produces:**
- `pub fn print(image: Arc<RgbaImage>, title: String, done: impl FnOnce(crate::Result<bool>) + Send + 'static)` — `platform` must not depend on `app`, so completion is a callback. Unix: portal dialog on the caller's thread, then PDF + send on a `std::thread`, then `done`; Windows: PNG snapshot on a thread, shell print verb, snapshot kept alive inside `platform::windows` (static `Mutex<Vec<TempPath>>`), then `done(Ok(true))`. `Ok(false)` = cancelled.
- The app passes `move |result| reporter.send(Message::Printed(result))` (a `jobs::Reporter`). `Message::Print` and `App.print_snapshots` are removed.

- [ ] **Step 1:** Keep `print_portal::tests` (PDF xref/fit) passing after the move.
- [ ] **Step 2:** Implement; GUI: print to file through the KDE portal in the nested test session yields an A4 PDF; cancel shows no error. Windows CI green. Commit.

### Task 8: Remove remaining Windows-only dead code paths

**Files:** `src/save_dialog.rs`, `src/main.rs`.

- [ ] **Step 1:** With the native dialog behind `platform`, delete `cfg_attr(..., allow(dead_code))` attributes added for Linux builds (`pause_down`, `Message::Print`, `selected_format`/`format_index` test-only cfg); clippy on both CI jobs must stay clean. Commit.

### Task 9: `app/settings.rs`

**Files:** Create `src/app/mod.rs` (empty `App` move happens in Task 10), `src/app/settings.rs`; Modify `src/main.rs` (move `Theme`, `ToolbarButtons`, `SettingsPage`, `Settings` + impls + `settings_tests`).

**Interfaces — Produces:** `pub struct Settings` (fields unchanged, `pub(crate)`), `Settings::load(storage: Option<&dyn eframe::Storage>) -> Settings` (deserialize + shortcut migrations + defaults now in `App::new`), `Settings::save(&self, storage: &mut dyn eframe::Storage)`.

- [ ] **Step 1: Failing test** `current_release_settings_round_trip`: fixture `tests/fixtures/settings_v0_38_11.json` written from today's `serde_json::to_string(&Settings{…all fields non-default…})` *before* moving code; assert load → serialize equals fixture.
- [ ] **Step 2:** Run (passes against old code; that is the baseline). **Step 3:** Move code, add `load`/`save`, make `App::new`/`App::save` call them. **Step 4:** Tests + clippy; commit.

### Task 10: App state sub-structs

**Files:** Create `src/app/state.rs`; move `App`, `App::new`, `impl eframe::App` into `src/app/mod.rs`; Modify all `self.<field>` uses.

**Interfaces — Produces (all `pub(crate)` fields, `Default` where possible):**
- `Document { files, index, path, image, has_alpha, file_bytes, created, image_info, texture, jpeg, book, loading, texture_cache, file_undo }`
- `Edits { editor, dirty, history, redo, selection, lossless, ratio, drag_start }`
- `ViewState { fit, wheel_fit, zoom, rotation (was view_rotation), align: bool (was align_view), pan, canvas, shown, pixel_ratio, zoom_notice }`
- `Chrome { fullscreen, last_shown (was fullscreen_chrome_last), opacity (was fullscreen_chrome_opacity), rect (was chrome_rect), hide_cursor, menu_bottom }`
- `Slideshow { active (was slide), paused, last_advance (was last_slide), pause_down }`
- `AnimationState { animation, generation, index, loops, deadline, paused }`
- `Feedback { dialog, settings_page, error, notice }`
- `Background { jobs, busy, saves, batch_progress, batch_cancel, force_close }`
- `App { settings, document, edits, view, chrome, slideshow, animation, feedback, background, loader, tiles, logo, dialog_art, checker_texture, clipboard, file_drop, last_navigation }`

- [ ] **Step 1:** Mechanical move (compiler-driven); no logic change. **Step 2:** Tests + clippy + GUI smoke (navigate, zoom, slideshow F9, GIF, edit + undo). Commit.

### Task 11: `app/messages.rs`

**Files:** Create `src/app/messages.rs` (Message enum, `impl App { pub(super) fn handle_messages(&mut self, ctx: &egui::Context) }`, split into one private method per variant group: `on_loaded`, `on_saved`, `on_batch`, `on_print`, …). Commit after tests + clippy.

### Task 12: `app/dialogs/`

**Files:** Create `src/app/dialogs/mod.rs` (`pub(crate) enum Dialog`, `PendingAction`, `impl App { pub(super) fn show_dialogs(&mut self, ctx) }`, shared `dialog_header`, `dialog_file`, `item`, `tool_button`, `human_bytes`) and one file per dialog: `about.rs` (About), `batch.rs` (Batch), `confirmations.rs` (Saving, Unsaved, FolderEnd, Delete), `dependencies.rs`, `effect.rs`, `go_to.rs`, `help.rs`, `information.rs`, `manual_ratio.rs`, `panorama.rs`, `rename.rs`, `resize.rs`, `save_as.rs`, `save_original.rs`, `search.rs`, `settings.rs` (Settings dialog pages).

**Interfaces:** each file exposes `pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut <VariantState>) -> Outcome` where `pub(super) enum Outcome { Keep, Close }`; variant payloads become named structs in their file (e.g. `pub struct Batch { files, dest, format, quality, convert, preserve_ai, resize, naming }`).

- [ ] **Step 1:** Move one dialog at a time, building after each; the dispatcher keeps the shared frame/art code. **Step 2:** `dialogs()` gone; no function in `app/dialogs/` over 120 lines. **Step 3:** Tests + clippy + GUI: open each dialog once (F1, P, I, Ctrl+S, F2, Del, batch, panorama, resize Ctrl+R, go-to, search Ctrl+F, about, dependencies). Commit.

### Task 13: `app/ui/` and `app/actions/`

**Files:** Create `src/app/ui/{menus,toolbar,status_bar,canvas}.rs`, `src/app/actions/{navigation,view,editing,files}.rs`; move the `impl App` methods listed in File Structure. `main.rs` ends with only `mod` lines, `cat_icon`, `fn main`.

- [ ] **Step 1:** Move by group, build after each. **Step 2:** `wc -l src/main.rs` < 80; no function in `src/app/` over 150 lines except `canvas` (split its paint-overlay and selection-overlay parts into private helpers until under 150). **Step 3:** Tests + clippy + GUI smoke; commit.

### Task 14: Sync workflow → notification

**Files:** Modify `.github/workflows/sync-upstream.yml`, `CLAUDE.md`.

- [ ] **Step 1:** Replace merge/test/push/tag steps: if tag `upstream-<tag>` is absent, create it at the upstream release commit, push it, write a job summary with the upstream release link and `compare/<previous-upstream-tag>...upstream-<tag>`, and fail once (`exit 1`) to notify; otherwise succeed quietly. Permissions: `contents: write` only.
- [ ] **Step 2:** Dispatch once; expect "already notified" path after creating `upstream-v0.38.11` manually. Commit.

### Task 15: Shortcut registry

**Files:** Create `src/shortcuts.rs` (replaces `src/keymap.rs`); Modify `src/app/input.rs`, `src/app/ui/menus.rs`, `src/app/dialogs/help.rs`, `src/app/dialogs/settings.rs`.

**Interfaces — Produces:**
- `pub enum Action { Open, Save, Print, ExportJpeg, ExportWebp, ExportPng, ExportJxl, Information, Preferences, Rename, Reload, MoveFile, CopyFile, ToggleFullscreen, Undo, Redo, ApplyCrop, Resize, Grayscale, Search, RandomImage, Slideshow, PauseSlideshow, Help, ToggleZoomAlignment, RotateViewRight, RotateViewLeft, … }` — one variant per entry of today's `keymap::ACTIONS` plus every hard-wired key in `shortcuts()`.
- `pub struct Shortcut { pub action: Action, pub label: &'static str, pub default: &'static str, pub remappable: bool }`
- `pub const SHORTCUTS: &[Shortcut]`; `pub const HELP_ONLY: &[(&'static str, &'static str)]` (mouse/gesture rows shown in F1 that are not key actions)
- `pub fn action_for(key: Key, modifiers: Modifiers, remaps: &BTreeMap<String, String>) -> Option<Action>`, `pub fn label(action: Action) -> String`, `pub fn validate(remaps) -> bool`, `parse`, and the two existing migrations.
- `impl App { pub(super) fn perform(&mut self, action: Action, ctx: &egui::Context) }` in `app/input.rs`.

- [ ] **Step 1: Failing tests:** `defaults_are_unique`; `existing_remaps_apply` (Review Focus 2); `help_lists_every_remappable_action`; keep the old keymap tests.
- [ ] **Step 2:** Run → FAIL. **Step 3:** Implement; menus call `shortcuts::label(Action::…)`; F1 list is built from `SHORTCUTS` + `HELP_ONLY`; input converts keys with `action_for` then `perform`. Paint-tool keys stay in `editor`. **Step 4:** Tests + clippy; GUI: F1 list unchanged in content, remap Ctrl+S → Alt+S works, F9 pause, Ctrl+P. Commit.

### Task 16: One translation table

**Files:** Replace `src/i18n.rs` with `src/i18n/mod.rs`; replace `src/translations.json` with `src/i18n/translations.json`; Create `tests/fixtures/i18n_golden.json`, `tools/migrate_translations.py` (deleted at the end of the task).

**Interfaces — Produces:** `translations.json` = `{ "<Portuguese source>": { "en": "...", "es": "...", "fr": "...", "it": "..." } }`; `pub fn t(text: &str) -> String` unchanged signature; prefix rules (`Exportar …`, `Recorte salvo: …`, `Zoom manual…`, `…` suffix) kept as a small `templates` section in `mod.rs` that looks up the same table.

- [ ] **Step 1:** Before changing code, write the golden file: for every source string reachable today (english() pairs ∪ `t("…")` literals in `src/`), store today's `t()` output for en/es/fr/it.
- [ ] **Step 2: Failing tests:** `golden_translations_unchanged` (Review Focus 3); `every_ui_string_has_all_languages` (scans `src/**/*.rs` for `t("…")`, `item(ui, "…"`, dialog titles and `SHORTCUTS` labels; asserts each has 4 non-empty entries, allowing identical-to-source only for a listed set: key names, `"File"`, `"Zoom"`, `"GitHub"`, URLs).
- [ ] **Step 3:** Migrate with the script; implement lookup; delete `english()`; delete the script. **Step 4:** Tests + clippy; commit.

### Task 17: Typed errors — core modules

**Files:** `src/error.rs`; Modify `backend.rs`, `publish.rs`, `batch.rs`, `comic.rs`, `animation.rs`, `panorama.rs`, `image_details.rs`, `save_metadata.rs`, `ai_webp.rs`, `jxl_metadata.rs`, `effects.rs`, `text_layer.rs`, `platform/*`.

**Interfaces — Produces:**
```rust
pub enum Error {
    Io(std::io::Error),
    Image(image::ImageError),
    Archive(zip::result::ZipError),
    ToolMissing { tool: String, source: std::io::Error },
    ToolFailed { tool: String, stderr: String },
    Portal(String),
    Message(&'static str),                       // fixed text, Portuguese source for i18n::t
    Detailed { message: &'static str, detail: String },
}
pub type Result<T> = std::result::Result<T, Error>;
impl Error { pub fn user_message(&self) -> String }  // translated, as shown in the error dialog today
```
`From` impls for `io::Error`, `ImageError`, `ZipError`, `tempfile::PersistError`, `tempfile::PathPersistError`; `Display` = `user_message()`.

- [ ] **Step 1: Failing tests:** `message_is_translated` (Message("Imagem vazia.") in English → "Empty image." once the table has it); `tool_missing_names_the_tool`; `io_error_keeps_detail`.
- [ ] **Step 2:** Migrate modules; `map_err(|e| e.to_string())` disappears outside UI glue. **Step 3:** `grep -c "Result<.*String>" src -r` → 0 in core modules. Tests + clippy (both OS); commit.

### Task 18: Typed errors — app

**Files:** `src/app/**`, `src/jobs.rs` users.

- [ ] **Step 1:** `Feedback.error: Option<String>` stays the displayed text; `App::fail(&mut self, error: impl Into<Error>)` stores `error.user_message()`. Messages carry `crate::Result<…>`.
- [ ] **Step 2:** Tests + clippy (both OS); GUI: trigger an error (open a corrupt `.cbz` from `tests/fixtures`) and see the translated message. Commit.

### Task 19: Documentation and release

**Files:** `CLAUDE.md` (architecture section rewritten for the new tree), `README.md` (build section unchanged; mention CI).

- [ ] **Step 1:** Update CLAUDE.md: module map, `platform` rule ("no cfg outside src/platform"), `jobs`/`publish`/`Error` usage, translation table and coverage test, shortcut registry.
- [ ] **Step 2:** Full verification: Linux tests + clippy + fmt, Windows CI, nested-KWin GUI smoke of: open/navigate, Save (portal), print to file, batch, panorama, F9, Italian UI. Tag `v0.38.11-linux.6`, watch `release.yml`, verify download checksum.
