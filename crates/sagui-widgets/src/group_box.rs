//! A titled card that groups related controls.

use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct GroupBox<V: View> {
    modifiers: sagui_core::tree::Modifiers,
    title: TextSource,
    child: V,
    padding: Option<ReactiveProp<Insets>>,
}

/// A card with a title: the surface colour, a hairline and the container radius and
/// padding of the theme.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn group_box<V: View>(title: impl IntoTextSource, child: V) -> GroupBox<V> {
    GroupBox {
        modifiers: Default::default(),
        title: title.into_text_source(),
        child,
        padding: None,
    }
}

impl<V: View> GroupBox<V> {
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = Some(padding.into_reactive());
        self
    }
}

struct GroupBoxWidget {
    title_source: TextSource,
    title: String,
    padding_prop: Option<ReactiveProp<Insets>>,
    padding: Insets,
    title_size: Size,
}

/// Height taken by the title and the space under it.
fn header(theme: &Theme, title: Size) -> f64 {
    title.height + f64::from(theme.metrics.gap_label) * 2.0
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
                    padding: Insets::ZERO,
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
            let padding = &mut self.padding;
            let pad_changed = self
                .padding_prop
                .as_ref()
                .is_some_and(|prop| prop.update(padding));
            title_changed || pad_changed
        })
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        if self.padding_prop.is_none() {
            self.padding = Insets::uniform(theme.container.padding.into());
        }
        self.title_size = chrome::measure(cx, &self.title, theme.typography.label);
        let header = header(cx.theme(), self.title_size);
        let inner_max = Size::new(
            (constraints.max.width - self.padding.x_value()).max(0.0),
            (constraints.max.height - self.padding.y_value() - header).max(0.0),
        );
        let child_size = if let Some(&c) = children.first() {
            cx.measure_child(c, BoxConstraints::loose(inner_max))
        } else {
            Size::ZERO
        };
        let w = (child_size.width.max(self.title_size.width) + self.padding.x_value())
            .min(constraints.max.width);
        let h = (child_size.height + self.padding.y_value() + header).min(constraints.max.height);
        Size::new(w, h)
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let header = header(cx.theme(), self.title_size);
        if let Some(&c) = children.first() {
            let x0 = bounds.x0 + self.padding.x0;
            let y0 = bounds.y0 + self.padding.y0 + header;
            let inner = Rect::new(
                x0,
                y0,
                (bounds.x1 - self.padding.x1).max(x0),
                (bounds.y1 - self.padding.y1).max(y0),
            );
            cx.arrange_child(c, inner);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = cx.theme();
        let shape = chrome::rounded(bounds, theme.container.radius);
        cx.fill_rounded_rect(shape, theme.colors.surface);
        cx.stroke_rounded_rect(shape, theme.colors.hairline, 1.0);
        let origin = Point::new(bounds.x0 + self.padding.x0, bounds.y0 + self.padding.y0);
        cx.draw_text_styled(
            self.title.clone(),
            origin,
            theme.typography.label.size.into(),
            chrome::font(theme.typography.label),
            theme.colors.text,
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
