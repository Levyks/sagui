use crate::color::{Brush, Color};
use crate::geometry::{Affine, Point, Rect, RoundedRect, Size};
use crate::style::{FontSpec, Theme};
use std::sync::Arc;

/// Straight-alpha RGBA8 bitmap image (`width * height * 4` bytes).
#[derive(Debug, Clone)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl ImageData {
    pub fn from_rgba(width: u32, height: u32, rgba: impl Into<Arc<[u8]>>) -> Self {
        Self {
            width,
            height,
            rgba: rgba.into(),
        }
    }
}

impl PartialEq for ImageData {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && (Arc::ptr_eq(&self.rgba, &other.rgba) || self.rgba == other.rgba)
    }
}

/// Retained immediate-mode draw command recorded per widget and replayed by backends.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderCommand {
    PushTransform(Affine),
    PopTransform,
    PushClip(Rect),
    PopClip,
    FillRect {
        rect: Rect,
        brush: Brush,
    },
    FillRoundedRect {
        rect: RoundedRect,
        brush: Brush,
    },
    StrokeRect {
        rect: Rect,
        brush: Brush,
        width: f64,
    },
    StrokeRoundedRect {
        rect: RoundedRect,
        brush: Brush,
        width: f64,
    },
    DrawLine {
        p0: Point,
        p1: Point,
        color: Color,
        width: f64,
    },
    FillCircle {
        center: Point,
        radius: f64,
        color: Color,
    },
    StrokeCircle {
        center: Point,
        radius: f64,
        color: Color,
        width: f64,
    },
    DrawImage {
        rect: Rect,
        image: ImageData,
    },
    DrawText {
        text: String,
        origin: Point,
        font_size: f64,
        font: FontSpec,
        color: Color,
    },
}

/// Recorded command stream for a frame or cached visual subtree.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RenderList {
    commands: Vec<RenderCommand>,
}

impl RenderList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }

    pub fn push(&mut self, cmd: RenderCommand) {
        self.commands.push(cmd);
    }

    pub fn commands(&self) -> &[RenderCommand] {
        &self.commands
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn extend_from(&mut self, other: &RenderList) {
        self.commands.extend_from_slice(&other.commands);
    }
}

/// Simple text measurement interface used during layout.
pub trait TextMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size;
}

impl TextMeasurer for Box<dyn TextMeasurer> {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        (**self).measure_text(text, font_size)
    }
}

/// Fast approximate text measurer used as a default when no font engine is plugged in.
#[derive(Debug, Default, Clone, Copy)]
pub struct ApproximateTextMeasurer;

impl TextMeasurer for ApproximateTextMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        let char_count = text.chars().count() as f64;
        Size::new(char_count * font_size * 0.56, font_size * 1.25)
    }
}

/// Context passed to widgets during `paint`; records commands into a `RenderList`.
pub struct PaintCx<'a> {
    list: &'a mut RenderList,
    dpi_scale: f64,
    theme: Theme,
}

impl<'a> PaintCx<'a> {
    pub fn new(list: &'a mut RenderList, dpi_scale: f64) -> Self {
        Self {
            list,
            dpi_scale,
            theme: Theme::LIGHT,
        }
    }

    pub fn with_theme(list: &'a mut RenderList, dpi_scale: f64, theme: Theme) -> Self {
        Self {
            list,
            dpi_scale,
            theme,
        }
    }

    #[inline]
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    #[inline]
    pub fn dpi_scale(&self) -> f64 {
        self.dpi_scale
    }

    pub fn fill_rect(&mut self, rect: Rect, brush: impl Into<Brush>) {
        self.list.push(RenderCommand::FillRect {
            rect,
            brush: brush.into(),
        });
    }

    pub fn fill_rounded_rect(&mut self, rect: RoundedRect, brush: impl Into<Brush>) {
        self.list.push(RenderCommand::FillRoundedRect {
            rect,
            brush: brush.into(),
        });
    }

    pub fn stroke_rect(&mut self, rect: Rect, brush: impl Into<Brush>, width: f64) {
        self.list.push(RenderCommand::StrokeRect {
            rect,
            brush: brush.into(),
            width,
        });
    }

    pub fn stroke_rounded_rect(&mut self, rect: RoundedRect, brush: impl Into<Brush>, width: f64) {
        self.list.push(RenderCommand::StrokeRoundedRect {
            rect,
            brush: brush.into(),
            width,
        });
    }

    pub fn draw_line(&mut self, p0: Point, p1: Point, color: Color, width: f64) {
        self.list.push(RenderCommand::DrawLine {
            p0,
            p1,
            color,
            width,
        });
    }

    pub fn fill_circle(&mut self, center: Point, radius: f64, color: Color) {
        self.list.push(RenderCommand::FillCircle {
            center,
            radius,
            color,
        });
    }

    pub fn stroke_circle(&mut self, center: Point, radius: f64, color: Color, width: f64) {
        self.list.push(RenderCommand::StrokeCircle {
            center,
            radius,
            color,
            width,
        });
    }

    pub fn draw_image(&mut self, rect: Rect, image: ImageData) {
        self.list.push(RenderCommand::DrawImage { rect, image });
    }

    pub fn draw_text(
        &mut self,
        text: impl Into<String>,
        origin: Point,
        font_size: f64,
        color: Color,
    ) {
        self.draw_text_styled(text, origin, font_size, FontSpec::default(), color);
    }

    pub fn draw_text_styled(
        &mut self,
        text: impl Into<String>,
        origin: Point,
        font_size: f64,
        font: FontSpec,
        color: Color,
    ) {
        self.list.push(RenderCommand::DrawText {
            text: text.into(),
            origin,
            font_size,
            font,
            color,
        });
    }

    pub fn with_clip(&mut self, rect: Rect, f: impl FnOnce(&mut Self)) {
        self.list.push(RenderCommand::PushClip(rect));
        f(self);
        self.list.push(RenderCommand::PopClip);
    }
}

/// Backend contract implemented by `sagui-wgpu`, `sagui-sw`, `sagui-gdi`, and `sagui-headless`.
pub trait Renderer {
    fn begin_frame(&mut self, width: u32, height: u32, dpi_scale: f64, clear: Color);

    /// Optional partial-frame start clipped to `dirty` (in logical DIPs).
    /// Backends that preserve their backbuffer (e.g. `sagui-sw`, `sagui-gdi`) override this to
    /// clear and rasterize only pixels inside `dirty`; swapchain GPU backends default to full frame.
    fn begin_frame_dirty(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f64,
        clear: Color,
        _dirty: Option<Rect>,
    ) {
        self.begin_frame(width, height, dpi_scale, clear);
    }

    fn replay(&mut self, list: &RenderList);
    fn end_frame(&mut self);
}
