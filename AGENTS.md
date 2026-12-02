# AGENTS.md — Rad Paint

## What this is

Rad Paint is a single-binary paint program in Rust: an eframe/egui window over a
wgpu-backed canvas, with twelve tools, region-based undo, and PNG import/export.
One crate (`rad_paint`), edition 2024, no workspace members and no
platform-specific code — the same source builds for Windows, macOS and Linux. It
is not a document editor: there are no layers and no editable text objects (text
is rasterised when inserted), no proprietary project file, and the selection is
a single rectangular marquee rather than an editable object. The app makes no network calls at runtime.

## Build

```bash
cargo build --release
cargo run --release -- path/to/image.png    # open an image on startup
```

- MSRV 1.95, declared as `rust-version` in [Cargo.toml](Cargo.toml). There is no
  `rust-toolchain.toml`, so the installed stable decides; the local one is
  1.97.1 MSVC.
- `eframe` is pulled with `default-features = false` and an explicit feature
  list (`wgpu`, `accesskit`, `clipboard`, `system_fonts`, `x11`, `wayland`). A
  new capability usually means adding a feature there, not swapping backends:
  `glow` is not in the build.
- Linux needs the usual winit/wgpu system libraries (X11 or Wayland, plus a
  Vulkan or GL adapter). Windows and macOS need nothing beyond the toolchain.
- Release is `lto = "thin"`, `codegen-units = 1`; dev is `opt-level = 1`. Keep
  it — the raster loops are the reason it is not 0.

## Test

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

- 79 tests, all inline `#[cfg(test)] mod tests`: `paint.rs` 12 (line width, soft
  falloff, flood-fill boundary and tolerance, ellipse geometry, curve bending,
  diff bounds), `history.rs` 7, `document.rs` 14, `text.rs` 2 (atlas
  rasterising), `app.rs` 44 (state, real pointer painting and undo, shape and
  fill workflows, selection marquee/lift/move/commit, resize frame and handles,
  canvas-size dialog, rotate/flip, clipboard events and pixel plumbing, text
  tool, curve tool, zoom shortcuts, dialogs, UI snapshots). `tests/` holds only
  `tests/snapshots/`.
- Tests never touch the OS clipboard: `selection_rgba` and `paste_image` carry
  the pixel plumbing that is worth testing, and the arboard calls stay thin.
- CI lives in `.github/workflows/`: `ci.yml` pins Rust 1.97.1, caches Cargo and
  runs `fmt --check`, `clippy -D warnings` and `cargo test -- --skip snapshot`
  (the snapshot tier needs a GPU adapter, so it is local-only). `release.yml`
  runs for a `v*` tag: Windows zip + MSI (WiX 5 via `setup-dotnet`), macOS app
  bundle and a Linux tarball, published as a GitHub release.
- UI tests drive the real `PaintApp::show` through an `egui_kittest::Harness`
  (`harness()` / `harness_sized()` in `app.rs`), so new UI behaviour is tested
  by stepping the actual interface, not by calling internals behind it.
- Snapshot tests need a working wgpu adapter. The standard software fallbacks
  are enough, but a host with no adapter fails them rather than skipping.
- Comparison tolerance lives in [kittest.toml](kittest.toml)
  (`threshold = 0.6`, `max_failed_pixels = 0`). `UPDATE_SNAPSHOTS=1 cargo test`
  rewrites only the snapshots that currently fail and keeps the previous image
  as `{name}.old.png`; `UPDATE_SNAPSHOTS=force` rewrites all of them. Either
  way, look at the changed PNG before keeping it: a green run only proves the
  pixels are within tolerance.
- Done means `cargo test` and clippy are green, with a test that would fail
  without the change. Raster changes get a test in `paint.rs`; UI changes get a
  harness test in `app.rs`.

## Layout

- `src/document.rs` — the opaque RGBA canvas, pixel access, resizing, rotation
  and flipping, PNG import/export, dirty tracking. The only module that encodes or decodes image files.
- `src/paint.rs` — brushes (coverage from the distance to each stroke segment),
  quadratic curves, scanline flood fill, shape rasterisation, spray, diff
  bounds. Pure functions over pixels and colors; no egui widgets.
- `src/history.rs` — bounded undo/redo of cropped before/after regions
  (96 MB / 256 edits by default), whole-document entries for size-changing
  edits such as resize, and the bookkeeping that keeps regions cropped.
- `src/geom.rs` — geometry helpers shared by `paint` and `app`.
- `src/app.rs` — `PaintApp`: immediate-mode UI, canvas transform, input mapping,
  selection state, the floating lift and its marquee, dialogs, file workflows,
  theme persistence, and the UI tests. The largest module (~3.8k lines); the
  canvas transform and zoom live here, not in `paint`.
- `src/icons.rs`, `src/theme.rs`, `src/tools.rs` — hand-drawn vector icons and
  the app mark, the light/dark palette and egui styling, and tool metadata with
  shortcuts and hints.
- `src/text.rs` — rasterises text into canvas pixels by sampling egui's font
  atlas, so canvas text matches the UI and no font dependency is needed.
- `src/lib.rs` — module list plus the `PaintApp` / `app_icon` re-exports.
  `src/main.rs` is only the eframe entry point (env_logger, window options,
  argv path); keep it thin, it cannot be tested.
- `build.rs` embeds the Windows icon and version resource from
  `packaging/rad-paint.ico` (`winresource`; it is linked on every host but only
  runs when the target is Windows).
  `cargo run --example icon` regenerates the .ico from `app_icon_at` in
  `app.rs` and `cargo run --example iconset` writes the macOS .iconset, so every
  icon is one drawing.
  `tests/snapshots/*.png` and that .ico are the only generated files in the
  tree, and they change only on purpose.

## Conventions

- No `unsafe`, and no `anyhow`/`thiserror`. Fallible work returns
  `Result<_, ImageError>` or `std::io::Result`, and the caller decides whether
  to show it in a dialog or drop it.
- `unwrap`/`expect` are for invariants the type system cannot state (a laid-out
  canvas rect, a literal color). There are 14 in the source; do not add more on
  paths a user can reach.
- Logging is `log` with `env_logger`, default filter `warn`, initialised once in
  `main`. Library code does not `println!`.
- Everything runs synchronously on the UI thread — no threads, channels or async
  runtimes. The one expensive operation is a texture upload, and it is limited
  to dirty rectangles; keep it that way.
- The `lib` surface exists so the UI can be tested headlessly: `PaintApp::show`,
  `PaintApp::blank`, and the `paint` / `document` / `history` items the tests
  use. Extend it for testability instead of testing through `eframe`.
- Persistence helpers take the file path (`load_theme_from`, `save_theme_to`).
  Keep new persistence path-injectable so tests never write to the real config
  directory.
- Dependencies are the egui ecosystem (`eframe`/`egui` 0.37, `egui_kittest`
  0.37), `image` 0.25, `rfd` 0.18, `arboard` 3.7 for the clipboard, `log`,
  `env_logger`. The egui crates move in lockstep — bump them together. Do not
  add a dependency for something a few lines of code can do. `arboard` enables
  `wayland-data-control` so Wayland sessions get native clipboard access (X11
  uses x11rb). `winresource` is a build dependency for the icon and version
  resource; it compiles everywhere and runs only for a Windows target.
- Commits are Conventional Commits: `type(scope): description`, imperative, with
  the reason in the body when the subject is not enough.

## Gotchas

- **Pasted floats carry alpha.** A pasted image keeps its transparency, is drawn
  over the canvas while it floats, and `Document::blend_region` composites it on
  commit, so the canvas shows through. Lifted selections are opaque.
- **The Windows subsystem.** `main.rs` sets
  `windows_subsystem = "windows"` for release builds so launching the app does
  not open a console. Debug builds keep the console, which is where `cargo run`
  logs go.
- **Clipboard shortcuts are events.** egui-winit turns Cmd/Ctrl+X/C/V into
  `Event::Cut`/`Copy`/`Paste`/`PasteImage` and does not emit key events for them;
  `handle_shortcuts` reads those events. Binding them with `consume_shortcut`
  compiles and silently never fires.
- **Line endings.** Everything is LF, and `.gitattributes` (`* text=auto eol=lf`)
  enforces that in the index, the worktree and on every platform. A tool that
  writes CRLF — a Windows editor, or a file copied back from a Windows checkout —
  shows up as a whole-file diff, so check `git diff --stat` before committing.
- **Snapshots are the slow, flaky tier.** They need a GPU or software adapter,
  and the tolerance means a small visual regression can still pass. Read the
  diff image rather than trusting the exit code.
- The harness runs at 1280×880 against a 900×620 minimum window. A test that
  depends on layout should use `harness_sized`, and changing the default window
  size moves every snapshot.
- An in-progress edit holds the whole canvas in memory (8 MB at 1600×1000) but
  commits only the changed rectangle. If a change pushes whole documents into
  history per stroke, undo will hit the memory budget and start dropping states.
- `eframe` is built without `glow`: a machine with no wgpu adapter fails at
  startup instead of falling back. That is a support question, not an app bug.
- The app writes `settings.conf` into the platform config directory when the
  theme changes. Tests must never touch it — use the path-taking helpers.
