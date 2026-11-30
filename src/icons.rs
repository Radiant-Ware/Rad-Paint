//! Small vector icons, drawn with egui so they stay crisp at any DPI.

use egui::{
    Color32, CornerRadius, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, accesskit::Role, pos2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Select,
    Pencil,
    Brush,
    Eraser,
    Line,
    Curve,
    Rectangle,
    Ellipse,
    Fill,
    Picker,
    Airbrush,
    Text,
    Undo,
    Redo,
    Swap,
    Help,
}

pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    selected: bool,
    enabled: bool,
    tooltip: &str,
) -> Response {
    icon_button_sized(ui, icon, 34.0, selected, enabled, tooltip, 1.0)
}

pub fn icon_button_sized(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    selected: bool,
    enabled: bool,
    tooltip: &str,
    stroke_scale: f32,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let visuals = ui.visuals();
    let accent = crate::theme::accent(ui.ctx());
    let text = visuals
        .override_text_color
        .unwrap_or(visuals.widgets.inactive.fg_stroke.color);

    let (bg, border) = if selected {
        (accent, Color32::TRANSPARENT)
    } else if enabled && response.hovered() {
        (
            visuals.widgets.hovered.weak_bg_fill,
            visuals.widgets.hovered.bg_stroke.color,
        )
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT)
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect(
            rect.shrink(0.5),
            CornerRadius::same((size * 0.22).round() as u8),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    }

    let fg = if !enabled {
        crate::theme::faint(ui.ctx())
    } else if selected {
        Color32::WHITE
    } else {
        text
    };
    draw_icon(
        ui.painter(),
        rect.shrink(size * 0.22),
        icon,
        fg,
        (size / 34.0) * stroke_scale,
    );
    let response = response.on_hover_text(tooltip);
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, tooltip));
    response
}

pub fn color_swatch(
    ui: &mut Ui,
    color: Color32,
    size: f32,
    selected: bool,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let painter = ui.painter();
    let accent = crate::theme::accent(ui.ctx());
    let border = if selected {
        accent
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_stroke.color
    } else {
        crate::theme::border(ui.ctx())
    };
    painter.rect(
        rect.shrink(0.5),
        CornerRadius::same(4),
        color,
        Stroke::new(if selected { 2.0 } else { 1.0 }, border),
        StrokeKind::Inside,
    );
    let response = response.on_hover_text(tooltip);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, tooltip));
    response
}

pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32, scale: f32) {
    let p = |x: f32, y: f32| {
        pos2(
            rect.min.x + rect.width() * x,
            rect.min.y + rect.height() * y,
        )
    };
    let width = (1.7 * scale).max(1.0);
    let stroke = Stroke::new(width, color);
    let thin = Stroke::new((1.35 * scale).max(1.0), color);
    let fill = color;

    match icon {
        Icon::Select => {
            // A dashed marquee: four edges, two dashes each.
            for (x0, y0, x1, y1) in [
                (0.14, 0.14, 0.40, 0.14),
                (0.56, 0.14, 0.86, 0.14),
                (0.14, 0.86, 0.40, 0.86),
                (0.56, 0.86, 0.86, 0.86),
                (0.14, 0.14, 0.14, 0.40),
                (0.14, 0.56, 0.14, 0.86),
                (0.86, 0.14, 0.86, 0.40),
                (0.86, 0.56, 0.86, 0.86),
            ] {
                painter.line_segment([p(x0, y0), p(x1, y1)], stroke);
            }
        }
        Icon::Pencil => {
            painter.line_segment([p(0.26, 0.78), p(0.66, 0.26)], stroke);
            painter.line_segment(
                [p(0.34, 0.86), p(0.74, 0.34)],
                Stroke::new(width * 0.65, color),
            );
            painter.add(Shape::convex_polygon(
                vec![p(0.18, 0.88), p(0.18, 0.68), p(0.38, 0.84)],
                color,
                Stroke::NONE,
            ));
            painter.line_segment([p(0.66, 0.26), p(0.76, 0.16)], thin);
        }
        Icon::Brush => {
            painter.line_segment(
                [p(0.16, 0.16), p(0.60, 0.60)],
                Stroke::new(width * 1.3, color),
            );
            painter.line_segment(
                [p(0.52, 0.70), p(0.70, 0.52)],
                Stroke::new(width * 1.5, color),
            );
            painter.add(Shape::convex_polygon(
                vec![p(0.62, 0.60), p(0.88, 0.68), p(0.82, 0.88), p(0.60, 0.82)],
                fill,
                Stroke::NONE,
            ));
            painter.add(Shape::ellipse_filled(
                p(0.73, 0.74),
                vec2(rect.width() * 0.14, rect.height() * 0.11),
                color,
            ));
        }
        Icon::Eraser => {
            let points = vec![p(0.22, 0.62), p(0.55, 0.22), p(0.82, 0.46), p(0.49, 0.86)];
            painter.add(Shape::convex_polygon(points, Color32::TRANSPARENT, stroke));
            painter.line_segment([p(0.44, 0.34), p(0.71, 0.58)], thin);
            painter.line_segment([p(0.28, 0.82), p(0.64, 0.82)], thin);
        }
        Icon::Line => {
            painter.line_segment([p(0.2, 0.8), p(0.8, 0.2)], stroke);
            painter.circle_filled(p(0.2, 0.8), width * 1.4, color);
            painter.circle_filled(p(0.8, 0.2), width * 1.4, color);
        }
        Icon::Curve => {
            let points: Vec<Pos2> = (0..=8)
                .map(|step| {
                    let t = step as f32 / 8.0;
                    let u = 1.0 - t;
                    p(
                        u * u * 0.18 + 2.0 * u * t * 0.28 + t * t * 0.82,
                        u * u * 0.82 + 2.0 * u * t * 0.14 + t * t * 0.42,
                    )
                })
                .collect();
            painter.add(Shape::line(points, stroke));
            painter.circle_filled(p(0.18, 0.82), width * 0.9, color);
            painter.circle_filled(p(0.82, 0.42), width * 0.9, color);
        }
        Icon::Rectangle => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.16, 0.22), p(0.84, 0.78)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Middle,
            );
        }
        Icon::Ellipse => {
            painter.add(Shape::ellipse_stroke(
                rect.center(),
                vec2(rect.width() * 0.36, rect.height() * 0.30),
                stroke,
            ));
        }
        Icon::Fill => {
            painter.add(Shape::convex_polygon(
                vec![p(0.18, 0.48), p(0.5, 0.16), p(0.82, 0.48), p(0.52, 0.8)],
                Color32::TRANSPARENT,
                stroke,
            ));
            painter.line_segment([p(0.18, 0.48), p(0.82, 0.48)], thin);
            painter.circle_filled(p(0.84, 0.72), width * 1.15, color);
            painter.line_segment([p(0.3, 0.3), p(0.3, 0.12)], thin);
        }
        Icon::Picker => {
            painter.line_segment([p(0.24, 0.84), p(0.68, 0.36)], stroke);
            painter.add(Shape::convex_polygon(
                vec![p(0.17, 0.88), p(0.2, 0.72), p(0.34, 0.83)],
                color,
                Stroke::NONE,
            ));
            painter.rect_stroke(
                Rect::from_min_max(p(0.58, 0.14), p(0.86, 0.4)),
                CornerRadius::same(3),
                thin,
                StrokeKind::Middle,
            );
        }
        Icon::Airbrush => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.16, 0.3), p(0.48, 0.88)),
                CornerRadius::same(3),
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_filled(
                Rect::from_min_max(p(0.24, 0.12), p(0.4, 0.3)),
                CornerRadius::same(1),
                color,
            );
            painter.line_segment([p(0.24, 0.56), p(0.4, 0.56)], thin);
            painter.line_segment([p(0.48, 0.42), p(0.62, 0.34)], thin);
            for (x, y, r) in [
                (0.66, 0.22, 1.5),
                (0.78, 0.3, 1.0),
                (0.9, 0.36, 1.7),
                (0.7, 0.46, 1.0),
                (0.84, 0.54, 1.4),
                (0.66, 0.64, 1.2),
                (0.9, 0.7, 1.0),
                (0.76, 0.78, 1.5),
            ] {
                painter.circle_filled(p(x, y), r * scale, color);
            }
        }
        Icon::Text => {
            // A capital T: a bar and a stem, with a small foot.
            painter.line_segment([p(0.20, 0.22), p(0.80, 0.22)], stroke);
            painter.line_segment([p(0.50, 0.22), p(0.50, 0.82)], stroke);
            painter.line_segment([p(0.36, 0.82), p(0.64, 0.82)], stroke);
        }
        Icon::Undo => {
            painter.line(
                vec![
                    p(0.3, 0.62),
                    p(0.36, 0.38),
                    p(0.62, 0.24),
                    p(0.8, 0.4),
                    p(0.76, 0.66),
                ],
                stroke,
            );
            painter.add(Shape::convex_polygon(
                vec![p(0.16, 0.48), p(0.42, 0.42), p(0.3, 0.7)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Redo => {
            painter.line(
                vec![
                    p(0.7, 0.62),
                    p(0.64, 0.38),
                    p(0.38, 0.24),
                    p(0.2, 0.4),
                    p(0.24, 0.66),
                ],
                stroke,
            );
            painter.add(Shape::convex_polygon(
                vec![p(0.84, 0.48), p(0.58, 0.42), p(0.7, 0.7)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Swap => {
            painter.line(vec![p(0.2, 0.36), p(0.74, 0.36)], thin);
            painter.line(vec![p(0.74, 0.36), p(0.6, 0.22)], thin);
            painter.line(vec![p(0.74, 0.36), p(0.6, 0.5)], thin);
            painter.line(vec![p(0.8, 0.64), p(0.26, 0.64)], thin);
            painter.line(vec![p(0.26, 0.64), p(0.4, 0.5)], thin);
            painter.line(vec![p(0.26, 0.64), p(0.4, 0.78)], thin);
        }
        Icon::Help => {
            painter.circle_stroke(rect.center(), rect.width() * 0.36, stroke);
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "?",
                egui::FontId::proportional(rect.height() * 0.5),
                color,
            );
        }
    }
}

/// A tiny square "logo": a warm tile with a loose paint stroke.
pub fn logo(painter: &egui::Painter, rect: Rect) {
    let accent = Color32::from_rgb(255, 12, 99);
    painter.rect_filled(
        rect,
        CornerRadius::same((rect.width() * 0.24) as u8),
        accent,
    );
    let p = |x: f32, y: f32| {
        pos2(
            rect.min.x + rect.width() * x,
            rect.min.y + rect.height() * y,
        )
    };
    painter.line(
        vec![p(0.2, 0.68), p(0.36, 0.4), p(0.56, 0.52), p(0.78, 0.24)],
        Stroke::new(rect.width() * 0.12, Color32::WHITE),
    );
    painter.circle_filled(
        p(0.76, 0.7),
        rect.width() * 0.075,
        Color32::from_rgb(255, 214, 92),
    );
    painter.circle_filled(
        p(0.58, 0.76),
        rect.width() * 0.05,
        Color32::from_rgb(255, 214, 92),
    );
}

pub fn centered_icon(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    icon: Icon,
    color: Color32,
) {
    let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    draw_icon(painter, rect, icon, color, 1.0);
}
