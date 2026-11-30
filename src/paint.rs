//! Raster painting primitives: brushes, lines, shapes, spray and flood fill.

use egui::Color32;

use crate::{document::Document, geom::RectI};

/// A round brush. `size` is the diameter in canvas pixels.
#[derive(Clone, Copy, Debug)]
pub struct Brush {
    pub size: f32,
    pub hardness: f32,
}

impl Brush {
    pub const PENCIL: Self = Self {
        size: 1.0,
        hardness: 1.0,
    };
    pub const ERASER: Self = Self {
        size: 18.0,
        hardness: 0.9,
    };

    pub fn round(size: f32, hardness: f32) -> Self {
        Self {
            size: size.max(0.5),
            hardness: hardness.clamp(0.0, 1.0),
        }
    }

    pub fn radius(self) -> f32 {
        self.size.max(0.5) * 0.5
    }
}

/// Paint a segment with a round, optionally feathered brush.
///
/// Coverage is computed from the distance to the segment rather than by
/// stamping along it. That keeps a soft brush from building up dark blobs
/// where stamps overlap.
pub fn stroke_segment(
    doc: &mut Document,
    from: egui::Pos2,
    to: egui::Pos2,
    brush: Brush,
    color: Color32,
) {
    let radius = brush.radius();
    let bbox = RectI::from_bounds(
        from.x.min(to.x) - radius - 1.0,
        from.y.min(to.y) - radius - 1.0,
        from.x.max(to.x) + radius + 1.0,
        from.y.max(to.y) + radius + 1.0,
    )
    .clamp_to(doc.width(), doc.height());
    if bbox.is_empty() {
        return;
    }

    let inner = radius * brush.hardness.clamp(0.0, 1.0);
    let feather = (radius - inner).max(1e-4);
    for y in bbox.y0..bbox.y1 {
        for x in bbox.x0..bbox.x1 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let distance = distance_to_segment_sq(px, py, from.x, from.y, to.x, to.y).sqrt();
            let coverage = if distance <= inner {
                1.0
            } else if distance >= radius {
                0.0
            } else {
                let t = (radius - distance) / feather;
                t * t * (3.0 - 2.0 * t)
            };
            if coverage > 0.0 {
                doc.blend_pixel(x, y, color, coverage);
            }
        }
    }
}

pub fn line(doc: &mut Document, from: egui::Pos2, to: egui::Pos2, thickness: f32, color: Color32) {
    stroke_segment(doc, from, to, Brush::round(thickness, 1.0), color);
}

/// A quadratic Bézier stroke, sampled densely enough to look smooth.
pub fn quadratic(
    doc: &mut Document,
    start: egui::Pos2,
    control: egui::Pos2,
    end: egui::Pos2,
    thickness: f32,
    color: Color32,
) {
    let length = start.distance(control) + control.distance(end);
    let steps = (length * 0.5).ceil().clamp(2.0, 512.0) as usize;
    let brush = Brush::round(thickness, 1.0);
    let mut previous = start;
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let point = quadratic_point(start, control, end, t);
        stroke_segment(doc, previous, point, brush, color);
        previous = point;
    }
}

/// A point on the quadratic Bézier `start → control → end`.
pub fn quadratic_point(
    start: egui::Pos2,
    control: egui::Pos2,
    end: egui::Pos2,
    t: f32,
) -> egui::Pos2 {
    let inverse = 1.0 - t;
    egui::pos2(
        inverse * inverse * start.x + 2.0 * inverse * t * control.x + t * t * end.x,
        inverse * inverse * start.y + 2.0 * inverse * t * control.y + t * t * end.y,
    )
}

fn distance_to_segment_sq(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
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
    dx * dx + dy * dy
}

/// A solid rectangle outline, or a filled rectangle with an outline.
pub fn rectangle(
    doc: &mut Document,
    rect: RectI,
    thickness: f32,
    fill: Option<Color32>,
    stroke: Color32,
) {
    let rect = rect.normalized().clamp_to(doc.width(), doc.height());
    if rect.is_empty() {
        return;
    }
    if let Some(fill) = fill {
        doc.fill_rect(rect, fill);
    }
    let t = thickness.round().max(1.0) as i32;
    if t * 2 >= rect.width().min(rect.height()) {
        // A thick outline on a small shape is just a filled shape.
        doc.fill_rect(rect, stroke);
        return;
    }
    doc.fill_rect(RectI::new(rect.x0, rect.y0, rect.x1, rect.y0 + t), stroke);
    doc.fill_rect(RectI::new(rect.x0, rect.y1 - t, rect.x1, rect.y1), stroke);
    doc.fill_rect(RectI::new(rect.x0, rect.y0, rect.x0 + t, rect.y1), stroke);
    doc.fill_rect(RectI::new(rect.x1 - t, rect.y0, rect.x1, rect.y1), stroke);
}

/// A filled and/or stroked ellipse inscribed in `rect`.
pub fn ellipse(
    doc: &mut Document,
    rect: RectI,
    thickness: f32,
    fill: Option<Color32>,
    stroke: Color32,
) {
    let rect = rect.normalized().clamp_to(doc.width(), doc.height());
    if rect.is_empty() {
        return;
    }
    let cx = (rect.x0 + rect.x1) as f32 * 0.5;
    let cy = (rect.y0 + rect.y1) as f32 * 0.5;
    let rx = (rect.width() as f32 * 0.5).max(0.5);
    let ry = (rect.height() as f32 * 0.5).max(0.5);
    let t = thickness.max(0.5);

    let mut dirty = RectI::ZERO;
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let nx = (x as f32 + 0.5 - cx) / rx;
            let ny = (y as f32 + 0.5 - cy) / ry;
            let norm = nx * nx + ny * ny;
            if norm > 1.0 {
                continue;
            }
            let in_inner = if rx - t <= 0.0 || ry - t <= 0.0 {
                false
            } else {
                let ix = (x as f32 + 0.5 - cx) / (rx - t);
                let iy = (y as f32 + 0.5 - cy) / (ry - t);
                ix * ix + iy * iy < 1.0
            };
            let color = if in_inner { fill } else { Some(stroke) };
            if let Some(color) = color {
                doc.set_pixel(x, y, color);
                dirty = dirty.union(RectI::new(x, y, x + 1, y + 1));
            }
        }
    }
    doc.mark_dirty(dirty);
}

/// Spray a puff of small dots inside a circle.
pub fn spray(
    doc: &mut Document,
    center: egui::Pos2,
    radius: f32,
    dots: usize,
    color: Color32,
    rng: &mut Rng,
) {
    let radius = radius.max(0.5);
    for _ in 0..dots {
        let angle = rng.next_f32() * std::f32::consts::TAU;
        // sqrt gives a uniform distribution over the disc.
        let distance = radius * rng.next_f32().sqrt();
        let x = center.x + angle.cos() * distance;
        let y = center.y + angle.sin() * distance;
        let px = x.floor() as i32;
        let py = y.floor() as i32;
        let coverage = 0.35 + rng.next_f32() * 0.45;
        doc.blend_pixel(px, py, color, coverage);
    }
}

/// Scanline flood fill constrained to pixels close to the pixel under the cursor.
///
/// Returns the dirty bounds when anything changed.
pub fn flood_fill(
    doc: &mut Document,
    start_x: i32,
    start_y: i32,
    color: Color32,
    tolerance: u8,
) -> Option<RectI> {
    if !doc.bounds().contains(start_x, start_y) {
        return None;
    }
    let target = doc.pixel(start_x, start_y);
    let replacement = Color32::from_rgb(color.r(), color.g(), color.b());
    if target == replacement {
        return None;
    }

    let width = doc.width() as i32;
    let height = doc.height() as i32;
    let tolerance_sq = 3.0 * (tolerance as f32).powi(2);
    let matches = |pixel: Color32| -> bool {
        if tolerance == 0 {
            pixel == target
        } else {
            let dr = pixel.r() as f32 - target.r() as f32;
            let dg = pixel.g() as f32 - target.g() as f32;
            let db = pixel.b() as f32 - target.b() as f32;
            dr * dr + dg * dg + db * db <= tolerance_sq
        }
    };

    let mut visited = vec![false; doc.pixels().len()];
    let mut stack = vec![(start_x, start_y)];
    let mut dirty = RectI::ZERO;

    while let Some((sx, sy)) = stack.pop() {
        let start_index = sy as usize * doc.width() + sx as usize;
        if visited[start_index] || !matches(doc.pixel(sx, sy)) {
            continue;
        }

        let mut left = sx;
        while left > 0 && !visited[(sy as usize * doc.width()) + (left - 1) as usize] {
            if matches(doc.pixel(left - 1, sy)) {
                left -= 1;
            } else {
                break;
            }
        }
        let mut right = sx;
        while right + 1 < width && !visited[(sy as usize * doc.width()) + (right + 1) as usize] {
            if matches(doc.pixel(right + 1, sy)) {
                right += 1;
            } else {
                break;
            }
        }

        let start = sy as usize * doc.width() + left as usize;
        let end = sy as usize * doc.width() + right as usize + 1;
        for (offset, pixel) in doc.pixels_mut()[start..end].iter_mut().enumerate() {
            *pixel = replacement;
            visited[start + offset] = true;
        }
        dirty = dirty.union(RectI::new(left, sy, right + 1, sy + 1));

        for ny in [sy - 1, sy + 1] {
            if ny < 0 || ny >= height {
                continue;
            }
            let mut x = left;
            while x <= right {
                let index = ny as usize * doc.width() + x as usize;
                if !visited[index] && matches(doc.pixel(x, ny)) {
                    stack.push((x, ny));
                    // Skip the rest of this run; it will be filled from this seed.
                    x += 1;
                    while x <= right {
                        let index = ny as usize * doc.width() + x as usize;
                        if visited[index] || !matches(doc.pixel(x, ny)) {
                            break;
                        }
                        x += 1;
                    }
                } else {
                    x += 1;
                }
            }
        }
    }

    doc.mark_dirty(dirty);
    (!dirty.is_empty()).then_some(dirty)
}

/// Compare two buffers and return the bounding box of every changed pixel.
pub fn diff_bounds(before: &[Color32], after: &[Color32], width: usize) -> Option<RectI> {
    debug_assert_eq!(before.len(), after.len());
    if before.len() != after.len() || width == 0 {
        return None;
    }
    let height = before.len() / width;
    let mut bounds: Option<RectI> = None;
    for y in 0..height {
        let start = y * width;
        let row_before = &before[start..start + width];
        let row_after = &after[start..start + width];
        if row_before == row_after {
            continue;
        }
        let first = row_before
            .iter()
            .zip(row_after)
            .position(|(a, b)| a != b)
            .unwrap_or(0);
        let last = row_before
            .iter()
            .zip(row_after)
            .rposition(|(a, b)| a != b)
            .unwrap_or(width - 1);
        let rect = RectI::new(first as i32, y as i32, last as i32 + 1, y as i32 + 1);
        bounds = Some(match bounds {
            Some(existing) => existing.union(rect),
            None => rect,
        });
    }
    bounds
}

/// Tiny, fast, deterministic PRNG for airbrush spatter.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u32(&mut self) -> u32 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    pub fn next_f32(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(width: usize, height: usize) -> Document {
        Document::new(width, height, Color32::WHITE)
    }

    #[test]
    fn horizontal_pencil_line_is_one_pixel_wide() {
        let mut doc = white(12, 6);
        line(
            &mut doc,
            egui::pos2(1.5, 2.5),
            egui::pos2(9.5, 2.5),
            1.0,
            Color32::BLACK,
        );
        for x in 1..=9 {
            assert_eq!(doc.pixel(x, 2), Color32::BLACK, "x={x}");
            assert_eq!(doc.pixel(x, 1), Color32::WHITE, "x={x}");
            assert_eq!(doc.pixel(x, 3), Color32::WHITE, "x={x}");
        }
    }

    #[test]
    fn diagonal_line_reaches_both_ends() {
        let mut doc = white(20, 20);
        line(
            &mut doc,
            egui::pos2(2.5, 2.5),
            egui::pos2(17.5, 17.5),
            1.0,
            Color32::BLACK,
        );
        assert_eq!(doc.pixel(2, 2), Color32::BLACK);
        assert_eq!(doc.pixel(17, 17), Color32::BLACK);
        assert_eq!(doc.pixel(10, 10), Color32::BLACK);
    }

    #[test]
    fn soft_brush_fades_at_the_edge() {
        let mut doc = white(30, 30);
        stroke_segment(
            &mut doc,
            egui::pos2(15.0, 15.0),
            egui::pos2(15.0, 15.0),
            Brush::round(16.0, 0.0),
            Color32::BLACK,
        );
        let center = doc.pixel(15, 15);
        let edge = doc.pixel(23, 15);
        let outside = doc.pixel(27, 15);
        assert!(center.r() < 10);
        assert!(edge.r() > center.r());
        assert_eq!(outside, Color32::WHITE);
    }

    #[test]
    fn rectangle_outline_leaves_the_center_alone() {
        let mut doc = white(20, 20);
        rectangle(
            &mut doc,
            RectI::new(2, 3, 18, 17),
            2.0,
            None,
            Color32::BLACK,
        );
        assert_eq!(doc.pixel(2, 3), Color32::BLACK);
        assert_eq!(doc.pixel(10, 3), Color32::BLACK);
        assert_eq!(doc.pixel(10, 10), Color32::WHITE);
        assert_eq!(doc.pixel(17, 16), Color32::BLACK);
    }

    #[test]
    fn filled_rectangle_uses_the_fill() {
        let mut doc = white(10, 10);
        rectangle(
            &mut doc,
            RectI::new(2, 2, 8, 8),
            1.0,
            Some(Color32::RED),
            Color32::BLACK,
        );
        assert_eq!(doc.pixel(5, 5), Color32::RED);
        assert_eq!(doc.pixel(2, 5), Color32::BLACK);
    }

    #[test]
    fn ellipse_is_round_not_rectangular() {
        let mut doc = white(41, 41);
        ellipse(
            &mut doc,
            RectI::new(5, 5, 36, 36),
            2.0,
            Some(Color32::from_rgb(0, 90, 200)),
            Color32::BLACK,
        );
        assert_ne!(doc.pixel(20, 20), Color32::WHITE);
        assert_eq!(
            doc.pixel(6, 6),
            Color32::WHITE,
            "corner is outside the ellipse"
        );
        assert_ne!(
            doc.pixel(20, 5),
            Color32::WHITE,
            "top edge is on the ellipse"
        );
    }

    #[test]
    fn flood_fill_stops_at_a_wall() {
        let mut doc = white(20, 20);
        rectangle(
            &mut doc,
            RectI::new(5, 5, 15, 15),
            1.0,
            None,
            Color32::BLACK,
        );
        flood_fill(&mut doc, 10, 10, Color32::RED, 0).unwrap();
        assert_eq!(doc.pixel(10, 10), Color32::RED);
        assert_eq!(doc.pixel(6, 6), Color32::RED);
        assert_eq!(doc.pixel(5, 5), Color32::BLACK);
        assert_eq!(doc.pixel(16, 16), Color32::WHITE);
    }

    #[test]
    fn flood_fill_respects_tolerance() {
        let mut doc = white(6, 2);
        doc.set_pixel(1, 0, Color32::from_rgb(250, 250, 250));
        doc.set_pixel(2, 0, Color32::from_rgb(120, 120, 120));
        flood_fill(&mut doc, 0, 0, Color32::BLUE, 10).unwrap();
        assert_eq!(doc.pixel(1, 0), Color32::BLUE);
        assert_eq!(doc.pixel(2, 0), Color32::from_rgb(120, 120, 120));
    }

    #[test]
    fn flood_fill_of_same_color_is_a_no_op() {
        let mut doc = white(5, 5);
        assert!(flood_fill(&mut doc, 2, 2, Color32::WHITE, 0).is_none());
    }

    #[test]
    fn flood_fill_within_tolerance_terminates() {
        // Replacement is inside the tolerance of the target; the visited set is
        // what keeps this from looping forever.
        let mut doc = white(50, 50);
        flood_fill(&mut doc, 25, 25, Color32::from_rgb(254, 254, 254), 20).unwrap();
        assert_eq!(doc.pixel(0, 0), Color32::from_rgb(254, 254, 254));
    }

    #[test]
    fn quadratic_bends_away_from_the_chord() {
        let mut doc = Document::new(100, 100, Color32::WHITE);
        quadratic(
            &mut doc,
            egui::pos2(10.0, 50.0),
            egui::pos2(50.0, 10.0),
            egui::pos2(90.0, 50.0),
            3.0,
            Color32::BLACK,
        );
        assert_ne!(doc.pixel(50, 30), Color32::WHITE, "apex should be painted");
        assert_eq!(
            doc.pixel(50, 49),
            Color32::WHITE,
            "the straight chord should stay empty"
        );
        assert_ne!(doc.pixel(10, 50), Color32::WHITE, "start should be painted");
        assert_ne!(doc.pixel(90, 50), Color32::WHITE, "end should be painted");
    }

    #[test]
    fn diff_bounds_finds_only_the_changed_box() {
        let mut before = white(100, 100);
        let mut after = before.clone();
        after.set_pixel(13, 7, Color32::BLACK);
        after.set_pixel(40, 61, Color32::BLACK);
        let diff = diff_bounds(before.pixels(), after.pixels(), 100).unwrap();
        assert_eq!(diff, RectI::new(13, 7, 41, 62));
        before.fill_all(Color32::WHITE);
        assert!(diff_bounds(before.pixels(), after.pixels(), 100).is_some());
    }
}
