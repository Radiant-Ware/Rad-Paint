# Changelog

All notable changes to Rad Paint are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); commits use
Conventional Commits.

## [1.0.0] - 2026-11-30

First release: the features the 0.1 README deferred are all in.

### Added

- Twelve tools: rectangular select, pencil, soft brush, eraser, line, curve,
  rectangle, ellipse, flood fill, eyedropper, airbrush and text.
- Rectangular selection: drag a marquee, drag inside it to lift and move the
  pixels as a floating layer, `Delete` to fill with the background colour,
  `Ctrl+A` to select all, `Esc`/`Ctrl+D` to deselect, `Esc` mid-drag to cancel.
- Canvas resize: an eight-handle frame that can grow or shrink the canvas, and
  `Ctrl+Alt+C` for an exact size in pixels. New area takes the background
  colour; content outside the frame is dropped.
- Rotate 90° clockwise/counter-clockwise/180° and flip horizontal/vertical,
  each one undo step.
- Clipboard: cut, copy and paste images with alpha preserved. Pasted content
  floats until placed, transparent areas show the canvas through, and pasting
  arms the select tool.
- Text tool: click to place, type with a live preview, pick the size, insert in
  the primary colour. Glyphs are rasterised from egui's font atlas.
- Curve tool: drag a chord, move to bend it, click to commit.
- Import PNG, JPEG, GIF, BMP and WebP (transparency flattened over white), and
  export PNG.
- Region-based undo/redo, bounded by a memory budget, extended with
  whole-document entries for size-changing edits.
- Zoom and pan (2%-1200%), fit/actual size, pixel grid, light/dark/system
  themes remembered between launches, native file dialogs, drag-and-drop
  opening, and unsaved-change prompts.
- The Windows build embeds the app icon and version metadata;
  `packaging/make-zip.ps1` builds a portable zip and
  `packaging/make-msi.ps1` an MSI installer (WiX 5). Reinstalling the same
  version replaces the previous installation instead of sitting beside it.
- `packaging/make-app.sh` builds a macOS `.app` bundle and zip, and
  `packaging/make-appimage.sh` a Linux AppImage.
- Windows release builds are windowed applications and no longer open a console
  window; debug builds keep it for logs.
- 79 tests, including headless UI snapshot tests.

### Notes

- The canvas is opaque: there is no alpha export.
- Remaining limits and post-1.0 ideas are tracked in [ROADMAP.md](ROADMAP.md).
