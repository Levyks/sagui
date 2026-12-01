use crate::layout::Layout;
use crate::render::PaintCx;

/// Base trait for UI elements in the `sagui` widget tree.
pub trait View: Layout {
    fn paint(&self, cx: &mut PaintCx<'_>);
}
