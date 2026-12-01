use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct Slider {
    value: RwSignal<f64>,
    min: f64,
    max: f64,
    step: f64,
    width: f64,
    out_id: Option<*mut NodeId>,
}

/// Creates a horizontal `Slider` bound to `value` in `[min, max]`.
pub fn slider(value: RwSignal<f64>, min: f64, max: f64) -> Slider {
    Slider {
        value,
        min,
        max,
        step: 1.0,
        width: 200.0,
        out_id: None,
    }
}

impl Slider {
    pub fn step(mut self, step: f64) -> Self {
        self.step = step.max(0.0);
        self
    }

    pub fn width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct SliderWidget {
    value: RwSignal<f64>,
    cached_value: f64,
    min: f64,
    max: f64,
    step: f64,
    width: f64,
}

impl View for Slider {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            SliderWidget {
                value: self.value,
                cached_value: self.min,
                min: self.min,
                max: self.max,
                step: self.step,
                width: self.width,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl SliderWidget {
    fn normalized(&self) -> f64 {
        let span = self.max - self.min;
        if span <= 0.0 {
            0.0
        } else {
            ((self.cached_value - self.min) / span).clamp(0.0, 1.0)
        }
    }

    fn set_from_x(&mut self, x: f64, bounds: Rect) {
        let thumb_r = 8.0;
        let track_x0 = bounds.x0 + thumb_r;
        let track_w = (bounds.width() - thumb_r * 2.0).max(1.0);
        let t = ((x - track_x0) / track_w).clamp(0.0, 1.0);
        let raw = self.min + t * (self.max - self.min);
        let snapped = if self.step > 0.0 {
            self.min + ((raw - self.min) / self.step).round() * self.step
        } else {
            raw
        };
        let clamped = snapped.clamp(self.min, self.max);
        self.value.set(clamped);
    }
}

impl Widget for SliderWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.value.get().clamp(self.min, self.max));
        let changed = (next - self.cached_value).abs() > f64::EPSILON;
        self.cached_value = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let w = self.width.min(constraints.max.width);
        Size::new(w, 24.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let thumb_r = 8.0;
        let track_h = 4.0;
        let track_x0 = bounds.x0 + thumb_r;
        let track_w = (bounds.width() - thumb_r * 2.0).max(1.0);
        let cy = bounds.y0 + bounds.height() * 0.5;

        let track = Rect::from_origin_size(
            Point::new(track_x0, cy - track_h * 0.5),
            Size::new(track_w, track_h),
        );
        cx.fill_rounded_rect(
            RoundedRect::from_rect(track, track_h * 0.5),
            theme.scrollbar_track,
        );

        let t = self.normalized();
        let fill_w = track_w * t;
        if fill_w > 0.5 {
            let fill = Rect::from_origin_size(
                Point::new(track_x0, cy - track_h * 0.5),
                Size::new(fill_w, track_h),
            );
            cx.fill_rounded_rect(RoundedRect::from_rect(fill, track_h * 0.5), theme.accent);
        }

        let thumb_cx = track_x0 + fill_w;
        let thumb = Rect::from_origin_size(
            Point::new(thumb_cx - thumb_r, cy - thumb_r),
            Size::new(thumb_r * 2.0, thumb_r * 2.0),
        );
        let thumb_rr = RoundedRect::from_rect(thumb, thumb_r);
        cx.fill_rounded_rect(thumb_rr, Color::WHITE);
        let ring = if state.contains(NodeFlags::FOCUS_VISIBLE) {
            theme.focus_ring
        } else {
            theme.accent
        };
        cx.stroke_rounded_rect(thumb_rr, ring, 2.0);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.set_from_x(pos.x, bounds);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                self.set_from_x(pos.x, bounds);
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => {
                let delta = if self.step > 0.0 {
                    self.step
                } else {
                    (self.max - self.min) * 0.05
                };
                match key {
                    Key::Left | Key::Down => {
                        self.value.set((self.cached_value - delta).clamp(self.min, self.max));
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Right | Key::Up => {
                        self.value.set((self.cached_value + delta).clamp(self.min, self.max));
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Home => {
                        self.value.set(self.min);
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::End => {
                        self.value.set(self.max);
                        cx.request_paint();
                        Propagation::Stop
                    }
                    _ => Propagation::Continue,
                }
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Slider);
        node.set_numeric_value(self.cached_value);
        node.set_min_numeric_value(self.min);
        node.set_max_numeric_value(self.max);
        node.add_action(sagui_core::accesskit::Action::SetValue);
        node.add_action(sagui_core::accesskit::Action::Increment);
        node.add_action(sagui_core::accesskit::Action::Decrement);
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
        if state.contains(NodeFlags::DISABLED) {
            return;
        }
        let delta = if self.step > 0.0 {
            self.step
        } else {
            (self.max - self.min) * 0.05
        };
        match req.action {
            sagui_core::accesskit::Action::Increment => {
                self.value.set((self.cached_value + delta).clamp(self.min, self.max));
                cx.request_paint();
            }
            sagui_core::accesskit::Action::Decrement => {
                self.value.set((self.cached_value - delta).clamp(self.min, self.max));
                cx.request_paint();
            }
            sagui_core::accesskit::Action::SetValue => {
                if let Some(sagui_core::accesskit::ActionData::NumericValue(v)) = &req.data {
                    self.value.set(v.clamp(self.min, self.max));
                    cx.request_paint();
                }
            }
            _ => {}
        }
    }
}
