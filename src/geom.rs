//! Small integer geometry types shared by the canvas and the history stack.

use egui::Rect;

/// A half-open rectangle in image pixels: `x0..x1`, `y0..y1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RectI {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl RectI {
    pub const ZERO: Self = Self {
        x0: 0,
        y0: 0,
        x1: 0,
        y1: 0,
    };

    pub fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self { x0, y0, x1, y1 }.normalized()
    }

    /// A rectangle expanded from a float bounding box to whole pixels.
    pub fn from_bounds(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self::new(
            min_x.floor() as i32,
            min_y.floor() as i32,
            max_x.ceil() as i32,
            max_y.ceil() as i32,
        )
    }

    pub fn from_egui(rect: Rect) -> Self {
        Self::from_bounds(rect.min.x, rect.min.y, rect.max.x, rect.max.y)
    }

    pub fn normalized(self) -> Self {
        Self {
            x0: self.x0.min(self.x1),
            y0: self.y0.min(self.y1),
            x1: self.x0.max(self.x1),
            y1: self.y0.max(self.y1),
        }
    }

    pub fn width(self) -> i32 {
        (self.x1 - self.x0).max(0)
    }

    pub fn height(self) -> i32 {
        (self.y1 - self.y0).max(0)
    }

    pub fn is_empty(self) -> bool {
        self.width() == 0 || self.height() == 0
    }

    pub fn area(self) -> usize {
        self.width().max(0) as usize * self.height().max(0) as usize
    }

    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    pub fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
        .normalized()
    }

    pub fn clamp_to(self, width: usize, height: usize) -> Self {
        self.intersect(Self::new(0, 0, width as i32, height as i32))
    }

    pub fn expand(self, amount: f32) -> Self {
        Self::from_bounds(
            self.x0 as f32 - amount,
            self.y0 as f32 - amount,
            self.x1 as f32 + amount,
            self.y1 as f32 + amount,
        )
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }

    pub fn to_egui(self) -> Rect {
        Rect::from_min_max(
            egui::pos2(self.x0 as f32, self.y0 as f32),
            egui::pos2(self.x1 as f32, self.y1 as f32),
        )
    }

    pub fn iter(self) -> impl Iterator<Item = (i32, i32)> {
        let (x0, y0, x1, y1) = (self.x0, self.y0, self.x1, self.y1);
        (y0..y1).flat_map(move |y| (x0..x1).map(move |x| (x, y)))
    }
}
