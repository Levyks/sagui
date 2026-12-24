//! Text measured by Android, cached because each measurement leaves Rust.

use sagui_core::geometry::Size;
use sagui_core::render::TextMeasurer;
use sagui_core::style::{FontFamily, FontSpec};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Widths kept for one font and size before they are forgotten.
const CACHED_WIDTHS: usize = 4096;
/// The least height of a line, in font sizes. Widgets place text as desktop fonts
/// need, whose lines are about this high. Roboto's are lower, so without the same
/// room above and below it would stand too high next to a check box.
const LINE: f64 = 4.0 / 3.0;

/// The system's fonts. Sizes and results are in physical pixels.
pub trait Fonts {
    /// Makes `font` known as `id`. `None` stands for the application's own family,
    /// or the system font.
    fn define(&self, id: u32, family: Option<&str>, monospace: bool, font: &FontSpec);
    /// Ascent and line height.
    fn metrics(&self, id: u32, size: f32) -> (f32, f32);
    fn width(&self, id: u32, size: f32, text: &str) -> f32;
}

struct Face {
    ascent: f64,
    height: f64,
    widths: HashMap<Box<str>, f64>,
}

struct Text {
    fonts: Box<dyn Fonts>,
    scale: f64,
    known: Vec<FontSpec>,
    /// By font and the bits of the size in pixels.
    faces: HashMap<(u32, u32), Face>,
}

impl Text {
    fn id(&mut self, font: &FontSpec) -> u32 {
        if let Some(id) = self.known.iter().position(|known| known == font) {
            return id as u32;
        }
        let id = self.known.len() as u32;
        self.known.push(font.clone());
        let family = match &font.family {
            FontFamily::Named(name) => Some(name.as_ref()),
            FontFamily::System | FontFamily::Monospace => None,
        };
        let monospace = font.family == FontFamily::Monospace;
        self.fonts.define(id, family, monospace, font);
        id
    }

    fn face(&mut self, id: u32, px: f32) -> &mut Face {
        let fonts = &self.fonts;
        self.faces.entry((id, px.to_bits())).or_insert_with(|| {
            let (ascent, height) = fonts.metrics(id, px);
            let height = f64::from(height);
            let line = height.max(f64::from(px) * LINE);
            Face {
                ascent: f64::from(ascent) + (line - height) * 0.5,
                height: line,
                widths: HashMap::new(),
            }
        })
    }

    fn width(&mut self, id: u32, px: f32, text: &str) -> f64 {
        if let Some(&width) = self.face(id, px).widths.get(text) {
            return width;
        }
        let width = f64::from(self.fonts.width(id, px, text));
        let widths = &mut self.face(id, px).widths;
        if widths.len() >= CACHED_WIDTHS {
            widths.clear();
        }
        widths.insert(text.into(), width);
        width
    }
}

/// Shared by the measurer and the encoder, so that both mean the same font.
#[derive(Clone)]
pub struct SharedText(Rc<RefCell<Text>>);

impl SharedText {
    pub fn new(fonts: impl Fonts + 'static) -> Self {
        Self(Rc::new(RefCell::new(Text {
            fonts: Box::new(fonts),
            scale: 1.0,
            known: Vec::new(),
            faces: HashMap::new(),
        })))
    }

    /// The font's id, its size in pixels and its ascent in pixels.
    pub fn resolve(&self, font: &FontSpec, size: f64, scale: f64) -> (u32, f32, f64) {
        let mut text = self.0.borrow_mut();
        let px = (size * scale) as f32;
        let id = text.id(font);
        (id, px, text.face(id, px).ascent)
    }

    fn measure(&self, content: &str, size: f64, font: &FontSpec) -> Size {
        let mut text = self.0.borrow_mut();
        let scale = text.scale;
        let px = (size * scale) as f32;
        let id = text.id(font);
        let height = text.face(id, px).height;
        let width = text.width(id, px, content);
        Size::new(width / scale, height / scale)
    }
}

impl TextMeasurer for SharedText {
    fn set_dpi_scale(&mut self, dpi_scale: f64) {
        let mut text = self.0.borrow_mut();
        if text.scale != dpi_scale {
            text.scale = dpi_scale;
            text.faces.clear();
        }
    }

    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.measure(text, font_size, &FontSpec::default())
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        self.measure(text, font_size, font)
    }

    fn baseline(&self, font_size: f64, font: &FontSpec) -> Option<f64> {
        let scale = self.0.borrow().scale;
        Some(self.resolve(font, font_size, scale).2 / scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct LowFonts;

    impl Fonts for LowFonts {
        fn define(&self, _: u32, _: Option<&str>, _: bool, _: &FontSpec) {}
        fn metrics(&self, _: u32, size: f32) -> (f32, f32) {
            (size, size)
        }
        fn width(&self, _: u32, _: f32, _: &str) -> f32 {
            10.0
        }
    }

    #[test]
    fn a_low_font_gets_the_same_room_above_and_below() {
        let mut text = SharedText::new(LowFonts);
        text.set_dpi_scale(2.0);
        let height = text.measure_text("a", 12.0).height;
        let baseline = text.baseline(12.0, &FontSpec::default()).unwrap();
        assert!((height - 16.0).abs() < 1e-6);
        assert!((baseline - 14.0).abs() < 1e-6);
        assert_eq!(text.measure_text("a", 12.0).width, 5.0);
    }
}
