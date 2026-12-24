use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::animation::{AnimatedValue, Easing};
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, ViewExt, Widget,
};
use smallvec::SmallVec;

pub struct ToggleSwitch {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    on: RwSignal<bool>,
    font_size: ReactiveProp<f64>,
    disabled: Option<ReactiveProp<bool>>,
}

/// Creates a two-way reactive `ToggleSwitch` bound to `on`.
pub fn toggle_switch(text: impl IntoTextSource, on: RwSignal<bool>) -> ToggleSwitch {
    ToggleSwitch {
        modifiers: Default::default(),
        text: text.into_text_source(),
        on,
        font_size: 14.0.into_reactive(),
        disabled: None,
    }
}

impl ToggleSwitch {
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = size.into_reactive();
        self
    }

    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = Some(disabled.into_reactive());
        self
    }
}

struct ToggleSwitchWidget {
    text_source: TextSource,
    text: String,
    on: RwSignal<bool>,
    cached_on: bool,
    font_size_prop: ReactiveProp<f64>,
    font_size: f64,
    layout_changed: bool,
    text_size: Size,
    knob_anim: AnimatedValue,
    initialized: bool,
}

impl ToggleSwitch {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for ToggleSwitch {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let initial = self.on.get_untracked();
            let disabled = self.disabled.take();
            let view = ToggleSwitchWidget {
                text_source: self.text,
                text: String::new(),
                on: self.on,
                cached_on: initial,
                font_size_prop: self.font_size,
                font_size: 14.0,
                layout_changed: false,
                text_size: Size::ZERO,
                knob_anim: AnimatedValue::new(
                    if initial { 1.0 } else { 0.0 },
                    std::time::Duration::from_millis(140),
                    Easing::EaseOutCubic,
                ),
                initialized: false,
            };
            match disabled {
                Some(disabled) => view.disabled_when(disabled).build(tree),
                None => view.build(tree),
            }
        };
        modifiers.apply(tree, id)
    }
}

impl View for ToggleSwitchWidget {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

impl Widget for ToggleSwitchWidget {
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
            let next = self.on.get();
            let state_changed = next != self.cached_on;
            self.cached_on = next;
            let target = if next { 1.0 } else { 0.0 };
            if !self.initialized {
                self.initialized = true;
                self.knob_anim.snap(target);
            } else if state_changed {
                self.knob_anim.animate_to(target);
            }
            self.layout_changed || state_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let track_w = 38.0;
        let track_h = 20.0;
        self.text_size = cx.measure_text(&self.text, self.font_size);
        constraints.constrain(Size::new(
            track_w + 8.0 + self.text_size.width,
            self.text_size.height.max(track_h),
        ))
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
        let knob = Rect::from_origin_size(
            Point::new(knob_x, track.y0 + 2.0),
            Size::new(knob_d, knob_d),
        );
        cx.fill_rounded_rect(RoundedRect::from_rect(knob, knob_d * 0.5), Color::WHITE);

        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(track.inflate(2.0, 2.0), (track_h + 4.0) * 0.5),
                theme.focus_ring,
                1.75,
            );
        }

        let text_y = bounds.y0 + (bounds.height() - self.text_size.height) * 0.5;
        let text_x = bounds.x0 + track_w + 8.0;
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
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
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
