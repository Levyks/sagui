use crate::scroll::scroll_viewer;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{LocaleFormats, Localization};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// Lightweight Gregorian calendar date (zero external date-crate dependencies).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SimpleDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl SimpleDate {
    pub const fn new(year: i32, month: u8, day: u8) -> Self {
        Self { year, month, day }
    }

    pub fn is_leap_year(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
    }

    pub fn days_in_month(year: i32, month: u8) -> u8 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                if Self::is_leap_year(year) {
                    29
                } else {
                    28
                }
            }
            _ => 30,
        }
    }

    /// Day of week (`0` = Sunday .. `6` = Saturday) via Tomohiko Sakamoto's algorithm.
    pub fn weekday(year: i32, month: u8, day: u8) -> usize {
        const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y = i64::from(year) - i64::from(month < 3);
        let m = (month.clamp(1, 12) - 1) as usize;
        (y + y.div_euclid(4) - y.div_euclid(100)
            + y.div_euclid(400)
            + i64::from(T[m])
            + i64::from(day))
        .rem_euclid(7) as usize
    }

    /// Returns the English month name when the English pack is enabled.
    #[cfg(feature = "locale-en")]
    pub fn month_name(month: u8) -> &'static str {
        sagui_core::localization::packs::ENGLISH_MONTHS
            .get(month.wrapping_sub(1) as usize)
            .copied()
            .unwrap_or("")
    }

    pub fn format_localized(self, formats: &LocaleFormats) -> String {
        formats.format_date(self.year, self.month, self.day)
    }

    pub(crate) fn first_day_column(year: i32, month: u8, formats: &LocaleFormats) -> usize {
        formats.weekday_column(Self::weekday(year, month, 1))
    }

    pub fn format_iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

pub struct DatePicker {
    modifiers: sagui_core::tree::Modifiers,
    date: RwSignal<SimpleDate>,
    width: f64,
}

/// Date selector input with a floating calendar month-grid popup.
pub fn date_picker(date: RwSignal<SimpleDate>) -> DatePicker {
    DatePicker {
        modifiers: Default::default(),
        date,
        width: 150.0,
    }
}

impl DatePicker {
    pub fn width(mut self, w: impl Into<f64>) -> Self {
        let w = w.into();
        self.width = w.max(110.0);
        self
    }
}

struct DatePickerWidget {
    locale: Localization,
    date: RwSignal<SimpleDate>,
    cached: SimpleDate,
    width: f64,
}

impl DatePicker {
    common_modifiers!();
    common_height!();
    common_size!();
}
impl View for DatePicker {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let initial = self.date.get();

            tree.insert_widget(
                DatePickerWidget {
                    locale: tree.localization().clone(),
                    date: self.date,
                    cached: initial,
                    width: self.width,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl DatePickerWidget {
    fn open_calendar(&self, cx: &mut Cx<'_>) {
        let current = self.cached;
        // It scrolls in a window too short for it.
        let calendar = CalendarPopupWidget {
            locale: self.locale.clone(),
            date: self.date,
            view_year: current.year,
            view_month: current.month,
            hovered_day: None,
        };
        let width = CalendarPopupWidget::WIDTH;
        cx.popup(scroll_viewer(calendar).frame_width(width)).open();
    }
}

impl Widget for DatePickerWidget {
    fn localization_changed(&mut self, localization: &Localization) {
        self.locale = localization.clone();
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> sagui_core::tree::ReactiveInvalidation {
        sagui_core::tree::ReactiveInvalidation::PaintOnly
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.date.get());
        let changed = next != self.cached;
        self.cached = next;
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
        cx.fill_rounded_rect(rr, theme.colors.surface);
        let border =
            if state.contains(NodeFlags::FOCUS_VISIBLE) || state.contains(NodeFlags::HOVERED) {
                theme.colors.accent
            } else {
                theme.colors.field
            };
        cx.stroke_rounded_rect(rr, border, 1.0);

        cx.draw_text(
            self.cached.format_localized(self.locale.formats()),
            Point::new(bounds.x0 + 10.0, bounds.y0 + (bounds.height() - 16.0) * 0.5),
            13.5,
            theme.colors.text,
        );
        crate::icons::draw_chevron_down(
            cx,
            Point::new(bounds.x1 - 14.0, bounds.y0 + bounds.height() * 0.5),
            theme.colors.muted,
        );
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
            } if bounds.contains(pos) => {
                self.open_calendar(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter | Key::Down,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.open_calendar(cx);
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::DateInput);
        node.set_has_popup(sagui_core::accesskit::HasPopup::Dialog);
        node.set_value(self.cached.format_localized(self.locale.formats()));
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _state: NodeFlags,
    ) {
        if req.action == sagui_core::accesskit::Action::Click {
            self.open_calendar(cx);
        }
    }
}

struct CalendarPopupWidget {
    locale: Localization,
    date: RwSignal<SimpleDate>,
    view_year: i32,
    view_month: u8,
    hovered_day: Option<u8>,
}

impl View for CalendarPopupWidget {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

impl CalendarPopupWidget {
    const PAD: f64 = 10.0;
    const HEADER_H: f64 = 28.0;
    const WEEKDAY_H: f64 = 20.0;
    const CELL: f64 = 28.0;
    const WIDTH: f64 = Self::PAD * 2.0 + Self::CELL * 7.0;

    fn prev_month(&mut self) {
        if self.view_month == 1 {
            self.view_month = 12;
            self.view_year -= 1;
        } else {
            self.view_month -= 1;
        }
    }

    fn next_month(&mut self) {
        if self.view_month == 12 {
            self.view_month = 1;
            self.view_year += 1;
        } else {
            self.view_month += 1;
        }
    }

    fn day_at(&self, bounds: Rect, pos: Point) -> Option<u8> {
        let grid_x0 = bounds.x0 + Self::PAD;
        let grid_y0 = bounds.y0 + Self::PAD + Self::HEADER_H + Self::WEEKDAY_H;
        if pos.x < grid_x0 || pos.y < grid_y0 {
            return None;
        }
        let col = ((pos.x - grid_x0) / Self::CELL).floor() as usize;
        let row = ((pos.y - grid_y0) / Self::CELL).floor() as usize;
        if col >= 7 || row >= 6 {
            return None;
        }
        let first_wd =
            SimpleDate::first_day_column(self.view_year, self.view_month, self.locale.formats());
        let slot = row * 7 + col;
        if slot < first_wd {
            return None;
        }
        let day = (slot - first_wd + 1) as u8;
        if day <= SimpleDate::days_in_month(self.view_year, self.view_month) {
            Some(day)
        } else {
            None
        }
    }
}

impl Widget for CalendarPopupWidget {
    fn localization_changed(&mut self, localization: &Localization) {
        if self.locale.formats().first_weekday != localization.formats().first_weekday {
            self.hovered_day = None;
        }
        self.locale = localization.clone();
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        Size::new(
            Self::WIDTH,
            Self::PAD * 2.0 + Self::HEADER_H + Self::WEEKDAY_H + Self::CELL * 6.0,
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 8.0);
        cx.fill_rounded_rect(rr, theme.colors.surface);
        cx.stroke_rounded_rect(rr, theme.colors.hairline, 1.0);

        let x0 = bounds.x0 + Self::PAD;
        let y0 = bounds.y0 + Self::PAD;

        // Month navigation header: <  Month YYYY  >
        cx.draw_text("<", Point::new(x0 + 6.0, y0 + 5.0), 13.0, theme.colors.text);
        let formats = self.locale.formats();
        let title = formats.format_month_year(self.view_year, self.view_month, false);
        cx.draw_text(
            title,
            Point::new(x0 + 44.0, y0 + 5.0),
            13.5,
            theme.colors.text,
        );
        cx.draw_text(
            ">",
            Point::new(bounds.x1 - Self::PAD - 16.0, y0 + 5.0),
            13.0,
            theme.colors.text,
        );

        // Weekday labels
        let wd_y = y0 + Self::HEADER_H;
        for i in 0..7 {
            cx.draw_text(
                formats.weekday_label(i),
                Point::new(x0 + i as f64 * Self::CELL + 5.0, wd_y + 2.0),
                11.5,
                theme.colors.muted,
            );
        }

        // Day grid
        let selected = self.date.get();
        let first_wd = SimpleDate::first_day_column(self.view_year, self.view_month, formats);
        let days = SimpleDate::days_in_month(self.view_year, self.view_month);
        let grid_y0 = wd_y + Self::WEEKDAY_H;

        for day in 1..=days {
            let slot = first_wd + (day as usize - 1);
            let col = slot % 7;
            let row = slot / 7;
            let cell = Rect::from_origin_size(
                Point::new(
                    x0 + col as f64 * Self::CELL,
                    grid_y0 + row as f64 * Self::CELL,
                ),
                Size::new(Self::CELL, Self::CELL),
            );
            let is_sel = selected.year == self.view_year
                && selected.month == self.view_month
                && selected.day == day;
            let is_hov = self.hovered_day == Some(day);

            if is_sel {
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(cell.inset(-2.0), 5.0),
                    theme.colors.accent,
                );
            } else if is_hov {
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(cell.inset(-2.0), 5.0),
                    theme.colors.hover,
                );
            }

            let color = if is_sel {
                theme.colors.on_accent
            } else {
                theme.colors.text
            };
            cx.draw_text(
                format!("{day:2}"),
                Point::new(cell.x0 + 6.0, cell.y0 + 6.0),
                12.5,
                color,
            );
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerMove { pos, .. } => {
                let next = self.day_at(bounds, pos);
                if next != self.hovered_day {
                    self.hovered_day = next;
                    cx.request_paint();
                }
                Propagation::Stop
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let y0 = bounds.y0 + Self::PAD;
                if pos.y >= y0 && pos.y <= y0 + Self::HEADER_H {
                    if pos.x < bounds.x0 + Self::PAD + 30.0 {
                        self.prev_month();
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                    if pos.x > bounds.x1 - Self::PAD - 30.0 {
                        self.next_month();
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                }
                if let Some(day) = self.day_at(bounds, pos) {
                    self.date
                        .set(SimpleDate::new(self.view_year, self.view_month, day));
                    cx.choose_popup();
                    return Propagation::Stop;
                }
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
