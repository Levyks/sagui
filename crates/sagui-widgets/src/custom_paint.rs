//! Custom 2D drawing `CustomPaint` widget that exposes `PaintCx` directly to user code.

use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub(crate) type PaintFn = BoxFn<dyn Fn(&mut PaintCx<'_>, Rect)>;

pub struct CustomPaint {
    modifiers: sagui_core::tree::Modifiers,
    width: ReactiveProp<f64>,
    height: ReactiveProp<f64>,
    paint_fn: PaintFn,
}

/// Creates a custom 2D drawing surface of `(width, height)` that invokes `paint_fn` during paint.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn custom_paint(
    width: impl IntoReactive<f64>,
    height: impl IntoReactive<f64>,
    paint_fn: impl Fn(&mut PaintCx<'_>, Rect) + 'static,
) -> CustomPaint {
    CustomPaint {
        modifiers: Default::default(),
        width: width.into_reactive(),
        height: height.into_reactive(),
        paint_fn: BoxFn::new(Box::new(paint_fn)),
    }
}

struct CustomPaintWidget {
    source_width: ReactiveProp<f64>,
    source_height: ReactiveProp<f64>,
    width: f64,
    height: f64,
    layout_changed: bool,
    paint_fn: PaintFn,
}

impl CustomPaint {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for CustomPaint {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                CustomPaintWidget {
                    source_width: self.width,
                    source_height: self.height,
                    width: 0.0,
                    height: 0.0,
                    layout_changed: false,
                    paint_fn: self.paint_fn,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for CustomPaintWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.layout_changed = self.source_width.update(&mut self.width)
                | self.source_height.update(&mut self.height);
            self.layout_changed
        })
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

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
