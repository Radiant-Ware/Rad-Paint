//! A warm, low-chrome palette for both light and dark rooms.

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Stroke, Style, TextStyle, Theme, ThemePreference,
    Visuals,
};

pub const LIGHT_ACCENT: Color32 = Color32::from_rgb(255, 12, 99);
pub const DARK_ACCENT: Color32 = Color32::from_rgb(255, 12, 99);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// Stable key used by the persisted app state.
    pub const fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    pub fn preference(self) -> ThemePreference {
        match self {
            Self::System => ThemePreference::System,
            Self::Light => ThemePreference::Light,
            Self::Dark => ThemePreference::Dark,
        }
    }
}

struct Palette {
    panel: Color32,
    desk: Color32,
    input: Color32,
    hover: Color32,
    pressed: Color32,
    text: Color32,
    muted: Color32,
    faint: Color32,
    border: Color32,
    accent: Color32,
    accent_soft: Color32,
    shadow: Color32,
}

const LIGHT: Palette = Palette {
    panel: Color32::from_rgb(252, 251, 249),
    desk: Color32::from_rgb(231, 226, 217),
    input: Color32::from_rgb(245, 242, 236),
    hover: Color32::from_rgb(240, 236, 228),
    pressed: Color32::from_rgb(228, 220, 209),
    text: Color32::from_rgb(42, 39, 35),
    muted: Color32::from_rgb(116, 108, 97),
    faint: Color32::from_rgb(170, 162, 150),
    border: Color32::from_rgb(216, 208, 197),
    accent: LIGHT_ACCENT,
    accent_soft: Color32::from_rgb(255, 216, 228),
    shadow: Color32::from_rgba_unmultiplied_const(40, 32, 24, 30),
};

const DARK: Palette = Palette {
    panel: Color32::from_rgb(36, 34, 31),
    desk: Color32::from_rgb(25, 24, 22),
    input: Color32::from_rgb(46, 43, 39),
    hover: Color32::from_rgb(53, 49, 44),
    pressed: Color32::from_rgb(65, 59, 52),
    text: Color32::from_rgb(241, 237, 230),
    muted: Color32::from_rgb(167, 158, 146),
    faint: Color32::from_rgb(114, 107, 98),
    border: Color32::from_rgb(63, 58, 52),
    accent: DARK_ACCENT,
    accent_soft: Color32::from_rgb(72, 23, 40),
    shadow: Color32::from_black_alpha(80),
};

/// Install both dark and light styles, then choose the requested preference.
pub fn apply(ctx: &egui::Context, mode: ThemeMode) {
    ctx.set_style_of(Theme::Light, style(LIGHT, false));
    ctx.set_style_of(Theme::Dark, style(DARK, true));
    ctx.set_theme(mode.preference());
}

fn style(p: Palette, dark: bool) -> Style {
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = dark;
    visuals.override_text_color = Some(p.text);
    visuals.weak_text_color = Some(p.muted);
    visuals.panel_fill = p.panel;
    visuals.window_fill = p.panel;
    visuals.window_stroke = Stroke::new(1.0, p.border);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.extreme_bg_color = p.input;
    visuals.text_edit_bg_color = Some(p.input);
    visuals.faint_bg_color = p.hover;
    visuals.code_bg_color = p.input;
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = Color32::from_rgb(222, 158, 42);
    visuals.error_fg_color = Color32::from_rgb(210, 68, 58);
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.32);
    visuals.selection.stroke = Stroke::new(1.0, p.text);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 90 } else { 35 }),
    };
    visuals.popup_shadow = visuals.window_shadow;

    visuals.widgets.noninteractive.bg_fill = p.panel;
    visuals.widgets.noninteractive.weak_bg_fill = p.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = p.input;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::TRANSPARENT);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = p.hover;
    visuals.widgets.hovered.weak_bg_fill = p.hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, p.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.pressed;
    visuals.widgets.active.weak_bg_fill = p.pressed;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.active.fg_stroke = Stroke::new(1.2, p.text);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.widgets.open.bg_fill = p.input;
    visuals.widgets.open.weak_bg_fill = p.hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    let mut style = Style {
        visuals,
        ..Default::default()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.menu_margin = egui::Margin::symmetric(5, 5);
    style.spacing.interact_size = egui::vec2(34.0, 26.0);
    style.spacing.slider_width = 116.0;
    style.spacing.combo_width = 110.0;
    style.animation_time = 0.10;
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(20.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.5, FontFamily::Monospace),
    );
    style
}

pub fn desk(ctx: &egui::Context) -> Color32 {
    if ctx.global_style().visuals.dark_mode {
        DARK.desk
    } else {
        LIGHT.desk
    }
}

pub fn shadow(ctx: &egui::Context) -> Color32 {
    if ctx.global_style().visuals.dark_mode {
        DARK.shadow
    } else {
        LIGHT.shadow
    }
}

pub fn muted(ctx: &egui::Context) -> Color32 {
    if ctx.global_style().visuals.dark_mode {
        DARK.muted
    } else {
        LIGHT.muted
    }
}

pub fn faint(ctx: &egui::Context) -> Color32 {
    if ctx.global_style().visuals.dark_mode {
        DARK.faint
    } else {
        LIGHT.faint
    }
}

pub fn border(ctx: &egui::Context) -> Color32 {
    if ctx.global_style().visuals.dark_mode {
        DARK.border
    } else {
        LIGHT.border
    }
}

pub fn accent(ctx: &egui::Context) -> Color32 {
    if ctx.global_style().visuals.dark_mode {
        DARK.accent
    } else {
        LIGHT.accent
    }
}

pub fn accent_soft(ctx: &egui::Context) -> Color32 {
    if ctx.global_style().visuals.dark_mode {
        DARK.accent_soft
    } else {
        LIGHT.accent_soft
    }
}
