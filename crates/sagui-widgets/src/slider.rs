//! [`Slider`] and the two-handled [`RangeSlider`].

use crate::chrome::Restyle;
use crate::form::InputOptions;
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::RcFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::{SmallVec, smallvec};
use std::cell::Cell;
use std::rc::Rc;

/// What a slider paints, for [`Slider::style`] and [`RangeSlider::style`].
///
/// Each call gets the style that the theme gives for the state and returns the
/// one to paint. Later releases may add fields, so write a style from the given
/// one, with `..s`:
/// `SliderStyle { track_height: 6.0, ..s }`.
#[derive(Clone, Copy, Debug)]
pub struct SliderStyle {
    /// The part of the track that is not filled.
    pub track: Color,
    pub fill: Color,
    pub thumb: Color,
    /// The ring of a thumb.
    pub border: Color,
    /// Thickness of the track, at most that of the thumb.
    pub track_height: f64,
}

type Custom = dyn Fn(SliderStyle, &Theme, NodeFlags) -> SliderStyle;

/// Length of a slider that was given no width.
const DEFAULT_LENGTH: f64 = 200.0;

type ValueText = RcFn<dyn Fn(f64) -> String>;

// ---------------------------------------------------------------------------
// Geometry and colours both sliders share
// ---------------------------------------------------------------------------

/// Where the track of a slider is inside its bounds.
#[derive(Clone, Copy, Default)]
struct Track {
    vertical: bool,
    /// Left end, or the bottom end of a vertical track.
    start: f64,
    length: f64,
    /// Coordinate across the track.
    cross: f64,
    thumb: f64,
}

impl Track {
    fn point(self, t: f64) -> Point {
        if self.vertical {
            Point::new(self.cross, self.start - self.length * t)
        } else {
            Point::new(self.start + self.length * t, self.cross)
        }
    }
    fn fraction_at(self, pos: Point) -> f64 {
        let along = if self.vertical {
            self.start - pos.y
        } else {
            pos.x - self.start
        };
        (along / self.length).clamp(0.0, 1.0)
    }
    fn thumb_rect(self, t: f64) -> Rect {
        let side = self.thumb;
        Rect::from_center_size(self.point(t), Size::new(side, side))
    }

    /// Whether a finger that came down at `pos` and moves this way drags a thumb. On a
    /// thumb, always. Beside one, unless it clearly goes across, to scroll the page.
    fn keeps_finger(self, pos: Point, dx: f64, dy: f64, thumbs: &[f64]) -> bool {
        let (along, across) = if self.vertical { (dy, dx) } else { (dx, dy) };
        along.abs() * 2.0 >= across.abs()
            || thumbs
                .iter()
                .any(|&t| self.thumb_rect(t).inflate(6.0, 6.0).contains(pos))
    }

    /// The bar with the part from `from` to `to` filled.
    fn paint(self, cx: &mut PaintCx<'_>, from: f64, to: f64, style: SliderStyle) {
        let width = style.track_height.max(0.0).min(self.thumb);
        let bar = |a: Point, b: Point| {
            if self.vertical {
                Rect::new(a.x - width * 0.5, b.y, a.x + width * 0.5, a.y)
            } else {
                Rect::new(a.x, a.y - width * 0.5, b.x, a.y + width * 0.5)
            }
        };
        let radius = width as f32 * 0.5;
        let track = bar(self.point(0.0), self.point(1.0));
        cx.fill_rounded_rect(crate::chrome::rounded(track, radius), style.track);
        if (to - from) * self.length > 0.5 {
            let fill = bar(self.point(from), self.point(to));
            cx.fill_rounded_rect(crate::chrome::rounded(fill, radius), style.fill);
        }
    }
}

/// The style of the theme in `state`, as `custom` changes it. A disabled
/// slider keeps the disabled colours.
fn look(theme: &Theme, state: NodeFlags, custom: &Restyle<Custom>) -> SliderStyle {
    let c = theme.colors;
    let disabled = state.contains(NodeFlags::DISABLED);
    let (thumb, border) = match () {
        () if disabled => (c.surface, c.field),
        () if state.intersects(NodeFlags::HOVERED | NodeFlags::PRESSED) => (c.hover, c.accent),
        () => (c.surface, c.accent),
    };
    let style = SliderStyle {
        track: c.track,
        fill: if disabled { c.field } else { c.accent },
        thumb,
        border,
        track_height: theme.slider.track.into(),
    };
    match custom {
        Some(custom) => custom(style, theme, state),
        None => style,
    }
}

/// `f` with what a slider asks of a style on top.
fn restyle(f: impl Fn(SliderStyle, &Theme, NodeFlags) -> SliderStyle + 'static) -> Restyle<Custom> {
    Some(Rc::new(Box::new(
        move |style: SliderStyle, theme: &Theme, state: NodeFlags| {
            let custom = f(style, theme, state);
            if state.contains(NodeFlags::DISABLED) {
                SliderStyle {
                    track_height: custom.track_height,
                    ..style
                }
            } else {
                custom
            }
        },
    )))
}

fn paint_thumb(
    cx: &mut PaintCx<'_>,
    rect: Rect,
    state: NodeFlags,
    hover: &Transition,
    custom: &Restyle<Custom>,
) {
    let theme = *cx.theme();
    let over = state.intersects(NodeFlags::HOVERED | NodeFlags::PRESSED);
    let lit = hover.highlight(cx, over);
    let idle = state - (NodeFlags::HOVERED | NodeFlags::PRESSED);
    let rest = look(&theme, idle, custom);
    let hovered = idle | NodeFlags::HOVERED | (state & NodeFlags::PRESSED);
    let over = look(&theme, hovered, custom);
    let fill = crate::chrome::mix(rest.thumb, over.thumb, lit);
    let edge = crate::chrome::mix(rest.border, over.border, lit);
    let radius = rect.width() * 0.5;
    cx.fill_circle(rect.center(), radius, fill);
    cx.stroke_circle(rect.center(), radius - 1.0, edge, 2.0);
    if state.contains(NodeFlags::FOCUS_VISIBLE) {
        crate::chrome::focus_ring(cx, rect, radius as f32);
    }
}

/// Room the value text takes and how the control is sized.
struct Layout {
    track: Track,
    /// Where the value text goes.
    text: Point,
    /// Room beside a horizontal track for the value text.
    beside: f64,
    /// Between the track and the value text.
    gap: f64,
}

/// Lays out a track with `text_size` room for the value: at the end of a
/// horizontal slider, under a vertical one. Coordinates start at the origin.
fn measure_track(
    theme: &Theme,
    vertical: bool,
    length: f64,
    ticks: bool,
    text_size: Size,
    constraints: BoxConstraints,
) -> (Size, Layout) {
    let thumb = f64::from(theme.slider.thumb);
    let gap = f64::from(theme.metrics.gap_label);
    let across = crate::chrome::choice_height(theme, thumb + gap * 2.0);
    let mut track = Track {
        vertical,
        thumb,
        ..Track::default()
    };
    if vertical {
        let below = if text_size.height > 0.0 {
            text_size.height + gap
        } else {
            0.0
        };
        let size = constraints.constrain(Size::new(
            across.max(text_size.width),
            length.min(constraints.max.height) + below,
        ));
        track.length = (size.height - below - thumb).max(1.0);
        track.start = thumb * 0.5 + track.length;
        track.cross = size.width * 0.5;
        let text = Point::new(
            (size.width - text_size.width) * 0.5,
            size.height - text_size.height,
        );
        let beside = 0.0;
        (
            size,
            Layout {
                track,
                text,
                beside,
                gap: gap * 3.0,
            },
        )
    } else {
        let beside = if text_size.width > 0.0 {
            text_size.width + gap * 3.0
        } else {
            0.0
        };
        let below = if ticks { gap * 1.5 } else { 0.0 };
        let size = constraints.constrain(Size::new(
            length.min(constraints.max.width) + beside,
            across + below,
        ));
        track.length = (size.width - beside - thumb).max(1.0);
        track.start = thumb * 0.5;
        track.cross = across * 0.5;
        let text = Point::new(
            size.width - text_size.width,
            track.cross - text_size.height * 0.5,
        );
        (
            size,
            Layout {
                track,
                text,
                beside,
                gap: gap * 3.0,
            },
        )
    }
}

impl Layout {
    fn track_in(&self, bounds: Rect) -> Track {
        let mut track = self.track;
        if track.vertical {
            track.start += bounds.y0;
            track.cross += bounds.x0;
        } else {
            // A parent may arrange it wider than it measured, as a stretching
            // stack does: the track follows.
            track.length = (bounds.width() - self.beside - track.thumb).max(1.0);
            track.start += bounds.x0;
            track.cross += bounds.y0;
        }
        track
    }

    fn paint_text(&self, cx: &mut PaintCx<'_>, bounds: Rect, text: &str, disabled: bool) {
        if text.is_empty() {
            return;
        }
        let theme = *cx.theme();
        let color = if disabled {
            theme.colors.disabled_text
        } else {
            theme.colors.muted
        };
        let mut at = bounds.origin() + self.text.to_vec2();
        if !self.track.vertical {
            // The value stays at the end of the track.
            at.x = bounds.x1 - (self.beside - self.gap).max(0.0);
        }
        cx.draw_text(
            text.to_owned(),
            at,
            theme.typography.caption.size.into(),
            color,
        );
    }
}

/// Snaps `raw` to the grid of `unit` steps from `min`, inside `min..=max`.
fn snap(raw: f64, min: f64, max: f64, unit: f64) -> f64 {
    let snapped = if unit > 0.0 {
        min + ((raw - min) / unit).round() * unit
    } else {
        raw
    };
    snapped.clamp(min, max)
}

fn fraction(value: f64, min: f64, max: f64) -> f64 {
    let span = max - min;
    if span <= 0.0 {
        0.0
    } else {
        ((value - min) / span).clamp(0.0, 1.0)
    }
}

/// Where one arrow key press or assistive step from `value` leads. The result
/// may lie past the ends, where the slider stops it. The maximum may lie between
/// two steps of the grid from `min`: the way down from it goes back to the grid.
fn stepped(value: f64, up: bool, step: f64, min: f64, max: f64) -> f64 {
    let by = if step > 0.0 { step } else { (max - min) * 0.05 };
    if up {
        value + by
    } else if step > 0.0 && value == max {
        let at = (max - min) / step;
        min + ((at - 1e-9 * at.abs().max(1.0)).ceil() - 1.0) * step
    } else {
        value - by
    }
}

// ---------------------------------------------------------------------------
// Slider
// ---------------------------------------------------------------------------

pub struct Slider {
    modifiers: sagui_core::tree::Modifiers,
    value: Binding<f64>,
    min: ReactiveProp<f64>,
    max: ReactiveProp<f64>,
    step: ReactiveProp<f64>,
    width: ReactiveProp<f64>,
    vertical: ReactiveProp<bool>,
    tick_frequency: ReactiveProp<Option<f64>>,
    snap_to_ticks: ReactiveProp<bool>,
    value_text: Option<ValueText>,
    options: InputOptions<f64>,
    style: Restyle<Custom>,
}

/// Creates a Slider bound to value with live minimum and maximum bounds.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn slider(
    value: impl Bind<f64>,
    min: impl IntoReactive<f64>,
    max: impl IntoReactive<f64>,
) -> Slider {
    Slider {
        modifiers: Default::default(),
        value: value.bind(),
        min: min.into_reactive(),
        max: max.into_reactive(),
        step: ReactiveProp::Static(1.0),
        width: ReactiveProp::Static(DEFAULT_LENGTH),
        vertical: ReactiveProp::Static(false),
        tick_frequency: ReactiveProp::Static(None),
        snap_to_ticks: ReactiveProp::Static(false),
        value_text: None,
        options: Default::default(),
        style: None,
    }
}

impl Slider {
    crate::form::input_methods!(f64);

    /// Adjusts the look. `f` receives the style of the theme and the state and
    /// returns the style to paint. The thumbs are painted with the style of the
    /// hovered and of the resting state, blended while the pointer comes over.
    /// A disabled slider keeps the disabled colours.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(SliderStyle, &Theme, NodeFlags) -> SliderStyle + 'static,
    ) -> Self {
        self.style = restyle(f);
        self
    }

    #[inline(never)]
    pub fn step(mut self, step: impl IntoReactive<f64>) -> Self {
        self.step = step.into_reactive().map(|step| step.max(0.0));
        self
    }

    /// Length of the track, not counting the value text.
    #[inline(never)]
    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(|width| width.max(0.0));
        self.hug_width()
    }

    #[inline(never)]
    pub fn vertical(self) -> Self {
        self.vertical_when(true)
    }

    #[inline(never)]
    pub fn vertical_when(mut self, vertical: impl IntoReactive<bool>) -> Self {
        self.vertical = vertical.into_reactive();
        self
    }

    #[inline(never)]
    pub fn tick_frequency(mut self, frequency: impl IntoReactive<f64>) -> Self {
        self.tick_frequency = frequency.into_reactive().map(|f| (f > 0.0).then_some(f));
        self
    }

    #[inline(never)]
    pub fn snap_to_ticks(mut self, snap: impl IntoReactive<bool>) -> Self {
        self.snap_to_ticks = snap.into_reactive();
        self
    }

    /// Shows the value as text, at the end of a horizontal slider and under a
    /// vertical one, where it neither covers the track nor moves with the
    /// pointer. Assistive technology reads the same text.
    #[inline(never)]
    pub fn show_value(mut self, text: impl Fn(f64) -> String + 'static) -> Self {
        self.value_text = Some(RcFn::new(Rc::new(text)));
        self
    }
}

struct SliderWidget {
    hover: Transition,
    source: Slider,
    cached_value: f64,
    min: f64,
    max: f64,
    step: f64,
    width: f64,
    vertical: bool,
    tick_frequency: Option<f64>,
    snap_to_ticks: bool,
    text: String,
    layout: Layout,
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
        let options = std::mem::take(&mut self.options);
        let value = self.value.clone();
        let widget = SliderWidget {
            hover: Default::default(),
            source: self,
            cached_value: 0.0,
            min: 0.0,
            max: 1.0,
            step: 1.0,
            width: DEFAULT_LENGTH,
            vertical: false,
            tick_frequency: None,
            snap_to_ticks: false,
            text: String::new(),
            layout: Layout {
                beside: 0.0,
                gap: 0.0,
                track: Track::default(),
                text: Point::ZERO,
            },
            layout_changed: false,
        };
        let id = options.insert(tree, value, widget);
        modifiers.apply(tree, id)
    }
}

impl SliderWidget {
    fn set(&mut self, cx: &mut Cx<'_>, value: f64) {
        self.source.value.set(value.clamp(self.min, self.max));
        cx.request_paint();
    }

    fn set_from_pos(&mut self, cx: &mut Cx<'_>, pos: Point, bounds: Rect) {
        let t = self.layout.track_in(bounds).fraction_at(pos);
        let raw = self.min + t * (self.max - self.min);
        let unit = if self.snap_to_ticks {
            self.tick_frequency.unwrap_or(self.step)
        } else {
            self.step
        };
        self.set(cx, snap(raw, self.min, self.max, unit));
    }
}

impl Widget for SliderWidget {
    fn wants_focus_on_press(&self) -> bool {
        true
    }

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
            let text = source
                .value_text
                .as_ref()
                .map(|f| f(value))
                .unwrap_or_default();
            let text_changed = text != self.text;
            self.text = text;
            // The room for the text depends on the range, not on the value.
            self.layout_changed = source.width.update(&mut self.width)
                | source.vertical.update(&mut self.vertical)
                | (had_ticks != self.tick_frequency.is_some())
                | (range_changed && source.value_text.is_some());
            let behavior_changed = source.step.update(&mut self.step)
                | source.snap_to_ticks.update(&mut self.snap_to_ticks);
            self.layout_changed
                || range_changed
                || value_changed
                || text_changed
                || ticks_changed
                || behavior_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let text_size = match &self.source.value_text {
            // The widest of the two ends, so the track does not move while dragging.
            Some(f) => {
                let font = f64::from(theme.typography.caption.size);
                let a = cx.measure_text(&f(self.min), font);
                let b = cx.measure_text(&f(self.max), font);
                Size::new(a.width.max(b.width), a.height.max(b.height))
            }
            None => Size::ZERO,
        };
        let (size, layout) = measure_track(
            &theme,
            self.vertical,
            self.width,
            self.tick_frequency.is_some(),
            text_size,
            constraints,
        );
        self.layout = layout;
        size
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::button::RING_ROOM, crate::button::RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let track = self.layout.track_in(bounds);
        let t = fraction(self.cached_value, self.min, self.max);
        let disabled = state.contains(NodeFlags::DISABLED);
        track.paint(cx, 0.0, t, look(cx.theme(), state, &self.source.style));

        if let Some(freq) = self.tick_frequency
            && !track.vertical
        {
            let gap = f64::from(theme.metrics.gap_label);
            let top = track.cross + track.thumb * 0.5 + 1.0;
            let span = (self.max - self.min).max(1e-6);
            let mut v = self.min;
            let mut guard = 0;
            while v <= self.max + 1e-6 && guard < 200 {
                let x = track.point(((v - self.min) / span).clamp(0.0, 1.0)).x;
                cx.draw_line(
                    Point::new(x, top),
                    Point::new(x, top + gap),
                    theme.colors.muted,
                    1.0,
                );
                v += freq;
                guard += 1;
            }
        }

        paint_thumb(
            cx,
            track.thumb_rect(t),
            state,
            &self.hover,
            &self.source.style,
        );
        self.layout.paint_text(cx, bounds, &self.text, disabled);
    }

    fn claims_touch_drag(&self, pos: Point, dx: f64, dy: f64, bounds: Rect) -> bool {
        let t = fraction(self.cached_value, self.min, self.max);
        self.layout.track_in(bounds).keeps_finger(pos, dx, dy, &[t])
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
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.set_from_pos(cx, pos, bounds);
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                self.set_from_pos(cx, pos, bounds);
                Propagation::Stop
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => {
                let by = |up| stepped(self.cached_value, up, self.step, self.min, self.max);
                let next = match key {
                    Key::Left | Key::Down => by(false),
                    Key::Right | Key::Up => by(true),
                    Key::Home => self.min,
                    Key::End => self.max,
                    _ => return Propagation::Continue,
                };
                self.set(cx, next);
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Slider);
        node.set_numeric_value(self.cached_value);
        node.set_min_numeric_value(self.min);
        node.set_max_numeric_value(self.max);
        if !self.text.is_empty() {
            node.set_value(self.text.clone());
        }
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
        let by = |up| stepped(self.cached_value, up, self.step, self.min, self.max);
        if let Some(next) = requested(req, by) {
            self.set(cx, next);
        }
    }
}

/// The value an accessibility action asks for.
#[cfg(feature = "a11y")]
fn requested(
    req: &sagui_core::accesskit::ActionRequest,
    stepped: impl Fn(bool) -> f64,
) -> Option<f64> {
    use sagui_core::accesskit::{Action, ActionData};
    match req.action {
        Action::Increment => Some(stepped(true)),
        Action::Decrement => Some(stepped(false)),
        Action::SetValue => match req.data {
            Some(ActionData::NumericValue(v)) => Some(v),
            _ => None,
        },
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// RangeSlider
// ---------------------------------------------------------------------------

/// Two handles choosing a span, made by [`range_slider`].
pub struct RangeSlider {
    modifiers: sagui_core::tree::Modifiers,
    value: Binding<(f64, f64)>,
    min: ReactiveProp<f64>,
    max: ReactiveProp<f64>,
    step: ReactiveProp<f64>,
    width: ReactiveProp<f64>,
    value_text: Option<ValueText>,
    options: InputOptions<(f64, f64)>,
    style: Restyle<Custom>,
}

/// A slider with a lower and an upper handle, bound to `(low, high)`.
///
/// The handles cannot cross. Each one is a Tab stop of its own: arrows move it
/// by [`step`](RangeSlider::step), Home and End take it as far as it can go. A
/// press on the track moves the nearer handle.
///
/// ```ignore
/// range_slider(price, 0.0, 500.0).show_value(|v| format!("${v:.0}"))
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn range_slider(
    value: impl Bind<(f64, f64)>,
    min: impl IntoReactive<f64>,
    max: impl IntoReactive<f64>,
) -> RangeSlider {
    RangeSlider {
        modifiers: Default::default(),
        value: value.bind(),
        min: min.into_reactive(),
        max: max.into_reactive(),
        step: ReactiveProp::Static(1.0),
        width: ReactiveProp::Static(DEFAULT_LENGTH),
        value_text: None,
        options: Default::default(),
        style: None,
    }
}

impl RangeSlider {
    common_modifiers!();
    common_height!();
    common_size!();
    crate::form::input_methods!((f64, f64));

    /// Adjusts the look. `f` receives the style of the theme and the state and
    /// returns the style to paint. The thumbs are painted with the style of the
    /// hovered and of the resting state, blended while the pointer comes over.
    /// A disabled slider keeps the disabled colours.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(SliderStyle, &Theme, NodeFlags) -> SliderStyle + 'static,
    ) -> Self {
        self.style = restyle(f);
        self
    }

    #[inline(never)]
    pub fn step(mut self, step: impl IntoReactive<f64>) -> Self {
        self.step = step.into_reactive().map(|step| step.max(0.0));
        self
    }

    /// Length of the track, not counting the value text.
    #[inline(never)]
    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(|width| width.max(0.0));
        self.hug_width()
    }

    /// Shows both values as text at the end of the slider, and gives each handle
    /// that text to assistive technology.
    #[inline(never)]
    pub fn show_value(mut self, text: impl Fn(f64) -> String + 'static) -> Self {
        self.value_text = Some(RcFn::new(Rc::new(text)));
        self
    }
}

/// What the slider and its two handles know about each other.
struct Handles {
    values: Cell<[f64; 2]>,
    range: Cell<(f64, f64)>,
    step: Cell<f64>,
    /// The handle that keys and drags move.
    active: Cell<usize>,
    ids: Cell<[NodeId; 2]>,
    /// A value asked of a handle by assistive technology. The slider applies it,
    /// so that `on_change` and the form hear of it.
    request: Cell<Option<(usize, f64)>>,
    requested: RwSignal<u32>,
    #[cfg(feature = "a11y")]
    value_text: Option<ValueText>,
}

impl Handles {
    /// How low and how high a handle can go: it stops at the other one.
    fn limits(&self, index: usize) -> (f64, f64) {
        let (min, max) = self.range.get();
        let values = self.values.get();
        if index == 0 {
            (min, values[1])
        } else {
            (values[0], max)
        }
    }
}

struct RangeWidget {
    source: RangeSlider,
    handles: Rc<Handles>,
    width: f64,
    text: String,
    layout: Layout,
    dragging: bool,
    layout_changed: bool,
}

struct ThumbWidget {
    hover: Transition,
    index: usize,
    handles: Rc<Handles>,
    name: String,
    touched: RwSignal<bool>,
    style: Restyle<Custom>,
}

impl View for RangeSlider {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let mut options = std::mem::take(&mut self.options);
        let value = self.value.clone();
        // Focus loss reaches only the handle, so the handles report it.
        let touched = signal(false);
        options.touched = Some(touched);
        let handles = Rc::new(Handles {
            values: Cell::new([0.0; 2]),
            range: Cell::new((0.0, 1.0)),
            step: Cell::new(1.0),
            active: Cell::new(0),
            ids: Cell::new([NodeId::default(); 2]),
            request: Cell::new(None),
            requested: signal(0),
            #[cfg(feature = "a11y")]
            value_text: self.value_text.clone(),
        });
        let thumbs: [NodeId; 2] = std::array::from_fn(|index| {
            let message = [Message::RangeMinimum, Message::RangeMaximum][index];
            let name = tree.localization().message(message).to_owned();
            tree.insert_widget(
                ThumbWidget {
                    hover: Default::default(),
                    index,
                    handles: handles.clone(),
                    name,
                    touched,
                    style: self.style.clone(),
                },
                SmallVec::new(),
            )
        });
        handles.ids.set(thumbs);
        let widget = RangeWidget {
            source: self,
            handles,
            width: DEFAULT_LENGTH,
            text: String::new(),
            layout: Layout {
                beside: 0.0,
                gap: 0.0,
                track: Track::default(),
                text: Point::ZERO,
            },
            dragging: false,
            layout_changed: false,
        };
        let id = options.insert(tree, value, widget);
        tree.replace_children(id, smallvec![thumbs[0], thumbs[1]]);
        modifiers.apply(tree, id)
    }
}

impl RangeWidget {
    fn set(&mut self, index: usize, value: f64) {
        let (low, high) = self.handles.limits(index);
        let mut values = self.handles.values.get();
        values[index] = value.clamp(low, high);
        if values != self.handles.values.get() {
            self.handles.values.set(values);
            self.source.value.set((values[0], values[1]));
        }
    }

    fn drag_to(&mut self, cx: &mut Cx<'_>, pos: Point, bounds: Rect) {
        let (min, max) = self.handles.range.get();
        let t = self.layout.track_in(bounds).fraction_at(pos);
        let value = snap(min + t * (max - min), min, max, self.handles.step.get());
        self.set(self.handles.active.get(), value);
        cx.request_paint();
    }

    /// The handle nearer to `pos`. Where both are together, the one that can go
    /// toward it.
    fn nearest(&self, pos: Point, bounds: Rect) -> usize {
        let track = self.layout.track_in(bounds);
        let (min, max) = self.handles.range.get();
        let [low, high] = self.handles.values.get().map(|v| fraction(v, min, max));
        let t = track.fraction_at(pos);
        match (t - low).abs().total_cmp(&(t - high).abs()) {
            std::cmp::Ordering::Less => 0,
            std::cmp::Ordering::Greater => 1,
            std::cmp::Ordering::Equal => usize::from(t > high || (t == high && high < 1.0)),
        }
    }
}

impl Widget for RangeWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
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
            let _ = self.handles.requested.get();
            let source = &self.source;
            let range = super::numeric::finite_range(source.min.eval(), source.max.eval());
            let range_changed = range != self.handles.range.get();
            self.handles.range.set(range);
            self.handles.step.set(source.step.eval());
            let width_changed = source.width.update(&mut self.width);
            let (low, high) = source.value.get();
            let low = super::numeric::effective_value(low, range);
            let high = super::numeric::effective_value(high, range).max(low);
            let mut values_changed = [low, high] != self.handles.values.get();
            self.handles.values.set([low, high]);
            if let Some((index, value)) = self.handles.request.take() {
                let before = self.handles.values.get();
                self.set(index, value);
                values_changed |= before != self.handles.values.get();
            }
            let [low, high] = self.handles.values.get();
            self.text = self
                .source
                .value_text
                .as_ref()
                .map(|f| format!("{} – {}", f(low), f(high)))
                .unwrap_or_default();
            // The handles are children, so moving them takes a layout.
            self.layout_changed = range_changed || width_changed || values_changed;
            self.layout_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let text_size = match &self.source.value_text {
            Some(f) => {
                let (min, max) = self.handles.range.get();
                let font = f64::from(theme.typography.caption.size);
                let a = cx.measure_text(&format!("{} – {}", f(min), f(max)), font);
                let b = cx.measure_text(&format!("{} – {}", f(max), f(max)), font);
                Size::new(a.width.max(b.width), a.height.max(b.height))
            }
            None => Size::ZERO,
        };
        let (size, layout) =
            measure_track(&theme, false, self.width, false, text_size, constraints);
        let side = Size::new(layout.track.thumb, layout.track.thumb);
        for &child in children {
            cx.measure_child(child, BoxConstraints::tight(side));
        }
        self.layout = layout;
        size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let track = self.layout.track_in(bounds);
        let (min, max) = self.handles.range.get();
        for (&child, value) in children.iter().zip(self.handles.values.get()) {
            cx.arrange_child(child, track.thumb_rect(fraction(value, min, max)));
        }
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::button::RING_ROOM, crate::button::RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let (min, max) = self.handles.range.get();
        let [low, high] = self.handles.values.get().map(|v| fraction(v, min, max));
        let disabled = state.contains(NodeFlags::DISABLED);
        let style = look(cx.theme(), state, &self.source.style);
        self.layout.track_in(bounds).paint(cx, low, high, style);
        self.layout.paint_text(cx, bounds, &self.text, disabled);
    }

    fn claims_touch_drag(&self, pos: Point, dx: f64, dy: f64, bounds: Rect) -> bool {
        let (min, max) = self.handles.range.get();
        let ends = self.handles.values.get().map(|v| fraction(v, min, max));
        self.layout
            .track_in(bounds)
            .keeps_finger(pos, dx, dy, &ends)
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
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let index = self.nearest(pos, bounds);
                self.handles.active.set(index);
                self.dragging = true;
                cx.focus(self.handles.ids.get()[index]);
                self.drag_to(cx, pos, bounds);
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if self.dragging => {
                self.drag_to(cx, pos, bounds);
                Propagation::Stop
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            }
            | Event::PointerCancel => {
                self.dragging = false;
                Propagation::Continue
            }
            // Only the handles take focus, and they set `active`.
            Event::KeyDown { key, modifiers } if modifiers.is_empty() => {
                let index = self.handles.active.get();
                let value = self.handles.values.get()[index];
                let (min, max) = self.handles.range.get();
                let by = |up| stepped(value, up, self.handles.step.get(), min, max);
                let next = match key {
                    Key::Left | Key::Down => by(false),
                    Key::Right | Key::Up => by(true),
                    Key::Home => min,
                    Key::End => max,
                    _ => return Propagation::Continue,
                };
                self.set(index, next);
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
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Group,
        ))
    }
}

impl Widget for ThumbWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }
    fn localization_changed(&mut self, localization: &Localization) {
        let message = [Message::RangeMinimum, Message::RangeMaximum][self.index];
        localization.message(message).clone_into(&mut self.name);
    }
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        constraints.max
    }
    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::button::RING_ROOM, crate::button::RING_ROOM)
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        paint_thumb(cx, bounds, state, &self.hover, &self.style);
    }
    fn event(&mut self, _: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        if matches!(event, Event::FocusGained | Event::KeyDown { .. }) {
            self.handles.active.set(self.index);
        }
        if matches!(event, Event::FocusLost) {
            self.touched.set_if_changed(true);
        }
        Propagation::Continue
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::Slider);
        let value = self.handles.values.get()[self.index];
        let (low, high) = self.handles.limits(self.index);
        node.set_label(self.name.clone());
        node.set_numeric_value(value);
        node.set_min_numeric_value(low);
        node.set_max_numeric_value(high);
        if let Some(f) = &self.handles.value_text {
            node.set_value(f(value));
        }
        node.add_action(Action::SetValue);
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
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
        let value = self.handles.values.get()[self.index];
        let (min, max) = self.handles.range.get();
        let step = self.handles.step.get();
        if let Some(next) = requested(req, |up| stepped(value, up, step, min, max)) {
            self.handles.request.set(Some((self.index, next)));
            self.handles.requested.update(|n| *n = n.wrapping_add(1));
            cx.request_layout();
        }
    }
}
