# Rad Paint

A fast, friendly, multi-platform paint program in Rust. It runs natively on
Windows, macOS and Linux through [`eframe`](https://github.com/emilk/egui) and
`wgpu`, with a canvas built for mouse, pen and trackpad alike.

![Rad Paint](tests/snapshots/main.png)

## Features

- **Twelve tools**: rectangular select, pencil, soft brush, eraser, line, curve,
  rectangle, ellipse, flood fill, eyedropper, airbrush and text.
- **Rectangular selection**: drag a marquee, drag inside it to lift and move
  those pixels; the canvas underneath stays intact while the selection floats
  and is only replaced when you deselect. `Delete` fills the selection with the
  background (secondary) color, `Ctrl+A` selects everything and `Esc` deselects.
- **Resize**: `Ctrl+Shift+X` shows a resize frame with eight handles, seeded from
  the selection or the whole canvas. Drag it smaller or larger, then press
  `Enter` to apply (`Esc` cancels); new area uses the background color and the
  resize is one undo step. `Ctrl+Alt+C` sets an exact size in pixels.
- **Rotate and flip**: quarter and half turns, and horizontal or vertical
  mirrors, from the Image menu. Each is one undo step, and a quarter turn swaps
  the canvas dimensions.
- **Clipboard**: cut or copy the selection (or the floating pixels) as an image,
  and paste an image from the clipboard. Pasted content floats until you place
  it and deselect, so it never lands by accident. Pasting switches to the select
  tool so the image can be dragged straight into place, and transparent areas
  show the canvas through, both while it floats and once it is placed.
- **Text**: pick the text tool (`T`) and click where the text should start, type
  in the dialog with a live preview behind it, choose the size, then press
  Insert. The text is rasterised in the primary color as one undo step.
- **Curves**: drag a chord with the curve tool (`C`), move the pointer to bend
  it, and click to draw. The stroke width follows the brush size.
- **Real paint behaviour**: secondary-color drawing with the right mouse
  button (and right-click on a palette swatch), shift-constrained lines and
  shapes, adjustable fill tolerance, and soft brush edges that do not turn into
  blobs where strokes overlap.
- **Region-based undo/redo**, stored as only the changed rectangle before and
  after each edit, capped by a memory budget (96 MB / 256 edits by default).
- **Zoom and pan** from 2% to 1200%, zoom-around-cursor, fit-to-window, and a
  pixel grid at high zoom.
- **Files**: open PNG, JPEG, GIF, BMP and WebP (transparency is composited onto
  paper white); save PNG. Drag an image onto the window, or pass a path on the
  command line.
- **A real desktop app**: native file dialogs, unsaved-change prompts before
  new/open/quit, keyboard shortcuts, a title-bar dirty marker, light / dark /
  system themes (remembered between launches), and a generated app icon.
- **No telemetry, no accounts, no network** at runtime.

## Run it

```bash
cargo run --release
# or open an image directly
cargo run --release -- path/to/drawing.png
```

Requires Rust 1.95 or newer. On Linux, the usual winit/wgpu system dependencies
are needed (X11 or Wayland, Vulkan or another wgpu backend). On macOS and
Windows, `cargo run --release` is all you need.

Build a standalone binary:

```bash
cargo build --release
./target/release/rad_paint
```

The app was smoke-tested on Linux/Wayland with an Intel Vulkan adapter. The
windowing and file-dialog crates are the standard cross-platform ones; no
platform-specific code is used.

## Controls

| Action | Input |
| --- | --- |
| Draw with primary / secondary color | Left-drag / right-drag |
| Swap colors / default black + white | `X` / `D` |
| Brush size down / up | `[` / `]` |
| Pan | `Space` + drag, or middle-drag |
| Zoom | `Ctrl` + wheel, `Ctrl+=`, `Ctrl+-` |
| Reset zoom / fit / actual size | `Ctrl+0` / `Ctrl+1` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Shift+Z` (or `Ctrl+Y`) |
| New / open / save / save as | `Ctrl+N` / `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S` |
| Pixel grid | `G` |
| Clear selection or canvas (fills with the background color) | `Delete` |
| Select all / deselect | `Ctrl+A` / `Ctrl+D` or `Esc` |
| Resize canvas (handles, then `Enter`) | `Ctrl+Shift+X` |
| Canvas size in pixels | `Ctrl+Alt+C` |
| Rotate 90° clockwise / counter-clockwise | `Ctrl+R` / `Ctrl+Shift+R` |
| Flip horizontal / vertical | `Ctrl+Shift+H` / `Ctrl+Shift+V` |
| Cut / copy / paste | `Ctrl+X` / `Ctrl+C` / `Ctrl+V` |
| Place text | `T`, then click |
| Shortcuts dialog | `F1` |

On macOS, `Command` replaces `Ctrl`. Tool keys are `M` (select), `P` (pencil),
`B` (brush), `E` (eraser), `L` (line), `R` (rectangle), `O` (ellipse), `F`
(fill), `I` (eyedropper), `A` (airbrush), `T` (text) and `C` (curve).

## How it works

- `src/document.rs` — the opaque RGBA canvas, resizing, rotation, flipping,
  blending, PNG import/export, dirty tracking.
- `src/text.rs` — rasterises text from egui's font atlas into canvas pixels.
- `src/paint.rs` — distance-to-segment brushes, scanline flood fill, shape
  rasterisation, spray, and diff bounds.
- `src/history.rs` — a bounded undo/redo stack of cropped `before`/`after`
  regions, plus whole-document entries for size-changing edits.
- `src/app.rs` — the immediate-mode UI, canvas transform, input handling,
  selection state, the floating lift and its marquee, dialogs and file
  workflows.
- `src/icons.rs` — hand-drawn vector tool icons and the app mark.
- `src/theme.rs` — the light/dark palette and egui styling.
- `src/tools.rs` — tool metadata, shortcuts and hints.

An edit snapshots the canvas once while it is in progress, then commits only
the changed bounding box into history; edits that change the canvas size, such
as a resize, store the whole document instead. A full-canvas 1600×1000 edit costs 8 MB
while it is happening, but a typical brush stroke costs a few kilobytes in
history. Soft brushes compute coverage from the distance to each stroke segment
rather than stamping overlapping circles, so edges stay clean.

Texture uploads are limited to dirty rectangles. At 100% and above the canvas
texture uses nearest-neighbour magnification, below 100% it uses linear
minification. Zooming, panning and shape previews never touch the document
buffer.

The whole UI is immediate-mode egui. `PaintApp::show` is independent of eframe,
which is what lets the snapshot tests drive the real interface headlessly.

## Tests

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

CI runs the same gate on GitHub Actions: `.github/workflows/ci.yml` checks
formatting, clippy and the tests on pushes to `dominant`, on pull requests and on
manual runs. The snapshot tests are skipped there, because they compare pixels
rendered by a GPU adapter; run them locally.

Pushing a `v*` tag runs `.github/workflows/release.yml`, which builds the Windows
zip and MSI, the macOS app bundle and a Linux tarball, and attaches them to a
GitHub release.

The suite has 79 tests covering the raster algorithms (line width, soft
falloff, flood-fill boundaries and tolerance, ellipse geometry, diff bounds),
document import/export, bounded undo/redo (including size-changing resizes),
real pointer painting and undo, shape and fill workflows, selection (marquee,
lift, move, commit, clear, deselect), canvas resizing with handles and the
pixel-size dialog, rotation and flipping, clipboard pixel plumbing (tests never
touch the OS clipboard), text rasterising and insertion, curve bending, zoom
shortcuts, the new-canvas dialog, and headless UI
snapshots for light, dark, dialogs, a painted gallery, an active marquee, a
floating selection and resize mode.

Snapshots live in `tests/snapshots/` and need a working wgpu adapter (the
standard software fallbacks work). Update them intentionally:

```bash
UPDATE_SNAPSHOTS=force cargo test
```

## Settings

The theme preference is written immediately to the platform config directory:

- Linux/BSD: `~/.config/rad-paint/settings.conf` (or `$XDG_CONFIG_HOME`)
- macOS: `~/Library/Application Support/Rad Paint/settings.conf`
- Windows: `%APPDATA%\Rad Paint\settings.conf`

The file is a plain `theme=light`, `theme=dark` or `theme=system` line.

## Packaging

`cargo build --release` produces the single binary in `target/release/rad_paint`.

On Linux, `packaging/make-appimage.sh` wraps it in an AppImage
(`target/release/RadPaint-<version>-x86_64.AppImage`); it needs `appimagetool`
(`APPIMAGETOOL=` points at one that is already extracted), and `VERSION=` and
`ARCH=` override the name. The desktop entry, the vector icon and the `AppRun`
entry point live in `packaging/`. The release workflow builds both the AppImage
and a plain tarball on the Linux runner.

A Windows build embeds the app icon and version metadata: `build.rs` compiles
`packaging/rad-paint.ico` into the executable, and `cargo run --example icon`
regenerates that file from the same drawing the window icon uses.

Two Windows packages come from that binary:

- `packaging/make-zip.ps1` — a portable zip
  (`target/release/RadPaint-<version>-windows-x86_64.zip`) holding the binary,
  license, README and changelog.
- `packaging/make-msi.ps1` — an MSI (`target/release/RadPaint-<version>-x64.msi`)
  that installs to `Program Files\Rad Paint` with a Start menu shortcut, the
  license beside the binary and an Apps & Features entry with the app icon. It
  needs WiX 5 (`dotnet tool install --global wix --version 5.0.2`); WiX 7 is not
  used because it requires accepting its Open Source Maintenance Fee EULA.

On macOS, `packaging/make-app.sh` builds `Rad Paint.app` (ad-hoc signed) and a
zip of it under `target/macos/`, using `packaging/Info.plist` and an `.icns`
generated from the same mark. Another Mac will ask you to confirm the first
launch of an ad-hoc signed copy; a release needs a Developer ID signature and
notarisation to avoid that.

## Roadmap

Rad Paint 1.0 is feature-complete against the 0.1 goals. What is deliberately
left out lives in [ROADMAP.md](ROADMAP.md): text is rasterised rather than an
editable layer, a curve has a single bend, painting is not clipped to a
selection, and lifted pixels cannot be scaled or rotated on their own. The
toolbar is deliberately small and the file format is PNG, so there is no
proprietary project file to keep in sync.

## License

MIT. See [LICENSE](LICENSE).
