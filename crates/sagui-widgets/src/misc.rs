//! Tier 1 utility & indicator controls: `Separator`, `GroupBox`, `ProgressRing`,
//! `ToggleButton`, `SegmentedControl`, and `ToastHost`.

use crate::stack::Orientation;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};
use std::f64::consts::TAU;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Separator
// ---------------------------------------------------------------------------

pub struct Separator {
    orientation: Orientation,
    thickness: f64,
    margin: f64,
}

/// Horizontal 1px divider line.
pub fn hseparator() -> Separator {
    Separator {
        orientation: Orientation::Horizontal,
        thickness: 1.0,
        margin: 4.0,
    }
}

/// Vertical 1px divider line.
pub fn vseparator() -> Separator {
    Separator {
        orientation: Orientation::Vertical,
        thickness: 1.0,
        margin: 4.0,
    }
}

impl Separator {
    pub fn thickness(mut self, px: f64) -> Self {
        self.thickness = px.max(1.0);
        self
    }

    pub fn margin(mut self, px: f64) -> Self {
        self.margin = px.max(0.0);
        self
    }
}

struct SeparatorWidget {
    orientation: Orientation,
    thickness: f64,
    margin: f64,
}

impl View for Separator {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            SeparatorWidget {
                orientation: self.orientation,
                thickness: self.thickness,
                margin: self.margin,
            },
            SmallVec::new(),
        )
    }
}

impl Widget for SeparatorWidget {
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let cross = self.thickness + self.margin * 2.0;
        match self.orientation {
            Orientation::Horizontal => {
                let w = if constraints.max.width.is_finite() {
                    constraints.max.width
                } else {
                    120.0
                };
                Size::new(w, cross)
            }
            Orientation::Vertical => {
                let h = if constraints.max.height.is_finite() {
                    constraints.max.height
                } else {
                    24.0
                };
                Size::new(cross, h)
            }
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let color = cx.theme().border;
        match self.orientation {
            Orientation::Horizontal => {
                let y = bounds.y0 + bounds.height() * 0.5;
                cx.draw_line(
                    Point::new(bounds.x0, y),
                    Point::new(bounds.x1, y),
                    color,
                    self.thickness,
                );
            }
            Orientation::Vertical => {
                let x = bounds.x0 + bounds.width() * 0.5;
                cx.draw_line(
                    Point::new(x, bounds.y0),
                    Point::new(x, bounds.y1),
                    color,
                    self.thickness,
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// GroupBox
// ---------------------------------------------------------------------------

pub struct GroupBox<V: View> {
    title: String,
    child: V,
    padding: Insets,
}

/// Framed container with an inline header label on its top border.
pub fn group_box<V: View>(title: impl Into<String>, child: V) -> GroupBox<V> {
    GroupBox {
        title: title.into(),
        child,
        padding: Insets::uniform(12.0),
    }
}

impl<V: View> GroupBox<V> {
    pub fn padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }
}

struct GroupBoxWidget {
    title: String,
    padding: Insets,
    title_size: Size,
}

impl<V: View> View for GroupBox<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child_id = self.child.build(tree);
        tree.insert_widget(
            GroupBoxWidget {
                title: self.title,
                padding: self.padding,
                title_size: Size::ZERO,
            },
            smallvec![child_id],
        )
    }
}

impl Widget for GroupBoxWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.title_size = cx.measure_text(&self.title, 12.5);
        let header_h = self.title_size.height.max(16.0);
        let inner_max = Size::new(
            (constraints.max.width - self.padding.x_value()).max(0.0),
            (constraints.max.height - self.padding.y_value() - header_h * 0.5).max(0.0),
        );
        let child_size = if let Some(&c) = children.first() {
            cx.measure_child(c, BoxConstraints::loose(inner_max))
        } else {
            Size::ZERO
        };
        let w = (child_size.width + self.padding.x_value())
            .max(self.title_size.width + 28.0)
            .min(constraints.max.width);
        let h = (child_size.height + self.padding.y_value() + header_h * 0.5)
            .min(constraints.max.height);
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let header_h = self.title_size.height.max(16.0);
        if let Some(&c) = children.first() {
            let inner = Rect::new(
                bounds.x0 + self.padding.x0,
                bounds.y0 + header_h * 0.5 + self.padding.y0,
                (bounds.x1 - self.padding.x1).max(bounds.x0 + self.padding.x0),
                (bounds.y1 - self.padding.y1).max(bounds.y0 + header_h * 0.5 + self.padding.y0),
            );
            cx.arrange_child(c, inner);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let top_y = bounds.y0 + self.title_size.height * 0.5;
        let frame = Rect::new(bounds.x0, top_y, bounds.x1, bounds.y1);
        cx.stroke_rounded_rect(RoundedRect::from_rect(frame, 6.0), theme.border, 1.0);

        let badge = Rect::new(
            bounds.x0 + 10.0,
            bounds.y0,
            bounds.x0 + 18.0 + self.title_size.width,
            bounds.y0 + self.title_size.height,
        );
        cx.fill_rect(badge, theme.window_bg);
        cx.draw_text(
            self.title.clone(),
            Point::new(bounds.x0 + 14.0, bounds.y0),
            12.5,
            theme.muted_text,
        );
    }
}

// ---------------------------------------------------------------------------
// ProgressRing (clock-animated indeterminate spinner)
// ---------------------------------------------------------------------------

pub struct ProgressRing {
    diameter: f64,
    active: Option<RwSignal<bool>>,
    out_id: Option<*mut NodeId>,
}

/// Indeterminate clock-animated circular loading spinner.
pub fn progress_ring() -> ProgressRing {
    ProgressRing {
        diameter: 28.0,
        active: None,
        out_id: None,
    }
}

impl ProgressRing {
    pub fn size(mut self, diameter: f64) -> Self {
        self.diameter = diameter.max(12.0);
        self
    }

    pub fn active(mut self, active: RwSignal<bool>) -> Self {
        self.active = Some(active);
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ProgressRingWidget {
    diameter: f64,
    active: Option<RwSignal<bool>>,
    cached_active: bool,
    phase: f64,
}

impl View for ProgressRing {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let cached_active = self.active.map(|s| s.get()).unwrap_or(true);
        let id = tree.insert_widget(
            ProgressRingWidget {
                diameter: self.diameter,
                active: self.active,
                cached_active,
                phase: 0.0,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for ProgressRingWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        if let Some(sig) = self.active {
            let (next, deps) = reactive::track_reads(|| sig.get());
            let changed = next != self.cached_active;
            self.cached_active = next;
            (changed, deps)
        } else {
            (false, FxHashSet::default())
        }
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        if !self.cached_active {
            return (false, false);
        }
        // Full revolution every 1.1 seconds.
        let next = (now.as_secs_f64() / 1.1).fract() * TAU;
        let changed = (next - self.phase).abs() > 1e-3;
        self.phase = next;
        (changed, true)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        Size::new(self.diameter, self.diameter)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if !self.cached_active {
            return;
        }
        let accent = cx.theme().accent;
        let center = Point::new(
            bounds.x0 + bounds.width() * 0.5,
            bounds.y0 + bounds.height() * 0.5,
        );
        let ring_r = (self.diameter * 0.5 - 3.5).max(3.0);
        let dots = 8usize;
        for i in 0..dots {
            let frac = i as f64 / dots as f64;
            let angle = self.phase - frac * TAU;
            let x = center.x + angle.cos() * ring_r;
            let y = center.y + angle.sin() * ring_r;
            let alpha = ((1.0 - frac * 0.82) * 255.0).round() as u8;
            let dot_r = (self.diameter * 0.09 * (1.0 - frac * 0.35)).max(1.5);
            cx.fill_circle(
                Point::new(x, y),
                dot_r,
                Color::rgba(accent.r, accent.g, accent.b, alpha),
            );
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::ProgressIndicator,
        ))
    }
}

// ---------------------------------------------------------------------------
// ToggleButton
// ---------------------------------------------------------------------------

pub struct ToggleButton {
    label: String,
    checked: RwSignal<bool>,
    out_id: Option<*mut NodeId>,
}

/// Push button that latches between pressed (checked) and unpressed states.
pub fn toggle_button(label: impl Into<String>, checked: RwSignal<bool>) -> ToggleButton {
    ToggleButton {
        label: label.into(),
        checked,
        out_id: None,
    }
}

impl ToggleButton {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ToggleButtonWidget {
    label: String,
    checked: RwSignal<bool>,
    cached_checked: bool,
    text_size: Size,
}

impl View for ToggleButton {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            ToggleButtonWidget {
                label: self.label,
                checked: self.checked,
                cached_checked: self.checked.get(),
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

impl Widget for ToggleButtonWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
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
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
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

// ---------------------------------------------------------------------------
// SegmentedControl
// ---------------------------------------------------------------------------

pub struct SegmentedControl {
    selected: RwSignal<usize>,
    options: Vec<String>,
    out_id: Option<*mut NodeId>,
}

/// Horizontal multi-option pill selector (e.g. `["Day", "Week", "Month"]`).
pub fn segmented_control(
    selected: RwSignal<usize>,
    options: impl IntoIterator<Item = impl Into<String>>,
) -> SegmentedControl {
    SegmentedControl {
        selected,
        options: options.into_iter().map(Into::into).collect(),
        out_id: None,
    }
}

impl SegmentedControl {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct SegmentedControlWidget {
    selected: RwSignal<usize>,
    cached_selected: usize,
    options: Vec<String>,
    seg_widths: Vec<f64>,
    line_height: f64,
    hovered_idx: Option<usize>,
}

impl View for SegmentedControl {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            SegmentedControlWidget {
                selected: self.selected,
                cached_selected: self.selected.get(),
                options: self.options,
                seg_widths: Vec::new(),
                line_height: 18.0,
                hovered_idx: None,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl SegmentedControlWidget {
    fn hit_segment(&self, bounds: Rect, x: f64) -> Option<usize> {
        let mut cur = bounds.x0 + 3.0;
        for (i, &w) in self.seg_widths.iter().enumerate() {
            if x >= cur && x < cur + w {
                return Some(i);
            }
            cur += w;
        }
        None
    }
}

impl Widget for SegmentedControlWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.selected.get());
        let changed = next != self.cached_selected;
        self.cached_selected = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.seg_widths.clear();
        self.line_height = cx.measure_text("Ag", 13.5).height;
        let mut total_w = 6.0;
        for opt in &self.options {
            let w = cx.measure_text(opt, 13.5).width + 22.0;
            self.seg_widths.push(w);
            total_w += w;
        }
        Size::new(total_w, self.line_height + 16.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        cx.fill_rounded_rect(RoundedRect::from_rect(bounds, 7.0), theme.surface_bg);
        cx.stroke_rounded_rect(RoundedRect::from_rect(bounds, 7.0), theme.border, 1.0);

        let mut x = bounds.x0 + 3.0;
        for (i, (opt, &w)) in self.options.iter().zip(self.seg_widths.iter()).enumerate() {
            let seg = Rect::new(x, bounds.y0 + 3.0, x + w, bounds.y1 - 3.0);
            let is_sel = i == self.cached_selected;
            if is_sel {
                cx.fill_rounded_rect(RoundedRect::from_rect(seg, 5.0), theme.accent);
            } else if self.hovered_idx == Some(i) {
                cx.fill_rounded_rect(RoundedRect::from_rect(seg, 5.0), theme.surface_alt_bg);
            }
            let fg = if is_sel {
                theme.accent_text
            } else {
                theme.text
            };
            let ty = seg.y0 + (seg.height() - self.line_height) * 0.5;
            cx.draw_text(opt.clone(), Point::new(seg.x0 + 11.0, ty), 13.5, fg);
            x += w;
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerMove { pos, .. } => {
                let next = self.hit_segment(bounds, pos.x);
                if next != self.hovered_idx {
                    self.hovered_idx = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hovered_idx.is_some() {
                    self.hovered_idx = None;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.hit_segment(bounds, pos.x) {
                    if i != self.cached_selected {
                        self.selected.set(i);
                        cx.request_paint();
                    }
                }
                Propagation::Stop
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => match key {
                Key::Left if self.cached_selected > 0 => {
                    self.selected.set(self.cached_selected - 1);
                    cx.request_paint();
                    Propagation::Stop
                }
                Key::Right if self.cached_selected + 1 < self.options.len() => {
                    self.selected.set(self.cached_selected + 1);
                    cx.request_paint();
                    Propagation::Stop
                }
                _ => Propagation::Continue,
            },
            _ => Propagation::Continue,
        }
    }
}

// ---------------------------------------------------------------------------
// ToastHost (floating dismissible notification overlay)
// ---------------------------------------------------------------------------

pub struct ToastHost<V: View> {
    message: RwSignal<Option<String>>,
    child: V,
    out_id: Option<*mut NodeId>,
}

/// Wraps a root view and displays a dismissible floating toast notification in the bottom-right corner
/// whenever `message` is `Some(text)`.
pub fn toast_host<V: View>(message: RwSignal<Option<String>>, child: V) -> ToastHost<V> {
    ToastHost {
        message,
        child,
        out_id: None,
    }
}

impl<V: View> ToastHost<V> {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct ToastHostWidget {
    message: RwSignal<Option<String>>,
    cached_message: Option<String>,
    msg_size: Size,
}

impl<V: View> View for ToastHost<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child_id = self.child.build(tree);
        let id = tree.insert_widget(
            ToastHostWidget {
                message: self.message,
                cached_message: self.message.get(),
                msg_size: Size::ZERO,
            },
            smallvec![child_id],
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl ToastHostWidget {
    fn toast_rect(&self, bounds: Rect) -> Option<Rect> {
        self.cached_message.as_ref()?;
        let w = (self.msg_size.width + 52.0).clamp(180.0, (bounds.width() - 32.0).max(180.0));
        let h = (self.msg_size.height + 20.0).max(38.0);
        let margin = 16.0;
        Some(Rect::new(
            bounds.x1 - margin - w,
            bounds.y1 - margin - h,
            bounds.x1 - margin,
            bounds.y1 - margin,
        ))
    }
}

impl Widget for ToastHostWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.message.get());
        let changed = next != self.cached_message;
        self.cached_message = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if let Some(msg) = &self.cached_message {
            self.msg_size = cx.measure_text(msg, 13.5);
        }
        if let Some(&c) = children.first() {
            cx.measure_child(c, constraints)
        } else {
            Size::ZERO
        }
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let (Some(msg), Some(rect)) = (&self.cached_message, self.toast_rect(bounds)) else {
            return;
        };
        let theme = *cx.theme();
        let shadow = Rect::new(rect.x0 + 2.0, rect.y0 + 3.0, rect.x1 + 2.0, rect.y1 + 4.0);
        cx.fill_rounded_rect(RoundedRect::from_rect(shadow, 8.0), Color::rgba(0, 0, 0, 50));
        cx.fill_rounded_rect(RoundedRect::from_rect(rect, 8.0), theme.surface_bg);
        cx.stroke_rounded_rect(RoundedRect::from_rect(rect, 8.0), theme.accent, 1.5);

        let ty = rect.y0 + (rect.height() - self.msg_size.height) * 0.5;
        cx.draw_text(msg.clone(), Point::new(rect.x0 + 14.0, ty), 13.5, theme.text);
        cx.draw_text(
            "×",
            Point::new(rect.x1 - 24.0, ty - 1.0),
            16.0,
            theme.muted_text,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            if let Some(rect) = self.toast_rect(bounds) {
                if rect.contains(*pos) {
                    self.message.set(None);
                    cx.request_paint();
                    return Propagation::Stop;
                }
            }
        }
        Propagation::Continue
    }
}
