//! The month grid: the standalone [`Calendar`] and the popup of the date fields.

use crate::chrome;
use crate::date::SimpleDate;
use crate::label::TextSource;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::host::{TodaySource, today_source};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::Localization;
#[cfg(feature = "a11y")]
use sagui_core::localization::Message;
use sagui_core::reactive::{self, Bind, Binding, ReactiveProp, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;

/// What the calendar shows: the days of a month, the months of a year or the
/// years of a decade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CalendarMode {
    #[default]
    Month,
    Year,
    Decade,
}

type Disabled = RcFn<dyn Fn(SimpleDate) -> bool>;
pub(crate) type Span = Option<(SimpleDate, SimpleDate)>;

/// The dates that can be chosen.
#[derive(Default)]
pub(crate) struct Limits {
    pub min: Option<ReactiveProp<SimpleDate>>,
    pub max: Option<ReactiveProp<SimpleDate>>,
    pub disabled: Option<Disabled>,
}

impl Limits {
    pub fn bounds(&self) -> (SimpleDate, SimpleDate) {
        (
            self.min
                .as_ref()
                .map_or(SimpleDate::new(1, 1, 1), ReactiveProp::eval),
            self.max
                .as_ref()
                .map_or(SimpleDate::new(9999, 12, 31), ReactiveProp::eval),
        )
    }

    pub fn allows(&self, date: SimpleDate) -> bool {
        let (min, max) = self.bounds();
        date >= min && date <= max && !self.disabled.as_ref().is_some_and(|d| d(date))
    }

    /// The allowed date closest to `target`, looking `step` days at a time in
    /// its direction first. `None` if there is none within a few hundred steps.
    fn nearest(&self, target: SimpleDate, step: i64) -> Option<SimpleDate> {
        let (min, max) = self.bounds();
        let start = target.max(min).min(max);
        let search = |step: i64| {
            (0..800)
                .map(|i| start.add_days(step * i))
                .take_while(|&d| d >= min && d <= max)
                .find(|&d| self.allows(d))
        };
        search(step).or_else(|| search(-step))
    }
}

/// The `min`, `max` and `disabled_if` methods, over the [`Limits`] at `self.$path`.
macro_rules! limit_methods {
    ($($limits:ident).+) => {
        /// The first date that can be chosen.
        #[inline(never)]
        pub fn min(
            mut self,
            date: impl sagui_core::reactive::IntoReactive<crate::date::SimpleDate>,
        ) -> Self {
            self.$($limits).+.min = Some(date.into_reactive());
            self
        }
        /// The last date that can be chosen.
        #[inline(never)]
        pub fn max(
            mut self,
            date: impl sagui_core::reactive::IntoReactive<crate::date::SimpleDate>,
        ) -> Self {
            self.$($limits).+.max = Some(date.into_reactive());
            self
        }
        /// Days for which `disabled` returns true are dimmed, skipped by the
        /// keyboard and cannot be chosen.
        #[inline(never)]
        pub fn disabled_if(
            mut self,
            disabled: impl Fn(crate::date::SimpleDate) -> bool + 'static,
        ) -> Self {
            self.$($limits).+.disabled = Some(sagui_core::held::RcFn::new(std::rc::Rc::new(disabled)));
            self
        }
    };
}
pub(crate) use limit_methods;

pub(crate) type Choose = RcFn<dyn Fn(SimpleDate, SimpleDate, &mut Cx<'_>)>;

type Change = BoxFn<dyn FnMut(SimpleDate, &mut Cx<'_>)>;

/// Where a grid reads its selection and sends the choice. A single date is a
/// range that starts and ends on it.
pub(crate) struct Source {
    pub value: RcFn<dyn Fn() -> Span>,
    pub choose: Choose,
    pub limits: Rc<Limits>,
}

pub struct Calendar {
    modifiers: sagui_core::tree::Modifiers,
    selected: Binding<SimpleDate>,
    mode: CalendarMode,
    limits: Limits,
    change: Option<Change>,
}

/// A month of days that shows and sets `selected`.
///
/// The keyboard moves by day and week with the arrows, by month with Page Up
/// and Page Down, by year with Shift or Ctrl added, and to the ends of the week
/// with Home and End. Enter or Space chooses. The title opens a grid of months,
/// and there a grid of years.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn calendar(selected: impl Bind<SimpleDate>) -> Calendar {
    Calendar {
        modifiers: Default::default(),
        selected: selected.bind(),
        mode: CalendarMode::Month,
        limits: Limits::default(),
        change: None,
    }
}

impl Calendar {
    /// What is shown first. The default is the days of a month.
    #[inline(never)]
    pub fn mode(mut self, mode: CalendarMode) -> Self {
        self.mode = mode;
        self
    }

    /// Called when the user chooses another day. Application writes are excluded.
    #[inline(never)]
    pub fn on_change(self, mut handler: impl FnMut(SimpleDate) + 'static) -> Self {
        self.on_change_with(move |date, _| handler(date))
    }

    /// Like [`on_change`](Self::on_change), with the event context.
    #[inline(never)]
    pub fn on_change_with(
        mut self,
        handler: impl FnMut(SimpleDate, &mut Cx<'_>) + 'static,
    ) -> Self {
        self.change = Some(BoxFn::new(Box::new(handler)));
        self
    }

    limit_methods!(limits);
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for Calendar {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let (read, write) = (self.selected.clone(), self.selected);
        let source = Source {
            value: RcFn::new(Rc::new(move || {
                let date = read.get();
                Some((date, date))
            })),
            choose: {
                let change = self.change.map(std::cell::RefCell::new);
                RcFn::new(Rc::new(move |date, _, cx| {
                    let chosen = write.with(|old| *old == date);
                    write.set(date);
                    // A handler which chooses again from within is not told of it.
                    if !chosen
                        && let Some(change) = &change
                        && let Ok(mut change) = change.try_borrow_mut()
                    {
                        change(date, cx);
                    }
                }))
            },
            limits: Rc::new(self.limits),
        };
        let panel = Panel {
            source,
            range: false,
            months: 1,
            popup: false,
            mode: self.mode,
            presets: Vec::new(),
        };
        let id = panel.build(tree);
        modifiers.apply(tree, id)
    }
}

/// A grid with its header, inline or as the content of a popup.
pub(crate) struct Panel {
    pub source: Source,
    pub range: bool,
    /// How many months may stand side by side.
    pub months: u8,
    pub popup: bool,
    pub mode: CalendarMode,
    pub presets: Vec<(TextSource, (SimpleDate, SimpleDate))>,
}

/// Sizes of a panel, which depend on the theme and on the width it gets.
#[derive(Clone, Copy, Default)]
pub(crate) struct Geometry {
    cell_w: f64,
    cell_h: f64,
    pad: f64,
    gap: f64,
    months: u8,
}

impl Geometry {
    pub fn new(theme: &Theme, max_width: f64, months: u8) -> Self {
        let cell = f64::from(theme.metrics.control_height);
        let gap = f64::from(theme.metrics.gap_field);
        let pad = f64::from(theme.metrics.gap_label) * 2.0;
        let two = 14.0 * cell + gap + pad * 2.0;
        let months = if months > 1 && max_width >= two { 2 } else { 1 };
        // A narrow window takes the padding first and then the cells.
        let pad = pad.min(((max_width - 7.0 * cell * f64::from(months)) * 0.5).max(0.0));
        Self {
            cell_w: cell.min((max_width / (7.0 * f64::from(months))).floor()),
            cell_h: cell,
            pad,
            gap,
            months,
        }
    }

    pub fn width(&self) -> f64 {
        self.pad * 2.0 + self.month_width() * f64::from(self.months) + self.extra_gap()
    }

    fn month_width(&self) -> f64 {
        self.cell_w * 7.0
    }

    fn extra_gap(&self) -> f64 {
        self.gap * f64::from(self.months.saturating_sub(1))
    }

    fn month_x(&self, bounds: Rect, month: u8) -> f64 {
        bounds.x0 + self.pad + (self.month_width() + self.gap) * f64::from(month)
    }
}

/// The first day of the month `months` after `(year, month)`.
fn month_start((year, month): (i32, u8), months: i32) -> SimpleDate {
    SimpleDate::new(year, month, 1).add_months(months)
}

fn month_of(date: SimpleDate) -> (i32, u8) {
    (date.year, date.month)
}

fn decade(year: i32) -> i32 {
    year - year.rem_euclid(10)
}

impl View for Panel {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let today = today_source();
        let (year, month, day) = today();
        let value = reactive::untracked(|| (self.source.value)());
        let start = value.map_or(SimpleDate::new(year, month, day), |v| v.0);
        let cursor = self.source.limits.nearest(start, 1).unwrap_or(start);
        let view = signal(month_of(cursor));
        let mode = signal(self.mode);
        let from_title = Rc::new(Cell::new(0u8));

        let mut children: SmallVec<[NodeId; 8]> = SmallVec::new();
        let mut add = |tree: &mut UiTree, face: Face, press: Press| {
            let button = NavButton {
                locale: tree.localization().clone(),
                face,
                view,
                mode,
                text: String::new(),
                short: String::new(),
                brief: false,
                width: 0.0,
                press,
            };
            children.push(tree.insert_widget(button, SmallVec::new()));
        };
        let step = move |by: i32| {
            move |_: &mut Cx<'_>| {
                let months = match mode.get_untracked() {
                    CalendarMode::Month => by,
                    CalendarMode::Year => by * 12,
                    CalendarMode::Decade => by * 120,
                };
                view.set(month_of(month_start(view.get_untracked(), months)));
            }
        };
        let title = |index: u8| {
            let from_title = from_title.clone();
            move |_: &mut Cx<'_>| {
                if mode.get_untracked() == CalendarMode::Month {
                    from_title.set(index);
                }
                mode.set(match mode.get_untracked() {
                    CalendarMode::Month => CalendarMode::Year,
                    CalendarMode::Year => CalendarMode::Decade,
                    CalendarMode::Decade => CalendarMode::Month,
                });
            }
        };
        add(tree, Face::Previous, BoxFn::new(Box::new(step(-1))));
        for index in 0..2u8 {
            add(tree, Face::Title(index), BoxFn::new(Box::new(title(index))));
        }
        add(tree, Face::Next, BoxFn::new(Box::new(step(1))));
        let has_presets = !self.presets.is_empty();
        for (label, (from, to)) in self.presets {
            let choose = self.source.choose.clone();
            add(
                tree,
                Face::Preset(label),
                BoxFn::new(Box::new(move |cx| {
                    choose(from.min(to), from.max(to), cx);
                    cx.choose_popup();
                })),
            );
        }
        let tree_theme = &tree.theme();
        let widget = CalendarWidget {
            locale: tree.localization().clone(),
            source: self.source,
            range: self.range,
            max_months: self.months,
            popup: self.popup,
            has_presets,
            geometry: Geometry::default(),
            view,
            mode,
            from_title,
            shown_view: month_of(cursor),
            shown_mode: self.mode,
            value,
            bounds: (cursor, cursor),
            cursor,
            anchor: None,
            hover: None,
            pressed: None,
            keys: false,
            today,
            widths: Widths::default(),
            theme: *tree_theme,
        };
        tree.insert_widget(widget, children)
    }
}

/// Text widths measured during layout, to centre text while painting.
#[derive(Default)]
struct Widths {
    digit: f64,
    weekdays: [f64; 7],
    months: [f64; 12],
}

struct CalendarWidget {
    locale: Localization,
    source: Source,
    range: bool,
    max_months: u8,
    popup: bool,
    has_presets: bool,
    geometry: Geometry,
    view: RwSignal<(i32, u8)>,
    mode: RwSignal<CalendarMode>,
    /// The title that opened the month grid.
    from_title: Rc<Cell<u8>>,
    shown_view: (i32, u8),
    shown_mode: CalendarMode,
    value: Span,
    bounds: (SimpleDate, SimpleDate),
    /// The day the keyboard is on.
    cursor: SimpleDate,
    /// The first end of a range being chosen.
    anchor: Option<SimpleDate>,
    hover: Option<SimpleDate>,
    /// The cell under a press that has not been released.
    pressed: Option<Spot>,
    /// A key was pressed since the last click, so the cursor is shown.
    keys: bool,
    today: TodaySource,
    widths: Widths,
    /// The theme of the last layout, to place cells while handling events.
    theme: Theme,
}

/// One clickable place in a grid.
#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Day(SimpleDate),
    Month(u8),
    Year(i32),
}

impl CalendarWidget {
    fn weekday_height(&self, theme: &Theme) -> f64 {
        f64::from(theme.typography.caption.line_height + theme.metrics.gap_label)
    }

    /// The area under the header, weekday names included.
    fn grid(&self, theme: &Theme, bounds: Rect) -> Rect {
        let g = self.geometry;
        let y =
            bounds.y0 + g.pad + f64::from(theme.metrics.control_height + theme.metrics.gap_label);
        Rect::new(
            bounds.x0 + g.pad,
            y,
            bounds.x0 + g.width() - g.pad,
            y + self.weekday_height(theme) + g.cell_h * 6.0,
        )
    }

    /// The rule between the grid and the presets, across the whole surface.
    fn presets_line(&self, theme: &Theme, bounds: Rect) -> Option<Rect> {
        let y = self.grid(theme, bounds).y1 + f64::from(theme.metrics.gap_label) * 2.0;
        let right = bounds.x0 + self.geometry.width();
        self.has_presets
            .then(|| Rect::new(bounds.x0, y, right, y + 1.0))
    }

    /// Every cell on show: what it stands for, where it is and the month it
    /// is in (days only).
    fn cells(&self, theme: &Theme, bounds: Rect) -> Vec<(Spot, Rect, u8)> {
        let g = self.geometry;
        let grid = self.grid(theme, bounds);
        let mut cells = Vec::new();
        if self.shown_mode != CalendarMode::Month {
            let (w, h) = (grid.width() / 3.0, grid.height() / 4.0);
            let first = decade(self.shown_view.0) - 1;
            for i in 0..12u8 {
                let origin = Point::new(
                    grid.x0 + f64::from(i % 3) * w,
                    grid.y0 + f64::from(i / 3) * h,
                );
                let cell = if self.shown_mode == CalendarMode::Year {
                    Spot::Month(i + 1)
                } else {
                    Spot::Year(first + i32::from(i))
                };
                cells.push((cell, Rect::from_origin_size(origin, Size::new(w, h)), 0));
            }
            return cells;
        }
        let top = grid.y0 + self.weekday_height(theme);
        for month in 0..g.months {
            let start = month_start(self.shown_view, month.into());
            let column =
                SimpleDate::first_day_column(start.year, start.month, self.locale.formats());
            let first = start.add_days(-(column as i64));
            let x0 = g.month_x(bounds, month);
            for i in 0..42u8 {
                let origin = Point::new(
                    x0 + f64::from(i % 7) * g.cell_w,
                    top + f64::from(i / 7) * g.cell_h,
                );
                cells.push((
                    Spot::Day(first.add_days(i.into())),
                    Rect::from_origin_size(origin, Size::new(g.cell_w, g.cell_h)),
                    start.month,
                ));
            }
        }
        cells
    }

    fn hit(&self, bounds: Rect, pos: Point) -> Option<Spot> {
        self.cells(&self.theme, bounds)
            .into_iter()
            .find(|(_, rect, _)| {
                pos.x >= rect.x0 && pos.x < rect.x1 && pos.y >= rect.y0 && pos.y < rect.y1
            })
            .map(|c| c.0)
    }

    /// Moves the view so that `date` is on show.
    fn reveal(&mut self, date: SimpleDate) {
        let months = i32::from(self.geometry.months.max(1));
        let first = month_start(self.view.get_untracked(), 0);
        if date < first {
            self.view.set(month_of(date));
        } else if date >= first.add_months(months) {
            self.view
                .set(month_of(month_start(month_of(date), 1 - months)));
        }
    }

    fn activate(&mut self, cx: &mut Cx<'_>, cell: Spot) {
        match cell {
            Spot::Day(date) => {
                if !self.source.limits.allows(date) {
                    return;
                }
                self.cursor = date;
                if !self.range {
                    (self.source.choose)(date, date, cx);
                } else if let Some(anchor) = self.anchor.take() {
                    (self.source.choose)(anchor.min(date), anchor.max(date), cx);
                } else {
                    self.anchor = Some(date);
                    cx.request_paint();
                    return;
                }
                if self.popup {
                    cx.choose_popup();
                }
            }
            Spot::Month(month) => {
                let offset = i32::from(self.from_title.get().min(self.geometry.months - 1));
                let chosen = month_start((self.shown_view.0, month), 0);
                self.view.set(month_of(chosen.add_months(-offset)));
                self.move_cursor_to(chosen);
                self.mode.set(CalendarMode::Month);
            }
            Spot::Year(year) => {
                self.view.set((year, self.shown_view.1));
                self.mode.set(CalendarMode::Year);
            }
        }
        cx.request_paint();
    }

    /// Puts the cursor on the same day of the month of `month`.
    fn move_cursor_to(&mut self, month: SimpleDate) {
        let day = self
            .cursor
            .day
            .min(SimpleDate::days_in_month(month.year, month.month));
        let target = SimpleDate::new(month.year, month.month, day);
        self.cursor = self.source.limits.nearest(target, 1).unwrap_or(target);
    }

    fn day_key(&mut self, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> bool {
        let years = modifiers.intersects(Modifiers::SHIFT | Modifiers::CTRL);
        let cursor = self.cursor;
        let column = self.locale.formats().weekday_column(SimpleDate::weekday(
            cursor.year,
            cursor.month,
            cursor.day,
        )) as i64;
        // Where to go, and the direction in which disabled days are passed.
        let (target, step) = match key {
            Key::Left => (cursor.add_days(-1), -1),
            Key::Right => (cursor.add_days(1), 1),
            Key::Up => (cursor.add_days(-7), -7),
            Key::Down => (cursor.add_days(7), 7),
            Key::Home => (cursor.add_days(-column), 1),
            Key::End => (cursor.add_days(6 - column), -1),
            Key::PageUp => (cursor.add_months(if years { -12 } else { -1 }), -1),
            Key::PageDown => (cursor.add_months(if years { 12 } else { 1 }), 1),
            Key::Enter | Key::Space => {
                self.activate(cx, Spot::Day(cursor));
                return true;
            }
            _ => return false,
        };
        let (min, max) = self.source.limits.bounds();
        // Past a limit the arrows stay, pages go to the limit.
        let next = match key {
            Key::Left | Key::Right | Key::Up | Key::Down if target < min || target > max => None,
            _ => self.source.limits.nearest(target, step),
        };
        if let Some(next) = next {
            self.cursor = next;
            self.reveal(next);
            cx.request_paint();
        }
        true
    }

    fn chooser_key(&mut self, cx: &mut Cx<'_>, key: Key) -> bool {
        let years = self.shown_mode == CalendarMode::Decade;
        let by = match key {
            Key::Left => -1,
            Key::Right => 1,
            Key::Up => -3,
            Key::Down => 3,
            Key::PageUp => -12,
            Key::PageDown => 12,
            Key::Enter | Key::Space => {
                let cell = if years {
                    Spot::Year(self.shown_view.0)
                } else {
                    Spot::Month(self.shown_view.1)
                };
                self.activate(cx, cell);
                return true;
            }
            _ => return false,
        };
        let months = if years { by * 12 } else { by };
        self.view
            .set(month_of(month_start(self.view.get_untracked(), months)));
        cx.request_paint();
        true
    }

    /// The range to highlight, the hovered or focused end included while a
    /// range is being chosen.
    fn highlighted(&self) -> Span {
        match self.anchor {
            Some(anchor) => {
                let other = self.hover.unwrap_or(self.cursor);
                Some((anchor.min(other), anchor.max(other)))
            }
            None => self.value,
        }
    }

    fn paint_day(
        &self,
        cx: &mut PaintCx<'_>,
        date: SimpleDate,
        rect: Rect,
        month: u8,
        focused: bool,
    ) {
        let theme = cx.theme();
        let c = theme.colors;
        let body = theme.typography.body;
        let radius = theme.metrics.radius;
        let side = rect.width().min(rect.height()) - f64::from(theme.metrics.gap_label) * 0.5;
        let square = Rect::from_center_size(rect.center(), Size::new(side, side));
        let inside = date.month == month;
        // With two months the days of a neighbour are also shown there.
        let marked = inside || self.geometry.months == 1;
        let span = self.highlighted().filter(|_| marked);
        let end = span.is_some_and(|(a, b)| date == a || date == b);
        if let Some((a, b)) = span
            && a < b
            && date >= a
            && date <= b
        {
            let x0 = if date == a { rect.center().x } else { rect.x0 };
            let x1 = if date == b { rect.center().x } else { rect.x1 };
            cx.fill_rect(Rect::new(x0, square.y0, x1, square.y1), c.selection);
        }
        let allowed = self.source.limits.allows(date);
        if end {
            cx.fill_rounded_rect(chrome::rounded(square, radius), c.accent);
        } else if self.pressed == Some(Spot::Day(date)) && allowed {
            cx.fill_rounded_rect(chrome::rounded(square, radius), c.pressed);
        } else if self.hover == Some(date) && allowed {
            cx.fill_rounded_rect(chrome::rounded(square, radius), c.hover);
        }
        let (year, m, d) = (self.today)();
        if marked && date == SimpleDate::new(year, m, d) {
            let ink = if end { c.on_accent } else { c.accent_ink };
            let gap = theme.button.focus_gap;
            let ring = square.inset(-f64::from(gap));
            cx.stroke_rounded_rect(chrome::rounded(ring, radius - gap), ink, 1.0);
        }
        let ink = match () {
            () if !allowed => c.disabled_text,
            () if end => c.on_accent,
            () if !inside => c.muted,
            () => c.text,
        };
        let digits = if date.day < 10 { 1.0 } else { 2.0 };
        chrome::text(
            cx,
            date.day.to_string(),
            rect.center().x - self.widths.digit * digits * 0.5,
            rect.center().y,
            body,
            ink,
        );
        if focused && inside && date == self.cursor {
            let gap = theme.button.focus_gap;
            chrome::focus_ring(cx, square.inset(-f64::from(gap)), radius - gap);
        }
    }

    fn weekday(&self, column: usize, width: f64) -> (String, f64) {
        let name = self.locale.formats().weekday_label(column);
        let measured = self.widths.weekdays[column];
        if measured <= width {
            return (name.to_owned(), measured);
        }
        let short: String = name.trim_end_matches('.').chars().take(2).collect();
        let count = name.chars().count().max(1) as f64;
        let width = measured / count * short.chars().count() as f64;
        (short, width)
    }

    #[cfg(feature = "a11y")]
    fn title(&self, month: u8, abbreviated: bool) -> String {
        title(
            &self.locale,
            self.shown_view,
            self.shown_mode,
            month,
            abbreviated,
        )
    }
}

fn title(
    locale: &Localization,
    view: (i32, u8),
    mode: CalendarMode,
    month: u8,
    abbreviated: bool,
) -> String {
    match mode {
        CalendarMode::Month => {
            let start = month_start(view, month.into());
            locale
                .formats()
                .format_month_year(start.year, start.month, abbreviated)
        }
        CalendarMode::Year => view.0.to_string(),
        CalendarMode::Decade => format!("{} - {}", decade(view.0), decade(view.0) + 9),
    }
}

impl Widget for CalendarWidget {
    fn debug_name(&self) -> &'static str {
        "CalendarWidget"
    }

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
        let ((value, view, mode, bounds), deps) = reactive::track_reads(|| {
            (
                (self.source.value)(),
                self.view.get(),
                self.mode.get(),
                self.source.limits.bounds(),
            )
        });
        let changed = value != self.value
            || view != self.shown_view
            || mode != self.shown_mode
            || bounds != self.bounds;
        self.bounds = bounds;
        self.shown_mode = mode;
        if view != self.shown_view {
            self.shown_view = view;
            let first = month_start(view, 0);
            let months = i32::from(self.geometry.months.max(1));
            if self.cursor < first || self.cursor >= first.add_months(months) {
                self.move_cursor_to(first);
            }
        }
        if value != self.value {
            self.value = value;
            if let Some((start, _)) = value {
                self.cursor = start;
                self.reveal(start);
            }
        }
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        self.theme = theme;
        let g = Geometry::new(&theme, constraints.max.width, self.max_months);
        self.geometry = g;
        let body = theme.typography.body;
        self.widths.digit = chrome::measure(cx, "0", body).width;
        let formats = self.locale.formats();
        for (i, width) in self.widths.weekdays.iter_mut().enumerate() {
            let caption = theme.typography.caption;
            *width = chrome::measure(cx, formats.weekday_label(i), caption).width;
        }
        for (i, width) in self.widths.months.iter_mut().enumerate() {
            *width = chrome::measure(cx, &formats.abbreviated_months[i], body).width;
        }
        let header = f64::from(theme.metrics.control_height);
        let spacing = f64::from(theme.metrics.gap_label);
        let side = header.min(g.cell_w);
        for (i, &child) in children.iter().enumerate() {
            let size = match i {
                0 | 3 => Size::new(side, header),
                1 | 2 => Size::new((g.month_width() - side * 2.0).max(0.0), header),
                _ => {
                    let max = Size::new(g.width() - g.pad * 2.0, header);
                    cx.measure_child(child, BoxConstraints::loose(max));
                    continue;
                }
            };
            cx.measure_child(child, BoxConstraints::tight(size));
        }
        let mut height = g.pad + header + spacing + self.weekday_height(&theme) + g.cell_h * 6.0;
        if children.len() > 4 {
            // A hairline with the padding above and below it, then the padding
            // under the buttons: all the full one, however narrow the grid got.
            let pad = spacing * 2.0;
            let rows = preset_places(cx, &children[4..], g.width() - pad * 2.0, header, spacing);
            height += pad * 3.0 + 1.0 + rows.last().map_or(0.0, |r| r.y1);
        } else {
            height += g.pad;
        }
        constraints.constrain(Size::new(g.width(), height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let g = self.geometry;
        let header = f64::from(theme.metrics.control_height);
        let spacing = f64::from(theme.metrics.gap_label);
        let side = header.min(g.cell_w);
        let y = bounds.y0 + g.pad;
        let at = |x0: f64, x1: f64| Rect::new(x0, y, x1, y + header);
        let right = bounds.x0 + g.width() - g.pad;
        let left = bounds.x0 + g.pad;
        cx.arrange_child(children[0], at(left, left + side));
        cx.arrange_child(children[3], at(right - side, right));
        let both = g.months == 2 && self.shown_mode == CalendarMode::Month;
        for month in 0..2u8 {
            let rect = if both {
                let x = g.month_x(bounds, month);
                at(x + side, x + g.month_width() - side)
            } else {
                at(left + side, right - side)
            };
            cx.arrange_child(children[usize::from(month) + 1], rect);
        }
        if children.len() > 4 {
            let pad = spacing * 2.0;
            let top = self.grid(&theme, bounds).y1 + pad * 2.0 + 1.0;
            let width = g.width() - pad * 2.0;
            let places = preset_places(cx, &children[4..], width, header, spacing);
            for (&child, place) in children[4..].iter().zip(places) {
                let origin = sagui_core::geometry::Vec2::new(bounds.x0 + pad, top);
                cx.arrange_child(child, place + origin);
            }
        }
    }

    fn is_child_visible(&self, index: usize) -> bool {
        index != 2 || self.geometry.months == 2 && self.shown_mode == CalendarMode::Month
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let c = theme.colors;
        if !self.popup {
            // Around the grid only: a parent may give the widget more room.
            let end = Point::new(
                bounds.x0 + self.geometry.width(),
                self.grid(theme, bounds).y1 + self.geometry.pad,
            );
            let shape = chrome::rounded(
                Rect::from_points(bounds.origin(), end),
                theme.container.radius,
            );
            cx.fill_rounded_rect(shape, c.surface);
            cx.stroke_rounded_rect(shape, c.hairline, 1.0);
        }
        if let Some(line) = self.presets_line(theme, bounds) {
            cx.fill_rect(line, c.hairline);
        }
        let focused = state.contains(NodeFlags::FOCUSED)
            && (self.keys || state.contains(NodeFlags::FOCUS_VISIBLE));
        let caption = theme.typography.caption;
        let body = theme.typography.body;
        let g = self.geometry;
        if self.shown_mode == CalendarMode::Month {
            let y = self.grid(theme, bounds).y0 + self.weekday_height(theme) * 0.5;
            for month in 0..g.months {
                let x0 = g.month_x(bounds, month);
                for column in 0..7 {
                    let (name, width) = self.weekday(column, g.cell_w);
                    let center = x0 + (column as f64 + 0.5) * g.cell_w;
                    chrome::text(cx, name, center - width * 0.5, y, caption, c.muted);
                }
            }
        }
        for (cell, rect, month) in self.cells(theme, bounds) {
            let (text, width, selected, cursor) = match cell {
                Spot::Day(date) => {
                    self.paint_day(cx, date, rect, month, focused);
                    continue;
                }
                Spot::Month(month) => {
                    let index = usize::from(month - 1);
                    (
                        self.locale.formats().abbreviated_months[index].clone(),
                        self.widths.months[index],
                        self.value
                            .is_some_and(|v| month_of(v.0) == (self.shown_view.0, month)),
                        month == self.shown_view.1,
                    )
                }
                Spot::Year(year) => {
                    let text = year.to_string();
                    let width = self.widths.digit * text.len() as f64;
                    (
                        text,
                        width,
                        self.value.is_some_and(|v| v.0.year == year),
                        year == self.shown_view.0,
                    )
                }
            };
            let square = rect.inset(-f64::from(theme.metrics.gap_label));
            let shape = chrome::rounded(square, theme.metrics.radius);
            if selected {
                cx.fill_rounded_rect(shape, c.accent);
            } else if self.pressed == Some(cell) {
                cx.fill_rounded_rect(shape, c.pressed);
            }
            let center = square.center();
            let ink = if selected { c.on_accent } else { c.text };
            chrome::text(cx, text, center.x - width * 0.5, center.y, body, ink);
            if focused && cursor {
                let gap = theme.button.focus_gap;
                let inner = square.inset(-f64::from(gap));
                chrome::focus_ring(cx, inner, theme.metrics.radius - gap);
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
        if state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerMove { pos, .. } => {
                let hover = match self.hit(bounds, pos) {
                    Some(Spot::Day(date)) => Some(date),
                    _ => None,
                };
                if hover != self.hover {
                    self.hover = hover;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hover.take().is_some() {
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.keys = false;
                // Chosen on release, so that a finger can still scroll the
                // popup and a pointer can slide off.
                self.pressed = self.hit(bounds, pos);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let pressed = self.pressed.take();
                if let Some(cell) = self.hit(bounds, pos).filter(|&c| Some(c) == pressed) {
                    self.activate(cx, cell);
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerCancel => {
                self.pressed = None;
                cx.request_paint();
                Propagation::Continue
            }
            Event::KeyDown { key, modifiers }
                if state.contains(NodeFlags::FOCUSED) && !modifiers.contains(Modifiers::ALT) =>
            {
                let taken = if self.shown_mode == CalendarMode::Month {
                    self.day_key(cx, key, modifiers)
                } else {
                    self.chooser_key(cx, key)
                };
                if taken {
                    self.keys = true;
                    cx.request_paint();
                    Propagation::Stop
                } else {
                    Propagation::Continue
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Grid);
        let formats = self.locale.formats();
        let titles: Vec<String> = (0..self.geometry.months.max(1))
            .map(|month| self.title(month, false))
            .collect();
        node.set_label(titles.join(", "));
        if let Some((start, end)) = self.value {
            let mut value = start.format_localized(formats);
            if end != start {
                value = format!("{value} – {}", end.format_localized(formats));
            }
            node.set_value(value);
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, AriaCurrent, Node, Role};
        let formats = self.locale.formats();
        let (year, month, day) = (self.today)();
        let span = self.highlighted();
        self.cells(&self.theme, bounds)
            .into_iter()
            .filter_map(|(cell, rect, month_shown)| {
                let mut node = Node::new(Role::GridCell);
                let (key, current) = match cell {
                    Spot::Day(date) => {
                        if self.geometry.months == 2 && date.month != month_shown {
                            return None;
                        }
                        node.set_label(date.format_long(formats));
                        node.set_selected(span.is_some_and(|(a, b)| date >= a && date <= b));
                        if !self.source.limits.allows(date) {
                            node.set_disabled();
                        }
                        if date == SimpleDate::new(year, month, day) {
                            node.set_aria_current(AriaCurrent::Date);
                        }
                        let current = date == self.cursor && date.month == month_shown;
                        (date.format_iso(), current)
                    }
                    Spot::Month(month) => {
                        node.set_label(formats.month_name(month, false));
                        (format!("m{month}"), month == self.shown_view.1)
                    }
                    Spot::Year(year) => {
                        node.set_label(year.to_string());
                        (format!("y{year}"), year == self.shown_view.0)
                    }
                };
                node.add_action(Action::Click);
                let mut child = sagui_core::tree::SemanticChild::new(key, rect, node);
                child.current = current;
                Some(child)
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
        if action != sagui_core::accesskit::Action::Click {
            return;
        }
        let number = |prefix| key.strip_prefix(prefix).and_then(|n| n.parse::<i32>().ok());
        let cell = if let Some(month) = number('m') {
            Some(Spot::Month(month as u8))
        } else if let Some(year) = number('y') {
            Some(Spot::Year(year))
        } else {
            let mut parts = key.split('-').map(|p| p.parse::<i32>().unwrap_or(0));
            let mut next = || parts.next().unwrap_or(0);
            let date = SimpleDate::new(next(), next() as u8, next() as u8);
            date.is_valid().then_some(Spot::Day(date))
        };
        if let Some(cell) = cell {
            self.activate(cx, cell);
        }
    }
}

/// Where preset buttons go: rows from the left, wrapped to `width`.
fn preset_places(
    cx: &mut TreeLayoutCx<'_>,
    presets: &[NodeId],
    width: f64,
    height: f64,
    spacing: f64,
) -> Vec<Rect> {
    let (mut x, mut y) = (0.0, 0.0);
    presets
        .iter()
        .map(|&child| {
            let max = Size::new(width, height);
            let w = cx.measure_child(child, BoxConstraints::loose(max)).width;
            if x > 0.0 && x + w > width {
                x = 0.0;
                y += height + spacing;
            }
            let place = Rect::new(x, y, x + w, y + height);
            x += w + spacing;
            place
        })
        .collect()
}

type Press = BoxFn<dyn FnMut(&mut Cx<'_>)>;

enum Face {
    Previous,
    Next,
    /// The title of a month, abbreviated when the whole name does not fit.
    Title(u8),
    Preset(TextSource),
}

/// A button of the header, or a preset under the grid.
struct NavButton {
    locale: Localization,
    face: Face,
    view: RwSignal<(i32, u8)>,
    mode: RwSignal<CalendarMode>,
    text: String,
    /// The abbreviated form of a title, and whether it is the one that fits.
    short: String,
    brief: bool,
    width: f64,
    press: Press,
}

impl NavButton {
    #[cfg(feature = "a11y")]
    fn name(&self) -> &str {
        let days = self.mode.get_untracked() == CalendarMode::Month;
        match self.face {
            Face::Previous if days => self.locale.message(Message::PreviousMonth),
            Face::Previous => self.locale.message(Message::PreviousYear),
            Face::Next if days => self.locale.message(Message::NextMonth),
            Face::Next => self.locale.message(Message::NextYear),
            _ => &self.text,
        }
    }
}

impl Widget for NavButton {
    fn semantic_leaf(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
        if let Face::Title(month) = self.face {
            let (view, mode) = (self.view.get_untracked(), self.mode.get_untracked());
            self.text = title(localization, view, mode, month, false);
            self.short = title(localization, view, mode, month, true);
        }
    }
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let (next, short) = match &self.face {
                Face::Title(month) => {
                    let (view, mode) = (self.view.get(), self.mode.get());
                    (
                        title(&self.locale, view, mode, *month, false),
                        title(&self.locale, view, mode, *month, true),
                    )
                }
                Face::Preset(label) => (label.eval(), String::new()),
                _ => return false,
            };
            let changed = next != self.text || short != self.short;
            self.text = next;
            self.short = short;
            changed
        })
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let (label, height, padding) = (
            theme.typography.label,
            f64::from(theme.metrics.control_height),
            f64::from(theme.input.padding_x),
        );
        self.width = chrome::measure(cx, &self.text, label).width;
        self.brief = !self.short.is_empty() && self.width > constraints.max.width;
        if self.brief {
            self.width = chrome::measure(cx, &self.short, label).width;
        }
        constraints.constrain(Size::new(self.width + padding * 2.0, height))
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let c = theme.colors;
        let radius = theme.button.radius;
        let disabled = state.contains(NodeFlags::DISABLED);
        let shape = chrome::rounded(bounds, radius);
        if state.contains(NodeFlags::PRESSED) {
            cx.fill_rounded_rect(shape, c.pressed);
        } else if state.contains(NodeFlags::HOVERED) {
            cx.fill_rounded_rect(shape, c.hover);
        }
        if matches!(self.face, Face::Preset(_)) {
            cx.stroke_rounded_rect(shape, c.field, 1.0);
        }
        let ink = if disabled { c.disabled_text } else { c.text };
        let center = bounds.center();
        let icon = f64::from(theme.metrics.icon_size);
        match self.face {
            Face::Previous => chevron(cx, center, icon, -1.0, ink),
            Face::Next => chevron(cx, center, icon, 1.0, ink),
            _ => {
                let x = center.x - self.width * 0.5;
                let label = theme.typography.label;
                let shown = if self.brief { &self.short } else { &self.text };
                cx.with_clip(bounds, |cx| {
                    chrome::text(cx, shown.clone(), x, center.y, label, ink);
                });
            }
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let gap = theme.button.focus_gap;
            chrome::focus_ring(cx, bounds.inset(-f64::from(gap)), radius - gap);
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
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if bounds.contains(pos) {
                    (self.press)(cx);
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                modifiers,
            } if state.contains(NodeFlags::FOCUSED) && modifiers.is_empty() => {
                (self.press)(cx);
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Button);
        node.set_label(self.name().to_owned());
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
        if req.action == sagui_core::accesskit::Action::Click
            && !state.contains(NodeFlags::DISABLED)
        {
            (self.press)(cx);
            cx.request_paint();
        }
    }
}

/// An arrow head pointing left (`direction` -1) or right (1).
fn chevron(
    cx: &mut PaintCx<'_>,
    center: Point,
    icon: f64,
    direction: f64,
    color: sagui_core::color::Color,
) {
    let (w, h, line) = (icon * 0.125, icon * 0.25, icon / 10.0);
    let tip = Point::new(center.x + w * direction, center.y);
    let x = center.x - w * direction;
    cx.draw_line(Point::new(x, center.y - h), tip, color, line);
    cx.draw_line(tip, Point::new(x, center.y + h), color, line);
}

/// The width of a popup from the theme and the room there is.
pub(crate) type SurfaceWidth = BoxFn<dyn Fn(&Theme, f64) -> f64>;

/// A popup surface around content that scrolls in a window too short for it.
pub(crate) struct Floating<V> {
    pub content: V,
    /// The width of the content, given the theme and the most it may take.
    pub width: SurfaceWidth,
}

impl<V: View + 'static> View for Floating<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        // The panels are laid out for their width and pad themselves: the bar of a
        // short window goes in that padding.
        let scroll = crate::scroll::scroll_viewer(self.content)
            .overlay_scrollbars(true)
            .build(tree);
        tree.insert_widget(
            FloatingWidget { width: self.width },
            smallvec::smallvec![scroll],
        )
    }
}

struct FloatingWidget {
    width: SurfaceWidth,
}

impl Widget for FloatingWidget {
    fn scrolls_when_short(&self) -> bool {
        true
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let width = (self.width)(cx.theme(), constraints.max.width);
        let inner = BoxConstraints::loose(Size::new(width, constraints.max.height));
        cx.measure_child(children[0], inner)
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        cx.arrange_child(children[0], bounds);
    }
    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(chrome::SHADOW, chrome::SHADOW)
    }
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        chrome::floating(cx, bounds);
    }
}
