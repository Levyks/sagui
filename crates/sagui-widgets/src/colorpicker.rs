//! The colour field and its popup: a saturation and brightness area, hue and
//! opacity sliders, a hex input and preset swatches.

use crate::calendar::Floating;
use crate::chrome;
use rustc_hash::FxHashSet;
use sagui_core::color::{Brush, Color, GradientStop, LinearGradient};
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{
    self, Bind, Binding, Effect, IntoReactive, ReactiveProp, RwSignal, signal,
};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, PopupFocus, ReactiveInvalidation, TreeLayoutCx, UiTree, View,
    ViewExt, Widget,
};
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;

pub struct ColorPicker {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<Color>,
    color: Binding<Color>,
    alpha: bool,
    swatches: Vec<Color>,
    width: ReactiveProp<f64>,
    style: crate::textbox::InputRestyle,
}

const PRESETS: [Color; 8] = [
    Color::rgb(37, 99, 235),
    Color::rgb(220, 38, 38),
    Color::rgb(22, 163, 74),
    Color::rgb(234, 179, 8),
    Color::rgb(147, 51, 234),
    Color::rgb(236, 72, 153),
    Color::rgb(15, 23, 42),
    Color::rgb(248, 250, 252),
];

/// A field showing a colour and its hex code, with a popup to change it.
///
/// The popup has an area for saturation and brightness, a hue slider, a hex
/// input and preset swatches, all usable with the keyboard. Opacity is only
/// offered with [`alpha`](ColorPicker::alpha); without it the alpha of the value
/// is kept.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn color_picker(color: impl Bind<Color>) -> ColorPicker {
    ColorPicker {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        color: color.bind(),
        alpha: false,
        swatches: PRESETS.to_vec(),
        width: 140.0.into_reactive(),
        style: None,
    }
}

impl ColorPicker {
    crate::form::input_methods!(Color);

    /// Offers an opacity slider and writes the hex code with alpha.
    #[inline(never)]
    pub fn alpha(mut self) -> Self {
        self.alpha = true;
        self
    }

    /// The preset colours of the popup, eight to a row. None are shown if empty.
    #[inline(never)]
    pub fn swatches(mut self, colors: impl IntoIterator<Item = Color>) -> Self {
        self.swatches = colors.into_iter().collect();
        self
    }

    /// The default is 140 DIP.
    #[inline(never)]
    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(|w| w.max(100.0));
        self.hug_width()
    }

    crate::textbox::input_style_method!(style);

    common_modifiers!();
    common_height!();
    common_size!();
}

impl View for ColorPicker {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let invalid = Rc::new(Cell::new(false));
        self.options.invalid = Some(invalid.clone());
        let widget = ColorField {
            typed: Default::default(),
            color: self.color.clone(),
            cached: reactive::untracked(|| self.color.get()),
            alpha: self.alpha,
            swatches: self.swatches.into(),
            width_prop: self.width,
            width: 0.0,
            pick: signal(None),
            invalid,
            fade: Default::default(),
            style: self.style,
        };
        let id = self.options.insert(tree, self.color, widget);
        modifiers.apply(tree, id)
    }
}

/// Tells the hex field a colour that came out of its own text, which it is not
/// to rewrite even if the model kept another.
#[derive(Default)]
struct Typed {
    /// The next pick was typed.
    pick: Cell<bool>,
    writing: Cell<bool>,
    kept: Cell<Option<Color>>,
}

struct ColorField {
    typed: Rc<Typed>,
    color: Binding<Color>,
    cached: Color,
    alpha: bool,
    swatches: Rc<[Color]>,
    width_prop: ReactiveProp<f64>,
    width: f64,
    /// A colour chosen in the popup, applied by the field itself so that it
    /// counts as an edit.
    pick: RwSignal<Option<Color>>,
    invalid: Rc<Cell<bool>>,
    fade: crate::button::Fade,
    style: crate::textbox::InputRestyle,
}

impl ColorField {
    fn open(&self, cx: &mut Cx<'_>) {
        let popup = Popup {
            color: self.color.clone(),
            pick: self.pick,
            typed: self.typed.clone(),
            alpha: self.alpha,
            swatches: self.swatches.clone(),
        };
        let surface = Floating {
            content: popup,
            width: BoxFn::new(Box::new(|theme, max| panel_width(theme).min(max))),
        };
        cx.popup(surface)
            .focus(PopupFocus::MoveInside)
            .sheet_on_phone()
            .open();
    }
}

fn panel_width(theme: &Theme) -> f64 {
    f64::from(theme.metrics.control_height) * 6.0 + f64::from(theme.metrics.gap_label) * 4.0
}

/// `#RRGGBB`, with two more digits for the alpha when it is offered.
fn format_hex(c: Color, alpha: bool) -> String {
    let mut text = format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b);
    if alpha {
        text += &format!("{:02X}", c.a);
    }
    text
}

/// Reads `#RGB` or `#RRGGBB`, and `#RRGGBBAA` when `alpha` is offered.
fn parse_hex(text: &str, alpha: bool) -> Option<Color> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    match digits.len() {
        3 => {
            let twice = |shift: u32| ((value >> shift) & 0xF) as u8 * 17;
            Some(Color::rgb(twice(8), twice(4), twice(0)))
        }
        6 => Some(Color::rgb(r, g, b)),
        8 if alpha => {
            let [r, g, b, a] = value.to_be_bytes();
            Some(Color::rgba(r, g, b, a))
        }
        _ => None,
    }
}

impl Widget for ColorField {
    fn debug_name(&self) -> &'static str {
        "ColorPickerWidget"
    }
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Pointer)
    }
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            if let Some(picked) = self.pick.get() {
                self.pick.set(None);
                let typed = self.typed.pick.take();
                self.typed.writing.set(typed);
                self.color.set(picked);
                self.typed.writing.set(false);
                let kept = typed.then(|| reactive::untracked(|| self.color.get()));
                self.typed.kept.set(kept);
            }
            let color = self.color.get();
            let recolored = std::mem::replace(&mut self.cached, color) != color;
            let width = self.width_prop.update(&mut self.width);
            recolored || width
        })
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let height = f64::from(cx.theme().input.height);
        Size::new(self.width.min(constraints.max.width), height)
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let invalid = self.invalid.get();
        chrome::field_with(
            cx,
            bounds,
            state,
            invalid,
            false,
            &self.style,
            |cx, style| {
                let fill = self.fade.fill(cx, state, style.radius);
                crate::button::paint_surface(cx, bounds, &fill);
            },
        );
        let theme = cx.theme();
        let c = theme.colors;
        let inset = f64::from(theme.input.padding_y);
        let side = (bounds.height() - inset * 2.0).max(0.0);
        let swatch = Rect::from_origin_size(
            Point::new(bounds.x0 + inset, bounds.y0 + inset),
            Size::new(side, side),
        );
        paint_swatch(cx, swatch, self.cached);
        let ink = if state.contains(NodeFlags::DISABLED) {
            c.disabled_text
        } else {
            c.text
        };
        cx.with_clip(bounds, |cx| {
            let x = swatch.x1 + f64::from(theme.metrics.gap_label) * 2.0;
            let text = format_hex(self.cached, self.alpha);
            chrome::text(cx, text, x, bounds.center().y, theme.typography.body, ink);
        });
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
            } if bounds.contains(pos) => Propagation::Stop,
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.open(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter | Key::Down,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.open(cx);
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::ColorWell);
        node.set_has_popup(sagui_core::accesskit::HasPopup::Dialog);
        node.set_value(format_hex(self.cached, self.alpha));
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        state: NodeFlags,
    ) {
        if req.action == sagui_core::accesskit::Action::Click
            && !state.contains(NodeFlags::DISABLED)
        {
            self.open(cx);
        }
    }
}

/// A square of `color` over a checkerboard, which shows how opaque it is.
fn paint_swatch(cx: &mut PaintCx<'_>, rect: Rect, color: Color) {
    let theme = cx.theme();
    let radius = theme.check.radius;
    if color.a < 255 {
        checkerboard(cx, rect);
    }
    cx.fill_rounded_rect(chrome::rounded(rect, radius), color);
    cx.stroke_rounded_rect(chrome::rounded(rect, radius), theme.colors.field, 1.0);
}

fn checkerboard(cx: &mut PaintCx<'_>, rect: Rect) {
    let side = rect.height() * 0.5;
    if side <= 0.0 {
        return;
    }
    cx.fill_rect(rect, Color::WHITE);
    let columns = (rect.width() / side).ceil() as usize;
    for i in 0..columns * 2 {
        let (column, row) = (i % columns, i / columns);
        if (column + row) % 2 == 1 {
            let x = rect.x0 + column as f64 * side;
            let y = rect.y0 + row as f64 * side;
            let square = Rect::new(x, y, (x + side).min(rect.x1), y + side);
            cx.fill_rect(square, Color::rgb(204, 204, 204));
        }
    }
}

/// Hue in degrees, saturation and value from 0 to 1.
fn to_hsv(c: Color) -> [f64; 3] {
    let r = c.r as f64 / 255.0;
    let g = c.g as f64 / 255.0;
    let b = c.b as f64 / 255.0;
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d < 1e-6 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max < 1e-6 { 0.0 } else { d / max };
    [h, s, max]
}

fn from_hsv([h, s, v]: [f64; 3], alpha: u8) -> Color {
    let channel = |n: f64| {
        let k = (n + h / 60.0).rem_euclid(6.0);
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    Color::rgba(channel(5.0), channel(3.0), channel(1.0), alpha)
}

/// Evenly spaced `colors` from the left of `rect` to its right.
fn across(rect: Rect, colors: &[Color]) -> Brush {
    gradient(
        Point::new(rect.x0, rect.y0),
        Point::new(rect.x1, rect.y0),
        colors,
    )
}

/// Evenly spaced `colors` from the top of `rect` to its bottom.
fn down(rect: Rect, colors: &[Color]) -> Brush {
    gradient(
        Point::new(rect.x0, rect.y0),
        Point::new(rect.x0, rect.y1),
        colors,
    )
}

fn gradient(start: Point, end: Point, colors: &[Color]) -> Brush {
    let last = colors.len().saturating_sub(1).max(1) as f32;
    let stops = colors.iter().enumerate();
    Brush::LinearGradient(LinearGradient {
        start,
        end,
        stops: stops
            .map(|(i, &color)| GradientStop::new(i as f32 / last, color))
            .collect(),
    })
}

struct Popup {
    typed: Rc<Typed>,
    color: Binding<Color>,
    pick: RwSignal<Option<Color>>,
    alpha: bool,
    swatches: Rc<[Color]>,
}

impl View for Popup {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let Self {
            typed: echo,
            color,
            pick,
            alpha,
            swatches,
        } = self;
        let start = reactive::untracked(|| color.get());
        let hsv = signal(to_hsv(start));
        let strip = |tree: &mut UiTree, kind: Kind| {
            let widget = Strip {
                locale: tree.localization().clone(),
                theme: tree.theme(),
                kind,
                color: color.clone(),
                seen: start,
                shown: to_hsv(start),
                hsv,
                pick,
                swatches: swatches.clone(),
                cursor: 0,
                dragging: false,
            };
            tree.insert_widget(widget, SmallVec::new())
        };
        let mut children: SmallVec<[NodeId; 8]> = SmallVec::new();
        children.push(strip(tree, Kind::Area));
        children.push(strip(tree, Kind::Hue));
        if alpha {
            children.push(strip(tree, Kind::Alpha));
        }
        let hex = signal(format_hex(start, alpha));
        // Follows the colour, leaving alone what is being typed for it.
        let model = color.clone();
        let echo_of = echo.clone();
        Effect::new(move || {
            let now = model.get();
            if echo_of.writing.get() || echo_of.kept.take() == Some(now) {
                return;
            }
            let typed = reactive::untracked(|| parse_hex(&hex.get(), alpha));
            let same = typed.is_some_and(|t| {
                (t.r, t.g, t.b) == (now.r, now.g, now.b) && (!alpha || t.a == now.a)
            });
            if !same {
                hex.set(format_hex(now, alpha));
            }
        });
        let name = tree.localization().message(Message::HexColor).to_owned();
        let kept = color.clone();
        let stored = color.clone();
        let input = crate::textbox::text_box(hex)
            .accessible_label(name)
            .max_length(if alpha { 9 } else { 7 })
            .validate(move |text| {
                parse_hex(text, alpha)
                    .map(drop)
                    .ok_or(Message::InvalidColor)
            })
            // Enter shows what the model kept of the text.
            .on_submit(move || {
                let now = reactive::untracked(|| stored.get());
                if parse_hex(&reactive::untracked(|| hex.get()), alpha).is_some() {
                    hex.set(format_hex(now, alpha));
                }
            })
            .on_change(move |text| {
                if let Some(mut typed) = parse_hex(&text, alpha) {
                    if !alpha {
                        typed.a = reactive::untracked(|| kept.get()).a;
                    }
                    echo.pick.set(true);
                    pick.set(Some(typed));
                }
            });
        children.push(input.boxed().build(tree));
        if !swatches.is_empty() {
            children.push(strip(tree, Kind::Swatches));
        }
        tree.insert_widget(Column, children)
    }
}

/// The parts of the popup, one under another.
struct Column;

impl Widget for Column {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let pad = f64::from(cx.theme().metrics.gap_label) * 2.0;
        let width = panel_width(cx.theme()).min(constraints.max.width);
        let inner = (width - pad * 2.0).max(0.0);
        let mut height = pad;
        for &child in children {
            let limits =
                BoxConstraints::new(Size::new(inner, 0.0), Size::new(inner, f64::INFINITY));
            height += cx.measure_child(child, limits).height + pad;
        }
        Size::new(width, height)
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let pad = f64::from(cx.theme().metrics.gap_label) * 2.0;
        let inner = (bounds.width() - pad * 2.0).max(0.0);
        let mut y = bounds.y0 + pad;
        for &child in children {
            let limits =
                BoxConstraints::new(Size::new(inner, 0.0), Size::new(inner, f64::INFINITY));
            let height = cx.measure_child(child, limits).height;
            let x = bounds.x0 + pad;
            cx.arrange_child(child, Rect::new(x, y, x + inner, y + height));
            y += height + pad;
        }
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Area,
    Hue,
    Alpha,
    Swatches,
}

/// One control of the popup that is painted rather than composed.
struct Strip {
    locale: Localization,
    theme: Theme,
    kind: Kind,
    color: Binding<Color>,
    /// The colour last read, to tell an outside change from our own.
    seen: Color,
    /// Kept apart from the colour: a grey has no hue of its own.
    hsv: RwSignal<[f64; 3]>,
    shown: [f64; 3],
    pick: RwSignal<Option<Color>>,
    swatches: Rc<[Color]>,
    /// The swatch the keyboard is on.
    cursor: usize,
    dragging: bool,
}

const COLUMNS: usize = 8;

impl Strip {
    fn current(&self) -> Color {
        self.color.with(|c| *c)
    }

    fn choose(&mut self, cx: &mut Cx<'_>, hsv: [f64; 3], alpha: u8) {
        self.shown = hsv;
        self.hsv.set(hsv);
        self.pick.set(Some(from_hsv(hsv, alpha)));
        cx.request_paint();
    }

    fn drag(&mut self, cx: &mut Cx<'_>, bounds: Rect, pos: Point) {
        let x = ((pos.x - bounds.x0) / bounds.width()).clamp(0.0, 1.0);
        let y = ((pos.y - bounds.y0) / bounds.height()).clamp(0.0, 1.0);
        let mut hsv = self.shown;
        let mut alpha = self.current().a;
        match self.kind {
            Kind::Area => (hsv[1], hsv[2]) = (x, 1.0 - y),
            Kind::Hue => hsv[0] = x * 359.0,
            Kind::Alpha => alpha = (x * 255.0).round() as u8,
            Kind::Swatches => return,
        }
        self.choose(cx, hsv, alpha);
    }

    fn swatch_rect(&self, bounds: Rect, index: usize) -> Rect {
        let cell = bounds.width() / COLUMNS as f64;
        let inset = f64::from(self.theme.metrics.gap_label) * 0.5;
        let origin = Point::new(
            bounds.x0 + (index % COLUMNS) as f64 * cell,
            bounds.y0 + (index / COLUMNS) as f64 * cell,
        );
        Rect::from_origin_size(origin, Size::new(cell, cell)).inset(-inset)
    }

    fn take_swatch(&mut self, cx: &mut Cx<'_>, index: usize) {
        if let Some(&color) = self.swatches.get(index) {
            self.cursor = index;
            self.choose(cx, to_hsv(color), color.a);
        }
    }

    fn key(&mut self, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> bool {
        let big = modifiers.contains(Modifiers::SHIFT);
        if self.kind == Kind::Swatches {
            let count = self.swatches.len() as isize;
            let by = match key {
                Key::Left => -1,
                Key::Right => 1,
                Key::Up => -(COLUMNS as isize),
                Key::Down => COLUMNS as isize,
                Key::Enter | Key::Space => {
                    self.take_swatch(cx, self.cursor);
                    return true;
                }
                _ => return false,
            };
            let next = self.cursor as isize + by;
            if (0..count).contains(&next) {
                self.cursor = next as usize;
                cx.request_paint();
            }
            return true;
        }
        let mut hsv = self.shown;
        let mut alpha = self.current().a;
        let step = if big { 10.0 } else { 1.0 };
        let (horizontal, vertical) = match key {
            Key::Left => (-step, 0.0),
            Key::Right => (step, 0.0),
            Key::Up => (0.0, step),
            Key::Down => (0.0, -step),
            Key::PageUp => (0.0, 10.0),
            Key::PageDown => (0.0, -10.0),
            Key::Home => (-1000.0, 0.0),
            Key::End => (1000.0, 0.0),
            _ => return false,
        };
        match self.kind {
            Kind::Area => {
                hsv[1] = (hsv[1] + horizontal * 0.01).clamp(0.0, 1.0);
                hsv[2] = (hsv[2] + vertical * 0.01).clamp(0.0, 1.0);
            }
            Kind::Hue => hsv[0] = (hsv[0] + horizontal + vertical).clamp(0.0, 359.0),
            _ => {
                let next = f64::from(alpha) + (horizontal + vertical) * 2.55;
                alpha = next.round().clamp(0.0, 255.0) as u8;
            }
        }
        self.choose(cx, hsv, alpha);
        true
    }

    fn thumb(&self, cx: &mut PaintCx<'_>, center: Point) {
        let radius = f64::from(cx.theme().check.size) * 0.4;
        cx.stroke_circle(center, radius + 1.5, Color::BLACK, 1.0);
        cx.stroke_circle(center, radius, Color::WHITE, 2.0);
    }
}

impl Widget for Strip {
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
    }
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::PaintOnly
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let color = self.color.get();
            let mut hsv = self.hsv.get();
            if std::mem::replace(&mut self.seen, color) != color {
                let same = from_hsv(hsv, color.a) == color;
                if !same {
                    let mut next = to_hsv(color);
                    if next[1] == 0.0 {
                        next[0] = hsv[0];
                    }
                    if next[2] == 0.0 {
                        next[1] = hsv[1];
                    }
                    hsv = next;
                    self.hsv.set(hsv);
                }
            }
            self.shown = hsv;
            true
        })
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        self.theme = theme;
        let width = constraints.max.width;
        let control = f64::from(theme.metrics.control_height);
        let height = match self.kind {
            Kind::Area => width * 0.75,
            Kind::Hue | Kind::Alpha => (control * 0.5).max(f64::from(theme.check.size)),
            Kind::Swatches => self.swatches.len().div_ceil(COLUMNS) as f64 * width / COLUMNS as f64,
        };
        Size::new(width, height)
    }
    fn paint_bounds(&self, bounds: Rect) -> Rect {
        let outset = f64::from(self.theme.check.size);
        bounds.inflate(outset, outset)
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let c = theme.colors;
        let radius = theme.check.radius;
        let [hue, sat, val] = self.shown;
        let focused = state.contains(NodeFlags::FOCUS_VISIBLE);
        match self.kind {
            Kind::Area => {
                // White to the pure hue gives the saturation, and black
                // fading in from the top the brightness.
                let pure = from_hsv([hue, 1.0, 1.0], 255);
                let black = Color::rgba(0, 0, 0, 0);
                cx.fill_rect(bounds, across(bounds, &[Color::WHITE, pure]));
                cx.fill_rect(bounds, down(bounds, &[black, Color::BLACK]));
                cx.stroke_rect(bounds, c.hairline, 1.0);
                let at = Point::new(
                    bounds.x0 + sat * bounds.width(),
                    bounds.y0 + (1.0 - val) * bounds.height(),
                );
                self.thumb(cx, at);
            }
            Kind::Hue => {
                let wheel: [Color; 7] =
                    std::array::from_fn(|i| from_hsv([i as f64 * 60.0, 1.0, 1.0], 255));
                cx.fill_rect(bounds, across(bounds, &wheel));
                cx.stroke_rect(bounds, c.hairline, 1.0);
                let x = bounds.x0 + hue / 359.0 * bounds.width();
                self.thumb(cx, Point::new(x, bounds.center().y));
            }
            Kind::Alpha => {
                let color = self.current();
                checkerboard(cx, bounds);
                let ends = [Color { a: 0, ..color }, Color { a: 255, ..color }];
                cx.fill_rect(bounds, across(bounds, &ends));
                cx.stroke_rect(bounds, c.hairline, 1.0);
                let x = bounds.x0 + f64::from(color.a) / 255.0 * bounds.width();
                self.thumb(cx, Point::new(x, bounds.center().y));
            }
            Kind::Swatches => {
                let current = self.current();
                for (i, &color) in self.swatches.iter().enumerate() {
                    let rect = self.swatch_rect(bounds, i);
                    paint_swatch(cx, rect, color);
                    let gap = f64::from(theme.button.focus_gap);
                    if color == current {
                        let mark = chrome::rounded(rect.inset(-gap), radius);
                        cx.stroke_rounded_rect(mark, c.surface, gap);
                    }
                    if focused && i == self.cursor {
                        chrome::focus_ring(cx, rect.inset(-gap), radius);
                    }
                }
                return;
            }
        }
        if focused {
            chrome::focus_ring(cx, bounds, radius);
        }
    }
    fn claims_touch_drag(&self, _pos: Point, _dx: f64, _dy: f64, _bounds: Rect) -> bool {
        self.kind != Kind::Swatches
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
                if self.kind == Kind::Swatches {
                    let hit = (0..self.swatches.len())
                        .find(|&i| self.swatch_rect(bounds, i).contains(pos));
                    if let Some(index) = hit {
                        self.take_swatch(cx, index);
                    }
                } else {
                    self.dragging = true;
                    self.drag(cx, bounds, pos);
                }
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if self.dragging => {
                self.drag(cx, bounds, pos);
                Propagation::Stop
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            }
            | Event::PointerCancel => {
                self.dragging = false;
                Propagation::Stop
            }
            Event::KeyDown { key, modifiers }
                if state.contains(NodeFlags::FOCUSED) && self.key(cx, key, modifiers) =>
            {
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
        use sagui_core::accesskit::{Action, Node, Role};
        let (role, name) = match self.kind {
            // Its two sliders are the semantic children.
            Kind::Area => (Role::Group, Message::Saturation),
            Kind::Hue => (Role::Slider, Message::Hue),
            Kind::Alpha => (Role::Slider, Message::Opacity),
            Kind::Swatches => (Role::ListBox, Message::ColorSwatches),
        };
        let mut node = Node::new(role);
        node.set_label(self.locale.message(name));
        if role == Role::Slider {
            let (value, max) = if self.kind == Kind::Hue {
                (self.shown[0], 359.0)
            } else {
                (f64::from(self.current().a) / 2.55, 100.0)
            };
            node.set_numeric_value(value.round());
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(max);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        use sagui_core::tree::SemanticChild;
        match self.kind {
            Kind::Area => [
                ("saturation", Message::Saturation, self.shown[1]),
                ("brightness", Message::Brightness, self.shown[2]),
            ]
            .into_iter()
            .map(|(key, name, value)| {
                let mut node = Node::new(Role::Slider);
                node.set_label(self.locale.message(name));
                node.set_numeric_value((value * 100.0).round());
                node.set_min_numeric_value(0.0);
                node.set_max_numeric_value(100.0);
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
                SemanticChild::new(key, bounds, node)
            })
            .collect(),
            Kind::Swatches => self
                .swatches
                .iter()
                .enumerate()
                .map(|(i, &color)| {
                    let mut node = Node::new(Role::ListBoxOption);
                    node.set_label(format_hex(color, color.a < 255));
                    node.set_selected(color == self.current());
                    node.add_action(Action::Click);
                    let mut child =
                        SemanticChild::new(i.to_string(), self.swatch_rect(bounds, i), node);
                    child.current = i == self.cursor;
                    child
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        use sagui_core::accesskit::Action;
        let by = match action {
            Action::Increment => 1.0,
            Action::Decrement => -1.0,
            _ => 0.0,
        };
        if self.kind == Kind::Swatches {
            if let Ok(index) = key.parse() {
                self.take_swatch(cx, index);
            }
        } else if by != 0.0 {
            let mut hsv = self.shown;
            let part = if key == "saturation" { 1 } else { 2 };
            hsv[part] = (hsv[part] + by * 0.01).clamp(0.0, 1.0);
            self.choose(cx, hsv, self.current().a);
        }
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _state: NodeFlags,
    ) {
        use sagui_core::accesskit::Action;
        match req.action {
            Action::Increment => {
                self.key(cx, Key::Right, Modifiers::empty());
            }
            Action::Decrement => {
                self.key(cx, Key::Left, Modifiers::empty());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_codes_and_hsv_round_trip() {
        assert_eq!(parse_hex("#f0a", false), Some(Color::rgb(255, 0, 170)));
        assert_eq!(parse_hex("2563EB", false), Some(Color::rgb(37, 99, 235)));
        assert_eq!(parse_hex("#2563EB80", false), None);
        assert_eq!(
            parse_hex("#2563EB80", true),
            Some(Color::rgba(37, 99, 235, 128))
        );
        assert_eq!(parse_hex("#25", true), None);
        for c in [
            Color::rgb(37, 99, 235),
            Color::rgb(234, 179, 8),
            Color::rgb(0, 0, 0),
            Color::rgb(128, 128, 128),
        ] {
            assert_eq!(from_hsv(to_hsv(c), 255), c);
        }
    }
}
