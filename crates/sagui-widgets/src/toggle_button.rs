//! Latched `ToggleButton` control bound to an `RwSignal<bool>`.

use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, ViewExt, Widget,
};
use smallvec::SmallVec;

pub struct ToggleButton {
    modifiers: sagui_core::tree::Modifiers,
    label: TextSource,
    checked: RwSignal<bool>,
    disabled: Option<ReactiveProp<bool>>,
}

/// Push button that latches between pressed (checked) and unpressed states.
pub fn toggle_button(label: impl IntoTextSource, checked: RwSignal<bool>) -> ToggleButton {
    ToggleButton {
        modifiers: Default::default(),
        label: label.into_text_source(),
        checked,
        disabled: None,
    }
}

impl ToggleButton {
    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = Some(disabled.into_reactive());
        self
    }
}

struct ToggleButtonWidget {
    label_source: TextSource,
    label: String,
    checked: RwSignal<bool>,
    cached_checked: bool,
    layout_changed: bool,
    text_size: Size,
}

impl ToggleButton {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for ToggleButton {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let disabled = self.disabled.take();
            let view = ToggleButtonWidget {
                label_source: self.label,
                label: String::new(),
                checked: self.checked,
                cached_checked: self.checked.get_untracked(),
                layout_changed: false,
                text_size: Size::ZERO,
            };
            match disabled {
                Some(disabled) => view.disabled_when(disabled).build(tree),
                None => view.build(tree),
            }
        };
        modifiers.apply(tree, id)
    }
}

impl View for ToggleButtonWidget {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

impl Widget for ToggleButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_label = self.label_source.eval();
            let text_changed = next_label != self.label;
            self.label = next_label;
            self.layout_changed = text_changed;
            let next = self.checked.get();
            let state_changed = next != self.cached_checked;
            self.cached_checked = next;
            self.layout_changed || state_changed
        })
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
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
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
