//! [`RadioButton`], and [`RadioGroup`] with the typed choice core it shares with
//! the segmented control.

use crate::CheckState;
use crate::checkbox::{CheckStyle, blended};
use crate::chrome::{Restyle, check_style};
use crate::form::InputOptions;
use crate::label::{IntoTextSource, TextSource};
use crate::table::tip::Tip;
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::RoundedRect;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{
    self, Bind, Binding, IntoReactive, Memo, ReactiveProp, ReadSignal, RwSignal, signal,
};
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::Theme;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// The look of one radio
// ---------------------------------------------------------------------------

/// Paints a radio as its style says and returns the corner radius it used. Set
/// only by `.style(...)`, so that other radios do not carry it.
type Custom = dyn Fn(&mut PaintCx<'_>, Point, bool, NodeFlags, f64, bool) -> f64;

/// `f` with what a styled radio needs around it.
fn restyle(
    f: impl Fn(CheckStyle, &Theme, NodeFlags, bool) -> CheckStyle + 'static,
) -> Restyle<Custom> {
    Some(Rc::new(Box::new(
        move |cx: &mut PaintCx<'_>, center, selected, state: NodeFlags, hover, invalid| {
            let theme = *cx.theme();
            let radius = f64::from(theme.check.size) * 0.5;
            let disabled = state.contains(NodeFlags::DISABLED);
            let check = if selected {
                CheckState::Checked
            } else {
                CheckState::Unchecked
            };
            let style = blended(
                |hover| CheckStyle {
                    radius,
                    ..check_style(&theme, check, disabled, hover)
                },
                |style, state| f(style, &theme, state, selected),
                state,
                hover,
            );
            // Round unless the style asks for less than a circle.
            let corner = style.radius.min(radius);
            let shape = |cx: &mut PaintCx<'_>, r: f64, corner: f64, color: Color| {
                if corner >= r {
                    cx.fill_circle(center, r, color);
                } else {
                    let square = Rect::from_center_size(center, Size::new(r * 2.0, r * 2.0));
                    cx.fill_rounded_rect(RoundedRect::from_rect(square, corner), color);
                }
            };
            let outline = |cx: &mut PaintCx<'_>, color: Color| {
                if corner >= radius {
                    cx.stroke_circle(center, radius - 0.5, color, 1.0);
                } else {
                    let side = radius * 2.0 - 1.0;
                    let square = Rect::from_center_size(center, Size::new(side, side));
                    cx.stroke_rounded_rect(RoundedRect::from_rect(square, corner), color, 1.0);
                }
            };
            shape(cx, radius, corner, style.background);
            if selected {
                shape(cx, radius * 0.4, corner * 0.4, style.mark);
            }
            if let Some(edge) = style.border {
                outline(cx, edge);
            }
            if invalid && !disabled {
                outline(cx, theme.colors.danger);
            }
            corner
        },
    )))
}

/// The circle of a radio, centred on `center`.
fn radio_mark(
    cx: &mut PaintCx<'_>,
    center: Point,
    selected: bool,
    state: NodeFlags,
    hover: f64,
    invalid: bool,
    custom: &Restyle<Custom>,
) {
    let theme = *cx.theme();
    let c = theme.colors;
    let radius = f64::from(theme.check.size) * 0.5;
    let disabled = state.contains(NodeFlags::DISABLED);
    let mut corner = radius;
    if let Some(custom) = custom {
        corner = custom(cx, center, selected, state, hover, invalid);
    } else if selected {
        let (fill, dot) = if disabled {
            (c.field, c.surface)
        } else {
            (c.accent, c.on_accent)
        };
        cx.fill_circle(center, radius, fill);
        cx.fill_circle(center, radius * 0.4, dot);
        if invalid && !disabled {
            cx.stroke_circle(center, radius - 0.5, c.danger, 1.0);
        }
    } else {
        let (fill, edge) = match () {
            () if disabled => (c.disabled_fill, c.field),
            () if invalid => (crate::chrome::mix(c.surface, c.hover, hover), c.danger),
            () => (
                crate::chrome::mix(c.surface, c.hover, hover),
                crate::chrome::mix(c.control, c.text, hover),
            ),
        };
        cx.fill_circle(center, radius, fill);
        cx.stroke_circle(center, radius - 0.5, edge, 1.0);
    }
    if state.contains(NodeFlags::FOCUS_VISIBLE) {
        let square = Rect::from_center_size(center, Size::new(radius * 2.0, radius * 2.0));
        crate::chrome::focus_ring(cx, square, corner as f32);
    }
}

// ---------------------------------------------------------------------------
// RadioButton
// ---------------------------------------------------------------------------

pub struct RadioButton<T: PartialEq + Clone + 'static> {
    modifiers: sagui_core::tree::Modifiers,
    text: TextSource,
    value: T,
    selected: Binding<T>,
    /// `None` follows the theme.
    font_size: Option<ReactiveProp<f64>>,
    change: Option<Change<T>>,
    style: Restyle<Custom>,
}

type Change<T> = Box<dyn FnMut(T, &mut Cx<'_>)>;

/// Creates a `RadioButton` bound to a shared model (no string group names needed).
///
/// This is the bare building block, for a choice laid out by hand. It has no
/// label, hint, validation or place in a form: those belong to [`radio_group`],
/// which is also one Tab stop in which the arrow keys move the choice. Prefer it
/// for a set of choices.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn radio_button<T: PartialEq + Clone + 'static>(
    text: impl IntoTextSource,
    value: T,
    selected: impl Bind<T>,
) -> RadioButton<T> {
    RadioButton {
        modifiers: Default::default(),
        text: text.into_text_source(),
        value,
        selected: selected.bind(),
        font_size: None,
        change: None,
        style: None,
    }
}

impl<T: PartialEq + Clone + 'static> RadioButton<T> {
    /// Called with this button's value when the user chooses it and it was not
    /// chosen already. Application writes are excluded.
    #[inline(never)]
    pub fn on_change(self, mut handler: impl FnMut(T) + 'static) -> Self {
        self.on_change_with(move |value, _| handler(value))
    }
    /// Like [`on_change`](Self::on_change), with the event context.
    #[inline(never)]
    pub fn on_change_with(mut self, handler: impl FnMut(T, &mut Cx<'_>) + 'static) -> Self {
        self.change = Some(Box::new(handler));
        self
    }
    /// Adjusts the look. `f` receives the style of the theme, the state of the
    /// widget and whether it is chosen, and returns the style to paint. Under the
    /// pointer it is called for the hovered and the resting state and the two
    /// are blended. A disabled radio keeps the disabled colours. A `radius`
    /// below half of `check.size` squares the circle off.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(CheckStyle, &Theme, NodeFlags, bool) -> CheckStyle + 'static,
    ) -> Self {
        self.style = restyle(f);
        self
    }
    #[inline(never)]
    pub fn font_size(mut self, size: impl IntoReactive<f64>) -> Self {
        self.font_size = Some(size.into_reactive());
        self
    }
}

struct RadioButtonWidget<T: PartialEq + Clone + 'static> {
    text_source: TextSource,
    text: String,
    value: T,
    selected: Binding<T>,
    change: Option<Change<T>>,
    is_selected: bool,
    font_size_prop: Option<ReactiveProp<f64>>,
    font_size: Option<f64>,
    layout_changed: bool,
    text_size: Size,
    scale: f64,
    hover: Transition,
    style: Restyle<Custom>,
}

impl<T: PartialEq + Clone + 'static> RadioButton<T> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<T: PartialEq + Clone + 'static> View for RadioButton<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(
            RadioButtonWidget {
                text_source: self.text,
                text: String::new(),
                value: self.value,
                selected: self.selected,
                change: self.change,
                is_selected: false,
                font_size_prop: self.font_size,
                font_size: None,
                layout_changed: false,
                text_size: Size::ZERO,
                scale: 1.0,
                hover: Default::default(),
                style: self.style,
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

impl<T: PartialEq + Clone + 'static> RadioButtonWidget<T> {
    fn text_font(&self, theme: &Theme) -> f64 {
        self.font_size
            .unwrap_or_else(|| f64::from(theme.typography.body.size))
    }
    fn choose(&mut self, cx: &mut Cx<'_>) {
        let chosen = self.selected.with(|v| *v == self.value);
        self.selected.set(self.value.clone());
        cx.request_paint();
        if !chosen && let Some(change) = &mut self.change {
            change(self.value.clone(), cx);
        }
    }
}

impl<T: PartialEq + Clone + 'static> Widget for RadioButtonWidget<T> {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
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
            let next_text = self.text_source.eval();
            let text_changed = next_text != self.text;
            self.text = next_text;
            let font = self.font_size_prop.as_ref().map(ReactiveProp::eval);
            self.layout_changed = text_changed || font != self.font_size;
            self.font_size = font;
            let next = self.selected.with(|v| *v == self.value);
            let sel_changed = next != self.is_selected;
            self.is_selected = next;
            self.layout_changed || sel_changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let d = f64::from(theme.check.size);
        self.scale = cx.dpi_scale();
        self.text_size = cx.measure_text(&self.text, self.text_font(&theme));
        // Leaf-control contract: clamp desired size to the offered constraints;
        // paint clips text overflow to the arranged bounds.
        constraints.constrain(Size::new(
            d + f64::from(theme.check.gap) + self.text_size.width,
            crate::chrome::labelled_height(&theme, self.text_size.height.max(d), &self.text),
        ))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::button::RING_ROOM, crate::button::RING_ROOM)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let d = f64::from(theme.check.size);
        let disabled = state.contains(NodeFlags::DISABLED);
        let hover = self.hover.highlight(cx, state.contains(NodeFlags::HOVERED));
        radio_mark(
            cx,
            crate::chrome::mark_center(bounds, d, d, self.scale),
            self.is_selected,
            state,
            hover,
            false,
            &self.style,
        );
        let color = if disabled {
            theme.colors.disabled_text
        } else {
            theme.colors.text
        };
        crate::chrome::choice_text(
            cx,
            bounds,
            d + f64::from(theme.check.gap),
            &self.text,
            self.text_size,
            self.text_font(&theme),
            color,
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
                self.choose(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.choose(cx);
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::RadioButton);
        node.set_label(self.text.clone());
        node.set_toggled(self.is_selected.into());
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
            self.choose(cx);
        }
    }
}

// ---------------------------------------------------------------------------
// Typed choices: the items of `radio_group` and `segmented`
// ---------------------------------------------------------------------------

/// What [`radio_group`] and [`segmented`](crate::segmented()) take as options: a
/// `Vec`, array or iterator, or a signal, memo or closure giving a `Vec`, which
/// keeps the choices up to date. `M` only tells these apart and is inferred.
pub trait IntoOptions<T: 'static, M> {
    /// Turns the value into the choices, which follow it if it is reactive.
    fn into_options(self) -> ReactiveProp<Vec<T>>;
}

#[doc(hidden)]
pub struct FromItems;
#[doc(hidden)]
pub struct FromReactive;

impl<T: 'static, I: IntoIterator<Item = T>> IntoOptions<T, FromItems> for I {
    fn into_options(self) -> ReactiveProp<Vec<T>> {
        ReactiveProp::Static(self.into_iter().collect())
    }
}

macro_rules! reactive_options {
    ($($source:ident),+) => {$(
        impl<T: Clone + 'static> IntoOptions<T, FromReactive> for $source<Vec<T>> {
            fn into_options(self) -> ReactiveProp<Vec<T>> {
                self.into_reactive()
            }
        }
    )+};
}
reactive_options!(RwSignal, ReadSignal, Memo);

impl<T: 'static, F: Fn() -> Vec<T> + 'static> IntoOptions<T, FromReactive> for F {
    fn into_options(self) -> ReactiveProp<Vec<T>> {
        ReactiveProp::Dynamic(Rc::new(self))
    }
}

/// The typed half of a set of choices.
type Label<T> = Rc<dyn Fn(&T) -> String>;
type Rule<T, R> = Box<dyn Fn(&T) -> R>;

/// The text of options that were given no label: strings show themselves. Anything
/// else has none, which debug builds say once for each control.
pub(crate) fn own_text<T: 'static>() -> Label<T> {
    let text = text_of(std::any::type_name::<T>());
    Rc::new(move |item| text(item))
}

/// [`own_text`] for items of the type with this name.
pub(crate) fn text_of(_name: &'static str) -> crate::engine::Read<String> {
    #[cfg(debug_assertions)]
    let told = Cell::new(false);
    Rc::new(move |item| {
        if let Some(text) = item.downcast_ref::<&'static str>() {
            return (*text).to_owned();
        }
        if let Some(text) = item.downcast_ref::<String>() {
            return text.clone();
        }
        #[cfg(debug_assertions)]
        if !told.replace(true) {
            eprintln!(
                "sagui: options of type `{_name}` show no text. Say what they show with \
                 `.label(..)` or `.format_label(..)`."
            );
        }
        String::new()
    })
}

pub(crate) struct Choices<T: 'static> {
    items: ReactiveProp<Vec<T>>,
    pub selected: Binding<T>,
    pub label: Label<T>,
    pub disabled: Option<Rule<T, bool>>,
    pub icon: Option<Rule<T, Option<Icon>>>,
    pub options: InputOptions<T>,
    /// Set while the control has an error to show.
    pub invalid: Rc<Cell<bool>>,
}

impl<T: 'static> Choices<T> {
    pub fn new(items: ReactiveProp<Vec<T>>, selected: Binding<T>) -> Self {
        Self {
            items,
            selected,
            label: own_text(),
            disabled: None,
            icon: None,
            options: Default::default(),
            invalid: Default::default(),
        }
    }
}

/// The builder methods `radio_group` and `segmented` share. The type has the
/// `choices` field. `label` names the items, so the caption of the whole control
/// is `field_label`.
macro_rules! choice_methods {
    () => {
        /// The text of each option, borrowed from it. It is also its accessible
        /// name. Strings need none.
        #[inline(never)]
        pub fn label(self, f: impl Fn(&T) -> &str + 'static) -> Self {
            self.format_label(move |item| f(item).to_owned())
        }
        /// Like [`label`](Self::label) for text that has to be built.
        #[inline(never)]
        pub fn format_label(mut self, f: impl Fn(&T) -> String + 'static) -> Self {
            self.choices.label = std::rc::Rc::new(f);
            self
        }
        /// Options for which this is `true` cannot be chosen. Signals read here
        /// are followed.
        #[inline(never)]
        pub fn disabled_if(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
            self.choices.disabled = Some(Box::new(f));
            self
        }
        /// The caption above the control and its accessible name.
        #[inline(never)]
        pub fn field_label(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.choices.options.label = Some(crate::stack::caption(text));
            self
        }
        #[inline(never)]
        pub fn hint(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.choices.options.hint = Some(text.into_text_source());
            self
        }
        /// Adds a rule for the value chosen; the message of an error is shown under the control.
        #[inline(never)]
        pub fn validate<E: Into<sagui_core::reactive::ValidationError>>(
            mut self,
            f: impl Fn(&T) -> Result<(), E> + 'static,
        ) -> Self {
            self.choices
                .options
                .validator
                .push(Box::new(move |value| f(value).map_err(Into::into)));
            self
        }
        /// A check that takes time; see the same method on the inputs.
        #[inline(never)]
        pub fn validate_async(
            mut self,
            check: impl Fn(&T, crate::form::ValidationReply) + 'static,
        ) -> Self {
            self.choices.options.check_later(check);
            self
        }
        #[inline(never)]
        pub fn validation_error(
            mut self,
            error: impl sagui_core::reactive::IntoReactive<
                Option<sagui_core::reactive::ValidationError>,
            >,
        ) -> Self {
            self.choices.options.error = Some(error.into_reactive());
            self
        }
        /// Called when the user chooses another option. Application writes are
        /// excluded.
        #[inline(never)]
        pub fn on_change(self, mut handler: impl FnMut(T) + 'static) -> Self {
            self.on_change_with(move |value, _| handler(value))
        }
        #[inline(never)]
        pub fn on_change_with(
            mut self,
            handler: impl FnMut(T, &mut sagui_core::tree::Cx<'_>) + 'static,
        ) -> Self {
            self.choices.options.change = Some(Box::new(handler));
            self
        }
    };
}
pub(crate) use choice_methods;

/// What is shown of the options, free of their type.
#[derive(Default)]
pub(crate) struct ChoiceState {
    pub labels: Vec<String>,
    pub disabled: Vec<bool>,
    pub icons: Vec<Option<Icon>>,
    pub selected: Option<usize>,
    pub hovered: Option<usize>,
    pub invalid: Rc<Cell<bool>>,
}

impl ChoiceState {
    pub fn len(&self) -> usize {
        self.labels.len()
    }

    /// The option that has the keyboard: the chosen one, else the first enabled.
    pub fn cursor(&self) -> Option<usize> {
        self.selected
            .filter(|&i| !self.disabled[i])
            .or_else(|| self.disabled.iter().position(|d| !d))
    }

    /// The option a key moves the choice to, skipping disabled ones and going
    /// round at the ends.
    fn target(&self, key: Key) -> Option<usize> {
        let n = self.len();
        let enabled = |i: &usize| !self.disabled[*i];
        let from = self.selected;
        match key {
            Key::Home => (0..n).find(enabled),
            Key::End => (0..n).rev().find(enabled),
            Key::Right | Key::Down => {
                let start = from.map_or(0, |i| i + 1);
                (0..n).map(|k| (start + k) % n).find(enabled)
            }
            Key::Left | Key::Up => {
                let start = from.unwrap_or(n);
                (1..=n).map(|k| (start + n - k) % n).find(enabled)
            }
            _ => None,
        }
    }
}

/// How a set of choices is laid out and painted.
pub(crate) trait Look: 'static {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        state: &ChoiceState,
        constraints: BoxConstraints,
    ) -> Size;
    /// The area of option `index`, which the pointer and assistive technology use.
    fn item_rect(&self, bounds: Rect, index: usize) -> Rect;
    /// See [`Widget::control_box`].
    fn control_box(&self, size: Size) -> (f64, f64) {
        (0.0, size.height)
    }
    /// Fits the options into `bounds`, cutting texts where they must be.
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, state: &ChoiceState, bounds: Rect);
    /// Whether the text of option `index` is cut.
    fn cut(&self, index: usize) -> bool;
    /// How much narrower the control is than its options can be.
    fn unfit_width(&self) -> f64;
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: &ChoiceState, flags: NodeFlags);
    #[cfg(feature = "a11y")]
    fn horizontal(&self) -> bool;
}

/// What the options are, read again whenever they may have changed.
struct Listed {
    labels: Vec<String>,
    disabled: Vec<bool>,
    icons: Vec<Option<Icon>>,
    selected: Option<usize>,
}

/// What needs the type of the options, so that the widget is compiled once for
/// each look and not for each type.
trait Options {
    fn read(&mut self) -> Listed;
    fn choose(&self, index: usize);
}

struct Typed<T: 'static> {
    choices: Choices<T>,
    items: Vec<T>,
}

impl<T: Clone + PartialEq + 'static> Options for Typed<T> {
    fn read(&mut self) -> Listed {
        self.items = self.choices.items.eval();
        let (choices, items) = (&self.choices, &self.items);
        let is_off = |item| choices.disabled.as_ref().is_some_and(|f| f(item));
        let icon = |item| choices.icon.as_ref().and_then(|f| f(item));
        Listed {
            labels: items.iter().map(|item| (choices.label)(item)).collect(),
            disabled: items.iter().map(is_off).collect(),
            icons: items.iter().map(icon).collect(),
            selected: choices
                .selected
                .with(|value| items.iter().position(|item| item == value)),
        }
    }

    fn choose(&self, index: usize) {
        self.choices.selected.set(self.items[index].clone());
    }
}

struct ChoiceWidget<L> {
    options: Box<dyn Options>,
    state: ChoiceState,
    look: L,
    layout_changed: bool,
    /// The whole text of a cut option.
    tip: Tip,
    /// Written by the tip when its wait is over.
    waker: RwSignal<u64>,
}

/// Mounts the control, with its caption and form registration when it has them.
pub(crate) fn insert_choices<T: Clone + PartialEq + 'static, L: Look>(
    tree: &mut UiTree,
    mut choices: Choices<T>,
    look: L,
) -> NodeId {
    let options = std::mem::take(&mut choices.options);
    let binding = choices.selected.clone();
    let state = ChoiceState {
        invalid: choices.invalid.clone(),
        ..Default::default()
    };
    let waker = signal(0_u64);
    let widget = ChoiceWidget {
        tip: Tip::new(move || waker.update(|n| *n += 1)),
        waker,
        options: Box::new(Typed {
            choices,
            items: Vec::new(),
        }),
        state,
        look,
        layout_changed: false,
    };
    options.insert(tree, binding, widget)
}

impl<L: Look> ChoiceWidget<L> {
    fn choose(&mut self, cx: &mut Cx<'_>, index: usize) {
        if self.state.disabled.get(index) != Some(&false) || self.state.selected == Some(index) {
            return;
        }
        self.state.selected = Some(index);
        self.options.choose(index);
        cx.request_paint();
    }

    fn item_at(&self, bounds: Rect, pos: Point) -> Option<usize> {
        (0..self.state.len()).find(|&i| self.look.item_rect(bounds, i).contains(pos))
    }

    fn hover(&mut self, cx: &mut Cx<'_>, next: Option<usize>) {
        if next != self.state.hovered {
            self.state.hovered = next;
            cx.request_paint();
        }
    }
}

impl<L: Look> Widget for ChoiceWidget<L> {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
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
            self.waker.get();
            let Listed {
                labels,
                disabled,
                icons,
                selected,
            } = self.options.read();
            self.layout_changed = labels != self.state.labels || icons != self.state.icons;
            let changed = self.layout_changed
                || disabled != self.state.disabled
                || selected != self.state.selected;
            self.state.labels = labels;
            self.state.disabled = disabled;
            self.state.icons = icons;
            self.state.selected = selected;
            self.state.hovered = self.state.hovered.filter(|&i| i < self.state.labels.len());
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        constraints.constrain(self.look.measure(cx, &self.state, constraints))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.look.arrange(cx, &self.state, bounds);
    }

    fn unfit_width(&self) -> f64 {
        self.look.unfit_width()
    }

    fn has_pending_change(&self) -> bool {
        self.tip.is_due()
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::button::RING_ROOM, crate::button::RING_ROOM)
    }

    fn control_box(&self, size: Size) -> (f64, f64) {
        self.look.control_box(size)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, flags: NodeFlags) {
        self.look.paint(cx, bounds, &self.state, flags);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        flags: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PendingChange => {
                self.tip.open(cx);
                return Propagation::Stop;
            }
            // A disabled option can still be read.
            Event::PointerMove { pos, .. } => {
                let cut = self.item_at(bounds, pos).filter(|&i| self.look.cut(i));
                let found = cut.map(|i| {
                    let text = self.state.labels[i].clone();
                    ((None, i), text, self.look.item_rect(bounds, i))
                });
                self.tip.over(cx, found);
            }
            Event::PointerLeave | Event::PointerDown { .. } | Event::KeyDown { .. } => {
                self.tip.hide(cx);
            }
            _ => {}
        }
        if flags.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerMove { pos, .. } => {
                let next = self.item_at(bounds, pos);
                self.hover(cx, next);
                Propagation::Continue
            }
            Event::PointerLeave => {
                self.hover(cx, None);
                Propagation::Continue
            }
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => Propagation::Stop,
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(index) = self.item_at(bounds, pos) {
                    self.choose(cx, index);
                }
                Propagation::Stop
            }
            Event::KeyDown { key, modifiers }
                if flags.contains(NodeFlags::FOCUSED) && modifiers.is_empty() =>
            {
                // Enter is left to the form around the control.
                let target = if key == Key::Space {
                    self.state.cursor()
                } else {
                    self.state.target(key)
                };
                match target {
                    Some(index) => {
                        self.choose(cx, index);
                        Propagation::Stop
                    }
                    None => Propagation::Continue,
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
        use sagui_core::accesskit::{Node, Orientation, Role};
        let mut node = Node::new(Role::RadioGroup);
        node.set_orientation(if self.look.horizontal() {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        });
        if let Some(i) = self.state.selected {
            node.set_value(self.state.labels[i].clone());
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        let cursor = self.state.cursor();
        (0..self.state.len())
            .map(|i| {
                let mut node = Node::new(Role::RadioButton);
                node.set_label(self.state.labels[i].clone());
                node.set_toggled((self.state.selected == Some(i)).into());
                if self.state.disabled[i] {
                    node.set_disabled();
                } else {
                    node.add_action(Action::Click);
                }
                let mut child = sagui_core::tree::SemanticChild::new(
                    i.to_string(),
                    self.look.item_rect(bounds, i),
                    node,
                );
                child.current = cursor == Some(i);
                child
            })
            .collect()
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        if action == sagui_core::accesskit::Action::Click
            && let Ok(index) = key.parse()
        {
            self.choose(cx, index);
        }
    }
}

// ---------------------------------------------------------------------------
// RadioGroup
// ---------------------------------------------------------------------------

/// Radios for one typed value, made by [`radio_group`].
pub struct RadioGroup<T: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    choices: Choices<T>,
    horizontal: bool,
    style: Restyle<Custom>,
}

/// One radio per option, choosing the value of `selected`.
///
/// The group is one Tab stop. Arrow keys move the choice and skip disabled
/// options, Home and End go to the first and last, and Space chooses. Strings
/// show themselves, options of another type show what
/// [`label`](RadioGroup::label) says. A value
/// that is not among the options leaves every radio off.
///
/// ```ignore
/// radio_group([Plan::Free, Plan::Pro], plan)
///     .format_label(|p| p.to_string())
///     .field_label("Plan")
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn radio_group<T: Clone + PartialEq + 'static, M>(
    options: impl IntoOptions<T, M>,
    selected: impl Bind<T>,
) -> RadioGroup<T> {
    RadioGroup {
        modifiers: Default::default(),
        choices: Choices::new(options.into_options(), selected.bind()),
        horizontal: false,
        style: None,
    }
}

impl<T: Clone + PartialEq + 'static> RadioGroup<T> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
    choice_methods!();

    /// Adjusts the look. `f` receives the style of the theme, the state of the
    /// option and whether it is chosen, and returns the style to paint. Under the
    /// pointer it is called for the hovered and the resting state and the two
    /// are blended. A disabled radio keeps the disabled colours. A `radius`
    /// below half of `check.size` squares the circle off.
    #[inline(never)]
    pub fn style(
        mut self,
        f: impl Fn(CheckStyle, &Theme, NodeFlags, bool) -> CheckStyle + 'static,
    ) -> Self {
        self.style = restyle(f);
        self
    }

    /// Lays the radios in a row instead of a column.
    #[inline(never)]
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }
}

impl<T: Clone + PartialEq + 'static> View for RadioGroup<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        self.choices.options.invalid = Some(self.choices.invalid.clone());
        let look = RadioLook {
            horizontal: self.horizontal,
            style: self.style,
            ..Default::default()
        };
        let id = insert_choices(tree, self.choices, look);
        modifiers.apply(tree, id)
    }
}

#[derive(Default)]
struct RadioLook {
    horizontal: bool,
    /// Item areas from the origin of the group.
    items: Vec<Rect>,
    text_sizes: Vec<Size>,
    /// The text of each option as shown.
    shown: Vec<String>,
    shown_sizes: Vec<Size>,
    unfit: f64,
    scale: f64,
    /// One per option.
    hover: Vec<Transition>,
    style: Restyle<Custom>,
}

impl Look for RadioLook {
    #[cfg(feature = "a11y")]
    fn horizontal(&self) -> bool {
        self.horizontal
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        state: &ChoiceState,
        _constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let d = f64::from(theme.check.size);
        let font = f64::from(theme.typography.body.size);
        self.scale = cx.dpi_scale();
        self.text_sizes = state
            .labels
            .iter()
            .map(|label| cx.measure_text(label, font))
            .collect();
        self.items.clear();
        self.hover
            .resize_with(self.text_sizes.len(), Default::default);
        let (mut x, mut y) = (0.0, 0.0);
        let mut size = Size::ZERO;
        for (text, label) in self.text_sizes.iter().zip(&state.labels) {
            let width = d + f64::from(theme.check.gap) + text.width;
            // Stacked or side by side, a row is like a single radio's.
            let height = crate::chrome::labelled_height(&theme, text.height.max(d), label);
            let item = Rect::new(x, y, x + width, y + height);
            self.items.push(item);
            size = Size::new(size.width.max(item.x1), size.height.max(item.y1));
            if self.horizontal {
                x = item.x1 + f64::from(theme.metrics.gap_field);
            } else {
                // Rows touch: their height alone sets the pitch.
                y = item.y1;
            }
        }
        size
    }

    fn control_box(&self, size: Size) -> (f64, f64) {
        // The first option stands for a stack of them.
        self.items
            .first()
            .map_or((0.0, size.height), |first| (first.y0, first.height()))
    }

    fn item_rect(&self, bounds: Rect, index: usize) -> Rect {
        self.items
            .get(index)
            .map_or(Rect::ZERO, |r| *r + bounds.origin().to_vec2())
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, state: &ChoiceState, bounds: Rect) {
        let theme = *cx.theme();
        let font = f64::from(theme.typography.body.size);
        let lead = f64::from(theme.check.size) + f64::from(theme.check.gap);
        let mut spacing = f64::from(theme.metrics.gap_field);
        let dots = cx.measure_text("...", font).width;
        let natural: Vec<f64> = self.text_sizes.iter().map(|t| lead + t.width).collect();
        let floor = vec![lead + dots; natural.len()];
        let (widths, unfit) = if self.horizontal {
            // The room between options gives way first.
            let gaps = natural.len().saturating_sub(1) as f64;
            if gaps > 0.0 {
                let room = (bounds.width() - natural.iter().sum::<f64>()) / gaps;
                spacing = spacing.min(room.max(f64::from(theme.metrics.gap_label)));
            }
            let between = spacing * gaps;
            crate::fit::share(&natural, &floor, bounds.width() - between)
        } else {
            let widths = natural
                .iter()
                .zip(&floor)
                .map(|(n, f)| n.min(bounds.width().max(*f)))
                .collect();
            let widest = natural.iter().zip(&floor).map(|(n, f)| n.min(*f));
            let unfit = (widest.fold(0.0, f64::max) - bounds.width()).max(0.0);
            (widths, unfit)
        };
        self.unfit = unfit;
        let mut x = 0.0;
        self.shown.clear();
        for (i, width) in widths.into_iter().enumerate() {
            let item = &mut self.items[i];
            if self.horizontal {
                *item = Rect::new(x, item.y0, x + width, item.y1);
                x = item.x1 + spacing;
            } else {
                item.x1 = item.x0 + width;
            }
            let label = &state.labels[i];
            self.shown.push(if width + 0.5 < natural[i] {
                crate::rich_text::trim_line(
                    label,
                    width - lead,
                    crate::rich_text::TextTrimming::CharacterEllipsis,
                    &|s| cx.measure_text(s, font).width,
                )
            } else {
                label.clone()
            });
        }
        self.shown_sizes.clone_from(&self.text_sizes);
        for i in 0..self.shown.len() {
            if self.cut(i) {
                self.shown_sizes[i].width = cx.measure_text(&self.shown[i], font).width;
            }
        }
    }

    fn cut(&self, index: usize) -> bool {
        self.shown.get(index).is_some_and(|s| s.ends_with("..."))
    }

    fn unfit_width(&self) -> f64 {
        self.unfit
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: &ChoiceState, flags: NodeFlags) {
        if self.unfit > 0.5 {
            cx.with_clip(bounds, |cx| self.draw(cx, bounds, state, flags));
        } else {
            self.draw(cx, bounds, state, flags);
        }
    }
}

impl RadioLook {
    fn draw(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: &ChoiceState, flags: NodeFlags) {
        let theme = *cx.theme();
        let d = f64::from(theme.check.size);
        let font = f64::from(theme.typography.body.size);
        let group = flags - NodeFlags::HOVERED - NodeFlags::FOCUS_VISIBLE - NodeFlags::FOCUSED;
        let focused = flags
            .contains(NodeFlags::FOCUS_VISIBLE)
            .then(|| state.cursor())
            .flatten();
        for (i, text_size) in self.shown_sizes.iter().enumerate().take(state.len()) {
            let item = self.item_rect(bounds, i);
            let disabled = flags.contains(NodeFlags::DISABLED) || state.disabled[i];
            let over = state.hovered == Some(i);
            let hover = self.hover.get(i).map_or(0.0, |t| t.highlight(cx, over));
            // The state of this option alone.
            let mut option = group;
            option.set(NodeFlags::DISABLED, disabled);
            option.set(NodeFlags::HOVERED, over && !disabled);
            if focused == Some(i) {
                option |= flags & (NodeFlags::FOCUSED | NodeFlags::FOCUS_VISIBLE);
            }
            radio_mark(
                cx,
                crate::chrome::mark_center(item, d, d, self.scale),
                state.selected == Some(i),
                option,
                hover,
                state.invalid.get(),
                &self.style,
            );
            let color = if disabled {
                theme.colors.disabled_text
            } else {
                theme.colors.text
            };
            crate::chrome::choice_text(
                cx,
                item,
                d + f64::from(theme.check.gap),
                &self.shown[i],
                *text_size,
                font,
                color,
            );
        }
    }
}
