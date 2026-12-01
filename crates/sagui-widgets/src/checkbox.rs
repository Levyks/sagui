use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct CheckBox {
    text: String,
    checked: RwSignal<bool>,
    font_size: f64,
    disabled: bool,
    out_id: Option<*mut NodeId>,
}

/// Creates a two-way reactive `CheckBox` bound to `checked`.
pub fn checkbox(text: impl Into<String>, checked: RwSignal<bool>) -> CheckBox {
    CheckBox {
        text: text.into(),
        checked,
        font_size: 14.0,
        disabled: false,
        out_id: None,
    }
}

impl CheckBox {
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

struct CheckBoxWidget {
    text: String,
    checked: RwSignal<bool>,
    cached_checked: bool,
    font_size: f64,
    disabled: bool,
    text_size: Size,
}

impl View for CheckBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            CheckBoxWidget {
                text: self.text,
                checked: self.checked,
                cached_checked: false,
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

impl Widget for CheckBoxWidget {
    fn initial_flags(&self) -> NodeFlags {
        if self.disabled {
            NodeFlags::FOCUSABLE | NodeFlags::DISABLED
        } else {
            NodeFlags::FOCUSABLE
        }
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
        let box_size = 18.0;
        let gap = 8.0;
        self.text_size = cx.measure_text(&self.text, self.font_size);
        let h = self.text_size.height.max(box_size);
        Size::new(box_size + gap + self.text_size.width, h)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let box_size = 18.0;
        let box_y = bounds.y0 + (bounds.height() - box_size) * 0.5;
        let box_rect = Rect::from_origin_size(Point::new(bounds.x0, box_y), Size::new(box_size, box_size));
        let rr = RoundedRect::from_rect(box_rect, 4.0);

        if self.cached_checked {
            let fill = if state.contains(NodeFlags::HOVERED) {
                theme.accent_hover
            } else {
                theme.accent
            };
            cx.fill_rounded_rect(rr, fill);
            let inner = Rect::from_origin_size(
                Point::new(box_rect.x0 + 4.5, box_rect.y0 + 4.5),
                Size::new(box_size - 9.0, box_size - 9.0),
            );
            cx.fill_rounded_rect(RoundedRect::from_rect(inner, 2.0), Color::WHITE);
        } else {
            cx.fill_rounded_rect(rr, theme.surface_bg);
            let border = if state.contains(NodeFlags::HOVERED) {
                theme.accent
            } else {
                theme.border
            };
            cx.stroke_rounded_rect(rr, border, 1.5);
        }

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(box_rect.inflate(2.0, 2.0), 6.0),
                theme.focus_ring,
                1.75,
            );
        }

        let text_y = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        let text_color = if state.contains(NodeFlags::DISABLED) {
            theme.muted_text
        } else {
            theme.text
        };
        cx.draw_text(
            self.text.clone(),
            Point::new(bounds.x0 + box_size + 8.0, text_y),
            self.font_size,
            text_color,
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::CheckBox);
        node.set_label(self.text.clone());
        node.set_toggled(if self.cached_checked {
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
            self.checked.update(|v| *v = !*v);
            cx.request_paint();
        }
    }
}
