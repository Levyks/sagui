use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct RadioButton<T: PartialEq + Clone + 'static> {
    text: String,
    value: T,
    selected: RwSignal<T>,
    font_size: f64,
    disabled: bool,
    out_id: Option<*mut NodeId>,
}

/// Creates a `RadioButton` bound to a shared `RwSignal<T>` (no string group names needed).
pub fn radio_button<T: PartialEq + Clone + 'static>(
    text: impl Into<String>,
    value: T,
    selected: RwSignal<T>,
) -> RadioButton<T> {
    RadioButton {
        text: text.into(),
        value,
        selected,
        font_size: 14.0,
        disabled: false,
        out_id: None,
    }
}

impl<T: PartialEq + Clone + 'static> RadioButton<T> {
    pub fn font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct RadioButtonWidget<T: PartialEq + Clone + 'static> {
    text: String,
    value: T,
    selected: RwSignal<T>,
    is_selected: bool,
    font_size: f64,
    disabled: bool,
    text_size: Size,
}

impl<T: PartialEq + Clone + 'static> View for RadioButton<T> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            RadioButtonWidget {
                text: self.text,
                value: self.value,
                selected: self.selected,
                is_selected: false,
                font_size: self.font_size,
                disabled: self.disabled,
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

impl<T: PartialEq + Clone + 'static> Widget for RadioButtonWidget<T> {
    fn initial_flags(&self) -> NodeFlags {
        if self.disabled {
            NodeFlags::FOCUSABLE | NodeFlags::DISABLED
        } else {
            NodeFlags::FOCUSABLE
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.selected.with(|v| *v == self.value));
        let changed = next != self.is_selected;
        self.is_selected = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        let d = 18.0;
        self.text_size = cx.measure_text(&self.text, self.font_size);
        Size::new(d + 8.0 + self.text_size.width, self.text_size.height.max(d))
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
            cx.fill_rounded_rect(
                RoundedRect::from_rect(inner, (d - 9.0) * 0.5),
                theme.accent,
            );
        }

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(outer.inflate(2.0, 2.0), (d + 4.0) * 0.5),
                theme.focus_ring,
                1.75,
            );
        }

        let text_y = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(
            self.text.clone(),
            Point::new(bounds.x0 + d + 8.0, text_y),
            self.font_size,
            theme.text,
        );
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
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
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
