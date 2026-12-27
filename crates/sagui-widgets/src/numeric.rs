use crate::adornment::{Adornments, Slots, adornment_methods};
use crate::label::TextSource;
use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{
    self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal, ValidationError, signal,
};
use sagui_core::render::PaintCx;
use sagui_core::tree::TextInputState;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TextInputKind, TreeLayoutCx, UiTree, View,
    Widget,
};
use std::cell::Cell;
use std::rc::Rc;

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

mod sealed {
    /// A number of any supported type: `i128` holds every integer of them.
    #[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
    pub enum Number {
        Int(i128),
        Float(f64),
    }

    pub trait Sealed: Sized {
        const OPTIONAL: bool;
        const INTEGER: bool;
        /// The smallest and largest value of the type.
        fn limits() -> (Number, Number);
        fn number(&self) -> Option<Number>;
        /// `None` only for an empty value of a type that cannot be empty.
        fn from_number(number: Option<Number>) -> Option<Self>;
    }
}
use sealed::Number;

/// A type that [`number_input`](numeric_up_down) can edit: `i32`, `i64`, `u8`,
/// `u16`, `u32`, `u64`, `usize`, `f32`, `f64`, and `Option` of each. Only an
/// `Option` can be left empty. The trait is sealed.
pub trait NumberValue: sealed::Sealed + Clone + PartialEq + 'static {
    /// The number inside: what `range` and `step` take.
    type Scalar: Copy + PartialEq + 'static + Into<ScalarNumber>;
}

/// A [`NumberValue::Scalar`] in the form the widget works with.
#[doc(hidden)]
pub struct ScalarNumber(Number);

macro_rules! number_types {
    ($kind:ident, $integer:literal, $wide:ty: $($t:ty),+) => {$(
        impl sealed::Sealed for $t {
            const OPTIONAL: bool = false;
            const INTEGER: bool = $integer;
            fn limits() -> (Number, Number) {
                (Number::$kind(<$t>::MIN as $wide), Number::$kind(<$t>::MAX as $wide))
            }
            fn number(&self) -> Option<Number> {
                Some(Number::$kind(*self as $wide))
            }
            fn from_number(number: Option<Number>) -> Option<Self> {
                number.map(|number| match number {
                    Number::Int(v) => v as $t,
                    Number::Float(v) => v as $t,
                })
            }
        }
        impl NumberValue for $t {
            type Scalar = $t;
        }
        impl From<$t> for ScalarNumber {
            fn from(value: $t) -> Self {
                Self(Number::$kind(value as $wide))
            }
        }
        impl sealed::Sealed for Option<$t> {
            const OPTIONAL: bool = true;
            const INTEGER: bool = $integer;
            fn limits() -> (Number, Number) {
                <$t as sealed::Sealed>::limits()
            }
            fn number(&self) -> Option<Number> {
                self.and_then(|v| v.number())
            }
            fn from_number(number: Option<Number>) -> Option<Self> {
                Some(<$t as sealed::Sealed>::from_number(number))
            }
        }
        impl NumberValue for Option<$t> {
            type Scalar = $t;
        }
    )+};
}
number_types!(Int, true, i128: i32, i64, u8, u16, u32, u64, usize);
number_types!(Float, false, f64: f32, f64);

impl Number {
    fn add(self, step: Self, times: i32) -> Self {
        match (self, step) {
            (Self::Int(a), Self::Int(b)) => {
                Self::Int(a.saturating_add(b.saturating_mul(times.into())))
            }
            (Self::Float(a), Self::Float(b)) => Self::Float(a + b * f64::from(times)),
            _ => self,
        }
    }

    /// The value a step down from `self`, on the steps counted from `origin`.
    fn below(self, step: Self, origin: Self) -> Self {
        match (self, step, origin) {
            (Self::Int(a), Self::Int(b), Self::Int(o)) if b > 0 => {
                Self::Int(o + (a - o - 1).div_euclid(b) * b)
            }
            (Self::Float(a), Self::Float(b), Self::Float(o)) if b > 0.0 => {
                let at = (a - o) / b;
                let k = (at - 1e-9 * at.abs().max(1.0)).ceil() - 1.0;
                Self::Float(o + k * b)
            }
            _ => self.add(step, -1),
        }
    }

    fn clamp(self, (min, max): (Self, Self)) -> Self {
        if self > max {
            max
        } else if self >= min {
            self
        } else {
            min
        }
    }

    fn within(self, (min, max): (Self, Self)) -> bool {
        self >= min && self <= max
    }

    fn rounded(self, decimals: usize) -> Self {
        match self {
            Self::Float(v) => {
                let scale = 10f64.powi(decimals as i32);
                let rounded = (v * scale).round() / scale;
                Self::Float(if rounded.is_finite() { rounded } else { v })
            }
            int => int,
        }
    }
}

/// How numbers are written.
#[derive(Clone, Copy)]
struct Style {
    decimals: usize,
    grouping: bool,
}

fn format(number: Number, style: Style, locale: &Localization) -> String {
    let formats = locale.formats();
    let plain = match number {
        Number::Int(v) => v.to_string(),
        Number::Float(v) if v.is_finite() => formats.format_decimal(v, style.decimals),
        Number::Float(_) => return String::new(),
    };
    if !style.grouping {
        return plain;
    }
    let digits = plain.strip_prefix('-').unwrap_or(&plain);
    let sign = &plain[..plain.len() - digits.len()];
    let whole = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    let mut out = sign.to_owned();
    for (i, c) in digits[..whole].chars().enumerate() {
        if i > 0 && (whole - i) % 3 == 0 {
            out.push(formats.group_separator());
        }
        out.push(c);
    }
    out.push_str(&digits[whole..]);
    out
}

/// Reads text written with the separators of the locale. Thousands separators
/// must stand before groups of three digits, so that `1,5` is not read as 15.
/// A single decimal point is accepted where the locale uses a comma.
fn parse(text: &str, integer: bool, locale: &Localization) -> Option<Number> {
    let formats = locale.formats();
    let (decimal, group) = (formats.decimal_separator, formats.group_separator());
    let mut text = text.trim().to_owned();
    if group.is_whitespace() {
        text = text.replace([' ', '\u{202f}'], &group.to_string());
    }
    let whole = text.split(decimal).next().unwrap_or_default();
    let grouped = whole.contains(group);
    let valid_groups = whole
        .trim_start_matches(['-', '+'])
        .split(group)
        .enumerate()
        .all(|(i, part)| {
            part.bytes().all(|b| b.is_ascii_digit())
                && if i == 0 {
                    (1..=3).contains(&part.len())
                } else {
                    part.len() == 3
                }
        });
    let plain = if !grouped || valid_groups {
        text.replace(group, "").replace(decimal, ".")
    } else if group == '.' && !text.contains(decimal) && text.matches('.').count() == 1 {
        text
    } else {
        return None;
    };
    if !integer {
        return plain
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite())
            .map(Number::Float);
    }
    let digits = plain.trim_start_matches(['-', '+']);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Too long for any type: still a number, so it is reported as out of range.
    Some(Number::Int(plain.parse().unwrap_or(
        if plain.starts_with('-') {
            i128::MIN
        } else {
            i128::MAX
        },
    )))
}

fn range_error(number: Number, limit: Number, style: Style) -> ValidationError {
    let key = if number < limit {
        Message::NumberTooSmall
    } else {
        Message::NumberTooLarge
    };
    ValidationError::localized(move |locale| {
        locale
            .message(key)
            .replace("{value}", &format(limit, style, locale))
    })
}

type Limit = Option<ReactiveProp<Number>>;

/// The range in force: what the app set, within what the type holds.
fn bounds(min: &Limit, max: &Limit, (low, high): (Number, Number)) -> (Number, Number) {
    let min = min.as_ref().map_or(low, |v| v.eval().clamp((low, high)));
    let max = max.as_ref().map_or(high, |v| v.eval().clamp((low, high)));
    (min, if max >= min { max } else { min })
}

/// A numeric field with minus and plus buttons. Made by [`numeric_up_down`].
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::numeric_up_down;
///
/// let copies = signal(1u32);
/// let field = numeric_up_down(copies).label("Copies").range(1, 99);
/// ```
pub struct NumericUpDown<T: NumberValue = f64> {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<T>,
    value: Binding<T>,
    min: Limit,
    max: Limit,
    step: ReactiveProp<Number>,
    decimals: ReactiveProp<usize>,
    width: ReactiveProp<f64>,
    read_only: ReactiveProp<bool>,
    clamp: bool,
    grouping: bool,
    around: Adornments,
    restyle: crate::textbox::InputRestyle,
    placeholder: Option<TextSource>,
}

/// The default width; `.width(..)` overrides it.
const WIDTH: f64 = 130.0;

/// Numeric input with minus and plus buttons, typing, Up/Down/PageUp/PageDown and
/// mouse wheel, for any [`NumberValue`].
///
/// There is no range unless [`range`](NumericUpDown::range) sets one: only the
/// limits of the type apply. Numbers are shown with the decimal and thousands
/// separators of the locale; thousands separators are removed while the field has
/// focus. Floating point values are shown with no decimals unless
/// [`decimals`](NumericUpDown::decimals) says otherwise.
///
/// A typed number is applied while typing if it is in range. On Enter or focus
/// loss, a number outside the range is kept and shown as an error (or clamped,
/// with [`clamp`](NumericUpDown::clamp)), an empty field becomes `None` for an
/// `Option` and otherwise returns to the last value, and text that is not a
/// number is discarded. The buttons, keys and wheel always stay in range.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn numeric_up_down<T: NumberValue>(value: impl Bind<T>) -> NumericUpDown<T> {
    NumericUpDown {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        value: value.bind(),
        min: None,
        max: None,
        step: ReactiveProp::Static(if T::INTEGER {
            Number::Int(1)
        } else {
            Number::Float(1.0)
        }),
        decimals: ReactiveProp::Static(0),
        width: ReactiveProp::Static(WIDTH),
        read_only: ReactiveProp::Static(false),
        clamp: false,
        grouping: true,
        around: Adornments::default(),
        restyle: None,
        placeholder: None,
    }
}

fn scalar<S: Copy + Into<ScalarNumber> + 'static>(
    value: impl IntoReactive<S>,
) -> ReactiveProp<Number> {
    value.into_reactive().map(|v| v.into().0)
}

impl<T: NumberValue> NumericUpDown<T> {
    crate::form::input_methods!(T);
    crate::textbox::input_style_method!(restyle);
    adornment_methods!(around);

    /// Marks an optional value as required, with the localized message while it is
    /// empty. A value that cannot be empty always passes.
    #[inline(never)]
    pub fn required(mut self) -> Self {
        self.options.require(|value| value.number().is_none());
        self
    }

    /// Smallest and largest value the field accepts. A maximum below the minimum
    /// counts as the minimum.
    #[inline(never)]
    pub fn range(
        mut self,
        min: impl IntoReactive<T::Scalar>,
        max: impl IntoReactive<T::Scalar>,
    ) -> Self {
        self.min = Some(scalar(min));
        self.max = Some(scalar(max));
        self
    }

    /// What the buttons and keys add or take away. The default is 1.
    #[inline(never)]
    pub fn step(mut self, step: impl IntoReactive<T::Scalar>) -> Self {
        self.step = scalar(step);
        self
    }

    /// Decimal places of a floating point value, at most 6. The default is 0.
    #[inline(never)]
    pub fn decimals(mut self, decimals: impl IntoReactive<usize>) -> Self {
        self.decimals = decimals.into_reactive().map(|decimals| decimals.min(6));
        self
    }

    /// Whether a typed number outside the range is moved to the nearest limit
    /// when the field is left. The default is false: it is kept, with an error.
    #[inline(never)]
    pub fn clamp(mut self, clamp: bool) -> Self {
        self.clamp = clamp;
        self
    }

    /// Whether thousands are separated. The default is true; turn it off for
    /// years, ports and other numbers that are names.
    #[inline(never)]
    pub fn grouping(mut self, grouping: bool) -> Self {
        self.grouping = grouping;
        self
    }

    /// A hint shown while the field is empty.
    #[inline(never)]
    pub fn placeholder(mut self, text: impl crate::label::IntoTextSource) -> Self {
        self.placeholder = Some(text.into_text_source());
        self
    }

    /// The value can be focused, selected and copied, but not changed.
    #[inline(never)]
    pub fn read_only(mut self, read_only: impl IntoReactive<bool>) -> Self {
        self.read_only = read_only.into_reactive();
        self
    }

    /// The default is 130 DIP.
    #[inline(never)]
    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(|width| width.max(64.0));
        self.hug_width()
    }

    common_modifiers!();
    common_height!();
    common_size!();
}

impl<T: NumberValue> View for NumericUpDown<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        // The editor works on the number; validators and callbacks see the value.
        let (read, write) = (self.value.clone(), self.value.clone());
        let number = Binding::new(
            move || read.with(sealed::Sealed::number),
            move |n| {
                if let Some(value) = T::from_number(n) {
                    write.set(value);
                }
            },
        );
        let (min, max) = (self.min.clone(), self.max.clone());
        let limits = T::limits();
        let (decimals, grouping) = (self.decimals.clone(), self.grouping);
        if min.is_some() || max.is_some() {
            let (min, max, decimals) = (min.clone(), max.clone(), decimals.clone());
            let check = move |value: &T| {
                let Some(number) = value.number() else {
                    return Ok(());
                };
                let range = bounds(&min, &max, limits);
                if number.within(range) {
                    return Ok(());
                }
                let style = Style {
                    decimals: decimals.eval(),
                    grouping,
                };
                Err(range_error(number, number.clamp(range), style))
            };
            self.options
                .validator
                .insert(0, BoxFn::new(Box::new(check)));
        }
        // Typed text that no value of the type can hold.
        let text_error = signal(None::<ValidationError>);
        let given = self.options.error.take();
        self.options.error = Some(ReactiveProp::Dynamic(RcFn::new(Rc::new(move || {
            given
                .as_ref()
                .and_then(ReactiveProp::eval)
                .or_else(|| text_error.get())
        }))));
        let invalid = Rc::new(Cell::new(false));
        self.options.invalid = Some(invalid.clone());

        // A form reset drops text the value never took.
        let resets = signal(0u32);
        self.options.resets = Some(resets);
        let mut editor = SingleLineEditor::new(RwSignal::new(String::new()), 0.0, Insets::ZERO);
        editor.invalid = Some(invalid);
        editor.restyle = self.restyle;
        editor.buf.rules.accept = Some(RcFn::new(Rc::new(|c: char| {
            c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | ',' | ' ' | '\u{a0}' | '\u{202f}')
        })));
        let focused = signal(false);
        let (children, slots) = self.around.build(tree, focused, None);
        let widget = NumericWidget {
            narrow: narrowed::<T>,
            placeholder_source: self.placeholder,
            placeholder: String::new(),
            resets,
            seen_resets: 0,
            before: None,
            locale: tree.localization().clone(),
            editor,
            typed: false,
            value: number,
            limits,
            min_prop: min,
            max_prop: max,
            step_prop: self.step,
            decimals_prop: self.decimals,
            width_prop: self.width,
            read_only_prop: self.read_only,
            integer: T::INTEGER,
            optional: T::OPTIONAL,
            clamp: self.clamp,
            grouping,
            cached: None,
            range: limits,
            step: Number::Int(1),
            decimals: 0,
            width: WIDTH,
            text_error,
            slots,
            focused,
            stepper: 0.0,
            inset: 0.0,
            target: None,
            layout_changed: false,
            hover: None,
        };
        let id = self
            .options
            .insert_with_children(tree, self.value, widget, children);
        modifiers.apply(tree, id)
    }
}

/// `number` as the value's type keeps it. An `f32` holds 1.1 as a slightly
/// different `f64`, which the field has to compare with. Integers are exact.
fn narrowed<T: NumberValue>(number: Number) -> Number {
    if T::INTEGER {
        return number;
    }
    T::from_number(Some(number))
        .and_then(|value| value.number())
        .unwrap_or(number)
}

struct NumericWidget {
    narrow: fn(Number) -> Number,
    placeholder_source: Option<TextSource>,
    placeholder: String,
    resets: RwSignal<u32>,
    seen_resets: u32,
    /// What the value was when typing began, to go back to if the text is
    /// more than the type holds.
    before: Option<Number>,
    locale: Localization,
    editor: SingleLineEditor,
    /// The text was typed and may differ from the formatted value.
    typed: bool,
    value: Binding<Option<Number>>,
    limits: (Number, Number),
    min_prop: Limit,
    max_prop: Limit,
    step_prop: ReactiveProp<Number>,
    decimals_prop: ReactiveProp<usize>,
    width_prop: ReactiveProp<f64>,
    read_only_prop: ReactiveProp<bool>,
    integer: bool,
    optional: bool,
    clamp: bool,
    grouping: bool,
    cached: Option<Number>,
    range: (Number, Number),
    step: Number,
    decimals: usize,
    width: f64,
    text_error: RwSignal<Option<ValidationError>>,
    slots: Slots,
    focused: RwSignal<bool>,
    /// Width of each of the two buttons.
    stepper: f64,
    /// Space between the buttons and the edge of the field.
    inset: f64,
    /// Touch density: the width of the area that presses each button, which
    /// is then as tall as the field and wider than what is drawn.
    target: Option<f64>,
    layout_changed: bool,
    /// The hovered button: true for plus.
    hover: Option<bool>,
}

impl NumericWidget {
    fn style(&self) -> Style {
        Style {
            decimals: self.decimals,
            // Separators would get in the way of editing.
            grouping: self.grouping && !self.focused.get_untracked(),
        }
    }

    fn formatted(&self, style: Style) -> String {
        self.cached
            .map_or_else(String::new, |v| format(v, style, &self.locale))
    }

    fn show_value(&mut self) {
        self.typed = false;
        self.text_error.set_if_changed(None);
        let text = self.formatted(self.style());
        if text != self.editor.cached_text() {
            self.editor.buf.load(text);
            let end = self.editor.buf.char_len();
            self.editor.buf.select(end, end);
        }
    }

    fn measure_text(&mut self, cx: &Cx<'_>) {
        let font_size = self.editor.font_size;
        self.editor.measure(|s| cx.measure_text(s, font_size));
    }

    /// Writes the value and notes what the model made of it, which may round,
    /// clamp or refuse. So that is not taken for a change from outside.
    fn store(&mut self, value: Option<Number>) {
        self.value.set(value);
        self.cached = self.value.get_untracked();
    }

    /// Sets the value and shows what is stored, formatted.
    fn set_value(&mut self, cx: &mut Cx<'_>, value: Option<Number>) {
        self.store(value);
        self.show_value();
        self.measure_text(cx);
        cx.request_layout();
    }

    fn bump(&mut self, cx: &mut Cx<'_>, times: i32) {
        if self.editor.read_only {
            return;
        }
        // An empty value starts at zero, or the limit nearest to it.
        let next = match self.cached {
            // The maximum may lie between two steps: the way down goes back to them.
            Some(v) if times < 0 && v == self.range.1 => {
                let origin = match () {
                    () if self.min_prop.is_some() => self.range.0,
                    () if self.integer => Number::Int(0),
                    () => Number::Float(0.0),
                };
                v.below(self.step, origin).add(self.step, times + 1)
            }
            Some(v) => v.add(self.step, times),
            None if self.integer => Number::Int(0),
            None => Number::Float(0.0),
        };
        let next = (self.narrow)(next.clamp(self.range).rounded(self.decimals));
        self.set_value(cx, Some(next));
    }

    /// Applies a number while it is being typed, leaving the text alone.
    fn apply_typed(&mut self) {
        if !self.typed {
            self.before = self.cached;
        }
        self.typed = true;
        self.text_error.set_if_changed(None);
        let text = self.editor.cached_text();
        let next = if text.trim().is_empty() {
            if !self.optional {
                return;
            }
            None
        } else {
            match parse(text, self.integer, &self.locale) {
                Some(v) if (self.narrow)(v).within(self.range) => {
                    Some((self.narrow)(v.rounded(self.decimals)))
                }
                _ => return,
            }
        };
        self.store(next);
    }

    fn commit(&mut self, cx: &mut Cx<'_>) {
        if !self.typed {
            return;
        }
        let text = self.editor.cached_text();
        if text.trim().is_empty() {
            let value = if self.optional { None } else { self.cached };
            return self.set_value(cx, value);
        }
        let Some(number) = parse(text, self.integer, &self.locale) else {
            return self.set_value(cx, self.cached);
        };
        let number = (self.narrow)(number.rounded(self.decimals));
        if number.within(self.range) {
            self.set_value(cx, Some(number));
        } else if self.clamp {
            self.set_value(cx, Some(number.clamp(self.range)));
        } else if number.within(self.limits) {
            self.set_value(cx, Some(number));
        } else {
            // Not what was typed up to the digit that was too much either.
            self.store(self.before);
            self.typed = false;
            let style = Style {
                decimals: self.decimals,
                grouping: self.grouping,
            };
            let error = range_error(number, number.clamp(self.range), style);
            self.text_error.set_if_changed(Some(error));
        }
    }

    fn stepper_rect(&self, bounds: Rect, plus: bool) -> Rect {
        let right = bounds.x1 - self.inset - if plus { 0.0 } else { self.stepper };
        let y = (bounds.height() - self.stepper).max(0.0) * 0.5;
        Rect::new(right - self.stepper, bounds.y0 + y, right, bounds.y1 - y)
    }

    fn hit_stepper(&self, bounds: Rect, pos: Point) -> Option<bool> {
        if self.editor.read_only {
            return None;
        }
        [false, true].into_iter().find(|&plus| {
            let mut r = self.stepper_rect(bounds, plus);
            if let Some(width) = self.target {
                // Side by side from the right edge, so they never overlap.
                let right = bounds.x1 - if plus { 0.0 } else { width };
                r = Rect::new(right - width, bounds.y0, right, bounds.y1);
            }
            pos.x >= r.x0 && pos.x < r.x1 && pos.y >= bounds.y0 && pos.y <= bounds.y1
        })
    }

    fn at_limit(&self, plus: bool) -> bool {
        self.cached.is_some_and(|v| {
            if plus {
                v >= self.range.1
            } else {
                v <= self.range.0
            }
        })
    }
}

impl Widget for NumericWidget {
    fn debug_name(&self) -> &'static str {
        "NumericUpDownWidget"
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
        self.show_value();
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
        let (text_changed, text_deps) = self.editor.update_reactive();
        if text_changed {
            // Edited from the context menu.
            self.apply_typed();
        }
        let (changed, mut deps) = reactive::track_reads(|| {
            let range = bounds(&self.min_prop, &self.max_prop, self.limits);
            let range_changed = range != self.range;
            self.range = range;
            let value = self.value.get();
            // NaN never equals itself, and must not count as a change every time.
            let value_changed = value != self.cached
                && !matches!(
                    (value, self.cached),
                    (Some(Number::Float(a)), Some(Number::Float(b))) if a.is_nan() && b.is_nan()
                );
            if value_changed {
                self.cached = value;
            }
            let width = self.width_prop.update(&mut self.width);
            let format_changed = self.decimals_prop.update(&mut self.decimals);
            let step_changed = self.step_prop.update(&mut self.step);
            let read_only = self.read_only_prop.update(&mut self.editor.read_only);
            let hint = self.placeholder_source.as_ref().map(TextSource::eval);
            let hint = hint.unwrap_or_default();
            let hinted = hint != self.placeholder;
            self.placeholder = hint;
            let resets = self.resets.get();
            let reset = std::mem::replace(&mut self.seen_resets, resets) != resets;
            if value_changed || format_changed || reset {
                self.show_value();
            }
            self.layout_changed =
                width || text_changed || value_changed || format_changed || read_only || reset;
            self.layout_changed || range_changed || step_changed || hinted
        });
        deps.extend(text_deps);
        (changed, deps)
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(if self.hover.is_some() {
            CursorType::Default
        } else {
            CursorType::Text
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let input = theme.input;
        let body = f64::from(theme.typography.body.size);
        let gap = f64::from(theme.metrics.gap_label);
        let (x, y) = (f64::from(input.padding_x), f64::from(input.padding_y));
        self.editor.padding = Insets::new(x, y, x, y);
        self.editor.font_size = body;
        self.editor.measure(|s| cx.measure_text(s, body));
        let size = Size::new(
            self.width.min(constraints.max.width),
            (self.editor.line_height + y * 2.0).max(f64::from(input.height)),
        );
        self.stepper = (f64::from(input.height) * 0.75).round();
        self.inset = (f64::from(input.height) - self.stepper) * 0.5;
        // The touch density has 44 DIP controls.
        self.target = (input.height >= 44.0).then_some(44.0);
        let (left, right) = self.slots.measure(cx, children, size);
        self.editor.left_reserve = left;
        let buttons = match self.target {
            _ if self.editor.read_only => 0.0,
            Some(width) => width * 2.0,
            None => self.stepper * 2.0 + gap,
        };
        self.editor.right_reserve = right.max(gap) + buttons;
        size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let buttons = if self.editor.read_only {
            0.0
        } else {
            self.stepper * 2.0
        };
        self.slots.arrange(cx, children, bounds, buttons);
        self.editor.arrange(bounds);
    }

    fn child_clip(&self, bounds: Rect, _: usize) -> Option<sagui_core::tree::ChildClip> {
        Some(sagui_core::tree::ChildClip::rect(bounds))
    }

    fn tick(&mut self, now: std::time::Duration) -> (bool, bool) {
        self.editor.tick(now)
    }

    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        (!self.editor.read_only).then(|| self.editor.caret_rect(bounds))
    }

    fn touch_info(&self, bounds: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::selection(self.editor.selection_ends(bounds))
    }

    fn text_input_state(&self) -> Option<TextInputState<'_>> {
        self.editor.input_state()
    }

    fn text_input_kind(&self) -> TextInputKind {
        // The decimal keyboard of an iPhone has no minus sign.
        let negative = match self.range.0 {
            Number::Int(min) => min < 0,
            Number::Float(min) => min < 0.0,
        };
        if !negative {
            TextInputKind::Decimal
        } else {
            TextInputKind::Text
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        self.editor.paint(cx, bounds, state, &self.placeholder);
        let theme = cx.theme();
        let c = theme.colors;
        let icon = f64::from(theme.metrics.icon_size);
        let radius = theme.input.radius;
        let buttons: &[bool] = if self.editor.read_only {
            &[]
        } else {
            &[false, true]
        };
        for &plus in buttons {
            let rect = self.stepper_rect(bounds, plus);
            let off = state.contains(NodeFlags::DISABLED) || self.at_limit(plus);
            if self.hover == Some(plus) && !off {
                cx.fill_rounded_rect(crate::chrome::rounded(rect, radius), c.hover);
            }
            let ink = if off { c.disabled_text } else { c.muted };
            let (center, arm) = (rect.center(), icon * 0.25);
            let line = icon / 12.0;
            cx.draw_line(
                Point::new(center.x - arm, center.y),
                Point::new(center.x + arm, center.y),
                ink,
                line,
            );
            if plus {
                cx.draw_line(
                    Point::new(center.x, center.y - arm),
                    Point::new(center.x, center.y + arm),
                    ink,
                    line,
                );
            }
        }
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
                if self.hover.take().is_some() {
                    cx.request_paint();
                }
            }
            Event::PointerMove { pos, .. } if !self.editor.buf.is_dragging() => {
                let next = self.hit_stepper(bounds, pos);
                if next != self.hover {
                    self.hover = next;
                    cx.request_paint();
                }
                return Propagation::Continue;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(plus) = self.hit_stepper(bounds, pos) {
                    self.editor.fresh_focus = false;
                    self.bump(cx, if plus { 1 } else { -1 });
                    return Propagation::Stop;
                }
            }
            Event::PointerWheel { delta_y, .. } if event.scroll_delta(1.0).is_some() => {
                if delta_y.abs() > 0.01 && !self.editor.read_only {
                    self.bump(cx, if delta_y > 0.0 { 1 } else { -1 });
                    return Propagation::Stop;
                }
                return Propagation::Continue;
            }
            Event::FocusGained => {
                self.focused.set_if_changed(true);
                if !self.typed {
                    self.show_value();
                    self.measure_text(cx);
                }
            }
            Event::FocusLost => {
                self.focused.set_if_changed(false);
                self.commit(cx);
                if self.text_error.get_untracked().is_none() {
                    self.show_value();
                    self.measure_text(cx);
                }
            }
            Event::KeyDown { key, modifiers }
                if state.contains(NodeFlags::FOCUSED) && modifiers.is_empty() =>
            {
                let steps = match key {
                    Key::Up => 1,
                    Key::Down => -1,
                    Key::PageUp => 10,
                    Key::PageDown => -10,
                    Key::Enter => {
                        // Not consumed: Enter may also trigger a default button.
                        self.commit(cx);
                        return Propagation::Continue;
                    }
                    _ => 0,
                };
                if steps != 0 {
                    self.bump(cx, steps);
                    return Propagation::Stop;
                }
            }
            _ => {}
        }
        let before = self.editor.cached_text().to_owned();
        let propagation = self.editor.handle_event(cx, event, bounds, state);
        if before != self.editor.cached_text() {
            self.apply_typed();
        }
        propagation
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let float = |n: Number| match n {
            Number::Int(v) => v as f64,
            Number::Float(v) => v,
        };
        let mut node = Node::new(Role::SpinButton);
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
        if let Some(value) = self.cached {
            node.set_numeric_value(float(value));
        }
        if self.min_prop.is_some() {
            node.set_min_numeric_value(float(self.range.0));
        }
        if self.max_prop.is_some() {
            node.set_max_numeric_value(float(self.range.1));
        }
        node.set_value(self.formatted(Style {
            decimals: self.decimals,
            grouping: self.grouping,
        }));
        if self.editor.read_only {
            node.set_read_only();
        } else {
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
            node.add_action(Action::SetValue);
        }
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
        use sagui_core::accesskit::{Action, ActionData};
        if state.contains(NodeFlags::DISABLED) || self.editor.read_only {
            return;
        }
        match req.action {
            Action::Increment => self.bump(cx, 1),
            Action::Decrement => self.bump(cx, -1),
            Action::SetValue => {
                let number = match &req.data {
                    Some(ActionData::NumericValue(v)) if self.integer => {
                        Some(Number::Int(v.round() as i128))
                    }
                    Some(ActionData::NumericValue(v)) => Some(Number::Float(*v)),
                    Some(ActionData::Value(text)) => parse(text, self.integer, &self.locale),
                    _ => None,
                };
                if let Some(number) = number {
                    let number = (self.narrow)(number).clamp(self.range);
                    self.set_value(cx, Some(number));
                }
            }
            _ => {}
        }
    }
}
