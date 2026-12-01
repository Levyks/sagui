//! Raster image display widget (`Image`) with `Contain`, `Cover`, and `Fill` scaling modes.

use sagui_core::geometry::{BoxConstraints, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::{ImageData, PaintCx};
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// How an `Image` scales its pixel buffer within its layout bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageFit {
    /// Preserves aspect ratio, fitting completely inside bounds (letterboxed).
    #[default]
    Contain,
    /// Preserves aspect ratio, filling bounds completely (cropped).
    Cover,
    /// Stretches to fill bounds exactly.
    Fill,
}

pub struct Image {
    data: ImageData,
    width: Option<f64>,
    height: Option<f64>,
    fit: ImageFit,
    border: bool,
    out_id: Option<*mut NodeId>,
}

/// Creates a raster `Image` widget from an RGBA `ImageData` buffer.
pub fn image_view(data: ImageData) -> Image {
    Image {
        data,
        width: None,
        height: None,
        fit: ImageFit::Contain,
        border: false,
        out_id: None,
    }
}

impl Image {
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.width = Some(width);
        self.height = Some(height);
        self
    }

    pub fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    pub fn bordered(mut self) -> Self {
        self.border = true;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ImageWidget {
    data: ImageData,
    width: Option<f64>,
    height: Option<f64>,
    fit: ImageFit,
    border: bool,
}

impl View for Image {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            ImageWidget {
                data: self.data,
                width: self.width,
                height: self.height,
                fit: self.fit,
                border: self.border,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for ImageWidget {
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let w = self
            .width
            .unwrap_or(self.data.width as f64)
            .min(constraints.max.width);
        let h = self
            .height
            .unwrap_or(self.data.height as f64)
            .min(constraints.max.height);
        Size::new(w, h)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if self.data.width == 0 || self.data.height == 0 {
            return;
        }
        let img_w = self.data.width as f64;
        let img_h = self.data.height as f64;
        let bw = bounds.width().max(1.0);
        let bh = bounds.height().max(1.0);

        let dest = match self.fit {
            ImageFit::Fill => bounds,
            ImageFit::Contain => {
                let scale = (bw / img_w).min(bh / img_h);
                let dw = img_w * scale;
                let dh = img_h * scale;
                let dx = bounds.x0 + (bw - dw) * 0.5;
                let dy = bounds.y0 + (bh - dh) * 0.5;
                Rect::new(dx, dy, dx + dw, dy + dh)
            }
            ImageFit::Cover => {
                let scale = (bw / img_w).max(bh / img_h);
                let dw = img_w * scale;
                let dh = img_h * scale;
                let dx = bounds.x0 + (bw - dw) * 0.5;
                let dy = bounds.y0 + (bh - dh) * 0.5;
                Rect::new(dx, dy, dx + dw, dy + dh)
            }
        };

        cx.with_clip(bounds, |cx| {
            cx.draw_image(dest, self.data.clone());
        });

        if self.border {
            let theme = *cx.theme();
            cx.stroke_rounded_rect(RoundedRect::from_rect(bounds, 4.0), theme.border, 1.0);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Image,
        ))
    }
}
