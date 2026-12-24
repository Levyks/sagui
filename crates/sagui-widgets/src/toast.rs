//! Floating dismissible bottom-right notification overlay (`ToastHost`).

use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct ToastHost<V: View> {
    modifiers: sagui_core::tree::Modifiers,
    message: RwSignal<Option<String>>,
    child: V,
}

/// Wraps a root view and displays a dismissible floating toast notification in the bottom-right corner
/// whenever `message` is `Some(text)`.
pub fn toast_host<V: View>(message: RwSignal<Option<String>>, child: V) -> ToastHost<V> {
    ToastHost {
        modifiers: Default::default(),
        message,
        child,
    }
}

impl<V: View> ToastHost<V> {}

struct ToastHostWidget {
    message: RwSignal<Option<String>>,
    cached_message: Option<String>,
    msg_size: Size,
}

impl<V: View> ToastHost<V> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<V: View> View for ToastHost<V> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_id = self.child.build(tree);

            tree.insert_widget(
                ToastHostWidget {
                    message: self.message,
                    cached_message: self.message.get(),
                    msg_size: Size::ZERO,
                },
                smallvec![child_id],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl ToastHostWidget {
    fn toast_rect(&self, bounds: Rect) -> Option<Rect> {
        self.cached_message.as_ref()?;
        let w = (self.msg_size.width + 52.0).clamp(180.0, (bounds.width() - 32.0).max(180.0));
        let h = (self.msg_size.height + 20.0).max(38.0);
        let margin = 16.0;
        Some(Rect::new(
            bounds.x1 - margin - w,
            bounds.y1 - margin - h,
            bounds.x1 - margin,
            bounds.y1 - margin,
        ))
    }
}

impl Widget for ToastHostWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.message.get());
        let changed = next != self.cached_message;
        self.cached_message = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if let Some(msg) = &self.cached_message {
            self.msg_size = cx.measure_text(msg, 13.5);
        }
        if let Some(&c) = children.first() {
            cx.measure_child(c, constraints)
        } else {
            Size::ZERO
        }
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let msg = self.cached_message.as_ref()?;
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Alert);
        node.set_label(msg.clone());
        Some(node)
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let (Some(msg), Some(rect)) = (&self.cached_message, self.toast_rect(bounds)) else {
            return;
        };
        let theme = *cx.theme();
        let shadow = Rect::new(rect.x0 + 2.0, rect.y0 + 3.0, rect.x1 + 2.0, rect.y1 + 4.0);
        cx.fill_rounded_rect(
            RoundedRect::from_rect(shadow, 8.0),
            Color::rgba(0, 0, 0, 50),
        );
        cx.fill_rounded_rect(RoundedRect::from_rect(rect, 8.0), theme.colors.surface);
        cx.stroke_rounded_rect(RoundedRect::from_rect(rect, 8.0), theme.colors.accent, 1.5);

        let ty = rect.y0 + (rect.height() - self.msg_size.height) * 0.5;
        cx.draw_text(
            msg.clone(),
            Point::new(rect.x0 + 14.0, ty),
            13.5,
            theme.colors.text,
        );
        crate::icons::draw_close_x(
            cx,
            Point::new(rect.x1 - 18.0, rect.y0 + rect.height() * 0.5),
            4.5,
            theme.colors.muted,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
            && let Some(rect) = self.toast_rect(bounds)
            && rect.contains(*pos)
        {
            self.message.set(None);
            cx.request_paint();
            return Propagation::Stop;
        }
        Propagation::Continue
    }
}
