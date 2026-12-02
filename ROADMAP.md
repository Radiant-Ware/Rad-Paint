# Roadmap

Rad Paint 1.0 covers everything the 0.1 README deferred: rectangular selection,
clipboard, text and curves, plus canvas resize/rotate/flip and a floating paste.
This file records what is deliberately *not* in 1.0, so it can be picked up later.
Nothing here is scheduled.

## Selection and editing

- **Scale and rotate a floating selection.** The floating layer and the
  whole-document history entry already exist; this needs a transform step before
  the commit (corners/rotation handle, and `Document::blend_image` for the
  resampling).
- **Clip painting to the selection.** Right now the marquee only moves and
  clears pixels; strokes ignore it.
- **Multi-bend curves.** The curve tool is a single quadratic. A cubic or a
  control-point editor would allow S-curves.
- **Editable text.** Inserted text is rasterised. Keeping it editable means a
  text-object model, which conflicts with the "no document format" choice.
- **Freehand smoothing.** Strokes are straight segments between pointer samples,
  which shows at high zoom. A small stabiliser would smooth them.
- **Brush hardness and opacity.** `paint::Brush::hardness` exists but the UI
  fixes it at 0.45 (brush) and 0.88 (eraser); exposing it is two sliders plus
  state.

## Canvas and colour

- **A real background/paper colour per document.** Cut, clear and erase use the
  secondary colour; opening a file and starting a canvas lose the paper choice.
  A stored background colour would make those operations consistent.
- **Layers.** A layer model is a different document model and is out of scope
  for this codebase as it stands.

## Platform and release

- **Linux packaging.** `packaging/` now holds a `.desktop` entry, a vector icon
  and an `appimagetool` script; a Flatpak recipe and a real-desktop test remain.
- **Signing and notarisation.** The macOS bundle is ad-hoc signed and the MSI is
  unsigned; a release needs a Developer ID signature plus notarisation, and
  Authenticode for the Windows packages.
- **Wayland verification.** The clipboard enables arboard's
  `wayland-data-control`, but this has only been built on Windows.
- **Snapshot coverage in CI.** CI runs the non-snapshot tests on GitHub Actions;
  the snapshot tier stays local because it needs a wgpu adapter, and its images
  are rendered on Windows.
- **Crash/quit edge cases.** A pending floating selection or curve draft is
  discarded on quit; the unsaved-changes prompt covers the document, not those
  drafts.

## Known limits (documented, not bugs)

- The canvas is opaque: imports flatten onto white, and there is no alpha export.
- Snapshots are adapter-sensitive; `main` has needed a deliberate refresh once
  already when the rendering environment changed.
- One document per window, PNG is the only export format.
