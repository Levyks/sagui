//! Framed container (`GroupBox`) with an inline header label on its top border.

use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct GroupBox<V: View> {
    title: String,
    child: V,
    padding: Insets,
}

/// Framed container with an inline header label on its top border.
pub fn group_box<V: View>(title: impl Into<String>, child: V) -> GroupBox<V> {
    GroupBox {
        title: title.into(),
        child,
        padding: Insets::uniform(12.0),
    }
}

impl<V: View> GroupBox<V> {
    pub fn padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }
}

struct GroupBoxWidget {
    title: String,
    padding: Insets,
    title_size: Size,
}

impl<V: View> View for GroupBox<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child_id = self.child.build(tree);
        tree.insert_widget(
            GroupBoxWidget {
                title: self.title,
                padding: self.padding,
                title_size: Size::ZERO,
            },
            smallvec![child_id],
        )
    }
}

impl Widget for GroupBoxWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.title_size = cx.measure_text(&self.title, 12.5);
        let header_h = self.title_size.height.max(16.0);
        let inner_max = Size::new(
            (constraints.max.width - self.padding.x_value()).max(0.0),
            (constraints.max.height - self.padding.y_value() - header_h * 0.5).max(0.0),
        );
        let child_size = if let Some(&c) = children.first() {
            cx.measure_child(c, BoxConstraints::loose(inner_max))
        } else {
            Size::ZERO
        };
        let w = (child_size.width + self.padding.x_value())
            .max(self.title_size.width + 28.0)
            .min(constraints.max.width);
        let h = (child_size.height + self.padding.y_value() + header_h * 0.5)
            .min(constraints.max.height);
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let header_h = self.title_size.height.max(16.0);
        if let Some(&c) = children.first() {
            let inner = Rect::new(
                bounds.x0 + self.padding.x0,
                bounds.y0 + header_h * 0.5 + self.padding.y0,
                (bounds.x1 - self.padding.x1).max(bounds.x0 + self.padding.x0),
                (bounds.y1 - self.padding.y1).max(bounds.y0 + header_h * 0.5 + self.padding.y0),
            );
            cx.arrange_child(c, inner);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let top_y = bounds.y0 + self.title_size.height * 0.5;
        let frame = Rect::new(bounds.x0, top_y, bounds.x1, bounds.y1);
        cx.stroke_rounded_rect(RoundedRect::from_rect(frame, 6.0), theme.border, 1.0);

        let badge = Rect::new(
            bounds.x0 + 10.0,
            bounds.y0,
            bounds.x0 + 18.0 + self.title_size.width,
            bounds.y0 + self.title_size.height,
        );
        cx.fill_rect(badge, theme.window_bg);
        cx.draw_text(
            self.title.clone(),
            Point::new(bounds.x0 + 14.0, bounds.y0),
            12.5,
            theme.muted_text,
        );
    }
}
