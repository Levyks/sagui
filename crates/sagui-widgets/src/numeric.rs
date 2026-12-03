use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::Localization;
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub(crate) fn finite_range(min: f64, max: f64) -> (f64, f64) {
    let min = if min.is_finite() { min } else { 0.0 };
    let max = if max.is_finite() { max.max(min) } else { min };
    (min, max)
}

pub(crate) fn effective_value(value: f64, (min, max): (f64, f64)) -> f64 {
    if value.is_nan() {
        min
    } else {
        value.clamp(min, max)
    }
}

pub struct NumericUpDown {
    value: RwSignal<f64>,
    min: ReactiveProp<f64>,
    max: ReactiveProp<f64>,
    step: ReactiveProp<f64>,
    decimals: ReactiveProp<usize>,
    width: ReactiveProp<f64>,
}

/// Numeric stepper input with plus/minus buttons, keyboard input, and mouse-wheel support.
pub fn numeric_up_down(value: RwSignal<f64>) -> NumericUpDown {
    NumericUpDown {
        value,
        min: ReactiveProp::Static(0.0),
        max: ReactiveProp::Static(100.0),
        step: ReactiveProp::Static(1.0),
        decimals: ReactiveProp::Static(0),
        width: ReactiveProp::Static(130.0),
    }
}

impl NumericUpDown {
    pub fn range(mut self, min: impl IntoReactive<f64>, max: impl IntoReactive<f64>) -> Self {
        self.min = min.into_reactive();
        self.max = max.into_reactive();
        self
    }

    pub fn step(mut self, step: impl IntoReactive<f64>) -> Self {
        self.step = step.into_reactive().map(|step| step.max(1e-6));
        self
    }

    pub fn decimals(mut self, decimals: impl IntoReactive<usize>) -> Self {
        self.decimals = decimals.into_reactive().map(|decimals| decimals.min(6));
        self
    }

    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(|width| width.max(64.0));
        self
    }
}

struct NumericUpDownWidget {
    locale: Localization,
    source: NumericUpDown,
    cached: f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    width: f64,
    layout_changed: bool,
    hover_btn: Option<bool>,
}

impl View for NumericUpDown {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            NumericUpDownWidget {
                locale: tree.localization().clone(),
                source: self,
                cached: 0.0,
                min: 0.0,
                max: 100.0,
                step: 1.0,
                decimals: 0,
                width: 130.0,
                layout_changed: false,
                hover_btn: None,
            },
            SmallVec::new(),
        )
    }
}

impl NumericUpDownWidget {
    const BTN_W: f64 = 24.0;

    fn bump(&mut self, delta: f64) {
        let next = (self.cached + delta).clamp(self.min, self.max);
        let scale = 10f64.powi(self.decimals as i32);
        let rounded = (next * scale).round() / scale;
        self.source.value.set(rounded.clamp(self.min, self.max));
    }

    fn formatted(&self) -> String {
        self.locale
            .formats()
            .format_decimal(self.cached, self.decimals)
    }

    fn hit_stepper(&self, bounds: Rect, pos: Point) -> Option<bool> {
        if pos.x >= bounds.x1 - Self::BTN_W
            && pos.x <= bounds.x1
            && pos.y >= bounds.y0
            && pos.y <= bounds.y1
        {
            let mid_y = (bounds.y0 + bounds.y1) * 0.5;
            Some(pos.y < mid_y)
        } else {
            None
        }
    }
}

impl Widget for NumericUpDownWidget {
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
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

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let source = &self.source;
            let range = finite_range(source.min.eval(), source.max.eval());
            let range_changed = range != (self.min, self.max);
            (self.min, self.max) = range;
            let value = effective_value(source.value.get(), range);
            let value_changed = value != self.cached;
            self.cached = value;
            self.layout_changed = source.width.update(&mut self.width);
            let format_changed = source.decimals.update(&mut self.decimals);
            let step_changed = source.step.update(&mut self.step);
            self.layout_changed || range_changed || value_changed || format_changed || step_changed
        })
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        Size::new(self.width.min(constraints.max.width), 32.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.surface_bg);
        let border =
            if state.contains(NodeFlags::FOCUS_VISIBLE) || state.contains(NodeFlags::FOCUSED) {
                theme.accent
            } else {
                theme.border
            };
        cx.stroke_rounded_rect(rr, border, 1.0);

        // Value text
        cx.draw_text(
            self.formatted(),
            Point::new(bounds.x0 + 10.0, bounds.y0 + (bounds.height() - 16.0) * 0.5),
            13.5,
            theme.text,
        );

        // Stepper divider and up/down buttons
        let div_x = bounds.x1 - Self::BTN_W;
        let mid_y = (bounds.y0 + bounds.y1) * 0.5;
        let up_rect = Rect::new(div_x, bounds.y0 + 1.0, bounds.x1 - 1.0, mid_y);
        let dn_rect = Rect::new(div_x, mid_y, bounds.x1 - 1.0, bounds.y1 - 1.0);

        if self.hover_btn == Some(true) {
            cx.fill_rect(up_rect, theme.surface_alt_bg);
        } else if self.hover_btn == Some(false) {
            cx.fill_rect(dn_rect, theme.surface_alt_bg);
        }

        cx.fill_rect(
            Rect::new(div_x, bounds.y0 + 1.0, div_x + 1.0, bounds.y1 - 1.0),
            theme.border,
        );
        cx.fill_rect(
            Rect::new(div_x, mid_y, bounds.x1 - 1.0, mid_y + 1.0),
            theme.border,
        );

        cx.draw_text(
            "+",
            Point::new(div_x + 8.0, bounds.y0 + 1.0),
            11.5,
            theme.text,
        );
        cx.draw_text("-", Point::new(div_x + 9.0, mid_y + 0.0), 11.5, theme.text);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerLeave => {
                if self.hover_btn.is_some() {
                    self.hover_btn = None;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerMove { pos, .. } => {
                let next = self.hit_stepper(bounds, pos);
                if next != self.hover_btn {
                    self.hover_btn = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(is_up) = self.hit_stepper(bounds, pos) {
                    self.bump(if is_up { self.step } else { -self.step });
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::PointerWheel { delta_y, .. } => {
                if delta_y.abs() > 0.01 {
                    let sign = if delta_y > 0.0 { 1.0 } else { -1.0 };
                    self.bump(sign * self.step);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => match key {
                Key::Up => {
                    self.bump(self.step);
                    cx.request_paint();
                    Propagation::Stop
                }
                Key::Down => {
                    self.bump(-self.step);
                    cx.request_paint();
                    Propagation::Stop
                }
                Key::PageUp => {
                    self.bump(self.step * 10.0);
                    cx.request_paint();
                    Propagation::Stop
                }
                Key::PageDown => {
                    self.bump(-self.step * 10.0);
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
            },
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::SpinButton);
        node.set_numeric_value(self.cached);
        node.set_min_numeric_value(self.min);
        node.set_max_numeric_value(self.max);
        node.set_value(self.formatted());
        node.add_action(sagui_core::accesskit::Action::Increment);
        node.add_action(sagui_core::accesskit::Action::Decrement);
        node.add_action(sagui_core::accesskit::Action::SetValue);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        _state: NodeFlags,
    ) {
        match req.action {
            sagui_core::accesskit::Action::Increment => {
                self.bump(self.step);
                cx.request_paint();
            }
            sagui_core::accesskit::Action::Decrement => {
                self.bump(-self.step);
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
