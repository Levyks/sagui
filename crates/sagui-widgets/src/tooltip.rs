use sagui_core::color::Color;
use sagui_core::event::{Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};

pub struct ToolTip<C> {
    child: C,
    text: String,
}

/// Wraps a child view so hovering over it displays a floating tooltip overlay.
pub fn tooltip<C: View>(child: C, text: impl Into<String>) -> ToolTip<C> {
    ToolTip {
        child,
        text: text.into(),
    }
}

struct ToolTipWidget {
    text: String,
    showing: bool,
}

impl<C: View> View for ToolTip<C> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child_id = self.child.build(tree);
        tree.insert_widget(
            ToolTipWidget {
                text: self.text,
                showing: false,
            },
            smallvec![child_id],
        )
    }
}

impl Widget for ToolTipWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        children
            .first()
            .map(|&c| cx.measure_child(c, constraints))
            .unwrap_or(Size::ZERO)
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerMove { pos, .. } => {
                if bounds.contains(pos) && !self.showing {
                    self.showing = true;
                    let text = self.text.clone();
                    cx.open_popup(
                        Point::new(bounds.x0, bounds.y1 + 6.0),
                        ToolTipBubble { text },
                    );
                }
            }
            Event::PointerLeave => {
                if self.showing {
                    self.showing = false;
                    cx.close_popups();
                }
            }
            _ => {}
        }
        Propagation::Continue
    }
}

struct ToolTipBubble {
    text: String,
}

impl View for ToolTipBubble {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(ToolTipBubbleWidget { text: self.text }, SmallVec::new())
    }
}

struct ToolTipBubbleWidget {
    text: String,
}

impl Widget for ToolTipBubbleWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        let ts = cx.measure_text(&self.text, 12.5);
        Size::new(ts.width + 16.0, ts.height + 10.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let rr = RoundedRect::from_rect(bounds, 5.0);
        cx.fill_rounded_rect(rr, Color::from_hex(0x0F172A));
        cx.stroke_rounded_rect(rr, Color::from_hex(0x334155), 1.0);
        cx.draw_text(
            self.text.clone(),
            Point::new(bounds.x0 + 8.0, bounds.y0 + 5.0),
            12.5,
            Color::WHITE,
        );
    }
}
