//! A field for a time of day, in hour, minute and optional second segments.

use crate::chrome;
use crate::date::SimpleTime;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, ImeEvent, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{
    self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal, ValidationError, signal,
};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{
    CursorType, Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;

/// A field for a time of day. Made by [`time_input`].
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::{SimpleTime, time_input};
///
/// let start = signal(Some(SimpleTime::new(9, 30)));
/// let field = time_input(start).label("Starts at");
/// ```
pub struct TimeInput {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<Option<SimpleTime>>,
    value: Binding<Option<SimpleTime>>,
    seconds: bool,
    step_minutes: u8,
    width: Option<ReactiveProp<f64>>,
}

/// A time of day typed segment by segment, on a 12 or 24 hour clock as the
/// locale does.
///
/// Digits fill the current segment and move on, the Up and Down arrows and the
/// wheel step it, Left and Right change segment, Backspace empties it, and A or
/// P pick the half of the day. The value is `None` until the hour and the
/// minute are both filled; a time left half filled shows an error.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn time_input(value: impl Bind<Option<SimpleTime>>) -> TimeInput {
    TimeInput {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        value: value.bind(),
        seconds: false,
        step_minutes: 1,
        width: None,
    }
}

impl TimeInput {
    crate::form::input_methods!(Option<SimpleTime>);

    /// Marks the field as required, with the localized message while it is empty.
    pub fn required(mut self) -> Self {
        self.options.require(Option::is_none);
        self
    }

    /// Adds a segment for the seconds, which are zero while it is left empty.
    pub fn seconds(mut self) -> Self {
        self.seconds = true;
        self
    }

    /// The arrows move the minutes between multiples of `step`, from 1 to 30.
    /// Any minute can still be typed.
    pub fn step_minutes(mut self, step: u8) -> Self {
        self.step_minutes = step.clamp(1, 30);
        self
    }

    /// The default fits the segments.
    pub fn width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.width = Some(width.into_reactive());
        self.hug_width()
    }

    common_modifiers!();
    common_height!();
    common_size!();
}

impl View for TimeInput {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let text_error = signal(None::<ValidationError>);
        let given = self.options.error.take();
        self.options.error = Some(ReactiveProp::Dynamic(Rc::new(move || {
            given
                .as_ref()
                .and_then(ReactiveProp::eval)
                .or_else(|| text_error.get())
        })));
        let invalid = Rc::new(Cell::new(false));
        self.options.invalid = Some(invalid.clone());
        // A form reset drops a half filled time, even if the value stays.
        let written = signal(0u32);
        let value = if self.value.error_signal().is_none() {
            let (read, write) = (self.value.clone(), self.value.clone());
            Binding::new(
                move || read.get(),
                move |next| {
                    written.update(|n| *n = n.wrapping_add(1));
                    write.set(next);
                },
            )
        } else {
            self.value.clone()
        };
        let widget = TimeWidget {
            locale: tree.localization().clone(),
            value: self.value,
            cached: None,
            shown: false,
            written,
            seen_written: 0,
            seconds: self.seconds,
            step: self.step_minutes,
            parts: [None; 3],
            afternoon: false,
            active: 0,
            pending: None,
            width_prop: self.width,
            width: None,
            text_error,
            invalid,
            widths: [0.0; 4],
            theme: tree.theme(),
        };
        let id = self.options.insert(tree, value, widget);
        modifiers.apply(tree, id)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Hour,
    Minute,
    Second,
    Period,
}

impl Part {
    #[cfg(feature = "a11y")]
    fn key(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Minute => "minute",
            Self::Second => "second",
            Self::Period => "period",
        }
    }
}

struct TimeWidget {
    locale: Localization,
    value: Binding<Option<SimpleTime>>,
    cached: Option<SimpleTime>,
    shown: bool,
    written: RwSignal<u32>,
    seen_written: u32,
    seconds: bool,
    step: u8,
    /// Hour (0 to 23), minute and second.
    parts: [Option<u8>; 3],
    /// The half of the day while there is no hour.
    afternoon: bool,
    active: usize,
    /// The first of two digits being typed.
    pending: Option<u8>,
    width_prop: Option<ReactiveProp<f64>>,
    width: Option<f64>,
    text_error: RwSignal<Option<ValidationError>>,
    invalid: Rc<Cell<bool>>,
    /// Widths of a digit, the colon, the wider day period and the gap.
    widths: [f64; 4],
    /// The theme of the last layout, to place segments while handling events.
    theme: Theme,
}

impl TimeWidget {
    /// The segment at or before `pos`.
    fn hit(&self, bounds: Rect, pos: Point) -> usize {
        (0..self.segments().len())
            .rev()
            .find(|&i| pos.x >= self.segment_rect(&self.theme, bounds, i).x0)
            .unwrap_or(0)
    }

    fn hour12(&self) -> bool {
        self.locale.formats().hour12
    }

    fn segments(&self) -> SmallVec<[Part; 4]> {
        let mut parts: SmallVec<[Part; 4]> = smallvec::smallvec![Part::Hour, Part::Minute];
        if self.seconds {
            parts.push(Part::Second);
        }
        if self.hour12() {
            parts.push(Part::Period);
        }
        parts
    }

    fn part(&self) -> Part {
        let segments = self.segments();
        segments[self.active.min(segments.len() - 1)]
    }

    fn is_afternoon(&self) -> bool {
        self.parts[0].map_or(self.afternoon, |h| h >= 12)
    }

    /// The number a segment shows.
    fn number(&self, part: Part) -> Option<u8> {
        match part {
            Part::Hour if self.hour12() => self.parts[0].map(|h| (h + 11) % 12 + 1),
            Part::Hour => self.parts[0],
            Part::Minute => self.parts[1],
            Part::Second => self.parts[2],
            Part::Period => Some(u8::from(self.is_afternoon())),
        }
    }

    fn range(&self, part: Part) -> (u8, u8) {
        match part {
            Part::Hour if self.hour12() => (1, 12),
            Part::Hour => (0, 23),
            Part::Minute | Part::Second => (0, 59),
            Part::Period => (0, 1),
        }
    }

    fn text(&self, part: Part) -> String {
        if part == Part::Period {
            return self.locale.formats().day_periods[usize::from(self.is_afternoon())].clone();
        }
        self.number(part)
            .map_or_else(|| "--".to_owned(), |n| format!("{n:02}"))
    }

    fn set_number(&mut self, part: Part, number: u8) {
        match part {
            Part::Hour if self.hour12() => {
                let half = if self.is_afternoon() { 12 } else { 0 };
                self.parts[0] = Some(number % 12 + half);
            }
            Part::Hour => self.parts[0] = Some(number),
            Part::Minute => self.parts[1] = Some(number),
            Part::Second => self.parts[2] = Some(number),
            Part::Period => {
                self.afternoon = number == 1;
                if let Some(hour) = self.parts[0] {
                    self.parts[0] = Some(hour % 12 + number * 12);
                }
            }
        }
    }

    fn assembled(&self) -> Option<SimpleTime> {
        let time = SimpleTime::new(self.parts[0]?, self.parts[1]?);
        Some(time.with_second(self.parts[2].unwrap_or(0)))
    }

    /// Writes what the segments hold to the value, after an edit.
    fn publish(&mut self, cx: &mut Cx<'_>) {
        let time = self.assembled();
        if time.is_some() {
            self.text_error.set_if_changed(None);
        }
        if time != self.cached {
            self.value.set(time);
            // What the model kept, which is shown when the field is left.
            self.cached = self.value.get_untracked();
        }
        cx.request_paint();
    }

    fn load(&mut self) {
        let time = self.cached;
        self.parts = [
            time.map(|t| t.hour),
            time.map(|t| t.minute),
            time.filter(|_| self.seconds).map(|t| t.second),
        ];
        self.afternoon = time.is_some_and(|t| t.hour >= 12);
        self.pending = None;
        self.shown = true;
        self.text_error.set_if_changed(None);
    }

    /// Shows what the model kept, if it is not what was typed.
    fn show_stored(&mut self) {
        if self.assembled().is_some() && self.assembled() != self.cached {
            self.load();
        }
    }

    fn move_to(&mut self, segment: isize) {
        let last = self.segments().len() as isize - 1;
        self.active = segment.clamp(0, last) as usize;
        self.pending = None;
    }

    fn step(&mut self, up: bool) {
        let part = self.part();
        self.pending = None;
        let (min, max) = self.range(part);
        if part == Part::Period {
            let next = u8::from(!self.is_afternoon());
            return self.set_number(part, next);
        }
        let size = if part == Part::Minute { self.step } else { 1 };
        // The largest value a step can reach: the last multiple.
        let top = max - (max - min) % size;
        let next = match self.number(part) {
            None if up => min,
            None => top,
            // The hours of one half of the day go round: 12, 1, 2 ... 11.
            Some(n) if part == Part::Hour && self.hour12() => {
                (n % 12 + if up { 1 } else { 11 }) % 12
            }
            Some(n) if up => {
                let next = (n / size + 1) * size;
                if next > max { min } else { next }
            }
            Some(n) if n % size != 0 => n - n % size,
            Some(n) => n.checked_sub(size).filter(|&v| v >= min).unwrap_or(top),
        };
        self.set_number(part, next);
    }

    fn digit(&mut self, digit: u8) {
        let part = self.part();
        if part == Part::Period {
            return;
        }
        let (min, max) = self.range(part);
        let combined = self
            .pending
            .map(|first| first * 10 + digit)
            .filter(|&n| n <= max);
        let number = combined.unwrap_or(digit);
        let done = combined.is_some() || digit * 10 > max;
        if number >= min {
            self.set_number(part, number);
        }
        if done {
            self.move_to(self.active as isize + 1);
        } else {
            self.pending = Some(number);
        }
    }

    fn typed(&mut self, cx: &mut Cx<'_>, text: &str) {
        for c in text.chars() {
            match c {
                '0'..='9' => self.digit(c as u8 - b'0'),
                ':' | '.' => self.move_to(self.active as isize + 1),
                'a' | 'A' | 'p' | 'P' if self.hour12() => {
                    self.set_number(Part::Period, u8::from(matches!(c, 'p' | 'P')));
                }
                _ => {}
            }
        }
        self.publish(cx);
    }

    fn clear(&mut self) {
        match self.part() {
            Part::Hour => self.parts[0] = None,
            Part::Minute => self.parts[1] = None,
            Part::Second => self.parts[2] = None,
            Part::Period => {}
        }
        self.pending = None;
    }

    fn segment_rect(&self, theme: &sagui_core::style::Theme, bounds: Rect, index: usize) -> Rect {
        let [digit, colon, period, gap] = self.widths;
        let mut x = bounds.x0 + f64::from(theme.input.padding_x) - gap * 0.5;
        let segments = self.segments();
        let number = digit * 2.0 + gap;
        let mut width = number;
        for (i, &part) in segments.iter().enumerate().take(index + 1) {
            if i > 0 {
                x += width;
                x += if part == Part::Period { gap } else { colon };
            }
            width = if part == Part::Period {
                period + gap
            } else {
                number
            };
        }
        let side = f64::from(theme.typography.body.line_height);
        let y = bounds.center().y - side * 0.5;
        Rect::new(x, y, x + width, y + side)
    }
}

impl Widget for TimeWidget {
    fn wants_focus_on_press(&self) -> bool {
        true
    }

    fn debug_name(&self) -> &'static str {
        "TimeInputWidget"
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
        self.active = 0;
    }
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::Text)
    }
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let written = self.written.get();
            let value = self.value.get();
            let written = std::mem::replace(&mut self.seen_written, written) != written;
            let width = self.width_prop.as_ref().map(ReactiveProp::eval);
            let resized = std::mem::replace(&mut self.width, width) != width;
            // A reset writes the value it already had; its own writes match `cached`.
            let reload =
                !self.shown || value != self.cached || written && value != self.assembled();
            if reload {
                self.cached = value;
                self.load();
            }
            reload || resized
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
        let body = theme.typography.body;
        let wide = |text: &str| chrome::measure(cx, text, body).width;
        let periods = &self.locale.formats().day_periods;
        self.widths = [
            wide("0"),
            wide(":"),
            wide(&periods[0]).max(wide(&periods[1])),
            f64::from(theme.metrics.gap_label),
        ];
        let height = f64::from(theme.input.height)
            .max(f64::from(body.line_height) + f64::from(theme.input.padding_y) * 2.0);
        let last = self.segments().len() - 1;
        let natural = self
            .segment_rect(&theme, Rect::new(0.0, 0.0, 0.0, height), last)
            .x1
            + f64::from(theme.input.padding_x);
        Size::new(
            self.width.unwrap_or(natural).min(constraints.max.width),
            height,
        )
    }

    // Digits are typed here, so a phone has to show its keyboard.
    fn ime_cursor_area(&self, bounds: Rect) -> Option<Rect> {
        Some(bounds)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        chrome::field(cx, bounds, state, self.invalid.get());
        let theme = cx.theme();
        let c = theme.colors;
        let body = theme.typography.body;
        let disabled = state.contains(NodeFlags::DISABLED);
        let focused = state.contains(NodeFlags::FOCUSED) && !disabled;
        cx.with_clip(bounds, |cx| {
            for (i, &part) in self.segments().iter().enumerate() {
                let rect = self.segment_rect(theme, bounds, i);
                if focused && i == self.active {
                    cx.fill_rounded_rect(chrome::rounded(rect, theme.check.radius), c.selection);
                }
                let ink = match () {
                    () if disabled => c.disabled_text,
                    () if part != Part::Period && self.number(part).is_none() => c.muted,
                    () => c.text,
                };
                let x = rect.x0 + self.widths[3] * 0.5;
                chrome::text(cx, self.text(part), x, rect.center().y, body, ink);
                if matches!(part, Part::Minute | Part::Second) {
                    let x = rect.x0 - self.widths[1];
                    let ink = if disabled { c.disabled_text } else { c.muted };
                    chrome::text(cx, ":", x, rect.center().y, body, ink);
                }
            }
        });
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
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let segment = self.hit(bounds, *pos);
                self.move_to(segment as isize);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerWheel { delta_y, .. }
                if state.contains(NodeFlags::FOCUSED)
                    && delta_y.abs() > 0.01
                    && event.scroll_delta(1.0).is_some() =>
            {
                self.step(*delta_y > 0.0);
                self.publish(cx);
                Propagation::Stop
            }
            Event::TextInput(text) | Event::Ime(ImeEvent::Commit(text))
                if state.contains(NodeFlags::FOCUSED) =>
            {
                self.typed(cx, text);
                Propagation::Stop
            }
            Event::FocusGained => {
                cx.request_paint();
                Propagation::Continue
            }
            Event::FocusLost => {
                // Coming back starts at the hour again.
                self.active = 0;
                self.pending = None;
                let partial = self.assembled().is_none() && self.parts.iter().any(Option::is_some);
                self.show_stored();
                if partial {
                    let error = ValidationError::keyed(Message::InvalidTime);
                    self.text_error.set_if_changed(Some(error));
                }
                cx.request_paint();
                Propagation::Continue
            }
            Event::KeyDown { key, modifiers }
                if state.contains(NodeFlags::FOCUSED) && modifiers.is_empty() =>
            {
                let active = self.active as isize;
                match key {
                    Key::Left => self.move_to(active - 1),
                    Key::Right => self.move_to(active + 1),
                    Key::Home => self.move_to(0),
                    Key::End => self.move_to(isize::MAX),
                    Key::Up => self.step(true),
                    Key::Down => self.step(false),
                    Key::Backspace | Key::Delete => self.clear(),
                    // Not consumed: Enter may also submit a form.
                    Key::Enter => {
                        self.show_stored();
                        cx.request_paint();
                        return Propagation::Continue;
                    }
                    _ => return Propagation::Continue,
                }
                self.publish(cx);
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
        let mut node = Node::new(Role::TimeInput);
        if let Some(t) = self.assembled() {
            let second = self.seconds.then_some(t.second);
            node.set_value(self.locale.formats().format_time(t.hour, t.minute, second));
        }
        node.add_action(Action::SetValue);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        self.segments()
            .iter()
            .enumerate()
            .map(|(i, &part)| {
                let mut node = Node::new(Role::SpinButton);
                node.set_label(self.locale.message(match part {
                    Part::Hour => Message::Hour,
                    Part::Minute => Message::Minute,
                    Part::Second => Message::Second,
                    Part::Period => Message::DayPeriod,
                }));
                let (min, max) = self.range(part);
                node.set_min_numeric_value(min.into());
                node.set_max_numeric_value(max.into());
                if let Some(number) = self.number(part) {
                    node.set_numeric_value(number.into());
                    node.set_value(self.text(part));
                }
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
                let rect = self.segment_rect(&self.theme, bounds, i);
                let mut child = sagui_core::tree::SemanticChild::new(part.key(), rect, node);
                child.current = i == self.active;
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
        use sagui_core::accesskit::Action;
        let Some(index) = self.segments().iter().position(|p| p.key() == key) else {
            return;
        };
        self.move_to(index as isize);
        match action {
            Action::Increment => self.step(true),
            Action::Decrement => self.step(false),
            _ => return cx.request_paint(),
        }
        self.publish(cx);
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
        if state.contains(NodeFlags::DISABLED) || req.action != Action::SetValue {
            return;
        }
        let Some(ActionData::Value(text)) = &req.data else {
            return;
        };
        // "14:30" or "14:30:15", on the 24 hour clock.
        let mut parts = text.split(':').map(|p| p.trim().parse::<u8>().ok());
        let (hour, minute) = (parts.next().flatten(), parts.next().flatten());
        if let (Some(h @ 0..=23), Some(m @ 0..=59)) = (hour, minute) {
            self.parts = [Some(h), Some(m), parts.next().flatten().map(|s| s.min(59))];
            self.publish(cx);
        }
    }
}
