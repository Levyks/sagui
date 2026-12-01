use rustc_hash::FxHashSet;
use sagui_core::animation::{AnimatedValue, Easing};
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct ToggleSwitch {
    text: String,
    on: RwSignal<bool>,
    font_size: f64,
    disabled: bool,
    out_id: Option<*mut NodeId>,
}

/// Creates a two-way reactive `ToggleSwitch` bound to `on`.
pub fn toggle_switch(text: impl Into<String>, on: RwSignal<bool>) -> ToggleSwitch {
    ToggleSwitch {
        text: text.into(),
        on,
        font_size: 14.0,
        disabled: false,
        out_id: None,
    }
}

impl ToggleSwitch {
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ToggleSwitchWidget {
    text: String,
    on: RwSignal<bool>,
    cached_on: bool,
    font_size: f64,
    disabled: bool,
    text_size: Size,
    knob_anim: AnimatedValue,
    initialized: bool,
}

impl View for ToggleSwitch {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let initial = self.on.get();
        let id = tree.insert_widget(
            ToggleSwitchWidget {
                text: self.text,
                on: self.on,
                cached_on: initial,
                font_size: self.font_size,
                disabled: self.disabled,
                text_size: Size::ZERO,
                knob_anim: AnimatedValue::new(
                    if initial { 1.0 } else { 0.0 },
                    std::time::Duration::from_millis(140),
                    Easing::EaseOutCubic,
                ),
                initialized: false,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for ToggleSwitchWidget {
    fn initial_flags(&self) -> NodeFlags {
        if self.disabled {
            NodeFlags::FOCUSABLE | NodeFlags::DISABLED
        } else {
            NodeFlags::FOCUSABLE
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.on.get());
        let changed = next != self.cached_on;
        self.cached_on = next;
        let target = if next { 1.0 } else { 0.0 };
        if !self.initialized {
            self.initialized = true;
            self.knob_anim.snap(target);
        } else if changed {
            self.knob_anim.animate_to(target);
        }
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        let track_w = 38.0;
        let track_h = 20.0;
        self.text_size = cx.measure_text(&self.text, self.font_size);
        Size::new(
            track_w + 8.0 + self.text_size.width,
            self.text_size.height.max(track_h),
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let track_w = 38.0;
        let track_h = 20.0;
        let ty = bounds.y0 + (bounds.height() - track_h) * 0.5;
        let track = Rect::from_origin_size(Point::new(bounds.x0, ty), Size::new(track_w, track_h));
        let track_rr = RoundedRect::from_rect(track, track_h * 0.5);

        let track_bg = if self.cached_on {
            theme.accent
        } else {
            theme.border
        };
        cx.fill_rounded_rect(track_rr, track_bg);

        let knob_d = track_h - 4.0;
        let t = self.knob_anim.value().clamp(0.0, 1.0);
        let knob_x = (track.x0 + 2.0) + (track_w - knob_d - 4.0) * t;
        let knob = Rect::from_origin_size(Point::new(knob_x, track.y0 + 2.0), Size::new(knob_d, knob_d));
        cx.fill_rounded_rect(RoundedRect::from_rect(knob, knob_d * 0.5), Color::WHITE);

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(track.inflate(2.0, 2.0), (track_h + 4.0) * 0.5),
                theme.focus_ring,
                1.75,
            );
        }

        let text_y = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        cx.draw_text(
            self.text.clone(),
            Point::new(bounds.x0 + track_w + 8.0, text_y),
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
                self.on.update(|v| *v = !*v);
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.on.update(|v| *v = !*v);
                cx.request_paint();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        let changed = self.knob_anim.tick(now);
        (changed, self.knob_anim.is_active())
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Switch);
        node.set_label(self.text.clone());
        node.set_toggled(if self.cached_on {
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
            self.on.update(|v| *v = !*v);
            cx.request_paint();
        }
    }
}
