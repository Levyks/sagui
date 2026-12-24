//! Framed container (`GroupBox`) with an inline header label on its top border.

use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct GroupBox<V: View> {
    modifiers: sagui_core::tree::Modifiers,
    title: TextSource,
    child: V,
    padding: ReactiveProp<Insets>,
}

/// Framed container with an inline header label on its top border.
pub fn group_box<V: View>(title: impl IntoTextSource, child: V) -> GroupBox<V> {
    GroupBox {
        modifiers: Default::default(),
        title: title.into_text_source(),
        child,
        padding: Insets::uniform(12.0).into_reactive(),
    }
}

impl<V: View> GroupBox<V> {
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }
}

struct GroupBoxWidget {
    title_source: TextSource,
    title: String,
    padding_prop: ReactiveProp<Insets>,
    padding: Insets,
    title_size: Size,
}

impl<V: View> GroupBox<V> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<V: View> View for GroupBox<V> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_id = self.child.build(tree);
            tree.insert_widget(
                GroupBoxWidget {
                    title_source: self.title,
                    title: String::new(),
                    padding_prop: self.padding,
                    padding: Insets::uniform(12.0),
                    title_size: Size::ZERO,
                },
                smallvec![child_id],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for GroupBoxWidget {
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_title = self.title_source.eval();
            let title_changed = next_title != self.title;
            self.title = next_title;
            let pad_changed = self.padding_prop.update(&mut self.padding);
            title_changed || pad_changed
        })
    }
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
        cx.stroke_rounded_rect(
            RoundedRect::from_rect(frame, 6.0),
            theme.colors.hairline,
            1.0,
        );

        let badge = Rect::new(
            bounds.x0 + 10.0,
            bounds.y0,
            bounds.x0 + 18.0 + self.title_size.width,
            bounds.y0 + self.title_size.height,
        );
        cx.fill_rect(badge, theme.colors.window);
        cx.draw_text(
            self.title.clone(),
            Point::new(bounds.x0 + 14.0, bounds.y0),
            12.5,
            theme.colors.muted,
        );
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Group);
        node.set_label(self.title.clone());
        Some(node)
    }
}
