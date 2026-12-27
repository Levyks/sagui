//! Shows software-rendered frames on the window's canvas.
//!
//! `softbuffer` would convert every pixel to `0RGB` and back, through copies of
//! the whole frame. The renderer already has the bytes that a canvas takes.

use crate::renderers::sw::tiny_skia::Pixmap;
use crate::sys::platform::web::WindowExtWebSys;
use crate::sys::window::Window;
use sagui_core::geometry::Rect;
use sagui_core::render::{Damage, FrameError};
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{CanvasRenderingContext2d, ContextAttributes2d, HtmlCanvasElement, ImageData};

pub(crate) struct CanvasSurface {
    canvas: HtmlCanvasElement,
    context: CanvasRenderingContext2d,
}

impl CanvasSurface {
    pub(crate) fn new(window: &Window) -> Option<Self> {
        let canvas = window.canvas()?;
        // Windows are opaque on every platform, whatever alpha the frame ends up with.
        let options = ContextAttributes2d::new();
        options.set_alpha(false);
        let context = canvas
            .get_context_with_context_options("2d", &options)
            .ok()??
            .dyn_into()
            .ok()?;
        Some(Self { canvas, context })
    }

    pub(crate) fn resize(&self, width: u32, height: u32) {
        self.canvas.set_width(width);
        self.canvas.set_height(height);
    }

    /// Shows the frame, or only `damage`, which `scale` turns into pixels.
    pub(crate) fn present(
        &self,
        frame: &Pixmap,
        damage: Option<Damage>,
        scale: f64,
    ) -> Result<(), FrameError> {
        // Borrow the frame straight from WebAssembly memory.
        let image = ImageData::new_with_u8_clamped_array(Clamped(frame.data()), frame.width())
            .map_err(|_| FrameError::Failed("canvas image allocation"))?;
        let full = Rect::new(0.0, 0.0, frame.width().into(), frame.height().into());
        let parts = damage.unwrap_or(full.into());
        for part in parts.rects() {
            let area = match damage {
                Some(_) => part.scale_from_origin(scale).expand().intersect(full),
                None => full,
            };
            if area.width() <= 0.0 || area.height() <= 0.0 {
                continue;
            }
            self.context
                .put_image_data_with_dirty_x_and_dirty_y_and_dirty_width_and_dirty_height(
                    &image,
                    0.0,
                    0.0,
                    area.x0,
                    area.y0,
                    area.width(),
                    area.height(),
                )
                .map_err(|_| FrameError::Retry("canvas presentation"))?;
        }
        Ok(())
    }
}
