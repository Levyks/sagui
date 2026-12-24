//! Fonts for tests: every character is half as wide as the font is high.

use crate::text::Fonts;
use sagui_core::style::FontSpec;

pub struct FakeFonts;

impl Fonts for FakeFonts {
    fn define(&self, _: u32, _: Option<&str>, _: bool, _: &FontSpec) {}
    fn metrics(&self, _: u32, size: f32) -> (f32, f32) {
        (size * 0.8, size * 1.2)
    }
    fn width(&self, _: u32, size: f32, text: &str) -> f32 {
        text.chars().count() as f32 * size * 0.5
    }
}
