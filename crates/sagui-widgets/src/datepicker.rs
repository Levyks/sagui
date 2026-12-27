//! The date field: typing in the locale's format, a calendar popup, limits and
//! forms. [`date_range_picker`](crate::daterange::date_range_picker) shares it.

use crate::calendar::{Floating, Geometry, Limits, Panel, Source, Span, limit_methods};
use crate::label::{IntoTextSource, TextSource};
use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, Modifiers as Keys, MouseButton, Propagation};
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
    CursorType, Cx, NodeFlags, PopupFocus, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use std::cell::Cell;
use std::rc::Rc;

pub use crate::date::{DateValue, SimpleDate};

/// What an app set on either date field.
pub(crate) struct Setup {
    pub limits: Limits,
    pub placeholder: TextSource,
    pub clearable: ReactiveProp<bool>,
    pub read_only: ReactiveProp<bool>,
    pub width: Option<ReactiveProp<f64>>,
    pub presets: Vec<(TextSource, (SimpleDate, SimpleDate))>,
    pub style: crate::textbox::InputRestyle,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            placeholder: "".into_text_source(),
            clearable: false.into_reactive(),
            read_only: false.into_reactive(),
            width: None,
            presets: Vec::new(),
            style: None,
        }
    }
}

/// The builder methods both date fields have, over `self.setup`.
macro_rules! date_methods {
    () => {
        limit_methods!(setup.limits);
        crate::textbox::input_style_method!(setup.style);

        /// Shown while the field is empty.
        #[inline(never)]
        pub fn placeholder(mut self, text: impl crate::label::IntoTextSource) -> Self {
            self.setup.placeholder = text.into_text_source();
            self
        }

        /// Shows a button that empties the field. A value that cannot be empty
        /// gets none.
        #[inline(never)]
        pub fn clearable(mut self) -> Self {
            self.setup.clearable = true.into_reactive();
            self
        }

        /// The date can be focused, selected and copied, but not changed. No
        /// button is shown and the calendar does not open.
        #[inline(never)]
        pub fn read_only(
            mut self,
            read_only: impl sagui_core::reactive::IntoReactive<bool>,
        ) -> Self {
            self.setup.read_only = read_only.into_reactive();
            self
        }

        /// The default is as wide as the field's text and buttons need.
        #[inline(never)]
        pub fn width(mut self, width: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
            self.setup.width = Some(width.into_reactive());
            self.hug_width()
        }

        common_modifiers!();
        common_height!();
        common_size!();
    };
}
pub(crate) use date_methods;

/// A date field with a calendar popup. Made by [`date_picker`].
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::{SimpleDate, date_picker};
///
/// let due = signal(SimpleDate::new(2026, 12, 24));
/// let field = date_picker(due)
///     .label("Due date")
///     .min(SimpleDate::new(2026, 1, 1));
/// ```
pub struct DatePicker<T: DateValue = SimpleDate> {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<T>,
    value: Binding<T>,
    setup: Setup,
}

/// A date field with a calendar popup, for a [`SimpleDate`] or, so that it can
/// be left empty, an `Option<SimpleDate>`.
///
/// A date can be typed in the order of the locale (`24/12/2026`, `12/24/2026`)
/// or as `2026-12-24`, always with a four digit year. The button, Alt+Down or
/// F4 opens the calendar. Text that is not a date stays in the field with an
/// error, and a date outside [`min`](DatePicker::min) and
/// [`max`](DatePicker::max), or disabled, is kept and shown as an error.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn date_picker<T: DateValue>(value: impl Bind<T>) -> DatePicker<T> {
    DatePicker {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        value: value.bind(),
        setup: Setup::default(),
    }
}

impl<T: DateValue> DatePicker<T> {
    crate::form::input_methods!(T);
    date_methods!();

    /// Marks an optional value as required, with the localized message while it
    /// is empty. A value that cannot be empty always passes.
    #[inline(never)]
    pub fn required(mut self) -> Self {
        self.options.require(|value| value.date().is_none());
        self
    }
}

impl<T: DateValue> View for DatePicker<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let (read, write) = (self.value.clone(), self.value.clone());
        let span = Binding::new(
            move || read.with(|v| v.date().map(|d| (d, d))),
            move |span: Span| {
                if let Some(value) = T::from_date(span.map(|s| s.0)) {
                    write.set(value);
                }
            },
        );
        if !T::OPTIONAL {
            self.setup.clearable = false.into_reactive();
        }
        let field = FieldSpec {
            value: span,
            range: false,
            optional: T::OPTIONAL,
            setup: self.setup,
        };
        let id = field.build(tree, self.options, self.value, |value| {
            value.date().map(|d| (d, d))
        });
        modifiers.apply(tree, id)
    }
}

/// Why `date` is not accepted.
fn limit_error(date: SimpleDate, limits: &Limits) -> Option<ValidationError> {
    if limits.allows(date) {
        return None;
    }
    let (min, max) = limits.bounds();
    let (key, limit) = if date < min {
        (Message::DateTooEarly, min)
    } else if date > max {
        (Message::DateTooLate, max)
    } else {
        (Message::DateUnavailable, date)
    };
    Some(ValidationError::localized(move |locale| {
        let value = limit.format_localized(locale.formats());
        locale.message(key).replace("{value}", &value)
    }))
}

/// What either date field is made of. A single date is a span of one day.
pub(crate) struct FieldSpec {
    pub value: Binding<Span>,
    pub range: bool,
    pub optional: bool,
    pub setup: Setup,
}

impl FieldSpec {
    /// Mounts the field under the form decoration of `options`, which works on
    /// the app's own value.
    pub fn build<T: Clone + PartialEq + 'static>(
        self,
        tree: &mut UiTree,
        mut options: crate::form::InputOptions<T>,
        value: Binding<T>,
        span: impl Fn(&T) -> Span + 'static,
    ) -> NodeId {
        let setup = self.setup;
        let limits = Rc::new(setup.limits);
        if limits.min.is_some() || limits.max.is_some() || limits.disabled.is_some() {
            let limits = limits.clone();
            options.validator.insert(
                0,
                BoxFn::new(Box::new(move |value: &T| {
                    let Some((start, end)) = span(value) else {
                        return Ok(());
                    };
                    match limit_error(start, &limits).or_else(|| limit_error(end, &limits)) {
                        Some(error) => Err(error),
                        None => Ok(()),
                    }
                })),
            );
        }
        // Typed text that is not a date.
        let text_error = signal(None::<ValidationError>);
        let given = options.error.take();
        options.error = Some(ReactiveProp::Dynamic(RcFn::new(Rc::new(move || {
            given
                .as_ref()
                .and_then(ReactiveProp::eval)
                .or_else(|| text_error.get())
        }))));
        let invalid = Rc::new(Cell::new(false));
        options.invalid = Some(invalid.clone());
        // A form reset drops what was typed, even if the value stays the same.
        let written = signal(0u32);
        options.resets = Some(written);
        let mut editor = SingleLineEditor::new(RwSignal::new(String::new()), 0.0, Insets::ZERO);
        editor.invalid = Some(invalid);
        editor.read_only = self.range;
        editor.plain = true;
        editor.restyle = setup.style;
        let separator = tree.localization().formats().date_separator;
        editor.buf.rules.accept = Some(RcFn::new(Rc::new(move |c: char| {
            c.is_ascii_digit() || matches!(c, '/' | '-' | '.' | ' ') || c == separator
        })));
        let widget = DateWidget {
            locale: tree.localization().clone(),
            editor,
            typed: false,
            range: self.range,
            optional: self.optional,
            value: self.value,
            cached: None,
            shown: false,
            limits,
            placeholder_source: setup.placeholder,
            placeholder: String::new(),
            clearable_prop: setup.clearable,
            clearable: false,
            read_only_prop: setup.read_only,
            read_only: false,
            width_prop: setup.width,
            width: None,
            presets: setup.presets,
            pick: signal(None),
            written,
            seen_written: 0,
            text_error,
            button: 0.0,
            inset: 0.0,
            layout_changed: false,
            hover: None,
            armed: None,
            fades: Default::default(),
        };
        options.insert(tree, value, widget)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Trailing {
    Open,
    Clear,
}

struct DateWidget {
    locale: Localization,
    editor: SingleLineEditor,
    /// The text was typed and may differ from the formatted value.
    typed: bool,
    range: bool,
    optional: bool,
    value: Binding<Span>,
    cached: Span,
    /// The text has been written from the value at least once.
    shown: bool,
    limits: Rc<Limits>,
    placeholder_source: TextSource,
    placeholder: String,
    clearable_prop: ReactiveProp<bool>,
    clearable: bool,
    read_only_prop: ReactiveProp<bool>,
    read_only: bool,
    width_prop: Option<ReactiveProp<f64>>,
    width: Option<f64>,
    presets: Vec<(TextSource, (SimpleDate, SimpleDate))>,
    /// A choice made in the popup, applied by the field itself so that it
    /// counts as an edit.
    pick: RwSignal<Span>,
    written: RwSignal<u32>,
    seen_written: u32,
    text_error: RwSignal<Option<ValidationError>>,
    /// Side of the trailing buttons.
    button: f64,
    inset: f64,
    layout_changed: bool,
    hover: Option<Trailing>,
    /// The button a press landed on, or [`Trailing::Open`] for the body of a
    /// range field. It acts when the press is released there.
    armed: Option<Trailing>,
    fades: [crate::button::Fade; 2],
}

impl DateWidget {
    fn formatted(&self) -> String {
        let formats = self.locale.formats();
        match self.cached {
            Some((start, end)) if self.range => format!(
                "{} – {}",
                start.format_localized(formats),
                end.format_localized(formats)
            ),
            Some((start, _)) => start.format_localized(formats),
            None => String::new(),
        }
    }

    fn show_value(&mut self) {
        self.typed = false;
        self.shown = true;
        self.text_error.set_if_changed(None);
        let text = self.formatted();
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

    /// Writes the value and notes what the model kept, so that is not taken for
    /// a change from outside.
    fn store(&mut self, value: Span) {
        self.value.set(value);
        self.cached = self.value.get_untracked();
    }

    fn set_value(&mut self, cx: &mut Cx<'_>, value: Span) {
        self.store(value);
        self.show_value();
        self.measure_text(cx);
        cx.request_layout();
    }

    /// Applies a date while it is being typed, leaving the text alone.
    fn apply_typed(&mut self) {
        self.typed = true;
        self.text_error.set_if_changed(None);
        let text = self.editor.cached_text();
        let next = if text.trim().is_empty() {
            if !self.optional {
                return;
            }
            None
        } else {
            match SimpleDate::parse(text, self.locale.formats()) {
                Some(date) if self.limits.allows(date) => Some((date, date)),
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
        match SimpleDate::parse(text, self.locale.formats()) {
            Some(date) => self.set_value(cx, Some((date, date))),
            None => {
                self.typed = false;
                let error = ValidationError::keyed(Message::InvalidDate);
                self.text_error.set_if_changed(Some(error));
            }
        }
    }

    fn open(&mut self, cx: &mut Cx<'_>) {
        if self.read_only {
            return;
        }
        self.commit(cx);
        let (value, pick) = (self.value.clone(), self.pick);
        let panel = Panel {
            source: Source {
                value: RcFn::new(Rc::new(move || value.get())),
                choose: RcFn::new(Rc::new(move |from, to, _| pick.set(Some((from, to))))),
                limits: self.limits.clone(),
            },
            range: self.range,
            months: if self.range { 2 } else { 1 },
            popup: true,
            mode: Default::default(),
            presets: self.presets.clone(),
        };
        let months = panel.months;
        let surface = Floating {
            content: panel,
            width: BoxFn::new(Box::new(move |theme, max| {
                Geometry::new(theme, max, months).width()
            })),
        };
        cx.popup(surface)
            .focus(PopupFocus::MoveInside)
            .sheet_on_phone()
            .open();
    }

    fn has_clear(&self) -> bool {
        self.clearable && self.cached.is_some() && !self.read_only
    }

    fn trailing_rect(&self, bounds: Rect, which: Trailing) -> Rect {
        let skip = match which {
            Trailing::Open => 0.0,
            Trailing::Clear => self.button,
        };
        let right = bounds.x1 - self.inset - skip;
        let y = (bounds.height() - self.button).max(0.0) * 0.5;
        Rect::new(right - self.button, bounds.y0 + y, right, bounds.y1 - y)
    }

    fn hit_trailing(&self, bounds: Rect, pos: Point) -> Option<Trailing> {
        [Trailing::Open, Trailing::Clear]
            .into_iter()
            .filter(|&which| self.shows(which))
            .find(|&which| {
                let r = self.trailing_rect(bounds, which);
                pos.x >= r.x0 && pos.x < r.x1 && pos.y >= bounds.y0 && pos.y <= bounds.y1
            })
    }
}

impl DateWidget {
    fn shows(&self, which: Trailing) -> bool {
        match which {
            Trailing::Open => !self.read_only,
            Trailing::Clear => self.has_clear(),
        }
    }
}

impl Widget for DateWidget {
    fn debug_name(&self) -> &'static str {
        "DatePickerWidget"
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
        if text_changed && !self.range {
            // Edited from the context menu.
            self.apply_typed();
        }
        let (mut changed, mut deps) = reactive::track_reads(|| {
            // Read so that a changed limit repaints the field and its popup.
            self.limits.bounds();
            let picked = self.pick.get();
            if picked.is_some() {
                self.pick.set(None);
                // A calendar left open when the field was locked.
                if !self.read_only_prop.eval() {
                    self.value.set(picked);
                }
            }
            let written = self.written.get();
            let value = self.value.get();
            let reload = !self.shown
                || value != self.cached
                || picked.is_some()
                || std::mem::replace(&mut self.seen_written, written) != written;
            self.cached = value;
            if reload {
                self.show_value();
            }
            let placeholder = self.placeholder_source.eval();
            let locked = self.read_only_prop.update(&mut self.read_only);
            // A range is only ever chosen in the calendar.
            self.editor.read_only = self.range || self.read_only;
            self.editor.plain = !self.read_only;
            let clearable = self.clearable_prop.update(&mut self.clearable);
            let width = self.width_prop.as_ref().map(ReactiveProp::eval);
            let resized = width != self.width;
            self.width = width;
            let hinted = placeholder != self.placeholder;
            self.placeholder = placeholder;
            self.layout_changed = text_changed || reload || clearable || resized || locked;
            self.layout_changed || hinted
        });
        changed |= text_changed;
        deps.extend(text_deps);
        (changed, deps)
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(if self.hover.is_some() {
            CursorType::Default
        } else if self.range {
            CursorType::Pointer
        } else {
            CursorType::Text
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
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
        self.button = (f64::from(input.height) * 0.75).round();
        self.inset = (f64::from(input.height) - self.button) * 0.5;
        let buttons = match () {
            () if self.read_only => 0.0,
            () if self.has_clear() => 2.0,
            () => 1.0,
        };
        self.editor.right_reserve = self.button * buttons + gap;
        self.editor.left_reserve = 0.0;
        let sample = if self.range {
            "00/00/0000 – 00/00/0000"
        } else {
            "00/00/0000"
        };
        // Room for the clear button too, so choosing a date does not move things.
        let spare = if matches!(self.clearable_prop, ReactiveProp::Static(false)) {
            1.0
        } else {
            2.0
        };
        let natural = x * 2.0 + cx.measure_text(sample, body).width + self.button * spare + gap;
        Size::new(
            self.width.unwrap_or(natural).min(constraints.max.width),
            (self.editor.line_height + y * 2.0).max(f64::from(input.height)),
        )
    }

    fn arrange(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        self.editor.arrange(bounds);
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

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        self.editor.paint(cx, bounds, state, &self.placeholder);
        let theme = cx.theme();
        let c = theme.colors;
        let icon = f64::from(theme.metrics.icon_size);
        let radius = theme.input.radius;
        let disabled = state.contains(NodeFlags::DISABLED);
        for which in [Trailing::Open, Trailing::Clear] {
            if !self.shows(which) {
                continue;
            }
            let rect = self.trailing_rect(bounds, which);
            let mut flags = state & NodeFlags::DISABLED;
            flags.set(NodeFlags::HOVERED, self.hover == Some(which));
            flags.set(
                NodeFlags::PRESSED,
                self.hover == Some(which) && self.armed == Some(which),
            );
            let fill = self.fades[which as usize].fill(cx, flags, f64::from(radius));
            crate::button::paint_surface(cx, rect, &fill);
            let ink = if disabled { c.disabled_text } else { c.muted };
            match which {
                Trailing::Open => calendar_icon(cx, rect.center(), icon, ink),
                Trailing::Clear => {
                    crate::icons::draw_close_x(cx, rect.center(), icon * 0.25, ink);
                }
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
                let next = self.hit_trailing(bounds, pos);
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
            } if bounds.contains(pos) => {
                let hit = self.hit_trailing(bounds, pos);
                self.hover = hit;
                let body = self.range && !self.read_only;
                self.armed = hit.or(body.then_some(Trailing::Open));
                if self.armed.is_some() {
                    cx.request_paint();
                    return Propagation::Stop;
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.armed.is_some() => {
                let armed = self.armed.take();
                let hit = self.hit_trailing(bounds, pos);
                let hit = hit.or(self.range.then_some(Trailing::Open));
                if bounds.contains(pos) && hit == armed {
                    match armed {
                        Some(Trailing::Clear) => self.set_value(cx, None),
                        _ => self.open(cx),
                    }
                }
                cx.request_paint();
                return Propagation::Stop;
            }
            Event::FocusGained => {
                if !self.typed && self.text_error.get_untracked().is_none() {
                    self.show_value();
                    self.measure_text(cx);
                }
            }
            Event::FocusLost => self.commit(cx),
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                let plain = modifiers.is_empty();
                let opens = !self.read_only
                    && (key == Key::Down && modifiers == Keys::ALT
                        || plain && key == Key::F(4)
                        || plain
                            && self.range
                            && matches!(key, Key::Down | Key::Enter | Key::Space));
                if opens {
                    self.open(cx);
                    return Propagation::Stop;
                }
                if plain && key == Key::Enter {
                    // Not consumed: Enter may also trigger a default button.
                    self.commit(cx);
                    return Propagation::Continue;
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
        use sagui_core::accesskit::{Action, HasPopup, Node, Role};
        let mut node = Node::new(if self.range {
            Role::ComboBox
        } else {
            Role::DateInput
        });
        node.set_value(self.editor.display_text());
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
        if self.read_only {
            node.set_read_only();
        } else {
            node.set_has_popup(HasPopup::Dialog);
            node.add_action(Action::Click);
            if !self.range {
                node.add_action(Action::SetValue);
            }
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        [
            (Trailing::Open, "open", Message::OpenCalendar),
            (Trailing::Clear, "clear", Message::ClearText),
        ]
        .into_iter()
        .filter(|(which, ..)| self.shows(*which))
        .map(|(which, key, name)| {
            let mut node = Node::new(Role::Button);
            node.set_label(self.locale.message(name));
            node.add_action(Action::Click);
            sagui_core::tree::SemanticChild::new(key, self.trailing_rect(bounds, which), node)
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
        if action != sagui_core::accesskit::Action::Click || self.read_only {
            return;
        }
        match key {
            "open" => self.open(cx),
            "clear" => self.set_value(cx, None),
            _ => {}
        }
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
        if state.contains(NodeFlags::DISABLED) || self.read_only {
            return;
        }
        match (req.action, &req.data) {
            (Action::Click, _) => self.open(cx),
            (Action::SetValue, Some(ActionData::Value(text))) if !self.range => {
                self.editor.buf.replace_all(text);
                self.apply_typed();
                self.commit(cx);
                cx.request_layout();
            }
            _ => {}
        }
    }
}

/// A sheet with two rings and a header line.
fn calendar_icon(cx: &mut PaintCx<'_>, center: Point, icon: f64, color: sagui_core::color::Color) {
    let unit = icon / 16.0;
    let at = |x: f64, y: f64| Point::new(center.x + x * unit, center.y + y * unit);
    let sheet = Rect::from_points(at(-6.0, -5.0), at(6.0, 6.5));
    let radius = 2.0 * unit;
    cx.stroke_rounded_rect(
        sagui_core::geometry::RoundedRect::from_rect(sheet, radius),
        color,
        1.3 * unit,
    );
    let width = 1.3 * unit;
    cx.draw_line(at(-6.0, -1.0), at(6.0, -1.0), color, width);
    cx.draw_line(at(-3.0, -6.8), at(-3.0, -3.6), color, width);
    cx.draw_line(at(3.0, -6.8), at(3.0, -3.6), color, width);
}
