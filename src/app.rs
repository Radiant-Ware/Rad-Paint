//! The paint application: canvas, toolbars, dialogs and file handling.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, ColorImage, CornerRadius, CursorIcon, Frame, Id, Key, KeyboardShortcut,
    Label, Layout, Margin, Modifiers, Panel, Pos2, Rect, RichText, Sense, Shape, Slider, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand, WidgetInfo, pos2, vec2,
};

use crate::{
    document::{Document, MAX_DIMENSION, MAX_PIXELS},
    geom::RectI,
    history::History,
    icons::{self, Icon},
    paint::{self, Brush, Rng},
    theme::{self, ThemeMode},
    tools::Tool,
};

const DEFAULT_WIDTH: usize = 1280;
const DEFAULT_HEIGHT: usize = 800;
const MIN_ZOOM: f32 = 0.02;
const MAX_ZOOM: f32 = 12.0;
const TOAST_TIME: Duration = Duration::from_secs(4);

const PALETTE: [(&str, u32); 12] = [
    ("Black", 0x1F1D1A),
    ("Gray", 0x8A847A),
    ("White", 0xFFFFFF),
    ("Red", 0xD6452E),
    ("Orange", 0xEE8A2E),
    ("Yellow", 0xF2C744),
    ("Green", 0x4A9B58),
    ("Teal", 0x2E8F8A),
    ("Blue", 0x3C6FD1),
    ("Purple", 0x7B5BB5),
    ("Brown", 0x8B5E3C),
    ("Pink", 0xE38AA8),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UiAction {
    New,
    Open,
    Save,
    SaveAs,
    Quit,
    Undo,
    Redo,
    ClearCanvas,
    ClearSelection,
    SelectAll,
    Deselect,
    Resize,
    CanvasSize,
    Cut,
    Copy,
    Paste,
    RotateCw,
    RotateCcw,
    Rotate180,
    FlipHorizontal,
    FlipVertical,
    ZoomIn,
    ZoomOut,
    Fit,
    ActualSize,
    SetTheme(ThemeMode),
    ShowShortcuts,
    ShowAbout,
}

/// A clipboard command. egui turns Cmd/Ctrl+X/C/V into events rather than key
/// presses, so these are read from the event list instead of shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClipboardAction {
    Cut,
    Copy,
    Paste,
}

fn clipboard_action(events: &[egui::Event]) -> Option<ClipboardAction> {
    let mut paste = false;
    for event in events {
        match event {
            egui::Event::Cut => return Some(ClipboardAction::Cut),
            egui::Event::Copy => return Some(ClipboardAction::Copy),
            egui::Event::Paste(_) | egui::Event::PasteImage(_) => paste = true,
            _ => {}
        }
    }
    paste.then_some(ClipboardAction::Paste)
}

#[derive(Clone, Debug)]
enum PendingAction {
    New,
    Open,
    OpenPath(PathBuf),
    Quit,
}

struct ActiveEdit {
    button: egui::PointerButton,
    tool: Tool,
    color: Color32,
    fill_color: Color32,
    size: f32,
    before: Vec<Color32>,
    start: Pos2,
    last: Pos2,
    current: Pos2,
}

/// Pixels lifted out of the canvas. They are drawn above the canvas and only
/// stamped into it when the selection is committed, so moving them leaves the
/// canvas underneath intact until then.
struct Floating {
    /// Where the lifted pixels currently sit.
    rect: RectI,
    /// Where they were lifted from, if they were cut out of the canvas.
    source: Option<RectI>,
    pixels: Vec<Color32>,
    /// The canvas before the lift, for committing or cancelling.
    before: Vec<Color32>,
    /// Whether the canvas was already modified when the lift happened.
    was_dirty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeDragKind {
    Move,
    Resize(ResizeHandle),
    New,
}

struct ResizeDrag {
    kind: ResizeDragKind,
    /// Where the drag began, in image space.
    anchor: Pos2,
    /// The resize rect when the drag began, kept for a click that selects nothing.
    start: RectI,
}

/// The pointer state one frame of resize adjustment needs.
struct ResizeInput {
    pointer: Option<Pos2>,
    pressed: bool,
    down: bool,
    released: bool,
    escape: bool,
}

/// An in-progress resize: the rectangle being adjusted, drawn with handles.
struct ResizeState {
    rect: RectI,
    drag: Option<ResizeDrag>,
    /// The marquee to restore if the resize is cancelled.
    previous_selection: Option<RectI>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectionDragKind {
    Marquee,
    Move,
}

/// An in-progress selection drag: drawing a marquee, or moving one.
struct SelectionDrag {
    kind: SelectionDragKind,
    /// Where the pointer went down, in image space.
    anchor: Pos2,
    /// The rect the drag started from: empty for a marquee, the selection (or
    /// the floating rect) for a move.
    origin: RectI,
}

struct PanDrag {
    middle: bool,
}

struct Toast {
    text: String,
    at: Instant,
}

#[derive(Clone)]
struct Alert {
    title: String,
    message: String,
}

struct CanvasSize {
    width: u32,
    height: u32,
}

/// A text being composed before it is rasterised into the canvas.
struct TextDraft {
    /// Top-left corner, in image pixels.
    pos: Pos2,
    text: String,
    size: f32,
    /// Set after the first frame so the editor only takes focus once.
    focus: bool,
}

/// A quadratic curve being shaped: the chord is dragged, then the pointer bends
/// it until a click commits.
#[derive(Clone, Copy)]
struct CurveDraft {
    start: Pos2,
    end: Pos2,
    control: Option<Pos2>,
    color: Color32,
}

struct NewCanvas {
    width: u32,
    height: u32,
    background: Color32,
}

impl Default for NewCanvas {
    fn default() -> Self {
        Self {
            width: DEFAULT_WIDTH as u32,
            height: DEFAULT_HEIGHT as u32,
            background: Color32::WHITE,
        }
    }
}

pub struct PaintApp {
    pub(crate) doc: Document,
    history: History,
    texture: Option<TextureHandle>,
    texture_size: [usize; 2],

    tool: Tool,
    primary: Color32,
    secondary: Color32,
    brush_size: f32,
    tolerance: u8,
    fill_shapes: bool,
    recent_colors: Vec<Color32>,

    zoom: f32,
    pan: Vec2,
    fit_pending: bool,
    auto_fit: bool,
    last_fit_viewport: Option<Vec2>,
    show_grid: bool,

    active: Option<ActiveEdit>,
    selection: Option<RectI>,
    selection_drag: Option<SelectionDrag>,
    floating: Option<Floating>,
    float_texture: Option<TextureHandle>,
    resize: Option<ResizeState>,
    canvas_size: Option<CanvasSize>,
    text_dialog: Option<TextDraft>,
    curve: Option<CurveDraft>,
    pan_drag: Option<PanDrag>,
    rng: Rng,

    file_path: Option<PathBuf>,
    dirty: bool,
    toast: Option<Toast>,
    alert: Option<Alert>,
    pending_confirm: Option<PendingAction>,
    new_dialog: Option<NewCanvas>,
    show_shortcuts: bool,
    show_about: bool,
    quitting: bool,
    theme_mode: ThemeMode,
    applied_theme: Option<ThemeMode>,

    last_canvas_rect: Option<Rect>,
    last_canvas_viewport: Option<Rect>,
    pointer_image: Option<Pos2>,
    last_title: String,
}

impl PaintApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        let _ = cc;
        let mut app = Self::blank();
        app.theme_mode = load_theme_preference().unwrap_or_default();
        if let Some(path) = initial_path {
            app.load_path(&path);
        }
        app
    }

    pub fn blank() -> Self {
        Self {
            doc: Document::new(DEFAULT_WIDTH, DEFAULT_HEIGHT, Color32::WHITE),
            history: History::default(),
            texture: None,
            texture_size: [0, 0],

            tool: Tool::Brush,
            primary: Color32::from_rgb(31, 29, 26),
            secondary: Color32::WHITE,
            brush_size: 10.0,
            tolerance: 8,
            fill_shapes: false,
            recent_colors: Vec::new(),

            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_pending: true,
            auto_fit: true,
            last_fit_viewport: None,
            show_grid: true,

            active: None,
            selection: None,
            selection_drag: None,
            floating: None,
            float_texture: None,
            resize: None,
            canvas_size: None,
            text_dialog: None,
            curve: None,
            pan_drag: None,
            rng: Rng::new(0x9E37_79B9_7F4A_7C15),

            file_path: None,
            dirty: false,
            toast: None,
            alert: None,
            pending_confirm: None,
            new_dialog: None,
            show_shortcuts: false,
            show_about: false,
            quitting: false,
            theme_mode: ThemeMode::default(),
            applied_theme: None,

            last_canvas_rect: None,
            last_canvas_viewport: None,
            pointer_image: None,
            last_title: String::new(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.applied_theme != Some(self.theme_mode) {
            theme::apply(&ctx, self.theme_mode);
            self.applied_theme = Some(self.theme_mode);
        }

        self.handle_close_request(&ctx);
        self.handle_dropped_files(&ctx);
        self.update_pointer_from_previous_frame(&ctx);

        let mut action = None;
        self.handle_shortcuts(&ctx, &mut action);

        Panel::top("menu_bar")
            .frame(
                Frame::new()
                    .fill(ctx.global_style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(10, 4)),
            )
            .show(ui, |ui| self.menu_bar(ui, &mut action));
        self.handle_action(action.take(), &ctx);

        Panel::top("toolbar")
            .frame(
                Frame::new()
                    .fill(ctx.global_style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| self.toolbar(ui, &mut action));
        self.handle_action(action.take(), &ctx);

        egui::Panel::left("toolbox")
            .exact_size(112.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(ctx.global_style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(10, 10)),
            )
            .show(ui, |ui| self.sidebar(ui));
        self.handle_action(action.take(), &ctx);

        Panel::bottom("status_bar")
            .frame(
                Frame::new()
                    .fill(ctx.global_style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(12, 4)),
            )
            .show(ui, |ui| self.status_bar(ui));

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(theme::desk(&ctx))
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| self.canvas(ui));
        self.handle_action(action.take(), &ctx);

        self.show_dialogs(&ctx);
        self.show_toast(&ctx);
        self.sync_title(&ctx);
    }

    fn menu_bar(&mut self, ui: &mut Ui, action: &mut Option<UiAction>) {
        egui::MenuBar::new().ui(ui, |ui| {
            let (logo_rect, logo_response) =
                ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            logo_response.widget_info(|| {
                WidgetInfo::labeled(egui::accesskit::Role::Image, true, "Rad Paint")
            });
            icons::logo(ui.painter(), logo_rect);
            ui.add_space(4.0);

            ui.menu_button("File", |ui| {
                if menu_entry(ui, "New…", Some(cmd(Key::N)), true) {
                    *action = Some(UiAction::New);
                    ui.close();
                }
                if menu_entry(ui, "Open…", Some(cmd(Key::O)), true) {
                    *action = Some(UiAction::Open);
                    ui.close();
                }
                if menu_entry(ui, "Save", Some(cmd(Key::S)), true) {
                    *action = Some(UiAction::Save);
                    ui.close();
                }
                if menu_entry(ui, "Save As…", Some(cmd_shift(Key::S)), true) {
                    *action = Some(UiAction::SaveAs);
                    ui.close();
                }
                ui.separator();
                if menu_entry(ui, "Quit", None, true) {
                    *action = Some(UiAction::Quit);
                    ui.close();
                }
            });

            ui.menu_button("Edit", |ui| {
                if menu_entry(ui, "Undo", Some(cmd(Key::Z)), self.history.can_undo()) {
                    *action = Some(UiAction::Undo);
                    ui.close();
                }
                if menu_entry(ui, "Redo", Some(cmd_shift(Key::Z)), self.history.can_redo()) {
                    *action = Some(UiAction::Redo);
                    ui.close();
                }
                ui.separator();
                let has_selection = self.selection.is_some() || self.floating.is_some();
                if menu_entry(ui, "Cut", Some(cmd(Key::X)), has_selection) {
                    *action = Some(UiAction::Cut);
                    ui.close();
                }
                if menu_entry(ui, "Copy", Some(cmd(Key::C)), has_selection) {
                    *action = Some(UiAction::Copy);
                    ui.close();
                }
                if menu_entry(ui, "Paste", Some(cmd(Key::V)), self.resize.is_none()) {
                    *action = Some(UiAction::Paste);
                    ui.close();
                }
                ui.separator();
                if menu_entry(ui, "Select All", Some(cmd(Key::A)), true) {
                    *action = Some(UiAction::SelectAll);
                    ui.close();
                }
                if menu_entry(ui, "Deselect", Some(cmd(Key::D)), self.selection.is_some()) {
                    *action = Some(UiAction::Deselect);
                    ui.close();
                }
                ui.separator();
                let clear = if self.selection.is_some() {
                    ("Clear Selection", UiAction::ClearSelection)
                } else {
                    ("Clear Canvas", UiAction::ClearCanvas)
                };
                if menu_entry(ui, clear.0, Some(KeyShortcut::DELETE), true) {
                    *action = Some(clear.1);
                    ui.close();
                }
                ui.separator();
                if menu_entry(ui, "Swap Colors", Some(KeyShortcut::SWAP), true) {
                    std::mem::swap(&mut self.primary, &mut self.secondary);
                    ui.close();
                }
                if menu_entry(ui, "Default Colors", Some(KeyShortcut::DEFAULT), true) {
                    self.primary = Color32::from_rgb(31, 29, 26);
                    self.secondary = Color32::WHITE;
                    ui.close();
                }
            });

            ui.menu_button("Image", |ui| {
                if menu_entry(
                    ui,
                    "Resize…",
                    Some(cmd_shift(Key::X)),
                    self.resize.is_none(),
                ) {
                    *action = Some(UiAction::Resize);
                    ui.close();
                }
                if menu_entry(
                    ui,
                    "Canvas Size…",
                    Some(cmd_alt(Key::C)),
                    self.resize.is_none(),
                ) {
                    *action = Some(UiAction::CanvasSize);
                    ui.close();
                }
                ui.separator();
                let free = self.resize.is_none();
                if menu_entry(ui, "Rotate 90° Clockwise", Some(cmd(Key::R)), free) {
                    *action = Some(UiAction::RotateCw);
                    ui.close();
                }
                if menu_entry(
                    ui,
                    "Rotate 90° Counter-clockwise",
                    Some(cmd_shift(Key::R)),
                    free,
                ) {
                    *action = Some(UiAction::RotateCcw);
                    ui.close();
                }
                if menu_entry(ui, "Rotate 180°", None, free) {
                    *action = Some(UiAction::Rotate180);
                    ui.close();
                }
                ui.separator();
                if menu_entry(ui, "Flip Horizontal", Some(cmd_shift(Key::H)), free) {
                    *action = Some(UiAction::FlipHorizontal);
                    ui.close();
                }
                if menu_entry(ui, "Flip Vertical", Some(cmd_shift(Key::V)), free) {
                    *action = Some(UiAction::FlipVertical);
                    ui.close();
                }
            });

            ui.menu_button("View", |ui| {
                if menu_entry(ui, "Zoom In", Some(cmd(Key::Equals)), true) {
                    *action = Some(UiAction::ZoomIn);
                    ui.close();
                }
                if menu_entry(ui, "Zoom Out", Some(cmd(Key::Minus)), true) {
                    *action = Some(UiAction::ZoomOut);
                    ui.close();
                }
                if menu_entry(ui, "Actual Size", Some(cmd(Key::Num1)), true) {
                    *action = Some(UiAction::ActualSize);
                    ui.close();
                }
                if menu_entry(ui, "Fit to Window", Some(cmd(Key::Num0)), true) {
                    *action = Some(UiAction::Fit);
                    ui.close();
                }
                ui.separator();
                ui.checkbox(&mut self.show_grid, "Pixel grid when zoomed in");
                ui.separator();
                ui.menu_button("Theme", |ui| {
                    for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
                        if ui
                            .selectable_label(self.theme_mode == mode, mode.label())
                            .clicked()
                        {
                            *action = Some(UiAction::SetTheme(mode));
                            ui.close();
                        }
                    }
                });
            });

            ui.menu_button("Help", |ui| {
                if menu_entry(ui, "Keyboard Shortcuts", Some(KeyShortcut::HELP), true) {
                    *action = Some(UiAction::ShowShortcuts);
                    ui.close();
                }
                if menu_entry(ui, "About Rad Paint", None, true) {
                    *action = Some(UiAction::ShowAbout);
                    ui.close();
                }
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let name = self.display_name();
                let marker = if self.dirty { "  •" } else { "" };
                ui.add(
                    Label::new(
                        RichText::new(format!("{name}{marker}"))
                            .size(12.5)
                            .color(theme::muted(ui.ctx())),
                    )
                    .truncate(),
                );
            });
        });
    }

    fn toolbar(&mut self, ui: &mut Ui, action: &mut Option<UiAction>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let tool_color = theme::accent(ui.ctx());
            ui.label(RichText::new(self.tool.name()).strong().color(tool_color));
            ui.separator();

            let size_enabled = self.tool.uses_size();
            let size_label = ui.add_enabled(size_enabled, Label::new("Size"));
            ui.add_enabled(
                size_enabled,
                Slider::new(&mut self.brush_size, 1.0..=96.0)
                    .show_value(false)
                    .integer(),
            )
            .labelled_by(size_label.id);
            let size_text = if self.tool.uses_size() {
                format!("{:>2} px", self.brush_size.round() as i32)
            } else if self.tool == Tool::Pencil {
                " 1 px".to_owned()
            } else {
                " —".to_owned()
            };
            ui.add_enabled(
                size_enabled || self.tool == Tool::Pencil,
                Label::new(RichText::new(size_text).monospace().size(12.0)),
            );

            if self.tool == Tool::Fill {
                ui.separator();
                let tolerance_label = ui.label("Tolerance");
                ui.add(
                    Slider::new(&mut self.tolerance, 0..=100)
                        .show_value(false)
                        .integer(),
                )
                .labelled_by(tolerance_label.id);
                ui.label(
                    RichText::new(format!("{:>3}", self.tolerance))
                        .monospace()
                        .size(12.0),
                );
            } else if self.tool.can_fill() {
                ui.separator();
                ui.checkbox(&mut self.fill_shapes, "Fill shape");
            }

            ui.separator();
            let undo = icons::icon_button_sized(
                ui,
                Icon::Undo,
                28.0,
                false,
                self.history.can_undo(),
                "Undo",
                0.9,
            );
            if undo.clicked() {
                *action = Some(UiAction::Undo);
            }
            let redo = icons::icon_button_sized(
                ui,
                Icon::Redo,
                28.0,
                false,
                self.history.can_redo(),
                "Redo",
                0.9,
            );
            if redo.clicked() {
                *action = Some(UiAction::Redo);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_sized([28.0, 26.0], egui::Button::new("+"))
                    .on_hover_text("Zoom in (Ctrl +)")
                    .clicked()
                {
                    *action = Some(UiAction::ZoomIn);
                }
                ui.add_sized(
                    [50.0, 26.0],
                    Label::new(
                        RichText::new(format!("{:.0}%", self.zoom * 100.0))
                            .monospace()
                            .size(12.0),
                    ),
                );
                if ui
                    .add_sized([28.0, 26.0], egui::Button::new("−"))
                    .on_hover_text("Zoom out (Ctrl −)")
                    .clicked()
                {
                    *action = Some(UiAction::ZoomOut);
                }
                if ui
                    .add_sized([36.0, 26.0], egui::Button::new("Fit"))
                    .on_hover_text("Fit canvas to window")
                    .clicked()
                {
                    *action = Some(UiAction::Fit);
                }
                ui.separator();
                let state = if self.dirty { "Unsaved" } else { "Saved" };
                ui.label(
                    RichText::new(state)
                        .size(11.5)
                        .color(theme::muted(ui.ctx())),
                );
            });
        });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.vertical_centered(|ui| {
            egui::Grid::new("tools_grid")
                .num_columns(2)
                .spacing(vec2(6.0, 6.0))
                .show(ui, |ui| {
                    for (index, tool) in Tool::ALL.into_iter().enumerate() {
                        let tooltip = format!(
                            "{} ({})\n{}",
                            tool.name(),
                            tool.shortcut_label(),
                            tool.hint()
                        );
                        let response =
                            icons::icon_button(ui, tool.icon(), self.tool == tool, true, &tooltip);
                        if response.clicked() {
                            self.commit_floating();
                            self.curve = None;
                            self.tool = tool;
                        }
                        if index % 2 == 1 {
                            ui.end_row();
                        }
                    }
                    ui.end_row();
                });
        });

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(2.0);
        ui.label(
            RichText::new("COLOR")
                .size(10.5)
                .color(theme::muted(ui.ctx())),
        );

        ui.scope(|ui| {
            ui.spacing_mut().interact_size = vec2(30.0, 26.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let primary = egui::color_picker::color_edit_button_srgba(
                    ui,
                    &mut self.primary,
                    egui::color_picker::Alpha::Opaque,
                )
                .on_hover_text("Primary color");
                let secondary = egui::color_picker::color_edit_button_srgba(
                    ui,
                    &mut self.secondary,
                    egui::color_picker::Alpha::Opaque,
                )
                .on_hover_text("Secondary color");
                for response in [&primary, &secondary] {
                    ui.painter().rect_stroke(
                        response.rect.expand(0.5),
                        CornerRadius::same(4),
                        Stroke::new(1.0, theme::faint(ui.ctx())),
                        StrokeKind::Outside,
                    );
                }
                if icons::icon_button_sized(
                    ui,
                    Icon::Swap,
                    22.0,
                    false,
                    true,
                    "Swap colors (X)",
                    0.8,
                )
                .clicked()
                {
                    std::mem::swap(&mut self.primary, &mut self.secondary);
                }
            });
        });

        ui.add_space(4.0);
        let swatch = 19.0;
        let gap = 4.0;
        let row_width = 4.0 * swatch + 3.0 * gap;
        let indent = ((ui.available_width() - row_width) * 0.5).max(0.0);
        for row in PALETTE.chunks(4) {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                ui.spacing_mut().item_spacing.x = gap;
                for (name, rgb) in row {
                    let color = color_from_hex(*rgb);
                    let response =
                        icons::color_swatch(ui, color, swatch, self.primary == color, name);
                    if response.clicked() {
                        self.primary = color;
                    }
                    if response.secondary_clicked() {
                        self.secondary = color;
                    }
                }
            });
            ui.add_space(gap);
        }

        if !self.recent_colors.is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new("RECENT")
                    .size(10.5)
                    .color(theme::muted(ui.ctx())),
            );
            let recent = self.recent_colors.clone();
            for row in recent.chunks(4) {
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    ui.spacing_mut().item_spacing.x = gap;
                    for color in row {
                        let hex = format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
                        let response = icons::color_swatch(ui, *color, swatch, false, &hex);
                        if response.clicked() {
                            self.primary = *color;
                        }
                        if response.secondary_clicked() {
                            self.secondary = *color;
                        }
                    }
                });
                ui.add_space(gap);
            }
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(
                RichText::new(format!("{} × {}", self.doc.width(), self.doc.height()))
                    .monospace()
                    .size(12.0),
            );
            ui.separator();
            if let Some(image) = self.pointer_image {
                ui.label(
                    RichText::new(format!(
                        "x {:>4}  y {:>4}",
                        image.x.floor() as i32,
                        image.y.floor() as i32
                    ))
                    .monospace()
                    .size(12.0)
                    .color(theme::muted(ui.ctx())),
                );
            } else {
                ui.label(
                    RichText::new("x    —  y    —")
                        .monospace()
                        .size(12.0)
                        .color(theme::faint(ui.ctx())),
                );
            }
            ui.separator();
            let hint = if let Some(resize) = &self.resize {
                format!(
                    "Resize to {} × {} — Enter to apply, Esc to cancel",
                    resize.rect.width(),
                    resize.rect.height()
                )
            } else if let Some(active) = &self.active {
                if active.tool.is_shape() {
                    let start = active.start;
                    let end = active.current;
                    format!(
                        "{} × {} px",
                        (end.x - start.x).abs().round() as i32,
                        (end.y - start.y).abs().round() as i32
                    )
                } else {
                    self.tool.hint().to_owned()
                }
            } else {
                self.tool.hint().to_owned()
            };
            ui.label(RichText::new(hint).size(11.5).color(theme::muted(ui.ctx())));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{}%", (self.zoom * 100.0).round() as i32))
                        .monospace()
                        .size(12.0)
                        .color(theme::muted(ui.ctx())),
                );
                ui.separator();
                let history_label = if self.history.undo_len() == 1 {
                    "1 undo".to_owned()
                } else {
                    format!("{} undo", self.history.undo_len())
                };
                ui.label(
                    RichText::new(history_label)
                        .monospace()
                        .size(11.5)
                        .color(theme::faint(ui.ctx())),
                );
            });
        });
    }

    fn handle_action(&mut self, action: Option<UiAction>, ctx: &egui::Context) {
        let Some(action) = action else {
            return;
        };
        match action {
            UiAction::New => self.request_action(PendingAction::New, ctx),
            UiAction::Open => self.request_action(PendingAction::Open, ctx),
            UiAction::Save => {
                self.save(ctx, false);
            }
            UiAction::SaveAs => {
                self.save(ctx, true);
            }
            UiAction::Quit => self.request_action(PendingAction::Quit, ctx),
            UiAction::Undo => {
                if self.curve.is_some() {
                    self.curve = None;
                } else if self.floating.is_some() || self.selection_drag.is_some() {
                    // Undo the pending move rather than the edit before it.
                    self.cancel_selection();
                } else if self.history.undo(&mut self.doc) {
                    self.dirty = true;
                    self.pointer_image = None;
                    self.refit_if_resized();
                }
            }
            UiAction::Redo => {
                if self.curve.is_some() {
                    self.curve = None;
                } else if self.floating.is_some() || self.selection_drag.is_some() {
                    self.cancel_selection();
                } else if self.history.redo(&mut self.doc) {
                    self.dirty = true;
                    self.pointer_image = None;
                    self.refit_if_resized();
                }
            }
            UiAction::ClearCanvas => self.clear_canvas(),
            UiAction::ClearSelection => self.clear_selection(),
            UiAction::SelectAll => self.select_all(),
            UiAction::Deselect => self.deselect(),
            UiAction::Resize => self.begin_resize(),
            UiAction::CanvasSize => self.open_canvas_size(),
            UiAction::Cut => self.cut_selection(),
            UiAction::Copy => self.copy_selection(),
            UiAction::Paste => self.paste_clipboard(),
            UiAction::RotateCw => self.transform_canvas(Document::rotate_90_cw),
            UiAction::RotateCcw => self.transform_canvas(Document::rotate_90_ccw),
            UiAction::Rotate180 => self.transform_canvas(Document::rotate_180),
            UiAction::FlipHorizontal => self.transform_canvas(Document::flip_horizontal),
            UiAction::FlipVertical => self.transform_canvas(Document::flip_vertical),
            UiAction::ZoomIn => {
                let viewport = self.zoom_viewport(ctx);
                self.set_zoom_at(self.zoom * 1.25, viewport.center(), viewport);
            }
            UiAction::ZoomOut => {
                let viewport = self.zoom_viewport(ctx);
                self.set_zoom_at(self.zoom / 1.25, viewport.center(), viewport);
            }
            UiAction::Fit => {
                self.auto_fit = true;
                self.fit_pending = true;
            }
            UiAction::ActualSize => {
                let viewport = self.zoom_viewport(ctx);
                self.set_zoom_at(1.0, viewport.center(), viewport);
            }
            UiAction::SetTheme(mode) => {
                self.theme_mode = mode;
                theme::apply(ctx, mode);
                self.applied_theme = Some(mode);
                if let Err(error) = save_theme_preference(mode) {
                    log::warn!("could not save theme preference: {error}");
                }
            }
            UiAction::ShowShortcuts => {
                self.show_shortcuts = true;
            }
            UiAction::ShowAbout => {
                self.show_about = true;
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, action: &mut Option<UiAction>) {
        if self.modal_open() || ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) {
            return;
        }
        if self.resize.is_some() {
            return;
        }
        if let Some(action) = ctx.input(|input| clipboard_action(&input.events)) {
            match action {
                ClipboardAction::Cut => self.cut_selection(),
                ClipboardAction::Copy => self.copy_selection(),
                ClipboardAction::Paste => self.paste_clipboard(),
            }
            return;
        }

        let hit = |modifiers: Modifiers, key: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
        };

        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            *action = Some(UiAction::SaveAs);
        } else if hit(Modifiers::COMMAND, Key::S) {
            *action = Some(UiAction::Save);
        } else if hit(Modifiers::COMMAND, Key::O) {
            *action = Some(UiAction::Open);
        } else if hit(Modifiers::COMMAND, Key::N) {
            *action = Some(UiAction::New);
        } else if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || hit(Modifiers::COMMAND, Key::Y)
        {
            *action = Some(UiAction::Redo);
        } else if hit(Modifiers::COMMAND, Key::Z) {
            *action = Some(UiAction::Undo);
        } else if hit(Modifiers::NONE, Key::Delete) {
            *action = Some(if self.selection.is_some() {
                UiAction::ClearSelection
            } else {
                UiAction::ClearCanvas
            });
        } else if hit(Modifiers::COMMAND, Key::A) {
            *action = Some(UiAction::SelectAll);
        } else if hit(Modifiers::COMMAND, Key::D)
            || (self.active.is_none()
                && self.selection_drag.is_none()
                && self.selection.is_some()
                && hit(Modifiers::NONE, Key::Escape))
        {
            *action = Some(UiAction::Deselect);
        } else if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::R) {
            *action = Some(UiAction::RotateCcw);
        } else if hit(Modifiers::COMMAND, Key::R) {
            *action = Some(UiAction::RotateCw);
        } else if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::H) {
            *action = Some(UiAction::FlipHorizontal);
        } else if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::V) {
            *action = Some(UiAction::FlipVertical);
        } else if hit(Modifiers::COMMAND | Modifiers::ALT, Key::C) {
            *action = Some(UiAction::CanvasSize);
        } else if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::X) {
            *action = Some(UiAction::Resize);
        } else if hit(Modifiers::NONE, Key::X) {
            std::mem::swap(&mut self.primary, &mut self.secondary);
        } else if hit(Modifiers::NONE, Key::D) {
            self.primary = Color32::from_rgb(31, 29, 26);
            self.secondary = Color32::WHITE;
        } else if hit(Modifiers::NONE, Key::G) {
            self.show_grid = !self.show_grid;
        } else if hit(Modifiers::NONE, Key::OpenBracket) {
            self.brush_size = (self.brush_size - 1.0).max(1.0);
        } else if hit(Modifiers::NONE, Key::CloseBracket) {
            self.brush_size = (self.brush_size + 1.0).min(96.0);
        } else if hit(Modifiers::COMMAND, Key::Equals)
            || hit(Modifiers::COMMAND, Key::Plus)
            || hit(Modifiers::NONE, Key::Plus)
            || hit(Modifiers::NONE, Key::Equals)
        {
            *action = Some(UiAction::ZoomIn);
        } else if hit(Modifiers::COMMAND, Key::Minus) || hit(Modifiers::NONE, Key::Minus) {
            *action = Some(UiAction::ZoomOut);
        } else if hit(Modifiers::COMMAND, Key::Num0) || hit(Modifiers::NONE, Key::Num0) {
            *action = Some(UiAction::Fit);
        } else if hit(Modifiers::COMMAND, Key::Num1) || hit(Modifiers::NONE, Key::Num1) {
            *action = Some(UiAction::ActualSize);
        } else if hit(Modifiers::NONE, Key::F1) {
            *action = Some(UiAction::ShowShortcuts);
        } else {
            for tool in Tool::ALL {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, tool.shortcut())) {
                    self.commit_floating();
                    self.curve = None;
                    self.tool = tool;
                    break;
                }
            }
        }
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if self.quitting {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.dirty {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                if self.pending_confirm.is_none() {
                    self.pending_confirm = Some(PendingAction::Quit);
                }
            } else {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            self.request_action(PendingAction::OpenPath(path), ctx);
        }
    }

    fn request_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        if self.dirty {
            self.pending_confirm = Some(action);
        } else {
            self.perform_action(action, ctx);
        }
    }

    fn perform_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        match action {
            PendingAction::New => {
                self.new_dialog = Some(NewCanvas {
                    width: self.doc.width() as u32,
                    height: self.doc.height() as u32,
                    background: Color32::WHITE,
                });
            }
            PendingAction::Open => {
                if let Some(path) = pick_open_file() {
                    self.load_path(&path);
                }
            }
            PendingAction::OpenPath(path) => {
                self.load_path(&path);
            }
            PendingAction::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn clear_canvas(&mut self) {
        if self.active.is_some() {
            self.cancel_active();
        }
        let before = self.doc.pixels().to_vec();
        self.doc.fill_all(self.secondary);
        if self.history.record(&mut self.doc, &before) {
            self.dirty = true;
            self.toast("Canvas cleared".to_owned());
        }
    }

    fn zoom_viewport(&self, ctx: &egui::Context) -> Rect {
        self.last_canvas_viewport
            .unwrap_or_else(|| ctx.content_rect())
    }

    fn sync_title(&mut self, ctx: &egui::Context) {
        let marker = if self.dirty { "• " } else { "" };
        let title = format!("{}{} — Rad Paint", marker, self.display_name());
        if title != self.last_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    fn display_name(&self) -> String {
        self.file_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_owned())
    }

    fn modal_open(&self) -> bool {
        self.alert.is_some()
            || self.pending_confirm.is_some()
            || self.new_dialog.is_some()
            || self.canvas_size.is_some()
            || self.text_dialog.is_some()
            || self.show_shortcuts
            || self.show_about
    }

    fn toast(&mut self, text: String) {
        self.toast = Some(Toast {
            text,
            at: Instant::now(),
        });
    }

    fn add_recent(&mut self, color: Color32) {
        let color = Color32::from_rgb(color.r(), color.g(), color.b());
        self.recent_colors.retain(|existing| *existing != color);
        self.recent_colors.insert(0, color);
        self.recent_colors.truncate(8);
    }

    fn update_pointer_from_previous_frame(&mut self, ctx: &egui::Context) {
        let Some(rect) = self.last_canvas_rect else {
            self.pointer_image = None;
            return;
        };
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        self.pointer_image = pointer
            .filter(|pos| rect.contains(*pos))
            .map(|pos| self.screen_to_image(pos, rect.min));
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(egui::accesskit::Role::Canvas, true, "Canvas"));
        let viewport = response.rect;
        self.last_canvas_viewport = Some(viewport);
        if viewport.width() < 8.0 || viewport.height() < 8.0 {
            return;
        }

        if self.fit_pending || (self.auto_fit && self.last_fit_viewport != Some(viewport.size())) {
            self.fit_to(viewport);
        }
        let origin = self.canvas_origin(viewport);
        let canvas_rect = Rect::from_min_size(
            origin,
            vec2(
                self.doc.width() as f32 * self.zoom,
                self.doc.height() as f32 * self.zoom,
            ),
        );
        self.last_canvas_rect = Some(canvas_rect);

        self.handle_canvas_input(&ctx, &response, viewport, canvas_rect, origin);
        self.ensure_texture(&ctx);
        self.ensure_float_texture(&ctx);

        painter.rect_filled(viewport, CornerRadius::ZERO, theme::desk(&ctx));

        // A soft offset shadow, then the paper itself.
        for (offset, alpha) in [(5.0, 10u8), (3.0, 16), (1.5, 24)] {
            painter.rect_filled(
                canvas_rect.translate(vec2(offset * 0.6, offset)),
                CornerRadius::same(2),
                Color32::from_black_alpha(alpha),
            );
        }
        if let Some(resize) = &self.resize {
            painter.rect_filled(
                rect_to_screen(resize.rect, origin, self.zoom),
                CornerRadius::same(2),
                self.secondary,
            );
        }
        if let Some(texture) = &self.texture {
            painter.image(
                texture.id(),
                canvas_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.rect_stroke(
            canvas_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, theme::border(&ctx)),
            StrokeKind::Outside,
        );

        // The floating selection rides above the canvas: what is underneath it
        // stays untouched until the selection is committed.
        if let (Some(float), Some(texture)) = (&self.floating, &self.float_texture) {
            let rect = Rect::from_min_max(
                origin
                    + vec2(
                        float.rect.x0 as f32 * self.zoom,
                        float.rect.y0 as f32 * self.zoom,
                    ),
                origin
                    + vec2(
                        float.rect.x1 as f32 * self.zoom,
                        float.rect.y1 as f32 * self.zoom,
                    ),
            );
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        if self.show_grid && self.zoom >= 8.0 {
            self.paint_pixel_grid(&painter, canvas_rect, viewport, origin);
        }

        self.paint_selection(&painter, origin);
        self.paint_resize(&painter, canvas_rect, origin);
        self.paint_text_preview(&painter, canvas_rect, origin);
        self.paint_curve_preview(&painter, canvas_rect, origin);
        self.paint_shape_preview(&painter, &ctx, canvas_rect, viewport, origin);
        self.paint_brush_cursor(&painter, &ctx, canvas_rect);
    }

    fn fit_to(&mut self, viewport: Rect) {
        let margin = 56.0;
        let available = (viewport.size() - vec2(margin * 2.0, margin * 2.0)).max(vec2(1.0, 1.0));
        let zoom_x = available.x / self.doc.width() as f32;
        let zoom_y = available.y / self.doc.height() as f32;
        self.zoom = zoom_x.min(zoom_y).clamp(MIN_ZOOM, 1.0);
        self.pan = Vec2::ZERO;
        self.fit_pending = false;
        self.last_fit_viewport = Some(viewport.size());
    }

    fn canvas_origin(&self, viewport: Rect) -> Pos2 {
        let size = vec2(
            self.doc.width() as f32 * self.zoom,
            self.doc.height() as f32 * self.zoom,
        );
        viewport.center() - size * 0.5 + self.pan
    }

    fn screen_to_image(&self, screen: Pos2, origin: Pos2) -> Pos2 {
        let x = ((screen.x - origin.x) / self.zoom).clamp(0.0, self.doc.width() as f32 - 0.0001);
        let y = ((screen.y - origin.y) / self.zoom).clamp(0.0, self.doc.height() as f32 - 0.0001);
        pos2(x, y)
    }

    fn set_zoom_at(&mut self, zoom: f32, focus: Pos2, viewport: Rect) {
        let new_zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let size = vec2(
            self.doc.width() as f32 * self.zoom,
            self.doc.height() as f32 * self.zoom,
        );
        let base = viewport.center() - size * 0.5;
        let image_point = (focus - base - self.pan) / self.zoom;
        let new_size = vec2(
            self.doc.width() as f32 * new_zoom,
            self.doc.height() as f32 * new_zoom,
        );
        let new_base = viewport.center() - new_size * 0.5;
        self.pan = (focus - new_base) - image_point * new_zoom;
        self.zoom = new_zoom;
        self.auto_fit = false;
    }

    fn ensure_texture(&mut self, ctx: &egui::Context) {
        const TEXTURE_OPTIONS: TextureOptions = TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::ClampToEdge,
            mipmap_mode: None,
        };
        let size = [self.doc.width(), self.doc.height()];
        if self.texture.is_none() || self.texture_size != size {
            let image = ColorImage::new(size, self.doc.pixels().to_vec());
            self.texture = Some(ctx.load_texture("rad-paint-canvas", image, TEXTURE_OPTIONS));
            self.texture_size = size;
            self.doc.take_dirty();
            return;
        }
        if let Some(dirty) = self.doc.take_dirty() {
            let pixels = self.doc.region(dirty);
            let image = ColorImage::new([dirty.width() as usize, dirty.height() as usize], pixels);
            if let Some(texture) = &mut self.texture {
                texture.set_partial(
                    [dirty.x0.max(0) as usize, dirty.y0.max(0) as usize],
                    image,
                    TEXTURE_OPTIONS,
                );
            }
        }
    }

    fn ensure_float_texture(&mut self, ctx: &egui::Context) {
        const TEXTURE_OPTIONS: TextureOptions = TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Linear,
            wrap_mode: egui::TextureWrapMode::ClampToEdge,
            mipmap_mode: None,
        };
        let Some(float) = &self.floating else {
            self.float_texture = None;
            return;
        };
        let size = [float.rect.width() as usize, float.rect.height() as usize];
        if self
            .float_texture
            .as_ref()
            .is_some_and(|texture| texture.size() == size)
        {
            return;
        }
        let image = ColorImage::new(size, float.pixels.clone());
        self.float_texture = Some(ctx.load_texture("rad-paint-floating", image, TEXTURE_OPTIONS));
    }

    fn handle_canvas_input(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        viewport: Rect,
        canvas_rect: Rect,
        origin: Pos2,
    ) {
        if self.modal_open() {
            self.pointer_image = None;
            return;
        }

        let (
            pointer,
            primary_pressed,
            secondary_pressed,
            middle_pressed,
            primary_down,
            secondary_down,
            middle_down,
            primary_released,
            secondary_released,
            shift,
            space,
            scroll,
            zoom_delta,
            escape,
            delta,
        ) = ctx.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.button_pressed(egui::PointerButton::Primary),
                i.pointer.button_pressed(egui::PointerButton::Secondary),
                i.pointer.button_pressed(egui::PointerButton::Middle),
                i.pointer.button_down(egui::PointerButton::Primary),
                i.pointer.button_down(egui::PointerButton::Secondary),
                i.pointer.button_down(egui::PointerButton::Middle),
                i.pointer.button_released(egui::PointerButton::Primary),
                i.pointer.button_released(egui::PointerButton::Secondary),
                i.modifiers.shift,
                i.key_down(Key::Space),
                i.smooth_scroll_delta,
                i.zoom_delta(),
                i.key_pressed(Key::Escape),
                i.pointer.delta(),
            )
        });

        self.pointer_image = pointer
            .filter(|pos| canvas_rect.contains(*pos))
            .map(|pos| self.screen_to_image(pos, origin));

        if self.resize.is_some() {
            self.handle_resize_input(
                ctx,
                response,
                viewport,
                origin,
                ResizeInput {
                    pointer,
                    pressed: primary_pressed,
                    down: primary_down,
                    released: primary_released,
                    escape,
                },
            );
            return;
        }

        let clamp_to_canvas = |pos: Pos2| {
            pos2(
                pos.x.clamp(canvas_rect.min.x, canvas_rect.max.x),
                pos.y.clamp(canvas_rect.min.y, canvas_rect.max.y),
            )
        };

        if self.curve.is_some() {
            if escape {
                self.curve = None;
                return;
            }
            if primary_pressed {
                self.finish_curve();
                return;
            }
            if let Some(pos) = pointer {
                let image = self.screen_to_image(clamp_to_canvas(pos), origin);
                if let Some(curve) = &mut self.curve {
                    if primary_down {
                        curve.end = image;
                    } else {
                        curve.control = Some(image);
                    }
                }
            }
            ctx.set_cursor_icon(CursorIcon::Crosshair);
            return;
        }

        if self.selection_drag.is_some() {
            if escape {
                self.cancel_selection();
                return;
            }
            if let Some(pos) = pointer {
                self.update_selection(self.screen_to_image(clamp_to_canvas(pos), origin));
            }
            if primary_released || !primary_down {
                self.finish_selection();
            } else {
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                ctx.request_repaint();
            }
            return;
        }

        if let Some((button, tool)) = self.active.as_ref().map(|edit| (edit.button, edit.tool)) {
            if escape {
                self.cancel_active();
                return;
            }
            let released = match button {
                egui::PointerButton::Primary => primary_released,
                egui::PointerButton::Secondary => secondary_released,
                _ => false,
            };
            let down = match button {
                egui::PointerButton::Primary => primary_down,
                egui::PointerButton::Secondary => secondary_down,
                _ => false,
            };
            if released || !down {
                if let Some(pos) = pointer {
                    self.update_active(self.screen_to_image(clamp_to_canvas(pos), origin), shift);
                }
                self.finish_active();
            } else if let Some(pos) = pointer {
                self.update_active(self.screen_to_image(clamp_to_canvas(pos), origin), shift);
                if tool == Tool::Airbrush {
                    ctx.request_repaint();
                }
            }
            ctx.set_cursor_icon(CursorIcon::Crosshair);
            return;
        }

        if self.pan_drag.is_none()
            && response.hovered()
            && (middle_pressed || (space && primary_pressed))
        {
            self.pan_drag = Some(PanDrag {
                middle: middle_pressed,
            });
            self.auto_fit = false;
        }
        if let Some(drag) = &self.pan_drag {
            let still_down = if drag.middle {
                middle_down
            } else {
                primary_down
            };
            if still_down {
                self.pan += delta;
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                return;
            }
            self.pan_drag = None;
        }

        if response.hovered() {
            if (zoom_delta - 1.0).abs() > 1e-4 {
                if let Some(pos) = pointer {
                    self.set_zoom_at(self.zoom * zoom_delta, pos, viewport);
                }
            } else if scroll != Vec2::ZERO {
                self.pan += scroll;
                self.auto_fit = false;
            }
        }

        if response.hovered()
            && let Some(pointer) = pointer
            && canvas_rect.contains(pointer)
            && !space
        {
            let image_pos = self.screen_to_image(pointer, origin);
            if let Some(button) = if primary_pressed {
                Some(egui::PointerButton::Primary)
            } else if secondary_pressed {
                Some(egui::PointerButton::Secondary)
            } else {
                None
            } {
                match self.tool {
                    Tool::Picker => self.pick_color(image_pos, button),
                    Tool::Fill => self.fill_at(image_pos, button),
                    Tool::Select => self.begin_selection(button, image_pos),
                    Tool::Text => self.begin_text(image_pos),
                    Tool::Curve => self.begin_curve(button, image_pos),
                    _ => self.begin_active(button, image_pos),
                }
            }

            if self.tool == Tool::Picker && (primary_down || secondary_down) {
                let button = if primary_down {
                    egui::PointerButton::Primary
                } else {
                    egui::PointerButton::Secondary
                };
                self.pick_color(image_pos, button);
            }

            let cursor = if space {
                CursorIcon::Grab
            } else {
                match self.tool {
                    Tool::Picker | Tool::Fill => CursorIcon::PointingHand,
                    Tool::Select => {
                        if self.selection.is_some_and(|sel| {
                            sel.contains(image_pos.x.floor() as i32, image_pos.y.floor() as i32)
                        }) {
                            CursorIcon::Move
                        } else {
                            CursorIcon::Crosshair
                        }
                    }
                    Tool::Text => CursorIcon::Text,
                    _ => CursorIcon::Crosshair,
                }
            };
            ctx.set_cursor_icon(cursor);
        }
    }

    fn begin_active(&mut self, button: egui::PointerButton, pos: Pos2) {
        self.commit_floating();
        let tool = self.tool;
        let stroke_color = if tool == Tool::Eraser {
            self.secondary
        } else if button == egui::PointerButton::Primary {
            self.primary
        } else {
            self.secondary
        };
        let (fill_color, _) = if button == egui::PointerButton::Primary {
            (self.secondary, self.primary)
        } else {
            (self.primary, self.secondary)
        };
        let size = self.brush_size;
        let before = self.doc.pixels().to_vec();
        self.add_recent(stroke_color);

        self.active = Some(ActiveEdit {
            button,
            tool,
            color: stroke_color,
            fill_color,
            size,
            before,
            start: pos,
            last: pos,
            current: pos,
        });

        match tool {
            Tool::Pencil | Tool::Brush | Tool::Eraser => {
                self.paint_segment(pos, pos, tool, size, stroke_color);
            }
            Tool::Airbrush => self.spray_at(pos, size, stroke_color),
            _ => {}
        }
    }

    fn update_active(&mut self, pos: Pos2, shift: bool) {
        let Some(active) = &self.active else {
            return;
        };
        let tool = active.tool;
        let start = active.start;
        let last = active.last;
        let size = active.size;
        let color = active.color;

        if tool.is_shape() {
            let constrained = constrain_shape(start, pos, shift, tool);
            if let Some(active) = &mut self.active {
                active.current = constrained;
            }
            return;
        }

        if tool == Tool::Airbrush {
            if last.distance(pos) > 0.5 {
                let midpoint = pos2((last.x + pos.x) * 0.5, (last.y + pos.y) * 0.5);
                self.spray_at(midpoint, size, color);
            }
            self.spray_at(pos, size, color);
        } else if last.distance(pos) > 0.001 {
            self.paint_segment(last, pos, tool, size, color);
        }

        if let Some(active) = &mut self.active {
            active.last = pos;
            active.current = pos;
        }
    }

    fn paint_segment(&mut self, from: Pos2, to: Pos2, tool: Tool, size: f32, color: Color32) {
        let brush = match tool {
            Tool::Pencil => Brush::PENCIL,
            Tool::Eraser => Brush::round(size, 0.88),
            Tool::Brush => Brush::round(size, 0.45),
            _ => Brush::round(size, 1.0),
        };
        paint::stroke_segment(&mut self.doc, from, to, brush, color);
    }

    fn spray_at(&mut self, center: Pos2, size: f32, color: Color32) {
        let radius = (size * 0.5).max(1.0);
        let dots = ((size * 1.4) as usize).max(4);
        paint::spray(&mut self.doc, center, radius, dots, color, &mut self.rng);
    }

    fn finish_active(&mut self) {
        let Some(edit) = self.active.take() else {
            return;
        };
        if edit.tool.is_shape() {
            let rect = RectI::from_bounds(
                edit.start.x.min(edit.current.x),
                edit.start.y.min(edit.current.y),
                edit.start.x.max(edit.current.x),
                edit.start.y.max(edit.current.y),
            );
            match edit.tool {
                Tool::Line => {
                    paint::line(
                        &mut self.doc,
                        edit.start,
                        edit.current,
                        edit.size,
                        edit.color,
                    );
                }
                Tool::Rectangle => {
                    paint::rectangle(
                        &mut self.doc,
                        rect,
                        edit.size,
                        self.fill_shapes.then_some(edit.fill_color),
                        edit.color,
                    );
                }
                Tool::Ellipse => {
                    paint::ellipse(
                        &mut self.doc,
                        rect,
                        edit.size,
                        self.fill_shapes.then_some(edit.fill_color),
                        edit.color,
                    );
                }
                _ => {}
            }
        }
        if self.history.record(&mut self.doc, &edit.before) {
            self.dirty = true;
        }
    }

    fn cancel_active(&mut self) {
        if let Some(edit) = self.active.take() {
            let bounds = self.doc.bounds();
            self.doc.replace_region(bounds, &edit.before);
        }
    }

    fn begin_text(&mut self, pos: Pos2) {
        if self.text_dialog.is_some() {
            return;
        }
        self.commit_floating();
        self.text_dialog = Some(TextDraft {
            pos,
            text: String::new(),
            size: 32.0,
            focus: false,
        });
    }

    fn insert_text(&mut self, ctx: &egui::Context, pos: Pos2, text: &str, size: f32) {
        let Some((width, height, pixels)) = crate::text::rasterize(ctx, text, size, self.primary)
        else {
            return;
        };
        let before = self.doc.pixels().to_vec();
        self.doc.blend_image(
            pos.x.round() as i32,
            pos.y.round() as i32,
            width,
            height,
            &pixels,
        );
        if self.history.record(&mut self.doc, &before) {
            self.dirty = true;
            self.toast("Text inserted".to_owned());
        }
    }

    fn paint_text_preview(&self, painter: &egui::Painter, canvas_rect: Rect, origin: Pos2) {
        let Some(draft) = &self.text_dialog else {
            return;
        };
        if draft.text.is_empty() {
            return;
        }
        let pos = origin + vec2(draft.pos.x * self.zoom, draft.pos.y * self.zoom);
        painter.with_clip_rect(canvas_rect).text(
            pos,
            Align2::LEFT_TOP,
            &draft.text,
            egui::FontId::proportional((draft.size * self.zoom).max(1.0)),
            self.primary,
        );
    }

    fn begin_curve(&mut self, button: egui::PointerButton, pos: Pos2) {
        let color = if button == egui::PointerButton::Primary {
            self.primary
        } else {
            self.secondary
        };
        self.add_recent(color);
        self.curve = Some(CurveDraft {
            start: pos,
            end: pos,
            control: None,
            color,
        });
    }

    fn finish_curve(&mut self) {
        let Some(curve) = self.curve.take() else {
            return;
        };
        let control = curve.control.unwrap_or(curve.end);
        if curve.start.distance(curve.end) < 0.5 && control.distance(curve.start) < 0.5 {
            return;
        }
        let before = self.doc.pixels().to_vec();
        paint::quadratic(
            &mut self.doc,
            curve.start,
            control,
            curve.end,
            self.brush_size,
            curve.color,
        );
        if self.history.record(&mut self.doc, &before) {
            self.dirty = true;
        }
    }

    fn paint_curve_preview(&self, painter: &egui::Painter, canvas_rect: Rect, origin: Pos2) {
        let Some(curve) = &self.curve else {
            return;
        };
        let control = curve.control.unwrap_or(curve.end);
        let steps = 32;
        let points: Vec<Pos2> = (0..=steps)
            .map(|index| {
                let t = index as f32 / steps as f32;
                let point = paint::quadratic_point(curve.start, control, curve.end, t);
                origin + point.to_vec2() * self.zoom
            })
            .collect();
        painter.with_clip_rect(canvas_rect).add(Shape::line(
            points,
            Stroke::new((self.brush_size * self.zoom).max(1.0), curve.color),
        ));
    }

    fn begin_selection(&mut self, button: egui::PointerButton, pos: Pos2) {
        if button != egui::PointerButton::Primary {
            return;
        }
        let hit = self
            .selection
            .filter(|sel| sel.contains(pos.x.floor() as i32, pos.y.floor() as i32));
        if let Some(sel) = hit {
            // A move only lifts the pixels once the pointer actually moves, so
            // a plain click neither cuts the canvas nor flashes it white.
            self.selection_drag = Some(SelectionDrag {
                kind: SelectionDragKind::Move,
                anchor: pos,
                origin: sel,
            });
            return;
        }
        // Pressing outside commits a floating selection before a new one starts.
        if self.floating.is_some() {
            self.commit_floating();
        }
        let empty = RectI::new(
            pos.x.round() as i32,
            pos.y.round() as i32,
            pos.x.round() as i32,
            pos.y.round() as i32,
        );
        self.selection = Some(empty);
        self.selection_drag = Some(SelectionDrag {
            kind: SelectionDragKind::Marquee,
            anchor: pos,
            origin: RectI::ZERO,
        });
    }

    fn update_selection(&mut self, pos: Pos2) {
        let Some(drag) = &self.selection_drag else {
            return;
        };
        let (kind, anchor, origin) = (drag.kind, drag.anchor, drag.origin);
        if kind == SelectionDragKind::Marquee {
            self.selection = Some(
                RectI::from_bounds(
                    anchor.x.min(pos.x),
                    anchor.y.min(pos.y),
                    anchor.x.max(pos.x),
                    anchor.y.max(pos.y),
                )
                .clamp_to(self.doc.width(), self.doc.height()),
            );
            return;
        }

        let dx = (pos.x - anchor.x).round() as i32;
        let dy = (pos.y - anchor.y).round() as i32;
        let dx = dx.clamp(-origin.x0, self.doc.width() as i32 - origin.x1);
        let dy = dy.clamp(-origin.y0, self.doc.height() as i32 - origin.y1);
        let rect = RectI::new(
            origin.x0 + dx,
            origin.y0 + dy,
            origin.x1 + dx,
            origin.y1 + dy,
        );
        if self.floating.is_none() {
            // Still a click rather than a move: leave the canvas alone.
            if rect == origin {
                return;
            }
            self.lift_selection(origin);
        }
        let Some(float) = &mut self.floating else {
            return;
        };
        float.rect = rect;
        self.selection = Some(rect);
    }

    /// Cut the selected pixels out of the canvas so they can float above it.
    fn lift_selection(&mut self, sel: RectI) {
        let before = self.doc.pixels().to_vec();
        let pixels = self.doc.region(sel);
        let background = self.secondary;
        self.doc.fill_rect(sel, background);
        self.floating = Some(Floating {
            rect: sel,
            source: Some(sel),
            pixels,
            before,
            was_dirty: self.dirty,
        });
        self.dirty = true;
        self.float_texture = None;
    }

    /// Stamp the floating pixels into the canvas as one undoable edit.
    fn commit_floating(&mut self) {
        let Some(float) = self.floating.take() else {
            return;
        };
        self.float_texture = None;
        self.doc.blend_region(float.rect, &float.pixels);
        if self.history.record(&mut self.doc, &float.before) {
            self.dirty = true;
        }
    }

    /// Throw the floating pixels away, leaving the hole they were cut from.
    fn delete_floating(&mut self) -> bool {
        let Some(float) = self.floating.take() else {
            return false;
        };
        self.float_texture = None;
        if self.history.record(&mut self.doc, &float.before) {
            self.dirty = true;
        } else {
            self.dirty = float.was_dirty;
        }
        true
    }

    fn finish_selection(&mut self) {
        let Some(drag) = self.selection_drag.take() else {
            return;
        };
        // A click without a drag leaves an empty marquee behind: deselect.
        if drag.kind == SelectionDragKind::Marquee
            && self
                .selection
                .is_some_and(|sel| sel.width() < 2 || sel.height() < 2)
        {
            self.selection = None;
        }
        // A move stays floating: the canvas under it is only replaced when the
        // selection is committed.
    }

    fn cancel_selection(&mut self) {
        self.selection_drag = None;
        let Some(float) = self.floating.take() else {
            self.selection = None;
            return;
        };
        self.float_texture = None;
        if let Some(source) = float.source {
            let area = float.rect.union(source);
            let restored = region_from(&float.before, self.doc.width(), area);
            self.doc.replace_region(area, &restored);
        }
        self.dirty = float.was_dirty;
        self.selection = float.source;
    }

    fn deselect(&mut self) {
        self.selection_drag = None;
        self.commit_floating();
        self.selection = None;
    }

    fn clear_selection(&mut self) {
        if self.delete_floating() {
            self.selection = None;
            return;
        }
        let Some(sel) = self.selection else {
            return;
        };
        if sel.is_empty() {
            return;
        }
        let before = self.doc.pixels().to_vec();
        self.doc.fill_rect(sel, self.secondary);
        if self.history.record(&mut self.doc, &before) {
            self.dirty = true;
        }
    }

    fn select_all(&mut self) {
        self.deselect();
        self.selection = Some(self.doc.bounds());
    }

    /// Open the canvas size dialog, seeded with the current size.
    fn open_canvas_size(&mut self) {
        self.commit_floating();
        self.canvas_size = Some(CanvasSize {
            width: self.doc.width() as u32,
            height: self.doc.height() as u32,
        });
    }

    /// Start adjusting a resize rectangle, seeded from the selection or the canvas.
    fn begin_resize(&mut self) {
        if self.resize.is_some() {
            return;
        }
        self.commit_floating();
        let rect = self
            .selection
            .map(|sel| sel.clamp_to(self.doc.width(), self.doc.height()))
            .filter(|sel| !sel.is_empty())
            .unwrap_or_else(|| self.doc.bounds());
        self.resize = Some(ResizeState {
            rect,
            drag: None,
            previous_selection: self.selection,
        });
        self.selection = None;
    }

    /// Apply the resize rectangle as one undoable edit.
    fn apply_resize(&mut self) {
        let Some(rect) = self.resize.as_ref().map(|resize| resize.rect) else {
            return;
        };
        if rect.is_empty() {
            return;
        }
        if rect.area() > MAX_PIXELS {
            self.alert = Some(Alert {
                title: "Canvas too large".to_owned(),
                message: format!(
                    "{} x {} is over the {MAX_PIXELS} pixel limit.",
                    rect.width(),
                    rect.height()
                ),
            });
            return;
        }
        if rect == self.doc.bounds() {
            self.resize = None;
            return;
        }
        self.commit_resize(rect);
    }

    /// Reframe the canvas to `rect`, keeping content where it is.
    fn commit_resize(&mut self, rect: RectI) {
        let before = self.doc.clone();
        let background = self.secondary;
        self.doc.resize_to(rect, background);
        self.history.record_replace(before, self.doc.clone());
        self.resize = None;
        self.selection = None;
        self.texture = None;
        self.texture_size = [0, 0];
        self.fit_pending = true;
        self.auto_fit = true;
        self.dirty = true;
        self.toast(format!(
            "Canvas resized to {} × {}",
            self.doc.width(),
            self.doc.height()
        ));
    }

    fn cancel_resize(&mut self) {
        if let Some(resize) = self.resize.take() {
            self.selection = resize.previous_selection;
        }
    }

    /// Pixels of the floating layer, or of the selection, as RGBA8.
    fn selection_rgba(&self) -> Option<(usize, usize, Vec<u8>)> {
        if let Some(float) = &self.floating {
            let width = float.rect.width() as usize;
            let height = float.rect.height() as usize;
            if width == 0 || height == 0 || float.pixels.len() != width * height {
                return None;
            }
            return Some(Self::rgba_from(&float.pixels, width, height));
        }
        let sel = self.selection?;
        if sel.is_empty() {
            return None;
        }
        Some(Self::rgba_from(
            &self.doc.region(sel),
            sel.width() as usize,
            sel.height() as usize,
        ))
    }

    fn rgba_from(pixels: &[Color32], width: usize, height: usize) -> (usize, usize, Vec<u8>) {
        let mut bytes = Vec::with_capacity(pixels.len() * 4);
        for pixel in pixels {
            bytes.extend_from_slice(&pixel.to_srgba_unmultiplied());
        }
        (width, height, bytes)
    }

    fn put_selection_on_clipboard(&self) -> Result<(), String> {
        let Some((width, height, bytes)) = self.selection_rgba() else {
            return Err("nothing is selected".to_owned());
        };
        arboard::Clipboard::new()
            .and_then(|mut clipboard| {
                clipboard.set_image(arboard::ImageData {
                    width,
                    height,
                    bytes: bytes.into(),
                })
            })
            .map_err(|error| error.to_string())
    }

    fn copy_selection(&mut self) {
        match self.put_selection_on_clipboard() {
            Ok(()) => self.toast("Copied".to_owned()),
            Err(error) => self.toast(format!("Could not copy: {error}")),
        }
    }

    fn cut_selection(&mut self) {
        if self.selection.is_none() && self.floating.is_none() {
            self.toast("Select an area to cut".to_owned());
            return;
        }
        match self.put_selection_on_clipboard() {
            Ok(()) => {
                if self.floating.is_some() {
                    self.delete_floating();
                } else {
                    self.clear_selection();
                }
                self.selection = None;
                self.toast("Cut".to_owned());
            }
            Err(error) => self.toast(format!("Could not cut: {error}")),
        }
    }

    fn paste_clipboard(&mut self) {
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_image()) {
            Ok(image) => self.paste_image(image.width, image.height, &image.bytes),
            Err(_) => self.toast("The clipboard has no image".to_owned()),
        }
    }

    /// Float an image from the clipboard so it can be placed before it lands.
    fn paste_image(&mut self, width: usize, height: usize, rgba: &[u8]) {
        if self.resize.is_some() {
            return;
        }
        if width == 0
            || height == 0
            || width > MAX_DIMENSION
            || height > MAX_DIMENSION
            || width.saturating_mul(height) > MAX_PIXELS
            || rgba.len() != width * height * 4
        {
            self.toast("That image is too large to paste".to_owned());
            return;
        }
        // Keep the transparency: the float is drawn over the canvas, and
        // blending it in on commit lets the canvas show through.
        let pixels: Vec<Color32> = rgba
            .chunks_exact(4)
            .map(|pixel| Color32::from_rgba_unmultiplied(pixel[0], pixel[1], pixel[2], pixel[3]))
            .collect();
        self.commit_floating();
        let x = (self.doc.width().saturating_sub(width) / 2) as i32;
        let y = (self.doc.height().saturating_sub(height) / 2) as i32;
        let rect = RectI::new(x, y, x + width as i32, y + height as i32);
        self.floating = Some(Floating {
            rect,
            source: None,
            pixels,
            before: self.doc.pixels().to_vec(),
            was_dirty: self.dirty,
        });
        self.float_texture = None;
        self.selection = Some(rect);
        // Arm the tool that can drag the paste into place.
        self.tool = Tool::Select;
        self.dirty = true;
        self.toast("Pasted — drag to place, deselect to commit".to_owned());
    }

    fn handle_resize_input(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        viewport: Rect,
        origin: Pos2,
        input: ResizeInput,
    ) {
        let ResizeInput {
            pointer,
            pressed,
            down,
            released,
            escape,
        } = input;
        if self.resize.is_none() {
            return;
        }
        if escape {
            self.cancel_resize();
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Enter)) || response.double_clicked() {
            self.apply_resize();
            return;
        }
        let zoom = self.zoom;
        let to_image = move |pos: Pos2| pos2((pos.x - origin.x) / zoom, (pos.y - origin.y) / zoom);
        let Some(resize) = &mut self.resize else {
            return;
        };
        let rect_screen = rect_to_screen(resize.rect, origin, zoom);
        if pressed
            && let Some(pos) = pointer
            && viewport.contains(pos)
        {
            let kind = if let Some(handle) = resize_handle_at(pos, rect_screen) {
                ResizeDragKind::Resize(handle)
            } else if rect_screen.contains(pos) {
                ResizeDragKind::Move
            } else {
                ResizeDragKind::New
            };
            resize.drag = Some(ResizeDrag {
                kind,
                anchor: to_image(pos),
                start: resize.rect,
            });
        }
        if let Some(drag) = &resize.drag {
            if down {
                if let Some(pos) = pointer {
                    resize.rect = drag_resize(drag, to_image(pos), MAX_DIMENSION as i32);
                }
                ctx.set_cursor_icon(match drag.kind {
                    ResizeDragKind::Resize(ResizeHandle::TopLeft | ResizeHandle::BottomRight) => {
                        CursorIcon::ResizeNwSe
                    }
                    ResizeDragKind::Resize(ResizeHandle::TopRight | ResizeHandle::BottomLeft) => {
                        CursorIcon::ResizeNeSw
                    }
                    ResizeDragKind::Resize(ResizeHandle::Top | ResizeHandle::Bottom) => {
                        CursorIcon::ResizeVertical
                    }
                    ResizeDragKind::Resize(_) => CursorIcon::ResizeHorizontal,
                    _ => CursorIcon::Move,
                });
            }
            if released || !down {
                if resize.rect.is_empty() {
                    resize.rect = drag.start;
                }
                resize.drag = None;
            }
        } else if let Some(pos) = pointer.filter(|pos| viewport.contains(*pos)) {
            ctx.set_cursor_icon(if let Some(handle) = resize_handle_at(pos, rect_screen) {
                match handle {
                    ResizeHandle::TopLeft | ResizeHandle::BottomRight => CursorIcon::ResizeNwSe,
                    ResizeHandle::TopRight | ResizeHandle::BottomLeft => CursorIcon::ResizeNeSw,
                    ResizeHandle::Top | ResizeHandle::Bottom => CursorIcon::ResizeVertical,
                    _ => CursorIcon::ResizeHorizontal,
                }
            } else if rect_screen.contains(pos) {
                CursorIcon::Move
            } else {
                CursorIcon::Crosshair
            });
        }
    }

    /// Apply a whole-canvas transform as one undoable edit.
    fn transform_canvas(&mut self, transform: impl FnOnce(&mut Document)) {
        self.commit_floating();
        let size_before = self.doc.size();
        let before = self.doc.clone();
        transform(&mut self.doc);
        self.history.record_replace(before, self.doc.clone());
        self.selection = None;
        self.texture = None;
        self.texture_size = [0, 0];
        if self.doc.size() != size_before {
            self.fit_pending = true;
            self.auto_fit = true;
        }
        self.dirty = true;
    }

    /// Refit the view when undo or redo restores a differently sized canvas.
    fn refit_if_resized(&mut self) {
        if self.texture_size != [self.doc.width(), self.doc.height()] {
            self.texture = None;
            self.texture_size = [0, 0];
            self.fit_pending = true;
            self.auto_fit = true;
        }
    }

    fn pick_color(&mut self, pos: Pos2, button: egui::PointerButton) {
        let x = pos.x.floor() as i32;
        let y = pos.y.floor() as i32;
        if !self.doc.bounds().contains(x, y) {
            return;
        }
        let color = self.doc.pixel(x, y);
        if button == egui::PointerButton::Primary {
            self.primary = color;
        } else {
            self.secondary = color;
        }
        self.add_recent(color);
    }

    fn fill_at(&mut self, pos: Pos2, button: egui::PointerButton) {
        self.commit_floating();
        let color = if button == egui::PointerButton::Primary {
            self.primary
        } else {
            self.secondary
        };
        let x = pos.x.floor() as i32;
        let y = pos.y.floor() as i32;
        let before = self.doc.pixels().to_vec();
        if paint::flood_fill(&mut self.doc, x, y, color, self.tolerance).is_some() {
            self.add_recent(color);
            if self.history.record(&mut self.doc, &before) {
                self.dirty = true;
            }
        }
    }

    fn paint_pixel_grid(
        &self,
        painter: &egui::Painter,
        canvas_rect: Rect,
        viewport: Rect,
        origin: Pos2,
    ) {
        let clip = canvas_rect.intersect(viewport);
        if clip.width() <= 0.0 || clip.height() <= 0.0 {
            return;
        }
        let grid_color = {
            let border = theme::border(painter.ctx());
            Color32::from_rgba_unmultiplied(border.r(), border.g(), border.b(), 70)
        };
        let stroke = Stroke::new(1.0, grid_color);
        let x0 = ((clip.min.x - origin.x) / self.zoom).floor().max(0.0) as i32;
        let x1 = (((clip.max.x - origin.x) / self.zoom).ceil() as i32).min(self.doc.width() as i32);
        let y0 = ((clip.min.y - origin.y) / self.zoom).floor().max(0.0) as i32;
        let y1 =
            (((clip.max.y - origin.y) / self.zoom).ceil() as i32).min(self.doc.height() as i32);
        for x in x0..=x1 {
            let sx = origin.x + x as f32 * self.zoom;
            painter.line_segment([pos2(sx, clip.min.y), pos2(sx, clip.max.y)], stroke);
        }
        for y in y0..=y1 {
            let sy = origin.y + y as f32 * self.zoom;
            painter.line_segment([pos2(clip.min.x, sy), pos2(clip.max.x, sy)], stroke);
        }
    }

    fn paint_resize(&self, painter: &egui::Painter, canvas_rect: Rect, origin: Pos2) {
        let Some(resize) = &self.resize else {
            return;
        };
        let rect = rect_to_screen(resize.rect, origin, self.zoom);
        let dim = Color32::from_black_alpha(110);
        for shade in [
            Rect::from_min_max(canvas_rect.min, pos2(canvas_rect.max.x, rect.top())),
            Rect::from_min_max(pos2(canvas_rect.min.x, rect.bottom()), canvas_rect.max),
            Rect::from_min_max(
                pos2(canvas_rect.min.x, rect.top()),
                pos2(rect.left(), rect.bottom()),
            ),
            Rect::from_min_max(
                pos2(rect.right(), rect.top()),
                pos2(canvas_rect.max.x, rect.bottom()),
            ),
        ] {
            let shade = shade.intersect(canvas_rect);
            if shade.is_positive() {
                painter.rect_filled(shade, CornerRadius::ZERO, dim);
            }
        }
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::WHITE),
            StrokeKind::Outside,
        );
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            rect.left_top(),
        ];
        painter.extend(Shape::dashed_line(
            &corners,
            Stroke::new(1.0, Color32::from_black_alpha(220)),
            4.0,
            4.0,
        ));
        for (_, point) in resize_handle_points(rect) {
            let handle = Rect::from_center_size(point, vec2(9.0, 9.0));
            painter.rect_filled(handle, CornerRadius::same(1), Color32::WHITE);
            painter.rect_stroke(
                handle,
                CornerRadius::same(1),
                Stroke::new(1.0, Color32::from_black_alpha(200)),
                StrokeKind::Inside,
            );
        }
    }

    fn paint_selection(&self, painter: &egui::Painter, origin: Pos2) {
        let Some(sel) = self.selection else {
            return;
        };
        if sel.is_empty() {
            return;
        }
        let rect = Rect::from_min_max(
            origin + vec2(sel.x0 as f32 * self.zoom, sel.y0 as f32 * self.zoom),
            origin + vec2(sel.x1 as f32 * self.zoom, sel.y1 as f32 * self.zoom),
        );
        // A white underlay keeps the ants visible over dark pixels.
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::WHITE),
            StrokeKind::Outside,
        );
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            rect.left_top(),
        ];
        painter.extend(Shape::dashed_line(
            &corners,
            Stroke::new(1.0, Color32::from_black_alpha(220)),
            4.0,
            4.0,
        ));
    }

    fn paint_shape_preview(
        &self,
        painter: &egui::Painter,
        ctx: &egui::Context,
        canvas_rect: Rect,
        viewport: Rect,
        origin: Pos2,
    ) {
        let Some(active) = &self.active else {
            return;
        };
        if !active.tool.is_shape() || !ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let painter = painter.with_clip_rect(canvas_rect.intersect(viewport));
        let to_screen = |p: Pos2| origin + p.to_vec2() * self.zoom;
        let a = to_screen(active.start);
        let b = to_screen(active.current);
        let width = (active.size * self.zoom).max(1.0);
        let fill = Color32::from_rgba_unmultiplied(
            active.fill_color.r(),
            active.fill_color.g(),
            active.fill_color.b(),
            150,
        );
        match active.tool {
            Tool::Line => {
                painter.line_segment([a, b], Stroke::new(width, active.color));
                painter.circle_filled(a, (width * 0.5).max(1.0), active.color);
                painter.circle_filled(b, (width * 0.5).max(1.0), active.color);
            }
            Tool::Rectangle => {
                let rect = Rect::from_two_pos(a, b);
                if self.fill_shapes {
                    painter.rect_filled(rect, CornerRadius::ZERO, fill);
                }
                painter.rect_stroke(
                    rect,
                    CornerRadius::ZERO,
                    Stroke::new(width, active.color),
                    StrokeKind::Inside,
                );
            }
            Tool::Ellipse => {
                let rect = Rect::from_two_pos(a, b);
                let center = rect.center();
                let radius = rect.size() * 0.5;
                if self.fill_shapes {
                    painter.add(Shape::ellipse_filled(center, radius, fill));
                }
                painter.add(Shape::ellipse_stroke(
                    center,
                    radius,
                    Stroke::new(width, active.color),
                ));
            }
            _ => {}
        }
    }

    fn paint_brush_cursor(&self, painter: &egui::Painter, ctx: &egui::Context, canvas_rect: Rect) {
        if self.resize.is_some() {
            return;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|edit| edit.tool.is_shape())
        {
            return;
        }
        if !matches!(
            self.tool,
            Tool::Pencil | Tool::Brush | Tool::Eraser | Tool::Airbrush
        ) {
            return;
        }
        let Some(pointer) = ctx.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        if !canvas_rect.contains(pointer) || self.pan_drag.is_some() {
            return;
        }
        let size = if self.tool == Tool::Pencil {
            1.0
        } else {
            self.brush_size
        };
        let radius = (size * 0.5 * self.zoom).max(2.5);
        painter.circle_stroke(
            pointer,
            radius + 1.0,
            Stroke::new(1.0, Color32::from_white_alpha(150)),
        );
        painter.circle_stroke(
            pointer,
            radius,
            Stroke::new(1.4, Color32::from_black_alpha(150)),
        );
        if self.tool == Tool::Eraser {
            painter.circle_stroke(
                pointer,
                radius - 1.5,
                Stroke::new(1.0, Color32::from_white_alpha(200)),
            );
        }
    }

    fn show_dialogs(&mut self, ctx: &egui::Context) {
        if self.alert.is_some() {
            self.show_alert(ctx);
            return;
        }
        if self.pending_confirm.is_some() {
            self.show_unsaved(ctx);
            return;
        }
        if self.new_dialog.is_some() {
            self.show_new_canvas(ctx);
            return;
        }
        if self.canvas_size.is_some() {
            self.show_canvas_size(ctx);
            return;
        }
        if self.text_dialog.is_some() {
            self.show_text_dialog(ctx);
            return;
        }
        if self.show_shortcuts {
            self.show_shortcut_dialog(ctx);
            return;
        }
        if self.show_about {
            self.show_about_dialog(ctx);
        }
    }

    fn show_alert(&mut self, ctx: &egui::Context) {
        let Some(alert) = self.alert.clone() else {
            return;
        };
        let mut close = false;
        let response = egui::Modal::new(stable_id("alert_modal"))
            .frame(modal_frame(ctx))
            .backdrop_color(Color32::from_black_alpha(110))
            .show(ctx, |ui| {
                ui.set_width(400.0);
                ui.heading(&alert.title);
                ui.add_space(6.0);
                ui.label(&alert.message);
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                });
            });
        if close
            || response.backdrop_response.clicked()
            || ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.alert = None;
        }
    }

    fn show_unsaved(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_confirm.clone() else {
            return;
        };
        let message = match &pending {
            PendingAction::Quit => "Save your changes before quitting?",
            PendingAction::Open | PendingAction::OpenPath(_) => {
                "Save your changes before opening another image?"
            }
            PendingAction::New => "Save your changes before starting a new canvas?",
        };
        let mut choice = None;
        let response = egui::Modal::new(stable_id("unsaved_modal"))
            .frame(modal_frame(ctx))
            .backdrop_color(Color32::from_black_alpha(110))
            .show(ctx, |ui| {
                ui.set_width(430.0);
                ui.heading("Unsaved changes");
                ui.add_space(6.0);
                ui.label(message);
                ui.label(
                    RichText::new(self.display_name())
                        .strong()
                        .color(theme::accent(ui.ctx())),
                );
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Save…").clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Discard").clicked() {
                        choice = Some(2);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(3);
                    }
                });
            });
        if response.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            choice = Some(3);
        }

        match choice {
            Some(1) => {
                if self.save(ctx, false) {
                    let pending = self.pending_confirm.take().unwrap();
                    self.perform_action(pending, ctx);
                }
            }
            Some(2) => {
                let pending = self.pending_confirm.take().unwrap();
                self.perform_action(pending, ctx);
            }
            Some(3) => self.pending_confirm = None,
            _ => {}
        }
    }

    fn show_new_canvas(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.new_dialog.take() else {
            return;
        };
        let mut create = false;
        let mut cancel = false;
        let response = egui::Modal::new(stable_id("new_canvas_modal"))
            .frame(modal_frame(ctx))
            .backdrop_color(Color32::from_black_alpha(110))
            .show(ctx, |ui| {
                ui.set_width(400.0);
                ui.heading("New canvas");
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    let width_label = ui.label("Width");
                    ui.add(
                        egui::DragValue::new(&mut dialog.width)
                            .range(1..=MAX_DIMENSION as u32)
                            .speed(8.0)
                            .suffix(" px"),
                    )
                    .labelled_by(width_label.id);
                    ui.add_space(10.0);
                    let height_label = ui.label("Height");
                    ui.add(
                        egui::DragValue::new(&mut dialog.height)
                            .range(1..=MAX_DIMENSION as u32)
                            .speed(8.0)
                            .suffix(" px"),
                    )
                    .labelled_by(height_label.id);
                    ui.add_space(8.0);
                    if ui.button("Swap").clicked() {
                        std::mem::swap(&mut dialog.width, &mut dialog.height);
                    }
                });

                ui.add_space(6.0);
                ui.label(
                    RichText::new("Presets")
                        .size(11.5)
                        .color(theme::muted(ui.ctx())),
                );
                ui.horizontal_wrapped(|ui| {
                    for (width, height, label) in [
                        (1280, 800, "1280 x 800"),
                        (1920, 1080, "1920 x 1080"),
                        (1024, 1024, "1024 x 1024"),
                        (2480, 3508, "A4 portrait"),
                    ] {
                        if ui.button(label).clicked() {
                            dialog.width = width;
                            dialog.height = height;
                        }
                    }
                });

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Paper")
                        .size(11.5)
                        .color(theme::muted(ui.ctx())),
                );
                ui.horizontal(|ui| {
                    for (name, color) in [
                        ("White", Color32::WHITE),
                        ("Cream", Color32::from_rgb(248, 243, 232)),
                        ("Sky", Color32::from_rgb(226, 239, 247)),
                        ("Charcoal", Color32::from_rgb(45, 43, 40)),
                    ] {
                        let selected = dialog.background == color;
                        if icons::color_swatch(ui, color, 26.0, selected, name).clicked() {
                            dialog.background = color;
                        }
                    }
                });

                let pixels = dialog.width as u64 * dialog.height as u64;
                let valid = dialog.width > 0
                    && dialog.height > 0
                    && pixels <= MAX_PIXELS as u64
                    && dialog.width <= MAX_DIMENSION as u32
                    && dialog.height <= MAX_DIMENSION as u32;
                ui.add_space(6.0);
                if valid {
                    ui.label(
                        RichText::new(format!(
                            "{} x {}  ·  {:.1} MP",
                            dialog.width,
                            dialog.height,
                            pixels as f64 / 1_000_000.0
                        ))
                        .size(11.5)
                        .color(theme::muted(ui.ctx())),
                    );
                } else {
                    ui.colored_label(
                        ctx.global_style().visuals.error_fg_color,
                        format!("Too large: the limit is {} pixels.", MAX_PIXELS),
                    );
                }

                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(valid, egui::Button::new("Create")).clicked() {
                        create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if response.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }

        if create && dialog.width > 0 && dialog.height > 0 {
            self.new_document(
                dialog.width as usize,
                dialog.height as usize,
                dialog.background,
            );
        } else if !cancel {
            self.new_dialog = Some(dialog);
        }
    }

    fn show_canvas_size(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.canvas_size.take() else {
            return;
        };
        let mut apply = false;
        let mut cancel = false;
        let response = egui::Modal::new(stable_id("canvas_size_modal"))
            .frame(modal_frame(ctx))
            .backdrop_color(Color32::from_black_alpha(110))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.heading("Canvas size");
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    let width_label = ui.label("Width");
                    ui.add(
                        egui::DragValue::new(&mut dialog.width)
                            .range(1..=MAX_DIMENSION as u32)
                            .speed(8.0)
                            .suffix(" px"),
                    )
                    .labelled_by(width_label.id);
                    ui.add_space(10.0);
                    let height_label = ui.label("Height");
                    ui.add(
                        egui::DragValue::new(&mut dialog.height)
                            .range(1..=MAX_DIMENSION as u32)
                            .speed(8.0)
                            .suffix(" px"),
                    )
                    .labelled_by(height_label.id);
                });

                let pixels = dialog.width as u64 * dialog.height as u64;
                let valid = pixels <= MAX_PIXELS as u64;
                ui.add_space(6.0);
                if valid {
                    ui.label(
                        RichText::new(format!(
                            "{} x {}  ·  {:.1} MP",
                            dialog.width,
                            dialog.height,
                            pixels as f64 / 1_000_000.0
                        ))
                        .size(11.5)
                        .color(theme::muted(ui.ctx())),
                    );
                } else {
                    ui.colored_label(
                        ctx.global_style().visuals.error_fg_color,
                        format!("Too large: the limit is {MAX_PIXELS} pixels."),
                    );
                }
                ui.label(
                    RichText::new(
                        "The image stays at the top left; new area uses the background color.",
                    )
                    .size(11.5)
                    .color(theme::muted(ui.ctx())),
                );

                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(valid, egui::Button::new("Resize")).clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if response.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if apply && dialog.width > 0 && dialog.height > 0 {
            self.commit_resize(RectI::new(0, 0, dialog.width as i32, dialog.height as i32));
        } else if !cancel {
            self.canvas_size = Some(dialog);
        }
    }

    fn show_text_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.text_dialog.take() else {
            return;
        };
        let mut insert = false;
        let mut cancel = false;
        let response = egui::Modal::new(stable_id("text_modal"))
            .frame(modal_frame(ctx))
            .backdrop_color(Color32::from_black_alpha(40))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.heading("Text");
                ui.add_space(6.0);
                let edit = ui.add(
                    egui::TextEdit::multiline(&mut draft.text)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("Type here"),
                );
                if !draft.focus {
                    edit.request_focus();
                    draft.focus = true;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let size_label = ui.label("Size");
                    ui.add(
                        egui::DragValue::new(&mut draft.size)
                            .range(8.0..=256.0)
                            .speed(1.0)
                            .suffix(" px"),
                    )
                    .labelled_by(size_label.id);
                    ui.label(
                        RichText::new("Inserted in the primary color")
                            .size(11.5)
                            .color(theme::muted(ui.ctx())),
                    );
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enabled = !draft.text.trim().is_empty();
                    if ui
                        .add_enabled(enabled, egui::Button::new("Insert"))
                        .clicked()
                    {
                        insert = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if response.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if insert {
            self.insert_text(ctx, draft.pos, &draft.text, draft.size);
        } else if !cancel {
            self.text_dialog = Some(draft);
        }
    }

    fn show_shortcut_dialog(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let undo = ctx.format_shortcut(&cmd(Key::Z));
        let redo = ctx.format_shortcut(&cmd_shift(Key::Z));
        let new = ctx.format_shortcut(&cmd(Key::N));
        let open = ctx.format_shortcut(&cmd(Key::O));
        let save = ctx.format_shortcut(&cmd(Key::S));
        let save_as = ctx.format_shortcut(&cmd_shift(Key::S));
        let zoom = ctx.format_shortcut(&cmd(Key::Equals));
        let fit = ctx.format_shortcut(&cmd(Key::Num0));
        let actual = ctx.format_shortcut(&cmd(Key::Num1));

        let tools = [
            ("Select", "M"),
            ("Pencil", "P"),
            ("Brush", "B"),
            ("Eraser", "E"),
            ("Line", "L"),
            ("Curve", "C"),
            ("Rectangle", "R"),
            ("Ellipse", "O"),
            ("Fill", "F"),
            ("Eyedropper", "I"),
            ("Airbrush", "A"),
            ("Text", "T"),
        ];
        let colors = [
            ("Swap primary / secondary", "X"),
            ("Default black and white", "D"),
            ("Brush size", "[ and ]"),
        ];
        let select_all = ctx.format_shortcut(&cmd(Key::A));
        let resize = ctx.format_shortcut(&cmd_shift(Key::X));
        let canvas_size = ctx.format_shortcut(&cmd_alt(Key::C));
        let cut = ctx.format_shortcut(&cmd(Key::X));
        let copy = ctx.format_shortcut(&cmd(Key::C));
        let paste = ctx.format_shortcut(&cmd(Key::V));
        let rotate = ctx.format_shortcut(&cmd(Key::R));
        let rotate_ccw = ctx.format_shortcut(&cmd_shift(Key::R));
        let flip_h = ctx.format_shortcut(&cmd_shift(Key::H));
        let flip_v = ctx.format_shortcut(&cmd_shift(Key::V));
        let editing = [
            ("Undo", undo.as_str()),
            ("Redo", redo.as_str()),
            ("Cut", cut.as_str()),
            ("Copy", copy.as_str()),
            ("Paste", paste.as_str()),
            ("Select all", select_all.as_str()),
            ("Deselect", "Esc"),
            ("Resize…", resize.as_str()),
            ("Canvas size…", canvas_size.as_str()),
            ("Clear selection / canvas", "Delete"),
        ];
        let image = [
            ("Rotate 90° clockwise", rotate.as_str()),
            ("Rotate 90° counter-clockwise", rotate_ccw.as_str()),
            ("Flip horizontal", flip_h.as_str()),
            ("Flip vertical", flip_v.as_str()),
        ];
        let file = [
            ("New", new.as_str()),
            ("Open", open.as_str()),
            ("Save", save.as_str()),
            ("Save as", save_as.as_str()),
        ];
        let view = [
            ("Zoom in / out", zoom.as_str()),
            ("Fit to window", fit.as_str()),
            ("Actual size", actual.as_str()),
            ("Pan", "Space + drag"),
            ("Pixel grid", "G"),
        ];

        let response = egui::Modal::new(stable_id("shortcuts_modal"))
            .frame(modal_frame(ctx))
            .backdrop_color(Color32::from_black_alpha(110))
            .show(ctx, |ui| {
                ui.set_width(860.0);
                ui.heading("Keyboard shortcuts");
                ui.add_space(2.0);
                ui.label(
                    RichText::new("On macOS, use Command wherever Ctrl is shown.")
                        .size(11.5)
                        .color(theme::muted(ui.ctx())),
                );
                ui.add_space(12.0);
                enum ShortcutLine<'a> {
                    Heading(&'a str),
                    Item(&'a str, &'a str),
                }
                let mut left = vec![ShortcutLine::Heading("TOOLS")];
                left.extend(
                    tools
                        .iter()
                        .map(|(name, key)| ShortcutLine::Item(name, key)),
                );
                left.push(ShortcutLine::Heading("COLORS"));
                left.extend(
                    colors
                        .iter()
                        .map(|(name, key)| ShortcutLine::Item(name, key)),
                );

                let mut middle = vec![ShortcutLine::Heading("EDITING")];
                middle.extend(
                    editing
                        .iter()
                        .map(|(name, key)| ShortcutLine::Item(name, key)),
                );

                let mut right = vec![ShortcutLine::Heading("FILE")];
                right.extend(file.iter().map(|(name, key)| ShortcutLine::Item(name, key)));
                right.push(ShortcutLine::Heading("VIEW"));
                right.extend(view.iter().map(|(name, key)| ShortcutLine::Item(name, key)));
                right.push(ShortcutLine::Heading("IMAGE"));
                right.extend(
                    image
                        .iter()
                        .map(|(name, key)| ShortcutLine::Item(name, key)),
                );

                fn draw_column(ui: &mut Ui, id: &str, lines: &[ShortcutLine<'_>]) {
                    egui::Grid::new(id)
                        .num_columns(2)
                        .spacing(vec2(12.0, 4.0))
                        .show(ui, |ui| {
                            for line in lines {
                                match line {
                                    ShortcutLine::Heading(title) => {
                                        ui.label(
                                            RichText::new(*title)
                                                .strong()
                                                .size(10.5)
                                                .color(theme::accent(ui.ctx())),
                                        );
                                        ui.label("");
                                    }
                                    ShortcutLine::Item(name, key) => {
                                        ui.label(*name);
                                        ui.label(
                                            RichText::new(*key)
                                                .monospace()
                                                .size(11.5)
                                                .color(theme::muted(ui.ctx())),
                                        );
                                    }
                                }
                                ui.end_row();
                            }
                        });
                }

                ui.horizontal_top(|ui| {
                    draw_column(ui, "shortcut_tools", &left);
                    ui.add_space(26.0);
                    draw_column(ui, "shortcut_editing", &middle);
                    ui.add_space(26.0);
                    draw_column(ui, "shortcut_file", &right);
                });

                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
        if close
            || response.backdrop_response.clicked()
            || ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.show_shortcuts = false;
        }
    }

    fn show_about_dialog(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let response = egui::Modal::new(stable_id("about_modal"))
            .frame(modal_frame(ctx))
            .backdrop_color(Color32::from_black_alpha(110))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                    icons::logo(ui.painter(), rect);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.heading("Rad Paint");
                        ui.label(
                            RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                                .size(11.5)
                                .color(theme::muted(ui.ctx())),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label("A fast, friendly paint program for Windows, macOS and Linux.");
                ui.add_space(6.0);
                for line in [
                    "Twelve tools, from a soft brush to curves and text",
                    "Select, move, resize, rotate, flip and paste on a floating layer",
                    "Region-based undo, bounded by memory",
                    "PNG, JPEG, GIF, BMP and WebP import; PNG export",
                    "Zoom from 2% to 1200%, with a pixel grid up close",
                ] {
                    ui.label(format!("• {line}"));
                }
                ui.add_space(10.0);
                ui.hyperlink_to("Built with egui", "https://github.com/emilk/egui");
                ui.label(
                    RichText::new("MIT licensed. Paint happy.")
                        .size(11.5)
                        .color(theme::muted(ui.ctx())),
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
        if close
            || response.backdrop_response.clicked()
            || ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.show_about = false;
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else {
            return;
        };
        if toast.at.elapsed() > TOAST_TIME {
            self.toast = None;
            return;
        }
        egui::Area::new(stable_id("toast_area"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -42.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(ctx.global_style().visuals.panel_fill)
                    .stroke(Stroke::new(1.0, theme::accent(ctx)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 7))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(60),
                    })
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&toast.text)
                                .size(12.5)
                                .color(ctx.global_style().visuals.text_color()),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn save(&mut self, ctx: &egui::Context, save_as: bool) -> bool {
        let path = if !save_as && self.file_path.is_some() {
            self.file_path.clone().unwrap()
        } else {
            let Some(path) = pick_save_file(self.file_path.as_deref()) else {
                return false;
            };
            path
        };
        let path = normalize_png_path(path);
        // A floating selection is part of what the user sees: stamp it first.
        self.commit_floating();
        match self.doc.save_png(&path) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "image.png".to_owned());
                self.file_path = Some(path);
                self.dirty = false;
                self.sync_title(ctx);
                self.toast(format!("Saved {name}"));
                true
            }
            Err(error) => {
                self.alert = Some(Alert {
                    title: "Could not save image".to_owned(),
                    message: error.to_string(),
                });
                false
            }
        }
    }

    fn load_path(&mut self, path: &Path) -> bool {
        match Document::open(path) {
            Ok(doc) => {
                self.doc = doc;
                self.history.clear();
                self.texture = None;
                self.texture_size = [0, 0];
                self.active = None;
                self.selection = None;
                self.selection_drag = None;
                self.floating = None;
                self.float_texture = None;
                self.resize = None;
                self.curve = None;
                self.pan_drag = None;
                self.pointer_image = None;
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
                self.fit_pending = true;
                self.auto_fit = true;
                self.file_path = Some(path.to_path_buf());
                self.dirty = false;
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "image".to_owned());
                self.toast(format!("Opened {name}"));
                true
            }
            Err(error) => {
                self.alert = Some(Alert {
                    title: "Could not open image".to_owned(),
                    message: error.to_string(),
                });
                false
            }
        }
    }

    fn new_document(&mut self, width: usize, height: usize, background: Color32) {
        self.doc = Document::new(width, height, background);
        self.history.clear();
        self.texture = None;
        self.texture_size = [0, 0];
        self.active = None;
        self.selection = None;
        self.selection_drag = None;
        self.floating = None;
        self.float_texture = None;
        self.resize = None;
        self.curve = None;
        self.pan_drag = None;
        self.pointer_image = None;
        self.file_path = None;
        self.dirty = false;
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.fit_pending = true;
        self.auto_fit = true;
        self.toast(format!("New {width} × {height} canvas"));
    }
}

fn modal_frame(ctx: &egui::Context) -> Frame {
    Frame::window(&ctx.global_style())
        .inner_margin(Margin::symmetric(20, 16))
        .stroke(Stroke::new(1.0, theme::border(ctx)))
}

fn menu_entry(ui: &mut Ui, label: &str, shortcut: Option<KeyboardShortcut>, enabled: bool) -> bool {
    let mut button = egui::Button::new(label);
    if let Some(shortcut) = shortcut {
        button = button.shortcut_text(ui.ctx().format_shortcut(&shortcut));
    }
    ui.add_enabled(enabled, button).clicked()
}

#[allow(deprecated)]
fn stable_id(name: &str) -> Id {
    Id::new(name)
}

fn cmd(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, key)
}

fn cmd_alt(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::ALT, key)
}

fn cmd_shift(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, key)
}

struct KeyShortcut;

impl KeyShortcut {
    const DELETE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::Delete);
    const SWAP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::X);
    const DEFAULT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::D);
    const HELP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F1);
}

fn constrain_shape(start: Pos2, end: Pos2, shift: bool, tool: Tool) -> Pos2 {
    if !shift {
        return end;
    }
    match tool {
        Tool::Line => {
            let delta = end - start;
            let length = delta.length();
            if length < 0.01 {
                return end;
            }
            let step = std::f32::consts::FRAC_PI_4;
            let angle = (delta.y.atan2(delta.x) / step).round() * step;
            start + vec2(angle.cos(), angle.sin()) * length
        }
        Tool::Rectangle | Tool::Ellipse => {
            let dx = end.x - start.x;
            let dy = end.y - start.y;
            let side = dx.abs().max(dy.abs());
            let sx = if dx < 0.0 { -1.0 } else { 1.0 };
            let sy = if dy < 0.0 { -1.0 } else { 1.0 };
            pos2(start.x + side * sx, start.y + side * sy)
        }
        _ => end,
    }
}

fn color_from_hex(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

fn normalize_png_path(path: PathBuf) -> PathBuf {
    match path.extension() {
        Some(extension) if extension.eq_ignore_ascii_case("png") => path,
        _ => path.with_extension("png"),
    }
}

fn pick_open_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Open image")
        .add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp"])
        .pick_file()
}

fn pick_save_file(current: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Save image")
        .add_filter("PNG image", &["png"]);
    if let Some(path) = current {
        if let Some(parent) = path.parent() {
            dialog = dialog.set_directory(parent);
        }
        if let Some(name) = path.file_name() {
            dialog = dialog.set_file_name(name.to_string_lossy());
        }
    } else {
        dialog = dialog.set_file_name("untitled.png");
    }
    dialog.save_file()
}

/// A 64×64 window icon: a warm rounded tile with a white brush stroke.
pub fn app_icon() -> egui::IconData {
    app_icon_at(64)
}

/// The app mark, rendered into an icon of `size` pixels per side.
pub fn app_icon_at(size: u32) -> egui::IconData {
    let size = size.clamp(8, 1024);
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let accent = [255u8, 12, 99];
    let ink = [255u8, 255, 255];
    let yellow = [255u8, 214, 92];
    let radius = 0.20f32;
    let stroke_width = 0.055f32;
    let path = [(0.18, 0.72), (0.36, 0.42), (0.56, 0.55), (0.80, 0.22)];

    for y in 0..size {
        for x in 0..size {
            let fx = (x as f32 + 0.5) / size as f32;
            let fy = (y as f32 + 0.5) / size as f32;
            let qx = (fx - 0.5).abs() - (0.5 - radius);
            let qy = (fy - 0.5).abs() - (0.5 - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let signed = outside + qx.max(qy).min(0.0) - radius;
            let edge = 1.0 / size as f32;
            let tile_alpha = ((-signed / edge) * 255.0).clamp(0.0, 255.0);

            let mut rgb = accent.map(|c| c as f32);
            let mut alpha = tile_alpha;

            if tile_alpha > 0.0 {
                let mut distance = f32::INFINITY;
                for pair in path.windows(2) {
                    distance = distance.min(distance_to_segment_2d(
                        fx, fy, pair[0].0, pair[0].1, pair[1].0, pair[1].1,
                    ));
                }
                let brush = ((stroke_width - distance) / (edge * 1.1)).clamp(0.0, 1.0);
                if brush > 0.0 {
                    for channel in 0..3 {
                        rgb[channel] = rgb[channel] * (1.0 - brush) + ink[channel] as f32 * brush;
                    }
                }
                for (cx, cy, radius) in [(0.79, 0.70, 0.075), (0.62, 0.80, 0.05)] {
                    let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
                    let coverage = ((radius - d) / edge).clamp(0.0, 1.0);
                    if coverage > 0.0 {
                        for channel in 0..3 {
                            rgb[channel] =
                                rgb[channel] * (1.0 - coverage) + yellow[channel] as f32 * coverage;
                        }
                    }
                }
            } else {
                alpha = 0.0;
            }

            let index = ((y * size + x) * 4) as usize;
            rgba[index] = rgb[0].round().clamp(0.0, 255.0) as u8;
            rgba[index + 1] = rgb[1].round().clamp(0.0, 255.0) as u8;
            rgba[index + 2] = rgb[2].round().clamp(0.0, 255.0) as u8;
            rgba[index + 3] = alpha.round().clamp(0.0, 255.0) as u8;
        }
    }

    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

fn rect_to_screen(rect: RectI, origin: Pos2, zoom: f32) -> Rect {
    Rect::from_min_max(
        origin + vec2(rect.x0 as f32 * zoom, rect.y0 as f32 * zoom),
        origin + vec2(rect.x1 as f32 * zoom, rect.y1 as f32 * zoom),
    )
}

fn resize_handle_points(rect: Rect) -> [(ResizeHandle, Pos2); 8] {
    let center = rect.center();
    [
        (ResizeHandle::TopLeft, rect.left_top()),
        (ResizeHandle::Top, pos2(center.x, rect.top())),
        (ResizeHandle::TopRight, rect.right_top()),
        (ResizeHandle::Right, pos2(rect.right(), center.y)),
        (ResizeHandle::BottomRight, rect.right_bottom()),
        (ResizeHandle::Bottom, pos2(center.x, rect.bottom())),
        (ResizeHandle::BottomLeft, rect.left_bottom()),
        (ResizeHandle::Left, pos2(rect.left(), center.y)),
    ]
}

fn resize_handle_at(pos: Pos2, rect: Rect) -> Option<ResizeHandle> {
    resize_handle_points(rect)
        .into_iter()
        .find(|(_, point)| point.distance(pos) <= 7.0)
        .map(|(handle, _)| handle)
}

fn drag_resize(drag: &ResizeDrag, pos: Pos2, max: i32) -> RectI {
    let dx = (pos.x - drag.anchor.x).round() as i32;
    let dy = (pos.y - drag.anchor.y).round() as i32;
    match drag.kind {
        ResizeDragKind::Move => RectI::new(
            drag.start.x0 + dx,
            drag.start.y0 + dy,
            drag.start.x1 + dx,
            drag.start.y1 + dy,
        ),
        ResizeDragKind::Resize(handle) => {
            let mut rect = drag.start;
            match handle {
                ResizeHandle::TopLeft => {
                    rect.x0 = (rect.x0 + dx).clamp(rect.x1 - max, rect.x1 - 1);
                    rect.y0 = (rect.y0 + dy).clamp(rect.y1 - max, rect.y1 - 1);
                }
                ResizeHandle::Top => rect.y0 = (rect.y0 + dy).clamp(rect.y1 - max, rect.y1 - 1),
                ResizeHandle::TopRight => {
                    rect.x1 = (rect.x1 + dx).clamp(rect.x0 + 1, rect.x0 + max);
                    rect.y0 = (rect.y0 + dy).clamp(rect.y1 - max, rect.y1 - 1);
                }
                ResizeHandle::Right => rect.x1 = (rect.x1 + dx).clamp(rect.x0 + 1, rect.x0 + max),
                ResizeHandle::BottomRight => {
                    rect.x1 = (rect.x1 + dx).clamp(rect.x0 + 1, rect.x0 + max);
                    rect.y1 = (rect.y1 + dy).clamp(rect.y0 + 1, rect.y0 + max);
                }
                ResizeHandle::Bottom => rect.y1 = (rect.y1 + dy).clamp(rect.y0 + 1, rect.y0 + max),
                ResizeHandle::BottomLeft => {
                    rect.x0 = (rect.x0 + dx).clamp(rect.x1 - max, rect.x1 - 1);
                    rect.y1 = (rect.y1 + dy).clamp(rect.y0 + 1, rect.y0 + max);
                }
                ResizeHandle::Left => rect.x0 = (rect.x0 + dx).clamp(rect.x1 - max, rect.x1 - 1),
            }
            rect
        }
        ResizeDragKind::New => {
            let dragged = RectI::from_bounds(
                drag.anchor.x.min(pos.x),
                drag.anchor.y.min(pos.y),
                drag.anchor.x.max(pos.x),
                drag.anchor.y.max(pos.y),
            );
            RectI::new(
                dragged.x0,
                dragged.y0,
                dragged.x0 + dragged.width().clamp(1, max),
                dragged.y0 + dragged.height().clamp(1, max),
            )
        }
    }
}

/// Copy `rect` out of a full-canvas pixel slice.
fn region_from(pixels: &[Color32], width: usize, rect: RectI) -> Vec<Color32> {
    let rect = rect.clamp_to(width, pixels.len() / width.max(1));
    let mut out = Vec::with_capacity(rect.area());
    for y in rect.y0..rect.y1 {
        let row = y as usize * width;
        out.extend_from_slice(&pixels[row + rect.x0 as usize..row + rect.x1 as usize]);
    }
    out
}

fn distance_to_segment_2d(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let length_sq = abx * abx + aby * aby;
    let t = if length_sq <= f32::EPSILON {
        0.0
    } else {
        (((px - ax) * abx + (py - ay) * aby) / length_sq).clamp(0.0, 1.0)
    };
    let dx = px - (ax + abx * t);
    let dy = py - (ay + aby * t);
    (dx * dx + dy * dy).sqrt()
}

impl eframe::App for PaintApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

/// Where the user's theme preference lives, following each platform's
/// conventional per-user configuration directory.
fn settings_file_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("Rad Paint").join("settings.conf"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(PathBuf::from).map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("Rad Paint")
                .join("settings.conf")
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .map(|dir| dir.join("rad-paint").join("settings.conf"))
    }
}

fn theme_from_settings(text: &str) -> Option<ThemeMode> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "theme")
            .then(|| ThemeMode::from_key(value.trim()))
            .flatten()
    })
}

fn settings_text(mode: ThemeMode) -> String {
    format!("theme={}\n", mode.key())
}

fn load_theme_from(path: &Path) -> Option<ThemeMode> {
    let text = fs::read_to_string(path).ok()?;
    theme_from_settings(&text)
}

fn load_theme_preference() -> Option<ThemeMode> {
    load_theme_from(&settings_file_path()?)
}

fn save_theme_to(path: &Path, mode: ThemeMode) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, settings_text(mode))
}

fn save_theme_preference(mode: ThemeMode) -> std::io::Result<()> {
    match settings_file_path() {
        Some(path) => save_theme_to(&path, mode),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton};
    use egui_kittest::{Harness, kittest::Queryable};

    macro_rules! pt {
        ($x:expr, $y:expr) => {
            pos2($x as f32, $y as f32)
        };
    }

    fn harness_sized(size: Vec2) -> Harness<'static, PaintApp> {
        Harness::builder()
            .with_size(size)
            .with_max_steps(16)
            .build_ui_state(|ui, app| app.show(ui), PaintApp::blank())
    }

    fn harness() -> Harness<'static, PaintApp> {
        harness_sized(vec2(1280.0, 880.0))
    }

    fn pointer_drag(h: &mut Harness<'_, PaintApp>, from: Pos2, to: Pos2) {
        h.event(Event::PointerMoved(from));
        h.step();
        h.event(Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
        h.event(Event::PointerMoved(to));
        h.step();
        h.event(Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }

    #[test]
    fn theme_preference_round_trips_through_a_settings_file() {
        let dir =
            std::env::temp_dir().join(format!("rad-paint-settings-test-{}", std::process::id()));
        let path = dir.join("settings.conf");
        let _ = fs::remove_dir_all(&dir);

        // No file yet: the fallback is the light theme.
        assert_eq!(load_theme_from(&path), None);
        for mode in [ThemeMode::Dark, ThemeMode::System, ThemeMode::Light] {
            save_theme_to(&path, mode).unwrap();
            assert_eq!(load_theme_from(&path), Some(mode));
            assert_eq!(theme_from_settings(&settings_text(mode)), Some(mode));
        }

        fs::write(&path, "# user settings\ntheme=neon\n").unwrap();
        assert_eq!(load_theme_from(&path), None);
        fs::write(&path, "other=value\ntheme=dark\n").unwrap();
        assert_eq!(load_theme_from(&path), Some(ThemeMode::Dark));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn blank_ui_snapshot() {
        let mut h = harness();
        h.run();
        h.snapshot("blank");
    }

    #[test]
    fn clicking_tools_and_colors_updates_state() {
        let mut h = harness();
        h.run();
        h.get_by_label_contains("Pencil").click();
        h.run();
        assert_eq!(h.state().tool, Tool::Pencil);

        let red = h.get_by_role_and_label(egui::accesskit::Role::Button, "Red");
        red.click();
        h.run();
        assert_eq!(h.state().primary, color_from_hex(0xD6452E));
    }

    #[test]
    fn painting_and_undoing_through_the_canvas() {
        let mut h = harness();
        h.run();
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let from = canvas.center() - vec2(150.0, 35.0);
        let to = canvas.center() + vec2(150.0, 35.0);
        pointer_drag(&mut h, from, to);
        h.run();

        assert!(
            h.state().history.can_undo(),
            "the stroke should be in history"
        );
        let x = h.state().doc.width() as i32 / 2;
        let y = h.state().doc.height() as i32 / 2;
        assert_ne!(h.state().doc.pixel(x, y), Color32::WHITE);
        let painted = h
            .state()
            .doc
            .pixels()
            .iter()
            .filter(|p| **p != Color32::WHITE)
            .count();
        assert!(painted > 100, "only {painted} pixels were painted");

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(h.state().doc.pixel(x, y), Color32::WHITE);
        assert!(h.state().history.can_redo());
    }

    fn ink_count(app: &PaintApp) -> usize {
        app.doc
            .pixels()
            .iter()
            .filter(|pixel| **pixel != Color32::WHITE)
            .count()
    }

    fn ink_bounds(app: &PaintApp) -> Option<RectI> {
        let (width, height) = app.doc.size();
        let mut bounds: Option<RectI> = None;
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                if app.doc.pixel(x, y) != Color32::WHITE {
                    let pixel = RectI::new(x, y, x + 1, y + 1);
                    bounds = Some(bounds.map_or(pixel, |bounds| bounds.union(pixel)));
                }
            }
        }
        bounds
    }

    fn drag_selection(h: &mut Harness<'_, PaintApp>, from: Pos2, to: Pos2) -> RectI {
        h.state_mut().tool = Tool::Select;
        pointer_drag(h, from, to);
        h.run();
        h.state()
            .selection
            .expect("the drag should leave a selection")
    }

    #[test]
    fn dragging_the_select_tool_marks_a_rectangle() {
        let mut h = harness();
        h.run();
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let from = canvas.min + vec2(120.0, 90.0);
        let to = from + vec2(160.0, 80.0);
        let sel = drag_selection(&mut h, from, to);
        let x0 = ((from.x - canvas.min.x) / zoom).round() as i32;
        let y0 = ((from.y - canvas.min.y) / zoom).round() as i32;
        assert!((sel.x0 - x0).abs() <= 1, "{sel:?}, expected x0 {x0}");
        assert!((sel.y0 - y0).abs() <= 1, "{sel:?}, expected y0 {y0}");
        assert!((sel.width() as f32 - 160.0 / zoom).abs() <= 2.0, "{sel:?}");
        assert!((sel.height() as f32 - 80.0 / zoom).abs() <= 2.0, "{sel:?}");
    }

    #[test]
    fn delete_clears_only_the_selected_pixels() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 40.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let y = canvas.center().y;
        pointer_drag(
            &mut h,
            pos2(canvas.left() + 40.0, y),
            pos2(canvas.right() - 40.0, y),
        );
        h.run();
        let painted = ink_count(h.state());
        assert!(painted > 500, "only {painted} pixels were painted");

        let from = pos2(canvas.center().x - 100.0, canvas.top() + 20.0);
        let to = pos2(canvas.center().x + 100.0, canvas.bottom() - 20.0);
        let sel = drag_selection(&mut h, from, to);
        assert!(!sel.is_empty());

        h.key_press_modifiers(Modifiers::NONE, Key::Delete);
        h.run();
        assert!(
            sel.iter()
                .all(|(x, y)| h.state().doc.pixel(x, y) == Color32::WHITE),
            "every selected pixel should be white"
        );
        let left = ink_count(h.state());
        assert!(left > 0 && left < painted, "painted {painted}, {left} left");
        assert!(h.state().history.can_undo());

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(
            ink_count(h.state()),
            painted,
            "undo should restore the cleared pixels"
        );
        assert!(
            h.state().selection.is_some(),
            "undo should not drop the marquee"
        );
    }

    #[test]
    fn moving_a_selection_moves_its_pixels() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 12.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let start = canvas.center();
        pointer_drag(&mut h, start, start + vec2(6.0, 0.0));
        h.run();
        let before = ink_bounds(h.state()).expect("the stroke should paint something");

        drag_selection(&mut h, start - vec2(30.0, 30.0), start + vec2(30.0, 30.0));
        let shift = 60.0;
        pointer_drag(&mut h, start, start + vec2(shift, 0.0));
        h.run();
        // A move is only stamped into the canvas when the selection is committed.
        h.key_press_modifiers(Modifiers::COMMAND, Key::D);
        h.run();
        let after = ink_bounds(h.state()).expect("the pixels should still be there");
        let dx = (shift / zoom).round() as i32;
        assert_eq!(after.x0 - before.x0, dx, "{before:?} -> {after:?}");
        assert_eq!(after.y0, before.y0, "{before:?} -> {after:?}");
        assert_eq!(after.area(), before.area(), "{before:?} -> {after:?}");

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(
            ink_bounds(h.state()),
            Some(before),
            "one undo should put the pixels back"
        );
    }

    #[test]
    fn clicking_a_selection_does_not_cut_or_clear_it() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 12.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let start = canvas.center();
        pointer_drag(&mut h, start, start + vec2(6.0, 0.0));
        h.run();
        let before = ink_bounds(h.state()).expect("the stroke should paint something");
        drag_selection(&mut h, start - vec2(30.0, 30.0), start + vec2(30.0, 30.0));
        let undo_before = h.state().history.undo_len();

        // Press inside the marquee: the pixels must stay put, not flash white.
        h.event(Event::PointerMoved(start));
        h.step();
        h.event(Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
        assert_eq!(
            ink_bounds(h.state()),
            Some(before),
            "pressing must not cut the selection"
        );

        // Release without moving: still untouched, and no edit recorded.
        h.event(Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        h.step();
        h.run();
        assert_eq!(
            ink_bounds(h.state()),
            Some(before),
            "a click must not clear or move the selection"
        );
        assert_eq!(
            h.state().history.undo_len(),
            undo_before,
            "a click must not record an edit"
        );
        assert!(
            h.state().selection.is_some(),
            "the marquee should stay after a click"
        );
    }

    #[test]
    fn clearing_the_canvas_uses_the_background_color() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        pointer_drag(
            &mut h,
            canvas.center() - vec2(40.0, 0.0),
            canvas.center() + vec2(40.0, 0.0),
        );
        h.run();
        assert!(
            ink_count(h.state()) > 0,
            "the stroke should paint something"
        );

        let background = Color32::from_rgb(240, 200, 50);
        h.state_mut().secondary = background;
        h.key_press_modifiers(Modifiers::NONE, Key::Delete);
        h.run();
        assert!(
            h.state()
                .doc
                .pixels()
                .iter()
                .all(|pixel| *pixel == background),
            "clearing the canvas should fill it with the background color"
        );

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert!(
            h.state()
                .doc
                .pixels()
                .iter()
                .any(|pixel| *pixel != background),
            "undo should bring the painting back"
        );
    }

    #[test]
    fn cutting_a_selection_leaves_the_background_color() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 12.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let start = canvas.center();
        pointer_drag(&mut h, start, start + vec2(6.0, 0.0));
        h.run();
        let background = Color32::from_rgb(214, 132, 61);
        h.state_mut().secondary = background;

        let sel = drag_selection(&mut h, start - vec2(30.0, 30.0), start + vec2(30.0, 30.0));
        pointer_drag(&mut h, start, start + vec2(60.0, 0.0));
        h.run();

        assert_eq!(
            h.state().doc.pixel(sel.x0, sel.y0),
            background,
            "the vacated area should show the background color"
        );
    }

    #[test]
    fn clearing_a_selection_leaves_the_background_color() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 12.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let start = canvas.center();
        pointer_drag(&mut h, start, start + vec2(6.0, 0.0));
        h.run();
        let background = Color32::from_rgb(52, 96, 140);
        h.state_mut().secondary = background;
        let sel = drag_selection(&mut h, start - vec2(30.0, 30.0), start + vec2(30.0, 30.0));

        h.key_press_modifiers(Modifiers::NONE, Key::Delete);
        h.run();

        assert_eq!(
            h.state().doc.pixel(sel.x0 + 1, sel.y0 + 1),
            background,
            "clearing a selection should fill it with the background color"
        );
        assert_eq!(
            h.state().doc.pixel(sel.x1 + 5, sel.y0 + 1),
            Color32::WHITE,
            "pixels outside the selection must be untouched"
        );
    }

    #[test]
    fn clicking_outside_commits_the_floating_selection() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 12.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let start = canvas.center();
        pointer_drag(&mut h, start, start + vec2(6.0, 0.0));
        h.run();
        let before = ink_bounds(h.state()).expect("the stroke should paint something");

        drag_selection(&mut h, start - vec2(30.0, 30.0), start + vec2(30.0, 30.0));
        let shift = 60.0;
        pointer_drag(&mut h, start, start + vec2(shift, 0.0));
        h.run();

        pointer_click(&mut h, canvas.min + vec2(20.0, 20.0));
        h.run();
        assert!(
            h.state().selection.is_none(),
            "clicking outside should deselect"
        );
        let after = ink_bounds(h.state()).expect("the pixels should be stamped");
        let dx = (shift / zoom).round() as i32;
        assert_eq!(after.x0 - before.x0, dx, "{before:?} -> {after:?}");

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(
            ink_bounds(h.state()),
            Some(before),
            "one undo should restore the canvas"
        );
    }

    #[test]
    fn resizing_to_the_selection_shrinks_the_canvas() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 12.0;
        h.state_mut().primary = Color32::from_rgb(200, 30, 30);
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let screen = |x: f32, y: f32| canvas.min + vec2(x, y) * zoom;

        pointer_drag(&mut h, screen(190.0, 150.0), screen(210.0, 150.0));
        h.run();
        let ink = h.state().doc.pixel(200, 150);
        assert_ne!(ink, Color32::WHITE, "the stroke should paint");

        let sel = drag_selection(&mut h, screen(100.0, 60.0), screen(300.0, 240.0));
        let size_before = h.state().doc.size();

        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
        h.run();
        h.key_press_modifiers(Modifiers::NONE, Key::Enter);
        h.run();

        assert_eq!(
            h.state().doc.size(),
            (sel.width() as usize, sel.height() as usize)
        );
        assert_eq!(
            h.state().doc.pixel(200 - sel.x0, 150 - sel.y0),
            ink,
            "the painted pixels should survive the resize"
        );
        assert!(
            h.state().selection.is_none(),
            "resizing consumes the marquee"
        );

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(h.state().doc.size(), size_before);
        assert_eq!(h.state().doc.pixel(200, 150), ink);
    }

    #[test]
    fn resize_handles_change_the_canvas_width() {
        let mut h = harness();
        h.run();
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let size_before = h.state().doc.size();

        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
        h.run();
        assert!(h.state().resize.is_some(), "resize mode should start");

        // Drag the right-hand middle handle inwards by 120 screen pixels.
        let handle = pos2(canvas.right() - 2.0, canvas.center().y);
        pointer_drag(&mut h, handle, handle - vec2(120.0, 0.0));
        h.run();
        h.key_press_modifiers(Modifiers::NONE, Key::Enter);
        h.run();

        let dx = (-120.0 / zoom).round() as i32;
        assert_eq!(
            h.state().doc.size(),
            ((size_before.0 as i32 + dx) as usize, size_before.1)
        );
    }

    #[test]
    fn escape_cancels_the_resize_and_restores_the_marquee() {
        let mut h = harness();
        h.run();
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let sel = drag_selection(
            &mut h,
            canvas.min + vec2(80.0, 60.0),
            canvas.min + vec2(280.0, 220.0),
        );
        let size_before = h.state().doc.size();

        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
        h.run();
        assert!(h.state().resize.is_some());
        assert!(
            h.state().selection.is_none(),
            "the marquee becomes the resize frame"
        );

        h.key_press_modifiers(Modifiers::NONE, Key::Escape);
        h.run();
        assert!(h.state().resize.is_none(), "Escape leaves resize mode");
        assert_eq!(h.state().doc.size(), size_before);
        assert_eq!(h.state().selection, Some(sel), "the marquee comes back");
    }

    #[test]
    fn resize_mode_snapshot() {
        let mut h = harness();
        h.run();
        demo_art(h.state_mut());
        h.run();
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
        h.run();
        pointer_drag(
            &mut h,
            canvas.min + vec2(1.0, 1.0),
            canvas.min - vec2(60.0, 50.0),
        );
        h.event(Event::PointerGone);
        h.run();
        h.snapshot("resize_mode");
    }

    #[test]
    fn resize_handles_can_grow_the_canvas() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 12.0;
        h.state_mut().primary = Color32::from_rgb(200, 30, 30);
        let background = Color32::from_rgb(30, 60, 200);
        h.state_mut().secondary = background;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let screen = |x: f32, y: f32| canvas.min + vec2(x, y) * zoom;

        pointer_drag(&mut h, screen(50.0, 50.0), screen(70.0, 50.0));
        h.run();

        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
        h.run();
        // Pull the left-middle handle outwards to grow the canvas leftwards.
        let handle = pos2(canvas.left(), canvas.center().y);
        pointer_drag(&mut h, handle, handle - vec2(100.0, 0.0));
        h.run();
        h.key_press_modifiers(Modifiers::NONE, Key::Enter);
        h.run();

        let dx = (-100.0 / zoom).round() as i32;
        assert_eq!(
            (h.state().doc.width() as i32, h.state().doc.height()),
            (1280 - dx, 800)
        );
        assert_eq!(
            h.state().doc.pixel(0, 50),
            background,
            "the new area should be the background color"
        );
        assert_eq!(
            h.state().doc.pixel(50 - dx, 50),
            Color32::from_rgb(200, 30, 30),
            "content should keep its position relative to the canvas"
        );
    }

    #[test]
    fn rotating_with_the_shortcut_swaps_the_canvas_and_undoes() {
        let mut h = harness();
        h.run();
        h.state_mut().doc.set_pixel(0, 0, Color32::RED);
        h.run();

        h.key_press_modifiers(Modifiers::COMMAND, Key::R);
        h.run();

        assert_eq!(h.state().doc.size(), (800, 1280));
        assert_eq!(h.state().doc.pixel(799, 0), Color32::RED);

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(h.state().doc.size(), (1280, 800));
        assert_eq!(h.state().doc.pixel(0, 0), Color32::RED);
    }

    #[test]
    fn clipboard_shortcuts_arrive_as_events() {
        assert_eq!(clipboard_action(&[Event::Cut]), Some(ClipboardAction::Cut));
        assert_eq!(
            clipboard_action(&[Event::Copy]),
            Some(ClipboardAction::Copy)
        );
        assert_eq!(
            clipboard_action(&[Event::Paste("text".to_owned())]),
            Some(ClipboardAction::Paste)
        );
        let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
        assert_eq!(
            clipboard_action(&[Event::PasteImage(std::sync::Arc::new(image))]),
            Some(ClipboardAction::Paste)
        );
        assert_eq!(
            clipboard_action(&[Event::PointerMoved(pos2(1.0, 2.0))]),
            None
        );
    }

    #[test]
    fn a_copy_event_reaches_the_app() {
        let mut h = harness();
        h.run();
        h.event(Event::Copy);
        h.step();
        h.run();
        let toast = h.state().toast.as_ref().map(|toast| toast.text.clone());
        assert_eq!(
            toast.as_deref(),
            Some("Could not copy: nothing is selected")
        );
    }

    #[test]
    fn drawing_a_curve_bends_it_and_undoes() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Curve;
        h.state_mut().brush_size = 6.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let screen = |x: f32, y: f32| canvas.min + vec2(x, y) * zoom;

        // Drag a chord, then bend the control point upwards and click.
        pointer_drag(&mut h, screen(100.0, 300.0), screen(300.0, 300.0));
        h.run();
        assert!(h.state().curve.is_some(), "the chord should stay a draft");

        h.event(Event::PointerMoved(screen(200.0, 150.0)));
        h.step();
        h.run();
        pointer_click(&mut h, screen(200.0, 150.0));
        h.run();
        assert!(h.state().curve.is_none(), "a click should commit the curve");

        // The quadratic's apex at t = 0.5 is (200, 225).
        assert_ne!(h.state().doc.pixel(200, 225), Color32::WHITE);
        assert_eq!(
            h.state().doc.pixel(200, 299),
            Color32::WHITE,
            "the chord should be empty where the curve bends away"
        );

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert!(
            h.state()
                .doc
                .pixels()
                .iter()
                .all(|pixel| *pixel == Color32::WHITE),
            "undo should remove the curve"
        );
    }

    #[test]
    fn escape_cancels_a_curve_draft() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Curve;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let screen = |x: f32, y: f32| canvas.min + vec2(x, y) * zoom;

        pointer_drag(&mut h, screen(100.0, 200.0), screen(300.0, 200.0));
        h.run();
        assert!(h.state().curve.is_some());
        h.key_press_modifiers(Modifiers::NONE, Key::Escape);
        h.run();
        assert!(h.state().curve.is_none(), "Escape should drop the draft");
        assert!(
            h.state()
                .doc
                .pixels()
                .iter()
                .all(|pixel| *pixel == Color32::WHITE)
        );
    }

    #[test]
    fn the_text_tool_opens_a_draft_where_the_canvas_is_clicked() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Text;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        pointer_click(&mut h, canvas.center());
        h.run();
        let draft = h
            .state()
            .text_dialog
            .as_ref()
            .expect("a text draft should open");
        assert!(draft.text.is_empty());
        let zoom = h.state().zoom;
        let expected = (canvas.center() - canvas.min) / zoom;
        assert!((draft.pos.x - expected.x).abs() < 1.5, "{:?}", draft.pos);
        assert!((draft.pos.y - expected.y).abs() < 1.5, "{:?}", draft.pos);
    }

    #[test]
    fn inserting_text_rasterises_it_into_the_canvas() {
        let mut h = harness();
        h.run();
        h.state_mut().text_dialog = Some(TextDraft {
            pos: pos2(100.0, 100.0),
            text: "Hi".to_owned(),
            size: 48.0,
            focus: true,
        });
        h.step();
        h.step();
        h.get_by_label("Insert").click();
        h.step();
        h.step();
        assert!(h.state().text_dialog.is_none());
        let ink = h
            .state()
            .doc
            .pixels()
            .iter()
            .filter(|pixel| **pixel != Color32::WHITE)
            .count();
        assert!(ink > 20, "only {ink} pixels were drawn");
        assert!(h.state().history.can_undo());

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert!(
            h.state()
                .doc
                .pixels()
                .iter()
                .all(|pixel| *pixel == Color32::WHITE),
            "undo should remove the text"
        );
    }

    #[test]
    fn pasting_switches_to_the_select_tool_so_it_can_be_moved() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        let mut rgba = Vec::new();
        for _ in 0..16 {
            rgba.extend_from_slice(&[255, 0, 0, 255]);
        }
        h.state_mut().paste_image(4, 4, &rgba);
        h.run();
        assert_eq!(
            h.state().tool,
            Tool::Select,
            "pasting should arm the select tool"
        );

        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let before = h.state().selection.expect("the paste should be selected");
        let start = canvas.center();
        pointer_drag(&mut h, start, start + vec2(60.0, 0.0));
        h.run();
        let after = h.state().selection.expect("the selection should move");
        assert_eq!(after.x0 - before.x0, (60.0 / zoom).round() as i32);
    }

    #[test]
    fn pasting_a_transparent_image_shows_the_canvas_under_it() {
        let mut h = harness();
        h.run();
        let under = Color32::from_rgb(20, 80, 200);
        h.state_mut().doc.set_pixel(639, 399, under);
        // One fully transparent pixel, one opaque red.
        let rgba = [0, 0, 0, 0, 255, 0, 0, 255];
        h.state_mut().paste_image(2, 1, &rgba);
        h.run();
        assert_eq!(
            h.state().doc.pixel(639, 399),
            under,
            "the canvas is untouched while the paste floats"
        );

        h.key_press_modifiers(Modifiers::COMMAND, Key::D);
        h.run();
        assert_eq!(
            h.state().doc.pixel(639, 399),
            under,
            "a transparent pixel lets the canvas show through"
        );
        assert_eq!(h.state().doc.pixel(640, 399), Color32::RED);
    }

    #[test]
    fn copying_a_float_keeps_its_transparency() {
        let mut h = harness();
        h.run();
        h.state_mut().paste_image(1, 1, &[10, 20, 30, 128]);
        let (width, height, bytes) = h.state().selection_rgba().expect("rgba");
        assert_eq!((width, height), (1, 1));
        assert_eq!(
            bytes[3], 128,
            "alpha should survive the clipboard round trip"
        );
    }

    #[test]
    fn copying_reads_the_selected_pixels_as_rgba() {
        let mut h = harness();
        h.run();
        h.state_mut().doc.set_pixel(10, 10, Color32::RED);
        h.state_mut().selection = Some(RectI::new(10, 10, 11, 11));
        let (width, height, bytes) = h.state().selection_rgba().expect("rgba");
        assert_eq!((width, height), (1, 1));
        assert_eq!(bytes, vec![255, 0, 0, 255]);
    }

    #[test]
    fn pasting_floats_until_the_selection_is_committed() {
        let mut h = harness();
        h.run();
        let rgba = [
            255, 0, 0, 255, // red
            0, 255, 0, 255, // green
            0, 0, 255, 255, // blue
            255, 255, 0, 255, // yellow
        ];
        h.state_mut().paste_image(2, 2, &rgba);
        h.run();
        assert!(h.state().floating.is_some());
        assert_eq!(
            h.state().doc.pixel(0, 0),
            Color32::WHITE,
            "the canvas stays untouched while pasted content floats"
        );

        h.key_press_modifiers(Modifiers::COMMAND, Key::D);
        h.run();
        assert_eq!(h.state().doc.pixel(639, 399), Color32::RED);
        assert_eq!(h.state().doc.pixel(640, 399), Color32::GREEN);
        assert_eq!(h.state().doc.pixel(639, 400), Color32::BLUE);
        assert_eq!(h.state().doc.pixel(640, 400), Color32::YELLOW);

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(h.state().doc.pixel(639, 399), Color32::WHITE);
    }

    #[test]
    fn canvas_size_dialog_sets_an_exact_size() {
        let mut h = harness();
        h.run();
        h.state_mut().canvas_size = Some(CanvasSize {
            width: 640,
            height: 480,
        });
        h.step();
        h.step();
        h.get_by_label("Resize").click();
        h.step();
        h.step();
        assert_eq!(h.state().doc.size(), (640, 480));
        assert!(h.state().canvas_size.is_none());
        assert!(h.state().history.can_undo());
    }

    #[test]
    fn a_floating_selection_leaves_the_canvas_beneath_it_alone() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 16.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let zoom = h.state().zoom;
        let screen = |x: f32, y: f32| canvas.min + vec2(x, y) * zoom;
        let red = Color32::from_rgb(220, 40, 40);
        let blue = Color32::from_rgb(40, 80, 220);

        h.state_mut().primary = red;
        pointer_drag(&mut h, screen(180.0, 400.0), screen(220.0, 400.0));
        h.state_mut().primary = blue;
        pointer_drag(&mut h, screen(380.0, 400.0), screen(420.0, 400.0));
        h.run();
        assert_eq!(h.state().doc.pixel(400, 400), blue);

        drag_selection(&mut h, screen(160.0, 370.0), screen(240.0, 430.0));
        pointer_drag(&mut h, screen(200.0, 400.0), screen(400.0, 400.0));
        h.run();

        assert_eq!(
            h.state().doc.pixel(400, 400),
            blue,
            "the canvas under a floating selection must stay intact"
        );
        assert_eq!(
            h.state().doc.pixel(200, 400),
            Color32::WHITE,
            "the source is cut to the background color when the pixels lift"
        );

        h.key_press_modifiers(Modifiers::COMMAND, Key::D);
        h.run();
        assert_eq!(
            h.state().doc.pixel(400, 400),
            red,
            "committing the selection stamps it over the canvas"
        );

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(
            h.state().doc.pixel(400, 400),
            blue,
            "one undo restores the overwritten canvas"
        );
        assert_eq!(
            h.state().doc.pixel(200, 400),
            red,
            "and puts the lifted pixels back"
        );
    }

    #[test]
    fn escaping_a_move_puts_the_pixels_back() {
        let mut h = harness();
        h.run();
        h.state_mut().tool = Tool::Brush;
        h.state_mut().brush_size = 12.0;
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let start = canvas.center();
        pointer_drag(&mut h, start, start + vec2(6.0, 0.0));
        h.run();
        let before = ink_bounds(h.state()).expect("the stroke should paint something");
        drag_selection(&mut h, start - vec2(30.0, 30.0), start + vec2(30.0, 30.0));

        // Press inside, drag away, then cancel before releasing.
        h.event(Event::PointerMoved(start));
        h.step();
        h.event(Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
        h.event(Event::PointerMoved(start + vec2(60.0, 0.0)));
        h.step();
        h.key_press_modifiers(Modifiers::NONE, Key::Escape);
        h.step();
        h.event(Event::PointerButton {
            pos: start + vec2(60.0, 0.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        h.step();
        h.run();

        assert_eq!(
            ink_bounds(h.state()),
            Some(before),
            "cancelling a move must restore the pixels"
        );
        assert!(
            h.state().selection.is_some(),
            "the marquee should survive the cancel"
        );
    }

    #[test]
    fn escape_deselects_without_touching_the_canvas() {
        let mut h = harness();
        h.run();
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let ink_before = ink_count(h.state());
        drag_selection(
            &mut h,
            canvas.min + vec2(60.0, 60.0),
            canvas.min + vec2(220.0, 180.0),
        );
        h.key_press_modifiers(Modifiers::NONE, Key::Escape);
        h.run();
        assert!(
            h.state().selection.is_none(),
            "Escape should drop the marquee"
        );
        assert_eq!(ink_count(h.state()), ink_before);
    }

    #[test]
    fn selection_snapshot() {
        let mut h = harness();
        h.run();
        demo_art(h.state_mut());
        h.run();
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let from = canvas.min + canvas.size() * vec2(0.30, 0.28);
        let to = canvas.min + canvas.size() * vec2(0.56, 0.56);
        drag_selection(&mut h, from, to);
        // kittest draws the pointer into the frame; park it so the reference
        // image shows the marquee alone.
        h.event(Event::PointerGone);
        h.run();
        h.snapshot("selection");
    }

    #[test]
    fn floating_selection_snapshot() {
        let mut h = harness();
        h.run();
        demo_art(h.state_mut());
        h.run();
        let canvas = h
            .state()
            .last_canvas_rect
            .expect("canvas should be laid out");
        let from = canvas.min + canvas.size() * vec2(0.30, 0.28);
        let to = canvas.min + canvas.size() * vec2(0.56, 0.56);
        drag_selection(&mut h, from, to);
        pointer_drag(&mut h, from + vec2(40.0, 40.0), from + vec2(300.0, 180.0));
        h.event(Event::PointerGone);
        h.run();
        h.snapshot("floating_selection");
    }

    #[test]
    fn painted_gallery_snapshot() {
        let mut h = harness();
        h.run();
        demo_art(h.state_mut());
        h.run();
        h.snapshot("main");
    }

    #[test]
    fn shortcuts_dialog_snapshot() {
        let mut h = harness();
        h.run();
        h.state_mut().show_shortcuts = true;
        h.step();
        h.step();
        h.snapshot("shortcuts");
    }

    #[test]
    fn new_canvas_dialog_snapshot() {
        let mut h = harness();
        h.run();
        h.state_mut().new_dialog = Some(NewCanvas::default());
        h.step();
        h.step();
        h.snapshot("new_canvas");
    }

    #[test]
    fn about_dialog_snapshot() {
        let mut h = harness();
        h.run();
        h.state_mut().show_about = true;
        h.step();
        h.step();
        h.snapshot("about");
    }

    fn pointer_click(h: &mut Harness<'_, PaintApp>, pos: Pos2) {
        h.event(Event::PointerMoved(pos));
        h.step();
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }

    #[test]
    fn rectangle_fill_and_flood_fill_work_end_to_end() {
        let mut h = harness();
        h.run();
        {
            let app = h.state_mut();
            app.tool = Tool::Rectangle;
            app.fill_shapes = true;
            app.brush_size = 6.0;
            app.primary = Color32::BLACK;
            app.secondary = Color32::from_rgb(210, 40, 40);
        }
        let canvas = h.state().last_canvas_rect.expect("canvas laid out");
        let from = canvas.center() - vec2(140.0, 90.0);
        let to = canvas.center() + vec2(140.0, 90.0);
        pointer_drag(&mut h, from, to);
        h.run();

        let start = {
            let app = h.state();
            let origin = app.canvas_origin(canvas);
            app.screen_to_image(from, origin)
        };
        let app = h.state();
        let center = (app.doc.width() as i32 / 2, app.doc.height() as i32 / 2);
        assert_eq!(
            app.doc.pixel(center.0, center.1),
            Color32::from_rgb(210, 40, 40)
        );
        let edge_x = start.x.floor() as i32 + 40;
        let edge_y = start.y.floor() as i32 + 3;
        assert_eq!(app.doc.pixel(edge_x, edge_y), Color32::BLACK);
        assert!(app.history.can_undo());

        {
            let app = h.state_mut();
            app.tool = Tool::Fill;
            app.primary = Color32::from_rgb(40, 80, 210);
            app.tolerance = 0;
        }
        let canvas = h.state().last_canvas_rect.unwrap();
        pointer_click(&mut h, canvas.center());
        h.run();
        assert_eq!(
            h.state().doc.pixel(center.0, center.1),
            Color32::from_rgb(40, 80, 210)
        );
        assert_eq!(h.state().history.undo_len(), 2);

        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(
            h.state().doc.pixel(center.0, center.1),
            Color32::from_rgb(210, 40, 40)
        );
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(h.state().doc.pixel(center.0, center.1), Color32::WHITE);
    }

    #[test]
    fn zoom_shortcuts_change_scale() {
        let mut h = harness();
        h.run();
        let fit_zoom = h.state().zoom;
        h.key_press_modifiers(Modifiers::COMMAND, Key::Equals);
        h.run();
        assert!(h.state().zoom > fit_zoom, "zoom did not increase");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Num1);
        h.run();
        assert!((h.state().zoom - 1.0).abs() < 1e-4, "actual size failed");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
        h.run();
        assert!((h.state().zoom - fit_zoom).abs() < 1e-3, "fit failed");
    }

    #[test]
    fn new_canvas_dialog_creates_a_document() {
        let mut h = harness();
        h.run();
        h.state_mut().new_dialog = Some(NewCanvas {
            width: 640,
            height: 480,
            background: Color32::WHITE,
        });
        h.step();
        h.step();
        h.get_by_label("Create").click();
        h.step();
        h.step();
        assert_eq!(h.state().doc.size(), (640, 480));
        assert!(h.state().new_dialog.is_none());
        assert!(
            (h.state().zoom - 1.0).abs() < 0.01,
            "new document should fit after this frame"
        );
    }

    #[test]
    fn compact_window_snapshot() {
        let mut h = harness_sized(vec2(900.0, 620.0));
        h.run();
        h.snapshot("compact");
    }

    #[test]
    fn dark_theme_snapshot() {
        let mut h = harness();
        h.run();
        h.state_mut().theme_mode = ThemeMode::Dark;
        h.step();
        h.step();
        h.snapshot("dark");
    }

    fn demo_art(app: &mut PaintApp) {
        let cream = Color32::from_rgb(247, 241, 229);
        let cloud = Color32::from_rgb(253, 248, 238);
        let sun = Color32::from_rgb(242, 193, 78);
        let sun_edge = Color32::from_rgb(219, 137, 55);
        let sage = Color32::from_rgb(184, 196, 167);
        let deep_sage = Color32::from_rgb(113, 143, 116);
        let lake = Color32::from_rgb(111, 163, 184);
        let lake_edge = Color32::from_rgb(69, 118, 139);
        let lake_light = Color32::from_rgb(159, 197, 210);
        let fore = Color32::from_rgb(87, 121, 91);
        let path = Color32::from_rgb(232, 220, 196);
        let path_edge = Color32::from_rgb(203, 188, 159);
        let trunk = Color32::from_rgb(72, 53, 38);
        let pink = Color32::from_rgb(235, 150, 169);
        let light_pink = Color32::from_rgb(248, 201, 211);
        let ink = Color32::from_rgb(39, 35, 31);
        let coral = Color32::from_rgb(255, 12, 99);

        app.doc = Document::new(1280, 800, cream);
        let doc = &mut app.doc;

        // Slow morning clouds, with a soft underside.
        let cloud_shadow = Color32::from_rgb(239, 231, 216);
        paint::ellipse(
            doc,
            RectI::new(76, 116, 330, 174),
            0.5,
            Some(cloud_shadow),
            cloud_shadow,
        );
        paint::ellipse(doc, RectI::new(70, 104, 318, 160), 0.5, Some(cloud), cloud);
        paint::ellipse(doc, RectI::new(132, 80, 238, 128), 0.5, Some(cloud), cloud);
        paint::ellipse(doc, RectI::new(238, 88, 334, 140), 0.5, Some(cloud), cloud);
        paint::ellipse(
            doc,
            RectI::new(506, 138, 704, 184),
            0.5,
            Some(cloud_shadow),
            cloud_shadow,
        );
        paint::ellipse(doc, RectI::new(500, 126, 696, 172), 0.5, Some(cloud), cloud);
        paint::ellipse(doc, RectI::new(556, 104, 646, 148), 0.5, Some(cloud), cloud);

        // Sun.
        paint::ellipse(
            doc,
            RectI::new(850, 92, 1090, 332),
            4.0,
            Some(sun),
            sun_edge,
        );

        // Layered hills and a lake.
        paint::ellipse(doc, RectI::new(250, 350, 1620, 1040), 2.0, Some(sage), sage);
        paint::ellipse(
            doc,
            RectI::new(-340, 455, 900, 1130),
            2.0,
            Some(deep_sage),
            deep_sage,
        );
        paint::ellipse(
            doc,
            RectI::new(640, 534, 1800, 1030),
            3.0,
            Some(lake),
            lake_edge,
        );
        paint::ellipse(
            doc,
            RectI::new(-260, 690, 1060, 1320),
            2.0,
            Some(fore),
            fore,
        );

        // Broken sunlight on the lake.
        paint::spray(doc, pt!(946, 646), 74.0, 1100, sun, &mut Rng::new(7));
        paint::spray(doc, pt!(936, 722), 38.0, 260, sun, &mut Rng::new(8));
        let mut shimmer = Rng::new(21);
        for index in 0..34 {
            let y = 598.0 + index as f32 * 5.4;
            let half = 2.0 + (index % 6) as f32 * 3.5;
            let x = 942.0 + (shimmer.next_f32() - 0.5) * 76.0;
            paint::line(doc, pt!(x - half, y), pt!(x + half, y), 1.5, lake_light);
        }

        // A smooth, tapering trail winding up to the tree.
        let path_start = pt!(420, 830);
        let path_control = pt!(700, 690);
        let path_end = pt!(362, 588);
        let point_on_path = |t: f32| -> Pos2 {
            let u = 1.0 - t;
            pt!(
                path_start.x * u * u + path_control.x * 2.0 * u * t + path_end.x * t * t,
                path_start.y * u * u + path_control.y * 2.0 * u * t + path_end.y * t * t
            )
        };
        for (color, base, taper) in [(path_edge, 54.0, 20.0), (path, 42.0, 12.0)] {
            for i in 0..32 {
                let t0 = i as f32 / 32.0;
                let t1 = (i + 1) as f32 / 32.0;
                let width = (base * (1.0 - t0) + taper) * 0.5 + (base * (1.0 - t1) + taper) * 0.5;
                paint::line(doc, point_on_path(t0), point_on_path(t1), width, color);
            }
        }

        // Reeds at the lake's edge.
        for index in 0..12 {
            let x = 700.0 + index as f32 * 9.0;
            let top = 720.0 - (index * 23 % 60) as f32;
            paint::line(
                doc,
                pt!(x, 790.0),
                pt!(x + (index as f32 % 3.0 - 1.0) * 7.0, top),
                2.0,
                Color32::from_rgb(56, 88, 61),
            );
        }

        // Tree and branches.
        paint::line(doc, pt!(250, 800), pt!(290, 420), 17.0, trunk);
        paint::line(doc, pt!(278, 555), pt!(152, 418), 10.0, trunk);
        paint::line(doc, pt!(284, 512), pt!(426, 382), 9.0, trunk);
        paint::line(doc, pt!(285, 470), pt!(214, 342), 6.0, trunk);
        paint::line(doc, pt!(288, 456), pt!(346, 338), 5.0, trunk);
        paint::line(doc, pt!(278, 600), pt!(330, 540), 5.0, trunk);

        // Soft blossom canopy: a base of overlapping ellipses, then spray texture.
        for (rect, color) in [
            (RectI::new(196, 300, 300, 398), pink),
            (RectI::new(138, 348, 236, 446), light_pink),
            (RectI::new(296, 330, 408, 428), light_pink),
            (RectI::new(168, 286, 272, 388), light_pink),
            (RectI::new(258, 274, 366, 380), pink),
            (RectI::new(110, 396, 208, 474), pink),
            (RectI::new(360, 352, 456, 436), pink),
            (RectI::new(206, 362, 322, 470), light_pink),
        ] {
            paint::ellipse(doc, rect, 0.5, Some(color), color);
        }
        paint::spray(doc, pt!(286, 378), 124.0, 1600, pink, &mut Rng::new(11));
        paint::spray(doc, pt!(232, 412), 92.0, 900, light_pink, &mut Rng::new(12));
        paint::spray(
            doc,
            pt!(352, 388),
            88.0,
            1000,
            light_pink,
            &mut Rng::new(13),
        );
        paint::spray(
            doc,
            pt!(300, 336),
            82.0,
            700,
            Color32::WHITE,
            &mut Rng::new(14),
        );
        for (x, y) in [
            (214, 342),
            (356, 338),
            (152, 418),
            (426, 382),
            (250, 310),
            (390, 410),
            (190, 390),
            (318, 300),
        ] {
            paint::ellipse(
                doc,
                RectI::new(x - 5, y - 5, x + 5, y + 5),
                0.5,
                Some(sun),
                sun,
            );
        }

        // Birds.
        for (x, y) in [(604, 176), (650, 148), (706, 196)] {
            paint::line(doc, pt!(x, y), pt!(x + 18, y - 12), 3.0, ink);
            paint::line(doc, pt!(x + 18, y - 12), pt!(x + 36, y), 3.0, ink);
        }

        // Grass along the bottom, and a loose signature.
        for i in 0..38 {
            let x = 20 + i * 34;
            let height = 18.0 + (i * 37 % 36) as f32;
            paint::line(
                doc,
                pt!(x as f32, 810.0),
                pt!(x as f32 + (i as f32 % 3.0 - 1.0) * 10.0, 810.0 - height),
                2.0,
                Color32::from_rgb(62, 93, 66),
            );
        }
        paint::line(doc, pt!(1060, 744), pt!(1106, 714), 5.0, coral);
        paint::line(doc, pt!(1106, 714), pt!(1150, 726), 5.0, coral);
        paint::line(doc, pt!(1150, 726), pt!(1188, 702), 5.0, coral);

        doc.mark_all_dirty();
        app.tool = Tool::Brush;
        app.brush_size = 18.0;
        app.primary = coral;
        app.secondary = Color32::WHITE;
        app.recent_colors = vec![
            coral,
            Color32::from_rgb(69, 118, 139),
            sun,
            deep_sage,
            ink,
            pink,
            cream,
        ];
        app.dirty = false;
        app.history.clear();
    }
}
