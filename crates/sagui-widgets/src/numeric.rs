use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct NumericUpDown {
    value: RwSignal<f64>,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    width: f64,
    out_id: Option<*mut NodeId>,
}

/// Numeric stepper input with `+`/`-` buttons, keyboard Up/Down, and mouse-wheel support.
pub fn numeric_up_down(value: RwSignal<f64>) -> NumericUpDown {
    NumericUpDown {
        value,
        min: 0.0,
        max: 100.0,
        step: 1.0,
        decimals: 0,
        width: 130.0,
        out_id: None,
    }
}

impl NumericUpDown {
    pub fn range(mut self, min: f64, max: f64) -> Self {
        self.min = min;
        self.max = max.max(min);
        self
    }

    pub fn step(mut self, step: f64) -> Self {
        self.step = step.max(1e-6);
        self
    }

    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals.min(6);
        self
    }

    pub fn width(mut self, w: f64) -> Self {
        self.width = w.max(64.0);
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct NumericUpDownWidget {
    value: RwSignal<f64>,
    cached: f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    width: f64,
    hover_btn: Option<bool>, // Some(true) = up, Some(false) = down
}

impl View for NumericUpDown {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let initial = self.value.get().clamp(self.min, self.max);
        let id = tree.insert_widget(
            NumericUpDownWidget {
                value: self.value,
                cached: initial,
                min: self.min,
                max: self.max,
                step: self.step,
                decimals: self.decimals,
                width: self.width,
                hover_btn: None,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl NumericUpDownWidget {
    const BTN_W: f64 = 24.0;

    fn bump(&mut self, delta: f64) {
        let next = (self.cached + delta).clamp(self.min, self.max);
        let scale = 10f64.powi(self.decimals as i32);
        let rounded = (next * scale).round() / scale;
        self.value.set(rounded);
    }

    fn formatted(&self) -> String {
        format!("{:.prec$}", self.cached, prec = self.decimals)
    }

    fn hit_stepper(&self, bounds: Rect, pos: Point) -> Option<bool> {
        if pos.x >= bounds.x1 - Self::BTN_W && pos.x <= bounds.x1 && pos.y >= bounds.y0 && pos.y <= bounds.y1 {
            let mid_y = (bounds.y0 + bounds.y1) * 0.5;
            Some(pos.y < mid_y)
        } else {
            None
        }
    }
}

impl Widget for NumericUpDownWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.value.get());
        let clamped = next.clamp(self.min, self.max);
        let changed = (clamped - self.cached).abs() > 1e-9;
        self.cached = clamped;
        (changed, deps)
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
        let border = if state.contains(NodeFlags::FOCUS_VISIBLE) || state.contains(NodeFlags::FOCUSED) {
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

        cx.fill_rect(Rect::new(div_x, bounds.y0 + 1.0, div_x + 1.0, bounds.y1 - 1.0), theme.border);
        cx.fill_rect(Rect::new(div_x, mid_y, bounds.x1 - 1.0, mid_y + 1.0), theme.border);

        cx.draw_text("+", Point::new(div_x + 8.0, bounds.y0 + 1.0), 11.5, theme.text);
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
            },
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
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
                    self.value.set(v.clamp(self.min, self.max));
                    cx.request_paint();
                }
            }
            _ => {}
        }
    }
}
