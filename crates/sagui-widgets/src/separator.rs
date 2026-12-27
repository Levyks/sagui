//! Horizontal and vertical `Separator` divider widgets.

use crate::stack::Orientation;
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct Separator {
    modifiers: sagui_core::tree::Modifiers,
    orientation: Orientation,
    thickness: f64,
    margin: Option<f64>,
}

/// Horizontal 1px divider line.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn hseparator() -> Separator {
    Separator {
        modifiers: Default::default(),
        orientation: Orientation::Horizontal,
        thickness: 1.0,
        margin: None,
    }
}

/// Vertical 1px divider line.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn vseparator() -> Separator {
    Separator {
        modifiers: Default::default(),
        orientation: Orientation::Vertical,
        thickness: 1.0,
        margin: None,
    }
}

impl Separator {
    #[inline(never)]
    pub fn thickness(mut self, px: f64) -> Self {
        self.thickness = px.max(1.0);
        self
    }

    #[inline(never)]
    pub fn line_margin(mut self, px: f64) -> Self {
        self.margin = Some(px.max(0.0));
        self
    }
}

struct SeparatorWidget {
    orientation: Orientation,
    thickness: f64,
    margin: Option<f64>,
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
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let margin = self.margin.unwrap_or(theme.metrics.gap_label.into());
        let cross = self.thickness + margin * 2.0;
        match self.orientation {
            Orientation::Horizontal => {
                let w = if constraints.max.width.is_finite() {
                    constraints.max.width
                } else {
                    f64::from(theme.metrics.control_height) * 4.0
                };
                Size::new(w, cross)
            }
            Orientation::Vertical => {
                let h = if constraints.max.height.is_finite() {
                    constraints.max.height
                } else {
                    f64::from(theme.metrics.control_height)
                };
                Size::new(cross, h)
            }
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let color = cx.theme().colors.hairline;
        let scale = cx.dpi_scale();
        // Start on a device pixel so a hairline stays one crisp pixel wide.
        let snap = |v: f64| (v * scale).floor() / scale;
        let line = match self.orientation {
            Orientation::Horizontal => {
                let y = snap(bounds.y0 + (bounds.height() - self.thickness) * 0.5);
                Rect::new(bounds.x0, y, bounds.x1, y + self.thickness)
            }
            Orientation::Vertical => {
                let x = snap(bounds.x0 + (bounds.width() - self.thickness) * 0.5);
                Rect::new(x, bounds.y0, x + self.thickness, bounds.y1)
            }
        };
        cx.fill_rect(line, color);
    }
}
