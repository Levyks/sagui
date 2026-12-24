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

pub struct RadioButton<T: PartialEq + Clone + 'static> {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    value: T,
    selected: RwSignal<T>,
    font_size: ReactiveProp<f64>,
    disabled: Option<ReactiveProp<bool>>,
}

/// Creates a `RadioButton` bound to a shared `RwSignal<T>` (no string group names needed).
pub fn radio_button<T: PartialEq + Clone + 'static>(
    text: impl IntoTextSource,
    value: T,
    selected: RwSignal<T>,
) -> RadioButton<T> {
    RadioButton {
        modifiers: Default::default(),
        text: text.into_text_source(),
        value,
        selected,
        font_size: 14.0.into_reactive(),
        disabled: None,
    }
}

impl<T: PartialEq + Clone + 'static> RadioButton<T> {
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = size.into_reactive();
        self
    }

    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = Some(disabled.into_reactive());
        self
    }
}

struct RadioButtonWidget<T: PartialEq + Clone + 'static> {
    text_source: TextSource,
    text: String,
    value: T,
    selected: RwSignal<T>,
    is_selected: bool,
    font_size_prop: ReactiveProp<f64>,
    font_size: f64,
    layout_changed: bool,
    text_size: Size,
}

impl<T: PartialEq + Clone + 'static> RadioButton<T> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<T: PartialEq + Clone + 'static> View for RadioButton<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let disabled = self.disabled.take();
            let view = RadioButtonWidget {
                text_source: self.text,
                text: String::new(),
                value: self.value,
                selected: self.selected,
                is_selected: false,
                font_size_prop: self.font_size,
                font_size: 14.0,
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

impl<T: PartialEq + Clone + 'static> View for RadioButtonWidget<T> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

impl<T: PartialEq + Clone + 'static> Widget for RadioButtonWidget<T> {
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
            let next_text = self.text_source.eval();
            let text_changed = next_text != self.text;
            self.text = next_text;
            let font_changed = self.font_size_prop.update(&mut self.font_size);
            self.layout_changed = text_changed || font_changed;
            let next = self.selected.with(|v| *v == self.value);
            let sel_changed = next != self.is_selected;
            self.is_selected = next;
            self.layout_changed || sel_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let d = 18.0;
        self.text_size = cx.measure_text(&self.text, self.font_size);
        // Leaf-control contract: clamp desired size to the offered constraints;
        // paint clips text overflow to the arranged bounds.
        constraints.constrain(Size::new(
            d + 8.0 + self.text_size.width,
            self.text_size.height.max(d),
        ))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let d = 18.0;
        let cy = bounds.y0 + (bounds.height() - d) * 0.5;
        let outer = Rect::from_origin_size(Point::new(bounds.x0, cy), Size::new(d, d));
        let outer_rr = RoundedRect::from_rect(outer, d * 0.5);

        cx.fill_rounded_rect(outer_rr, theme.surface_bg);
        let stroke_color = if self.is_selected || state.contains(NodeFlags::HOVERED) {
            theme.accent
        } else {
            theme.border
        };
        cx.stroke_rounded_rect(outer_rr, stroke_color, 1.75);

        if self.is_selected {
            let inner = Rect::from_origin_size(
                Point::new(outer.x0 + 4.5, outer.y0 + 4.5),
                Size::new(d - 9.0, d - 9.0),
            );
            cx.fill_rounded_rect(RoundedRect::from_rect(inner, (d - 9.0) * 0.5), theme.accent);
        }

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(outer.inflate(2.0, 2.0), (d + 4.0) * 0.5),
                theme.focus_ring,
                1.75,
            );
        }

        let text_y = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        let text_x = bounds.x0 + d + 8.0;
        let paint_text = |cx: &mut PaintCx<'_>| {
            cx.draw_text(
                self.text.clone(),
                Point::new(text_x, text_y),
                self.font_size,
                theme.text,
            );
        };
        let avail_text_w = (bounds.x1 - text_x).max(0.0);
        if self.text_size.width > avail_text_w + 0.5 {
            cx.with_clip(bounds, paint_text);
        } else {
            paint_text(cx);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.selected.set(self.value.clone());
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.selected.set(self.value.clone());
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::RadioButton);
        node.set_label(self.text.clone());
        node.set_toggled(if self.is_selected {
            sagui_core::accesskit::Toggled::True
        } else {
            sagui_core::accesskit::Toggled::False
        });
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        state: NodeFlags,
    ) {
        if !state.contains(NodeFlags::DISABLED)
            && req.action == sagui_core::accesskit::Action::Click
        {
            self.selected.set(self.value.clone());
            cx.request_paint();
        }
    }
}
