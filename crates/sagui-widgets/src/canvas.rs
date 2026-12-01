//! Custom 2D drawing `Canvas` widget that exposes `PaintCx` directly to user code.

use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct Canvas {
    width: f64,
    height: f64,
    paint_fn: Box<dyn Fn(&mut PaintCx<'_>, Rect)>,
    out_id: Option<*mut NodeId>,
}

/// Creates a custom 2D drawing `Canvas` of `(width, height)` that invokes `paint_fn` during paint.
pub fn canvas(
    width: f64,
    height: f64,
    paint_fn: impl Fn(&mut PaintCx<'_>, Rect) + 'static,
) -> Canvas {
    Canvas {
        width,
        height,
        paint_fn: Box::new(paint_fn),
        out_id: None,
    }
}

impl Canvas {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct CanvasWidget {
    width: f64,
    height: f64,
    paint_fn: Box<dyn Fn(&mut PaintCx<'_>, Rect)>,
}

impl View for Canvas {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            CanvasWidget {
                width: self.width,
                height: self.height,
                paint_fn: self.paint_fn,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for CanvasWidget {
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        Size::new(
            self.width.min(constraints.max.width),
            self.height.min(constraints.max.height),
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        cx.with_clip(bounds, |cx| {
            (self.paint_fn)(cx, bounds);
        });
    }
}
