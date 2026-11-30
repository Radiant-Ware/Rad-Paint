//! Rad Paint: a small, cross-platform paint program.

pub mod app;
pub mod document;
pub mod geom;
pub mod history;
pub mod icons;
pub mod paint;
mod text;
pub mod theme;
pub mod tools;

pub use app::{PaintApp, app_icon, app_icon_at};
