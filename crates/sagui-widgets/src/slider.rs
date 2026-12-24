use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;

pub struct Slider {
    modifiers: sagui_core::tree::Modifiers,
    value: RwSignal<f64>,
    min: ReactiveProp<f64>,
    max: ReactiveProp<f64>,
    step: ReactiveProp<f64>,
    width: ReactiveProp<f64>,
    vertical: ReactiveProp<bool>,
    tick_frequency: ReactiveProp<Option<f64>>,
    snap_to_ticks: ReactiveProp<bool>,
}

/// Creates a Slider bound to value with live minimum and maximum bounds.
pub fn slider(
    value: RwSignal<f64>,
    min: impl IntoReactive<f64>,
    max: impl IntoReactive<f64>,
) -> Slider {
    Slider {
        modifiers: Default::default(),
        value,
        min: min.into_reactive(),
        max: max.into_reactive(),
        step: ReactiveProp::Static(1.0),
        width: ReactiveProp::Static(200.0),
        vertical: ReactiveProp::Static(false),
        tick_frequency: ReactiveProp::Static(None),
        snap_to_ticks: ReactiveProp::Static(false),
    }
}

impl Slider {
    pub fn step(mut self, step: impl IntoReactive<f64>) -> Self {
        self.step = step.into_reactive().map(|step| step.max(0.0));
        self
    }

    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(|width| width.max(0.0));
        self.hug_width()
    }

    pub fn vertical(self) -> Self {
        self.vertical_when(true)
    }

    pub fn vertical_when(mut self, vertical: impl IntoReactive<bool>) -> Self {
        self.vertical = vertical.into_reactive();
        self
    }

    pub fn tick_frequency(mut self, frequency: impl IntoReactive<f64>) -> Self {
        self.tick_frequency = frequency.into_reactive().map(|f| (f > 0.0).then_some(f));
        self
    }

    pub fn snap_to_ticks(mut self, snap: impl IntoReactive<bool>) -> Self {
        self.snap_to_ticks = snap.into_reactive();
        self
    }
}

struct SliderWidget {
    source: Slider,
    cached_value: f64,
    min: f64,
    max: f64,
    step: f64,
    width: f64,
    vertical: bool,
    tick_frequency: Option<f64>,
    snap_to_ticks: bool,
    layout_changed: bool,
}

impl Slider {
    common_modifiers!();
    common_height!();
    common_size!();
}
impl View for Slider {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                SliderWidget {
                    source: self,
                    cached_value: 0.0,
                    min: 0.0,
                    max: 1.0,
                    step: 1.0,
                    width: 200.0,
                    vertical: false,
                    tick_frequency: None,
                    snap_to_ticks: false,
                    layout_changed: false,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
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

    fn set_from_pos(&mut self, pos: Point, bounds: Rect) {
        let thumb_r = 8.0;
        let t = if self.vertical {
            let track_y0 = bounds.y0 + thumb_r;
            let track_h = (bounds.height() - thumb_r * 2.0).max(1.0);
            1.0 - ((pos.y - track_y0) / track_h).clamp(0.0, 1.0)
        } else {
            let track_x0 = bounds.x0 + thumb_r;
            let track_w = (bounds.width() - thumb_r * 2.0).max(1.0);
            ((pos.x - track_x0) / track_w).clamp(0.0, 1.0)
        };
        let raw = self.min + t * (self.max - self.min);
        let snap_unit = if self.snap_to_ticks {
            self.tick_frequency.unwrap_or(self.step)
        } else {
            self.step
        };
        let snapped = if snap_unit > 0.0 {
            self.min + ((raw - self.min) / snap_unit).round() * snap_unit
        } else {
            raw
        };
        let clamped = snapped.clamp(self.min, self.max);
        self.source.value.set(clamped);
    }
}

impl Widget for SliderWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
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

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let source = &self.source;
            let range = super::numeric::finite_range(source.min.eval(), source.max.eval());
            let range_changed = range != (self.min, self.max);
            (self.min, self.max) = range;
            let value = super::numeric::effective_value(source.value.get(), range);
            let value_changed = value != self.cached_value;
            self.cached_value = value;
            let had_ticks = self.tick_frequency.is_some();
            let ticks_changed = source.tick_frequency.update(&mut self.tick_frequency);
            self.layout_changed = source.width.update(&mut self.width)
                | source.vertical.update(&mut self.vertical)
                | (had_ticks != self.tick_frequency.is_some());
            let behavior_changed = source.step.update(&mut self.step)
                | source.snap_to_ticks.update(&mut self.snap_to_ticks);
            self.layout_changed
                || range_changed
                || value_changed
                || ticks_changed
                || behavior_changed
        })
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if self.vertical {
            Size::new(28.0, self.width.min(constraints.max.height))
        } else {
            let h = if self.tick_frequency.is_some() {
                30.0
            } else {
                24.0
            };
            Size::new(self.width.min(constraints.max.width), h)
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let thumb_r = 8.0;
        let track_t = 4.0;
        let t = self.normalized();
        let ring = if state.contains(NodeFlags::FOCUS_VISIBLE) {
            theme.colors.focus_ring
        } else {
            theme.colors.accent
        };

        if self.vertical {
            let track_y0 = bounds.y0 + thumb_r;
            let track_h = (bounds.height() - thumb_r * 2.0).max(1.0);
            let cx_mid = bounds.x0 + bounds.width() * 0.5;
            let track = Rect::from_origin_size(
                Point::new(cx_mid - track_t * 0.5, track_y0),
                Size::new(track_t, track_h),
            );
            cx.fill_rounded_rect(
                RoundedRect::from_rect(track, track_t * 0.5),
                theme.colors.track,
            );

            let fill_h = track_h * t;
            let thumb_cy = track_y0 + track_h - fill_h;
            if fill_h > 0.5 {
                let fill = Rect::from_origin_size(
                    Point::new(cx_mid - track_t * 0.5, thumb_cy),
                    Size::new(track_t, fill_h),
                );
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(fill, track_t * 0.5),
                    theme.colors.accent,
                );
            }
            let thumb = Rect::from_center_size(
                Point::new(cx_mid, thumb_cy),
                Size::new(thumb_r * 2.0, thumb_r * 2.0),
            );
            let thumb_rr = RoundedRect::from_rect(thumb, thumb_r);
            cx.fill_rounded_rect(thumb_rr, Color::WHITE);
            cx.stroke_rounded_rect(thumb_rr, ring, 2.0);
            return;
        }

        let track_x0 = bounds.x0 + thumb_r;
        let track_w = (bounds.width() - thumb_r * 2.0).max(1.0);
        let cy = bounds.y0 + 12.0;

        let track = Rect::from_origin_size(
            Point::new(track_x0, cy - track_t * 0.5),
            Size::new(track_w, track_t),
        );
        cx.fill_rounded_rect(
            RoundedRect::from_rect(track, track_t * 0.5),
            theme.colors.track,
        );

        let fill_w = track_w * t;
        if fill_w > 0.5 {
            let fill = Rect::from_origin_size(
                Point::new(track_x0, cy - track_t * 0.5),
                Size::new(fill_w, track_t),
            );
            cx.fill_rounded_rect(
                RoundedRect::from_rect(fill, track_t * 0.5),
                theme.colors.accent,
            );
        }

        if let Some(freq) = self.tick_frequency {
            let span = (self.max - self.min).max(1e-6);
            let mut v = self.min;
            let mut guard = 0;
            while v <= self.max + 1e-6 && guard < 200 {
                let tx = track_x0 + ((v - self.min) / span).clamp(0.0, 1.0) * track_w;
                cx.draw_line(
                    Point::new(tx, cy + 9.0),
                    Point::new(tx, cy + 14.0),
                    theme.colors.muted,
                    1.0,
                );
                v += freq;
                guard += 1;
            }
        }

        let thumb_cx = track_x0 + fill_w;
        let thumb = Rect::from_origin_size(
            Point::new(thumb_cx - thumb_r, cy - thumb_r),
            Size::new(thumb_r * 2.0, thumb_r * 2.0),
        );
        let thumb_rr = RoundedRect::from_rect(thumb, thumb_r);
        cx.fill_rounded_rect(thumb_rr, Color::WHITE);
        cx.stroke_rounded_rect(thumb_rr, ring, 2.0);
    }

    /// Sideways drags move the thumb; vertical ones still scroll the page.
    fn claims_touch_drag(&self, _pos: Point, dx: f64, dy: f64, _bounds: Rect) -> bool {
        dx.abs() >= dy.abs()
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
                self.set_from_pos(pos, bounds);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                self.set_from_pos(pos, bounds);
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
                        self.source
                            .value
                            .set((self.cached_value - delta).clamp(self.min, self.max));
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Right | Key::Up => {
                        self.source
                            .value
                            .set((self.cached_value + delta).clamp(self.min, self.max));
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Home => {
                        self.source.value.set(self.min);
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::End => {
                        self.source.value.set(self.max);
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
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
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
                self.source
                    .value
                    .set((self.cached_value + delta).clamp(self.min, self.max));
                cx.request_paint();
            }
            sagui_core::accesskit::Action::Decrement => {
                self.source
                    .value
                    .set((self.cached_value - delta).clamp(self.min, self.max));
                cx.request_paint();
            }
            sagui_core::accesskit::Action::SetValue => {
                if let Some(sagui_core::accesskit::ActionData::NumericValue(v)) = &req.data {
                    self.source.value.set(v.clamp(self.min, self.max));
                    cx.request_paint();
                }
            }
            _ => {}
        }
    }
}
