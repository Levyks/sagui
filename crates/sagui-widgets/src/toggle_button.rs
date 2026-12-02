//! Latched `ToggleButton` control bound to an `RwSignal<bool>`.

use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct ToggleButton {
    label: String,
    checked: RwSignal<bool>,
    out_id: Option<*mut NodeId>,
}

/// Push button that latches between pressed (checked) and unpressed states.
pub fn toggle_button(label: impl Into<String>, checked: RwSignal<bool>) -> ToggleButton {
    ToggleButton {
        label: label.into(),
        checked,
        out_id: None,
    }
}

impl ToggleButton {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ToggleButtonWidget {
    label: String,
    checked: RwSignal<bool>,
    cached_checked: bool,
    text_size: Size,
}

impl View for ToggleButton {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            ToggleButtonWidget {
                label: self.label,
                checked: self.checked,
                cached_checked: self.checked.get(),
                text_size: Size::ZERO,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for ToggleButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.checked.get());
        let changed = next != self.cached_checked;
        self.cached_checked = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.text_size = cx.measure_text(&self.label, 14.0);
        Size::new(self.text_size.width + 24.0, self.text_size.height + 14.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        let (bg, fg, border) = if self.cached_checked {
            (theme.accent, theme.accent_text, theme.accent)
        } else if state.contains(NodeFlags::HOVERED) {
            (theme.surface_alt_bg, theme.text, theme.border)
        } else {
            (theme.surface_bg, theme.text, theme.border)
        };
        cx.fill_rounded_rect(rr, bg);
        cx.stroke_rounded_rect(rr, border, 1.0);
        let tx = bounds.x0 + (bounds.width() - self.text_size.width) * 0.5;
        let ty = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(self.label.clone(), Point::new(tx, ty), 14.0, fg);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if state.contains(NodeFlags::HOVERED) => {
                self.checked.update(|v| *v = !*v);
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.checked.update(|v| *v = !*v);
                cx.request_paint();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Button);
        node.set_label(self.label.clone());
        node.set_toggled(if self.cached_checked {
            sagui_core::accesskit::Toggled::True
        } else {
            sagui_core::accesskit::Toggled::False
        });
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }
}
