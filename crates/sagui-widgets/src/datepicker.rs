use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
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
        let mut y = year;
        if month < 3 {
            y -= 1;
        }
        let m = (month.clamp(1, 12) - 1) as usize;
        ((y + y / 4 - y / 100 + y / 400 + T[m] + day as i32).rem_euclid(7)) as usize
    }

    pub fn month_name(month: u8) -> &'static str {
        match month {
            1 => "January",
            2 => "February",
            3 => "March",
            4 => "April",
            5 => "May",
            6 => "June",
            7 => "July",
            8 => "August",
            9 => "September",
            10 => "October",
            11 => "November",
            12 => "December",
            _ => "",
        }
    }

    pub fn format_iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

pub struct DatePicker {
    date: RwSignal<SimpleDate>,
    width: f64,
    out_id: Option<*mut NodeId>,
}

/// Date selector input with a floating calendar month-grid popup.
pub fn date_picker(date: RwSignal<SimpleDate>) -> DatePicker {
    DatePicker {
        date,
        width: 150.0,
        out_id: None,
    }
}

impl DatePicker {
    pub fn width(mut self, w: f64) -> Self {
        self.width = w.max(110.0);
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct DatePickerWidget {
    date: RwSignal<SimpleDate>,
    cached: SimpleDate,
    width: f64,
}

impl View for DatePicker {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let initial = self.date.get();
        let id = tree.insert_widget(
            DatePickerWidget {
                date: self.date,
                cached: initial,
                width: self.width,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl DatePickerWidget {
    fn open_calendar(&self, cx: &mut Cx<'_>, bounds: Rect) {
        let current = self.cached;
        cx.open_popup(
            Point::new(bounds.x0, bounds.y1 + 4.0),
            CalendarPopupWidget {
                date: self.date,
                view_year: current.year,
                view_month: current.month,
                hovered_day: None,
            },
        );
    }
}

impl Widget for DatePickerWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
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
        cx.fill_rounded_rect(rr, theme.surface_bg);
        let border = if state.contains(NodeFlags::FOCUS_VISIBLE) || state.contains(NodeFlags::HOVERED) {
            theme.accent
        } else {
            theme.border
        };
        cx.stroke_rounded_rect(rr, border, 1.0);

        cx.draw_text(
            self.cached.format_iso(),
            Point::new(bounds.x0 + 10.0, bounds.y0 + (bounds.height() - 16.0) * 0.5),
            13.5,
            theme.text,
        );
        cx.draw_text(
            "v",
            Point::new(bounds.x1 - 18.0, bounds.y0 + (bounds.height() - 15.0) * 0.5),
            12.0,
            theme.muted_text,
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
                self.open_calendar(cx, bounds);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter | Key::Down,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.open_calendar(cx, bounds);
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::DateInput);
        node.set_value(self.cached.format_iso());
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        bounds: Rect,
        _state: NodeFlags,
    ) {
        if req.action == sagui_core::accesskit::Action::Click {
            self.open_calendar(cx, bounds);
        }
    }
}

struct CalendarPopupWidget {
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
        let first_wd = SimpleDate::weekday(self.view_year, self.view_month, 1);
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
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        Size::new(
            Self::PAD * 2.0 + Self::CELL * 7.0,
            Self::PAD * 2.0 + Self::HEADER_H + Self::WEEKDAY_H + Self::CELL * 6.0,
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 8.0);
        cx.fill_rounded_rect(rr, theme.surface_bg);
        cx.stroke_rounded_rect(rr, theme.border, 1.0);

        let x0 = bounds.x0 + Self::PAD;
        let y0 = bounds.y0 + Self::PAD;

        // Month navigation header: <  Month YYYY  >
        cx.draw_text("<", Point::new(x0 + 6.0, y0 + 5.0), 13.0, theme.text);
        let title = format!("{} {}", SimpleDate::month_name(self.view_month), self.view_year);
        cx.draw_text(title, Point::new(x0 + 44.0, y0 + 5.0), 13.5, theme.text);
        cx.draw_text(">", Point::new(bounds.x1 - Self::PAD - 16.0, y0 + 5.0), 13.0, theme.text);

        // Weekday labels
        let wd_y = y0 + Self::HEADER_H;
        for (i, wd) in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].iter().enumerate() {
            cx.draw_text(
                (*wd).to_owned(),
                Point::new(x0 + i as f64 * Self::CELL + 5.0, wd_y + 2.0),
                11.5,
                theme.muted_text,
            );
        }

        // Day grid
        let selected = self.date.get();
        let first_wd = SimpleDate::weekday(self.view_year, self.view_month, 1);
        let days = SimpleDate::days_in_month(self.view_year, self.view_month);
        let grid_y0 = wd_y + Self::WEEKDAY_H;

        for day in 1..=days {
            let slot = first_wd + (day as usize - 1);
            let col = slot % 7;
            let row = slot / 7;
            let cell = Rect::from_origin_size(
                Point::new(x0 + col as f64 * Self::CELL, grid_y0 + row as f64 * Self::CELL),
                Size::new(Self::CELL, Self::CELL),
            );
            let is_sel = selected.year == self.view_year
                && selected.month == self.view_month
                && selected.day == day;
            let is_hov = self.hovered_day == Some(day);

            if is_sel {
                cx.fill_rounded_rect(RoundedRect::from_rect(cell.inset(-2.0), 5.0), theme.accent);
            } else if is_hov {
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(cell.inset(-2.0), 5.0),
                    theme.surface_alt_bg,
                );
            }

            let color = if is_sel { theme.accent_text } else { theme.text };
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
                    cx.close_popups();
                    return Propagation::Stop;
                }
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
