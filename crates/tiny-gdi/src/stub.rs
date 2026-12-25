//! Non-Windows stub so `tiny-gdi` compiles cleanly in cross-platform workspaces.

use crate::{GdiError, RectF, Rgba, SizeF};

pub struct GdiCanvas;

impl GdiCanvas {
    pub fn new(_width: u32, _height: u32, _dpi_scale: f32) -> Result<Self, GdiError> {
        Err(GdiError::UnsupportedPlatform)
    }
    pub fn resize(&mut self, _w: u32, _h: u32, _dpi: f32) -> Result<bool, GdiError> {
        Err(GdiError::UnsupportedPlatform)
    }
    pub fn width(&self) -> u32 {
        0
    }
    pub fn height(&self) -> u32 {
        0
    }
    pub fn dpi_scale(&self) -> f32 {
        1.0
    }
    pub fn pixels_bgra(&self) -> &[u8] {
        &[]
    }
    pub fn reset_clip(&mut self) {}
    pub fn push_clip(&mut self, _rect: RectF) {}
    pub fn pop_clip(&mut self) {}
    pub fn clear(&mut self, _color: Rgba) {}
    pub fn fill_rect(&mut self, _rect: RectF, _color: Rgba) {}
    pub fn fill_rounded_rect(&mut self, _rect: RectF, _radius: f32, _color: Rgba) {}
    pub fn stroke_rect(&mut self, _rect: RectF, _color: Rgba, _width: f32) {}
    pub fn stroke_rounded_rect(&mut self, _rect: RectF, _radius: f32, _color: Rgba, _width: f32) {}
    pub fn draw_line(&mut self, _x0: f32, _y0: f32, _x1: f32, _y1: f32, _color: Rgba, _width: f32) {
    }
    pub fn fill_circle(&mut self, _cx: f32, _cy: f32, _radius: f32, _color: Rgba) {}
    pub fn stroke_circle(&mut self, _cx: f32, _cy: f32, _radius: f32, _color: Rgba, _width: f32) {}
    pub fn draw_image_rgba(&mut self, _rect: RectF, _img_w: u32, _img_h: u32, _rgba: &[u8]) {}
    pub fn draw_text(&mut self, _text: &str, _x: f32, _y: f32, _font_size: f32, _color: Rgba) {}
    #[allow(clippy::too_many_arguments)]
    pub fn set_text_spacing(&mut self, _letter: i16, _tabular: bool) {}

    pub fn draw_text_styled(
        &mut self,
        _text: &str,
        _x: f32,
        _y: f32,
        _font_size: f32,
        _family: &str,
        _weight: u16,
        _color: Rgba,
    ) {
    }
    pub fn fill_shape(&mut self, _shape: &crate::Shape<'_>, _paint: &crate::Paint<'_>) {}
    pub fn stroke_shape(
        &mut self,
        _shape: &crate::Shape<'_>,
        _paint: &crate::Paint<'_>,
        _stroke: &crate::Stroke<'_>,
    ) {
    }
    pub fn flush(&mut self) {}
    pub fn present_to_hwnd(
        &mut self,
        _hwnd: isize,
        _dirty_px: Option<(i32, i32, i32, i32)>,
    ) -> bool {
        false
    }
}

pub struct GdiTextMeasurer;

impl GdiTextMeasurer {
    pub fn new() -> Result<Self, GdiError> {
        Err(GdiError::UnsupportedPlatform)
    }
    pub fn with_family(_family: impl Into<String>) -> Result<Self, GdiError> {
        Err(GdiError::UnsupportedPlatform)
    }
    pub fn measure_text(&self, text: &str, font_size: f32) -> SizeF {
        SizeF::new(
            text.chars().count() as f32 * font_size * 0.56,
            font_size * 1.25,
        )
    }
    pub fn set_dpi_scale(&self, _dpi_scale: f32) {}
    pub fn baseline(&self, _font_size: f32, _family: &str, _weight: u16) -> Option<f32> {
        None
    }
    pub fn set_text_spacing(&self, _letter: i16, _tabular: bool) {}

    pub fn measure_text_styled(
        &self,
        text: &str,
        font_size: f32,
        _family: &str,
        _weight: u16,
    ) -> SizeF {
        self.measure_text(text, font_size)
    }
}

/// There is no GDI here to hand a font to.
pub fn add_memory_font(_family: &str, _bytes: &[u8]) -> bool {
    false
}
