//! What a data widget needs to take drops between its own rows. The gesture itself
//! is `Cx::start_drag`; see `crates/sagui/docs/drag-and-drop.md`.

use sagui_core::geometry::Rect;
use sagui_core::render::PaintCx;

/// Where a drop at some height of a row would go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropEdge {
    /// Above the row.
    Before,
    /// Onto the row, such as into a tree node.
    Into,
    /// Below the row.
    After,
}

/// Which part of `row` the height `y` is in: the upper or lower half, or, when the
/// row also takes drops `into` it, the upper quarter, the middle or the lower one.
pub fn drop_edge(y: f64, row: Rect, into: bool) -> DropEdge {
    let edge = row.height() * if into { 0.25 } else { 0.5 };
    if y < row.y0 + edge {
        DropEdge::Before
    } else if y >= row.y1 - edge {
        DropEdge::After
    } else {
        DropEdge::Into
    }
}

/// Paints where a drop would land: a line between rows, from the left of `row` (move
/// its `x0` in for a tree level), or an outline around it for [`DropEdge::Into`].
pub fn paint_drop_mark(cx: &mut PaintCx<'_>, row: Rect, edge: DropEdge) {
    let theme = cx.theme();
    let (color, width) = (theme.colors.accent, f64::from(theme.button.focus_width));
    let y = match edge {
        DropEdge::Before => row.y0,
        DropEdge::After => row.y1,
        DropEdge::Into => {
            let inside = row.inflate(-width * 0.5, -width * 0.5);
            let shape = crate::chrome::rounded(inside, theme.row.radius);
            cx.stroke_rounded_rect(shape, color, width);
            return;
        }
    };
    cx.fill_rect(
        Rect::new(row.x0, y - width * 0.5, row.x1, y + width * 0.5),
        color,
    );
}
