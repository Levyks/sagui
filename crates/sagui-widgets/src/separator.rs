//! Horizontal and vertical `Separator` divider widgets.

use crate::stack::Orientation;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct Separator {
    modifiers: sagui_core::tree::Modifiers,
    orientation: Orientation,
    thickness: f64,
    margin: f64,
}

/// Horizontal 1px divider line.
pub fn hseparator() -> Separator {
    Separator {
        modifiers: Default::default(),
        orientation: Orientation::Horizontal,
        thickness: 1.0,
        margin: 4.0,
    }
}

/// Vertical 1px divider line.
pub fn vseparator() -> Separator {
    Separator {
        modifiers: Default::default(),
        orientation: Orientation::Vertical,
        thickness: 1.0,
        margin: 4.0,
    }
}

impl Separator {
    pub fn thickness(mut self, px: f64) -> Self {
        self.thickness = px.max(1.0);
        self
    }

    pub fn line_margin(mut self, px: f64) -> Self {
        self.margin = px.max(0.0);
        self
    }
}

struct SeparatorWidget {
    orientation: Orientation,
    thickness: f64,
    margin: f64,
}

impl Separator {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Separator {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                SeparatorWidget {
                    orientation: self.orientation,
                    thickness: self.thickness,
                    margin: self.margin,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for SeparatorWidget {
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let cross = self.thickness + self.margin * 2.0;
        match self.orientation {
            Orientation::Horizontal => {
                let w = if constraints.max.width.is_finite() {
                    constraints.max.width
                } else {
                    120.0
                };
                Size::new(w, cross)
            }
            Orientation::Vertical => {
                let h = if constraints.max.height.is_finite() {
                    constraints.max.height
                } else {
                    24.0
                };
                Size::new(cross, h)
            }
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let color = cx.theme().colors.hairline;
        match self.orientation {
            Orientation::Horizontal => {
                let y = bounds.y0 + bounds.height() * 0.5;
                cx.draw_line(
                    Point::new(bounds.x0, y),
                    Point::new(bounds.x1, y),
                    color,
                    self.thickness,
                );
            }
            Orientation::Vertical => {
                let x = bounds.x0 + bounds.width() * 0.5;
                cx.draw_line(
                    Point::new(x, bounds.y0),
                    Point::new(x, bounds.y1),
                    color,
                    self.thickness,
                );
            }
        }
    }
}
