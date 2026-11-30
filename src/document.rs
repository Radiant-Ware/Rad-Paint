//! The pixel buffer and its PNG import/export.

use std::path::Path;

use egui::Color32;

use crate::geom::RectI;

/// Hard limits that keep a stray huge file from exhausting memory.
pub const MAX_DIMENSION: usize = 8192;
pub const MAX_PIXELS: usize = 32_000_000;

/// An opaque RGBA canvas.
///
/// Paint canvas pixels are stored as `Color32` with alpha 255. Imported
/// transparent images are composited over white, which matches how a Paint
/// canvas behaves and keeps every blend and texture upload exact.
#[derive(Clone, Debug)]
pub struct Document {
    width: usize,
    height: usize,
    pixels: Vec<Color32>,
    dirty: Option<RectI>,
}

#[derive(Debug)]
pub enum ImageError {
    Io(std::io::Error),
    Image(image::ImageError),
    TooLarge { width: usize, height: usize },
    BufferSize,
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::Image(err) => write!(f, "{err}"),
            Self::TooLarge { width, height } => write!(
                f,
                "{width} x {height} is too large (max {MAX_DIMENSION} per side and {MAX_PIXELS} pixels)"
            ),
            Self::BufferSize => write!(f, "image buffer has the wrong size"),
        }
    }
}

impl std::error::Error for ImageError {}

impl From<std::io::Error> for ImageError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<image::ImageError> for ImageError {
    fn from(value: image::ImageError) -> Self {
        Self::Image(value)
    }
}

impl Document {
    pub fn new(width: usize, height: usize, background: Color32) -> Self {
        let width = width.clamp(1, MAX_DIMENSION);
        let height = height.clamp(1, MAX_DIMENSION);
        let background = Color32::from_rgb(background.r(), background.g(), background.b());
        Self {
            width,
            height,
            pixels: vec![background; width * height],
            dirty: Some(RectI::new(0, 0, width as i32, height as i32)),
        }
    }

    /// Load any format supported by the `image` crate, flattened over white.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ImageError> {
        let image = image::open(path)?;
        Self::from_dynamic_image(image)
    }

    pub fn from_dynamic_image(image: image::DynamicImage) -> Result<Self, ImageError> {
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        Self::from_rgba8(width as usize, height as usize, rgba.as_raw())
    }

    pub fn from_rgba8(width: usize, height: usize, rgba: &[u8]) -> Result<Self, ImageError> {
        if width == 0
            || height == 0
            || width > MAX_DIMENSION
            || height > MAX_DIMENSION
            || width.saturating_mul(height) > MAX_PIXELS
        {
            return Err(ImageError::TooLarge { width, height });
        }
        if rgba.len() != width * height * 4 {
            return Err(ImageError::BufferSize);
        }

        let mut pixels = Vec::with_capacity(width * height);
        for chunk in rgba.chunks_exact(4) {
            let a = chunk[3] as u32;
            if a == 255 {
                pixels.push(Color32::from_rgb(chunk[0], chunk[1], chunk[2]));
            } else {
                // Composite over white, in straight sRGB (the same arithmetic browsers use).
                let over = |c: u8| -> u8 { ((c as u32 * a + 255 * (255 - a)) / 255) as u8 };
                pixels.push(Color32::from_rgb(
                    over(chunk[0]),
                    over(chunk[1]),
                    over(chunk[2]),
                ));
            }
        }

        Ok(Self {
            width,
            height,
            pixels,
            dirty: Some(RectI::new(0, 0, width as i32, height as i32)),
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub fn bounds(&self) -> RectI {
        RectI::new(0, 0, self.width as i32, self.height as i32)
    }

    pub fn pixels(&self) -> &[Color32] {
        &self.pixels
    }

    /// Direct access is reserved for painting code that marks its dirty
    /// rectangle afterwards (notably flood fill).
    pub(crate) fn pixels_mut(&mut self) -> &mut [Color32] {
        &mut self.pixels
    }

    pub fn pixel(&self, x: i32, y: i32) -> Color32 {
        if self.bounds().contains(x, y) {
            self.pixels[y as usize * self.width + x as usize]
        } else {
            Color32::WHITE
        }
    }

    pub fn set_pixel(&mut self, x: i32, y: i32, color: Color32) {
        if self.bounds().contains(x, y) {
            let index = y as usize * self.width + x as usize;
            if self.pixels[index] != color {
                self.pixels[index] = color;
                self.mark_dirty(RectI::new(x, y, x + 1, y + 1));
            }
        }
    }

    /// Blend `color` over the existing pixel with the given coverage.
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color32, coverage: f32) {
        if !self.bounds().contains(x, y) || coverage <= 0.0 {
            return;
        }
        let coverage = coverage.min(1.0);
        if coverage >= 0.999 {
            self.set_pixel(x, y, color);
            return;
        }
        let index = y as usize * self.width + x as usize;
        let dst = self.pixels[index];
        let mixed = Color32::from_rgb(
            mix_channel(dst.r(), color.r(), coverage),
            mix_channel(dst.g(), color.g(), coverage),
            mix_channel(dst.b(), color.b(), coverage),
        );
        if mixed != dst {
            self.pixels[index] = mixed;
            self.mark_dirty(RectI::new(x, y, x + 1, y + 1));
        }
    }

    pub fn fill_rect(&mut self, rect: RectI, color: Color32) {
        let rect = rect.clamp_to(self.width, self.height);
        if rect.is_empty() || color == Color32::TRANSPARENT {
            return;
        }
        for y in rect.y0..rect.y1 {
            let start = y as usize * self.width + rect.x0 as usize;
            let end = start + rect.width() as usize;
            self.pixels[start..end].fill(color);
        }
        self.mark_dirty(rect);
    }

    pub fn fill_all(&mut self, color: Color32) {
        self.pixels
            .fill(Color32::from_rgb(color.r(), color.g(), color.b()));
        self.mark_all_dirty();
    }

    /// Blend `pixels` over `rect`, so transparent source pixels reveal the
    /// canvas instead of being dropped.
    pub fn blend_region(&mut self, rect: RectI, pixels: &[Color32]) {
        let rect = rect.clamp_to(self.width, self.height);
        if rect.is_empty() || pixels.len() != rect.area() {
            return;
        }
        for (index, (x, y)) in rect.iter().enumerate() {
            let target = y as usize * self.width + x as usize;
            self.pixels[target] = blend_over(pixels[index], self.pixels[target]);
        }
        self.mark_dirty(rect);
    }

    /// Blend an image over the canvas at `(x, y)`, clipping it to the canvas.
    pub fn blend_image(&mut self, x: i32, y: i32, width: usize, height: usize, pixels: &[Color32]) {
        if width == 0 || height == 0 || pixels.len() != width * height {
            return;
        }
        let mut dirty: Option<RectI> = None;
        for row in 0..height {
            let target_y = y + row as i32;
            if target_y < 0 || target_y >= self.height as i32 {
                continue;
            }
            for column in 0..width {
                let target_x = x + column as i32;
                if target_x < 0 || target_x >= self.width as i32 {
                    continue;
                }
                let source = pixels[row * width + column];
                if source.a() == 0 {
                    continue;
                }
                let index = target_y as usize * self.width + target_x as usize;
                self.pixels[index] = blend_over(source, self.pixels[index]);
                let pixel = RectI::new(target_x, target_y, target_x + 1, target_y + 1);
                dirty = Some(dirty.map_or(pixel, |dirty| dirty.union(pixel)));
            }
        }
        if let Some(dirty) = dirty {
            self.mark_dirty(dirty);
        }
    }

    pub fn replace_region(&mut self, rect: RectI, pixels: &[Color32]) {
        let rect = rect.clamp_to(self.width, self.height);
        if rect.is_empty() || pixels.len() != rect.area() {
            return;
        }
        for (row, y) in (rect.y0..rect.y1).enumerate() {
            let src = &pixels[row * rect.width() as usize..(row + 1) * rect.width() as usize];
            let dst_start = y as usize * self.width + rect.x0 as usize;
            self.pixels[dst_start..dst_start + src.len()].copy_from_slice(src);
        }
        self.mark_dirty(rect);
    }

    pub fn region(&self, rect: RectI) -> Vec<Color32> {
        let rect = rect.clamp_to(self.width, self.height);
        let mut out = Vec::with_capacity(rect.area());
        for y in rect.y0..rect.y1 {
            let start = y as usize * self.width + rect.x0 as usize;
            out.extend_from_slice(&self.pixels[start..start + rect.width() as usize]);
        }
        out
    }

    pub fn mark_dirty(&mut self, rect: RectI) {
        let rect = rect.clamp_to(self.width, self.height);
        if rect.is_empty() {
            return;
        }
        self.dirty = Some(match self.dirty {
            Some(dirty) => dirty.union(rect),
            None => rect,
        });
    }

    pub fn mark_all_dirty(&mut self) {
        self.dirty = Some(self.bounds());
    }

    pub fn dirty(&self) -> Option<RectI> {
        self.dirty
    }

    pub fn take_dirty(&mut self) -> Option<RectI> {
        self.dirty.take()
    }

    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for pixel in &self.pixels {
            out.extend_from_slice(&[pixel.r(), pixel.g(), pixel.b(), 255]);
        }
        out
    }

    /// Reframe the canvas to `rect` in the current coordinate space. Content
    /// keeps its position, anything outside `rect` is dropped, and the new area
    /// is filled with `background`.
    pub fn resize_to(&mut self, rect: RectI, background: Color32) {
        let width = rect.width() as usize;
        let height = rect.height() as usize;
        if width == 0 || height == 0 {
            return;
        }
        let background = Color32::from_rgb(background.r(), background.g(), background.b());
        let (old_width, old_height) = (self.width as i32, self.height as i32);
        let mut pixels = vec![background; width * height];
        for y in 0..height {
            let source_y = y as i32 + rect.y0;
            if !(0..old_height).contains(&source_y) {
                continue;
            }
            let from_x = rect.x0.max(0);
            let to_x = (rect.x0 + width as i32).min(old_width);
            if to_x <= from_x {
                continue;
            }
            let target_x = (from_x - rect.x0) as usize;
            let count = (to_x - from_x) as usize;
            let source = source_y as usize * self.width + from_x as usize;
            let target = y * width + target_x;
            pixels[target..target + count].copy_from_slice(&self.pixels[source..source + count]);
        }
        self.width = width;
        self.height = height;
        self.pixels = pixels;
        self.mark_all_dirty();
    }

    /// Mirror the canvas left to right.
    pub fn flip_horizontal(&mut self) {
        for y in 0..self.height {
            let row = y * self.width;
            for x in 0..self.width / 2 {
                self.pixels.swap(row + x, row + self.width - 1 - x);
            }
        }
        self.mark_all_dirty();
    }

    /// Mirror the canvas top to bottom.
    pub fn flip_vertical(&mut self) {
        for y in 0..self.height / 2 {
            let top = y * self.width;
            let bottom = (self.height - 1 - y) * self.width;
            for x in 0..self.width {
                self.pixels.swap(top + x, bottom + x);
            }
        }
        self.mark_all_dirty();
    }

    /// Rotate the canvas a quarter turn clockwise, swapping its dimensions.
    pub fn rotate_90_cw(&mut self) {
        let (width, height) = (self.width, self.height);
        let mut pixels = vec![Color32::TRANSPARENT; width * height];
        for y in 0..height {
            for x in 0..width {
                pixels[x * height + (height - 1 - y)] = self.pixels[y * width + x];
            }
        }
        self.pixels = pixels;
        self.width = height;
        self.height = width;
        self.mark_all_dirty();
    }

    /// Rotate the canvas a quarter turn counter-clockwise.
    pub fn rotate_90_ccw(&mut self) {
        let (width, height) = (self.width, self.height);
        let mut pixels = vec![Color32::TRANSPARENT; width * height];
        for y in 0..height {
            for x in 0..width {
                pixels[(width - 1 - x) * height + y] = self.pixels[y * width + x];
            }
        }
        self.pixels = pixels;
        self.width = height;
        self.height = width;
        self.mark_all_dirty();
    }

    /// Rotate the canvas half a turn.
    pub fn rotate_180(&mut self) {
        self.pixels.reverse();
        self.mark_all_dirty();
    }

    /// Save as PNG regardless of the path's extension.
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), ImageError> {
        let buffer =
            image::RgbaImage::from_raw(self.width as u32, self.height as u32, self.to_rgba8())
                .ok_or(ImageError::BufferSize)?;
        buffer.save_with_format(path, image::ImageFormat::Png)?;
        Ok(())
    }
}

/// Composite premultiplied `source` over `destination`.
pub(crate) fn blend_over(source: Color32, destination: Color32) -> Color32 {
    if source.a() == 0 {
        return destination;
    }
    let inverse = 255 - source.a() as u32;
    let mix = |src: u8, dst: u8| -> u8 {
        (src as u32 + (dst as u32 * inverse + 127) / 255).min(255) as u8
    };
    Color32::from_rgba_premultiplied(
        mix(source.r(), destination.r()),
        mix(source.g(), destination.g()),
        mix(source.b(), destination.b()),
        mix(source.a(), destination.a()),
    )
}

fn mix_channel(a: u8, b: u8, t: f32) -> u8 {
    let value = a as f32 + (b as f32 - a as f32) * t;
    value.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_canvas_is_opaque_and_dirty() {
        let doc = Document::new(20, 10, Color32::WHITE);
        assert_eq!(doc.size(), (20, 10));
        assert!(doc.pixels().iter().all(|p| *p == Color32::WHITE));
        assert_eq!(doc.dirty(), Some(RectI::new(0, 0, 20, 10)));
    }

    #[test]
    fn transparent_import_composites_over_white() {
        let rgba = [255, 0, 0, 0, 0, 0, 255, 255, 255, 0, 0, 128];
        let doc = Document::from_rgba8(3, 1, &rgba).unwrap();
        assert_eq!(doc.pixel(0, 0), Color32::WHITE);
        assert_eq!(doc.pixel(1, 0), Color32::BLUE);
        let pink = doc.pixel(2, 0);
        assert!(pink.r() == 255 && pink.g() < 130 && pink.b() < 130);
    }

    #[test]
    fn blending_shows_the_canvas_through_transparent_pixels() {
        let mut doc = Document::new(2, 1, Color32::from_rgb(200, 0, 0));
        let float = [
            Color32::from_rgba_unmultiplied(0, 0, 0, 0),
            Color32::from_rgba_unmultiplied(255, 255, 255, 255),
        ];
        doc.blend_region(RectI::new(0, 0, 2, 1), &float);
        assert_eq!(doc.pixel(0, 0), Color32::from_rgb(200, 0, 0));
        assert_eq!(doc.pixel(1, 0), Color32::WHITE);
    }

    #[test]
    fn blending_an_image_clips_to_the_canvas() {
        let mut doc = Document::new(2, 2, Color32::WHITE);
        doc.blend_image(1, 1, 2, 2, &[Color32::RED; 4]);
        assert_eq!(doc.pixel(1, 1), Color32::RED);
        assert_eq!(doc.pixel(0, 0), Color32::WHITE);
    }

    #[test]
    fn blending_a_half_transparent_pixel_mixes_with_the_canvas() {
        let mut doc = Document::new(1, 1, Color32::from_rgb(0, 0, 200));
        let float = [Color32::from_rgba_unmultiplied(200, 0, 0, 128)];
        doc.blend_region(RectI::new(0, 0, 1, 1), &float);
        let mixed = doc.pixel(0, 0);
        assert!(mixed.r() > 80 && mixed.b() > 40, "{mixed:?}");
    }

    #[test]
    fn png_round_trip_preserves_pixels() {
        let mut doc = Document::new(13, 7, Color32::WHITE);
        doc.set_pixel(3, 4, Color32::from_rgb(12, 34, 56));
        doc.fill_rect(RectI::new(8, 1, 11, 3), Color32::from_rgb(200, 100, 50));
        let path = std::env::temp_dir().join(format!("rad-paint-test-{}.png", std::process::id()));
        doc.save_png(&path).unwrap();
        let loaded = Document::open(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(loaded.size(), doc.size());
        assert_eq!(loaded.pixels(), doc.pixels());
    }

    #[test]
    fn shrinking_keeps_the_selected_pixels() {
        let mut doc = Document::new(10, 8, Color32::WHITE);
        doc.set_pixel(2, 1, Color32::RED);
        doc.resize_to(RectI::new(1, 1, 6, 5), Color32::BLACK);
        assert_eq!(doc.size(), (5, 4));
        assert_eq!(doc.pixel(1, 0), Color32::RED);
        assert!(doc.dirty().is_some());
    }

    #[test]
    fn growing_the_canvas_offsets_the_content() {
        let mut doc = Document::new(4, 4, Color32::WHITE);
        doc.set_pixel(0, 0, Color32::RED);
        let background = Color32::from_rgb(200, 100, 50);
        doc.resize_to(RectI::new(-2, -2, 4, 4), background);
        assert_eq!(doc.size(), (6, 6));
        assert_eq!(doc.pixel(2, 2), Color32::RED);
        assert_eq!(doc.pixel(0, 0), background);
    }

    #[test]
    fn resizing_to_an_empty_rect_is_a_no_op() {
        let mut doc = Document::new(4, 4, Color32::WHITE);
        doc.resize_to(RectI::new(2, 2, 2, 2), Color32::BLACK);
        assert_eq!(doc.size(), (4, 4));
    }

    #[test]
    fn rotating_a_quarter_turn_swaps_the_dimensions() {
        let mut doc = Document::new(4, 3, Color32::WHITE);
        doc.set_pixel(0, 0, Color32::RED);
        doc.set_pixel(3, 2, Color32::BLUE);
        doc.rotate_90_cw();
        assert_eq!(doc.size(), (3, 4));
        assert_eq!(doc.pixel(2, 0), Color32::RED);
        assert_eq!(doc.pixel(0, 3), Color32::BLUE);
    }

    #[test]
    fn rotating_back_and_forth_restores_the_canvas() {
        let mut doc = Document::new(5, 3, Color32::WHITE);
        doc.set_pixel(1, 2, Color32::RED);
        let before = doc.pixels().to_vec();
        doc.rotate_90_cw();
        doc.rotate_90_ccw();
        assert_eq!(doc.size(), (5, 3));
        assert_eq!(doc.pixels(), before.as_slice());
    }

    #[test]
    fn flipping_mirrors_the_pixels() {
        let mut doc = Document::new(4, 2, Color32::WHITE);
        doc.set_pixel(0, 0, Color32::RED);
        doc.flip_horizontal();
        assert_eq!(doc.pixel(3, 0), Color32::RED);
        assert_eq!(doc.pixel(0, 0), Color32::WHITE);
        doc.flip_vertical();
        assert_eq!(doc.pixel(3, 1), Color32::RED);
        doc.rotate_180();
        assert_eq!(doc.pixel(0, 0), Color32::RED);
    }

    #[test]
    fn rejects_oversized_images() {
        assert!(matches!(
            Document::from_rgba8(MAX_DIMENSION + 1, 1, &[0; 4 * (MAX_DIMENSION + 1)]),
            Err(ImageError::TooLarge { .. })
        ));
    }

    #[test]
    fn region_replacement_is_clipped_and_exact() {
        let mut doc = Document::new(4, 4, Color32::WHITE);
        doc.replace_region(RectI::new(1, 1, 3, 3), &[Color32::RED; 4]);
        assert_eq!(doc.pixel(1, 1), Color32::RED);
        assert_eq!(doc.pixel(2, 2), Color32::RED);
        assert_eq!(doc.pixel(3, 3), Color32::WHITE);
        assert_eq!(doc.pixel(0, 1), Color32::WHITE);
    }
}
