//! Rasterising text into canvas pixels using egui's own font atlas.
//!
//! Using the UI's atlas means canvas text matches what egui draws, and no extra
//! font or rasteriser dependency is needed.

use egui::{Color32, Context, FontId};

use crate::document::{MAX_DIMENSION, blend_over};

/// Rasterise `text` into premultiplied pixels at `size` points, tinted `color`.
///
/// Returns `(width, height, pixels)` in row-major order, or `None` when there is
/// nothing to draw.
pub fn rasterize(
    ctx: &Context,
    text: &str,
    size: f32,
    color: Color32,
) -> Option<(usize, usize, Vec<Color32>)> {
    if text.is_empty() || size <= 0.0 || !size.is_finite() {
        return None;
    }
    let (galley, atlas) = ctx.fonts_mut(|fonts| {
        let galley = fonts.layout(
            text.to_owned(),
            FontId::proportional(size),
            Color32::WHITE,
            f32::INFINITY,
        );
        (galley, fonts.image())
    });
    let width = galley.size().x.ceil().max(1.0) as usize;
    let height = galley.size().y.ceil().max(1.0) as usize;
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return None;
    }

    let mut pixels = vec![Color32::TRANSPARENT; width * height];
    for placed in &galley.rows {
        for glyph in &placed.row.glyphs {
            let uv = glyph.uv_rect;
            if uv.is_nothing() {
                continue;
            }
            // Glyph positions are row-local; the row's own position places it
            // in the galley. `text_layout` uses the same sum for its quads.
            let origin = placed.pos + glyph.pos.to_vec2() + uv.offset;
            let quad_width = uv.size.x.max(1.0);
            let quad_height = uv.size.y.max(1.0);
            let texels_x = (uv.max[0] - uv.min[0]) as f32;
            let texels_y = (uv.max[1] - uv.min[1]) as f32;
            for row in 0..quad_height.ceil() as i32 {
                for column in 0..quad_width.ceil() as i32 {
                    let x = origin.x.round() as i32 + column;
                    let y = origin.y.round() as i32 + row;
                    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
                        continue;
                    }
                    let u = uv.min[0] as f32 + (column as f32 + 0.5) * texels_x / quad_width;
                    let v = uv.min[1] as f32 + (row as f32 + 0.5) * texels_y / quad_height;
                    let sampled = sample(&atlas, u, v);
                    let source = if glyph.is_color {
                        sampled
                    } else {
                        let coverage = sampled.a() as u32;
                        let alpha = (color.a() as u32 * coverage / 255) as u8;
                        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
                    };
                    let index = y as usize * width + x as usize;
                    pixels[index] = blend_over(source, pixels[index]);
                }
            }
        }
    }
    Some((width, height, pixels))
}

/// Bilinear sample of the font atlas at texel coordinates.
fn sample(atlas: &egui::ColorImage, x: f32, y: f32) -> Color32 {
    let [width, height] = atlas.size;
    if width == 0 || height == 0 {
        return Color32::TRANSPARENT;
    }
    let x = (x - 0.5).clamp(0.0, width as f32 - 1.0);
    let y = (y - 0.5).clamp(0.0, height as f32 - 1.0);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let pixel = |x: usize, y: usize| atlas.pixels[y * width + x];
    let lerp = |a: u8, b: u8, t: f32| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    let mix = |a: Color32, b: Color32, t: f32| {
        Color32::from_rgba_premultiplied(
            lerp(a.r(), b.r(), t),
            lerp(a.g(), b.g(), t),
            lerp(a.b(), b.b(), t),
            lerp(a.a(), b.a(), t),
        )
    };
    let top = mix(pixel(x0, y0), pixel(x1, y0), fx);
    let bottom = mix(pixel(x0, y1), pixel(x1, y1), fx);
    mix(top, bottom, fy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> Context {
        let ctx = Context::default();
        ctx.begin_pass(egui::RawInput::default());
        ctx.end_pass().drop_without_applying_deltas();
        ctx
    }

    #[test]
    fn rasterising_text_produces_ink() {
        let ctx = context();
        let (width, height, pixels) = rasterize(&ctx, "Hi", 32.0, Color32::BLACK).expect("text");
        assert!(width > 8 && height > 8, "{width}x{height}");
        assert_eq!(pixels.len(), width * height);
        assert!(pixels.iter().any(|pixel| pixel.a() > 0), "no ink");
    }

    #[test]
    fn empty_text_is_not_rasterised() {
        let ctx = context();
        assert!(rasterize(&ctx, "", 32.0, Color32::BLACK).is_none());
    }
}
