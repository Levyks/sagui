//! Standalone [`Calendar`] control with `Month`, `Year`, and `Decade` modes (equivalent to MewUI's `Controls/Calendar`).

use crate::datepicker::SimpleDate;
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::Localization;
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarMode {
    #[default]
    Month,
    Year,
    Decade,
}

pub struct Calendar {
    modifiers: sagui_core::tree::Modifiers,
    selected: RwSignal<SimpleDate>,
    mode: CalendarMode,
}

pub fn calendar(selected: RwSignal<SimpleDate>) -> Calendar {
    Calendar {
        modifiers: Default::default(),
        selected,
        mode: CalendarMode::Month,
    }
}

impl Calendar {
    pub fn mode(mut self, mode: CalendarMode) -> Self {
        self.mode = mode;
        self
    }
}

struct CalendarWidget {
    locale: Localization,
    selected: RwSignal<SimpleDate>,
    cached: SimpleDate,
    view_year: i32,
    view_month: u8,
    mode: CalendarMode,
}

impl Calendar {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Calendar {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let initial = self.selected.get();
            tree.insert_widget(
                CalendarWidget {
                    locale: tree.localization().clone(),
                    selected: self.selected,
                    cached: initial,
                    view_year: initial.year,
                    view_month: initial.month,
                    mode: self.mode,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for CalendarWidget {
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
        let (next, deps) = reactive::track_reads(|| self.selected.get());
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
        constraints.constrain(Size::new(252.0, 232.0))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 8.0);
        cx.fill_rounded_rect(rr, theme.colors.surface);
        cx.stroke_rounded_rect(rr, theme.colors.hairline, 1.0);

        let bold = FontSpec::new(FontFamily::System, FontWeight::Bold);
        // Header bar (< Title >)
        cx.draw_text(
            "<",
            Point::new(bounds.x0 + 14.0, bounds.y0 + 10.0),
            14.0,
            theme.colors.text,
        );
        cx.draw_text(
            ">",
            Point::new(bounds.x1 - 24.0, bounds.y0 + 10.0),
            14.0,
            theme.colors.text,
        );

        let formats = self.locale.formats();
        let title = match self.mode {
            CalendarMode::Month => formats.format_month_year(self.view_year, self.view_month, true),
            CalendarMode::Year => format!("{}", self.view_year),
            CalendarMode::Decade => {
                let start = (self.view_year / 10) * 10;
                format!("{start} - {}", start + 9)
            }
        };
        cx.draw_text_styled(
            title,
            Point::new(bounds.x0 + 84.0, bounds.y0 + 10.0),
            14.0,
            bold,
            theme.colors.text,
        );

        match self.mode {
            CalendarMode::Month => {
                let cell_w = (bounds.width() - 16.0) / 7.0;
                for i in 0..7 {
                    cx.draw_text(
                        formats.weekday_label(i),
                        Point::new(bounds.x0 + 12.0 + i as f64 * cell_w, bounds.y0 + 38.0),
                        11.5,
                        theme.colors.muted,
                    );
                }
                let dim = SimpleDate::days_in_month(self.view_year, self.view_month);
                let first = SimpleDate::first_day_column(self.view_year, self.view_month, formats);
                for day in 1..=dim {
                    let idx = first + usize::from(day - 1);
                    let col = idx % 7;
                    let row = idx / 7;
                    let cell = Rect::from_origin_size(
                        Point::new(
                            bounds.x0 + 8.0 + col as f64 * cell_w,
                            bounds.y0 + 58.0 + row as f64 * 28.0,
                        ),
                        Size::new(cell_w - 2.0, 25.0),
                    );
                    let is_sel = self.cached.year == self.view_year
                        && self.cached.month == self.view_month
                        && self.cached.day == day;
                    if is_sel {
                        cx.fill_rounded_rect(
                            RoundedRect::from_rect(cell, 5.0),
                            theme.colors.accent,
                        );
                    }
                    cx.draw_text(
                        format!("{day}"),
                        Point::new(cell.x0 + 8.0, cell.y0 + 4.0),
                        12.5,
                        if is_sel {
                            theme.colors.on_accent
                        } else {
                            theme.colors.text
                        },
                    );
                }
            }
            CalendarMode::Year => {
                let cell_w = (bounds.width() - 16.0) / 4.0;
                let cell_h = 54.0;
                for (i, name) in formats.abbreviated_months.iter().enumerate() {
                    let col = i % 4;
                    let row = i / 4;
                    let cell = Rect::from_origin_size(
                        Point::new(
                            bounds.x0 + 8.0 + col as f64 * cell_w,
                            bounds.y0 + 46.0 + row as f64 * cell_h,
                        ),
                        Size::new(cell_w - 4.0, cell_h - 6.0),
                    );
                    let is_sel =
                        self.cached.year == self.view_year && self.cached.month as usize == i + 1;
                    if is_sel {
                        cx.fill_rounded_rect(
                            RoundedRect::from_rect(cell, 6.0),
                            theme.colors.accent,
                        );
                    } else {
                        cx.fill_rounded_rect(RoundedRect::from_rect(cell, 6.0), theme.colors.hover);
                    }
                    cx.draw_text(
                        name.as_str(),
                        Point::new(cell.x0 + 14.0, cell.y0 + 15.0),
                        13.0,
                        if is_sel {
                            theme.colors.on_accent
                        } else {
                            theme.colors.text
                        },
                    );
                }
            }
            CalendarMode::Decade => {
                let start = (self.view_year / 10) * 10;
                let cell_w = (bounds.width() - 16.0) / 4.0;
                let cell_h = 54.0;
                for i in 0..12 {
                    let yr = start - 1 + i;
                    let col = i % 4;
                    let row = i / 4;
                    let cell = Rect::from_origin_size(
                        Point::new(
                            bounds.x0 + 8.0 + col as f64 * cell_w,
                            bounds.y0 + 46.0 + row as f64 * cell_h,
                        ),
                        Size::new(cell_w - 4.0, cell_h - 6.0),
                    );
                    let is_sel = self.cached.year == yr;
                    if is_sel {
                        cx.fill_rounded_rect(
                            RoundedRect::from_rect(cell, 6.0),
                            theme.colors.accent,
                        );
                    } else {
                        cx.fill_rounded_rect(RoundedRect::from_rect(cell, 6.0), theme.colors.hover);
                    }
                    cx.draw_text(
                        format!("{yr}"),
                        Point::new(cell.x0 + 10.0, cell.y0 + 15.0),
                        13.0,
                        if is_sel {
                            theme.colors.on_accent
                        } else {
                            theme.colors.text
                        },
                    );
                }
            }
        }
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
        } = *event
        {
            // Header row
            if pos.y < bounds.y0 + 36.0 {
                if pos.x < bounds.x0 + 44.0 {
                    match self.mode {
                        CalendarMode::Month => {
                            if self.view_month == 1 {
                                self.view_month = 12;
                                self.view_year -= 1;
                            } else {
                                self.view_month -= 1;
                            }
                        }
                        CalendarMode::Year => self.view_year -= 1,
                        CalendarMode::Decade => self.view_year -= 10,
                    }
                } else if pos.x > bounds.x1 - 44.0 {
                    match self.mode {
                        CalendarMode::Month => {
                            if self.view_month == 12 {
                                self.view_month = 1;
                                self.view_year += 1;
                            } else {
                                self.view_month += 1;
                            }
                        }
                        CalendarMode::Year => self.view_year += 1,
                        CalendarMode::Decade => self.view_year += 10,
                    }
                } else {
                    self.mode = match self.mode {
                        CalendarMode::Month => CalendarMode::Year,
                        CalendarMode::Year => CalendarMode::Decade,
                        CalendarMode::Decade => CalendarMode::Month,
                    };
                }
                cx.request_paint();
                return Propagation::Stop;
            }

            match self.mode {
                CalendarMode::Month if pos.y >= bounds.y0 + 58.0 => {
                    let cell_w = (bounds.width() - 16.0) / 7.0;
                    let col = ((pos.x - bounds.x0 - 8.0) / cell_w).floor() as isize;
                    let row = ((pos.y - bounds.y0 - 58.0) / 28.0).floor() as isize;
                    if (0..7).contains(&col) && (0..6).contains(&row) {
                        let first = SimpleDate::first_day_column(
                            self.view_year,
                            self.view_month,
                            self.locale.formats(),
                        ) as isize;
                        let day = row * 7 + col + 1 - first;
                        let dim = SimpleDate::days_in_month(self.view_year, self.view_month);
                        if (1..=isize::from(dim)).contains(&day) {
                            self.selected.set(SimpleDate::new(
                                self.view_year,
                                self.view_month,
                                day as u8,
                            ));
                            cx.request_paint();
                            return Propagation::Stop;
                        }
                    }
                }
                CalendarMode::Year if pos.y >= bounds.y0 + 46.0 => {
                    let cell_w = (bounds.width() - 16.0) / 4.0;
                    let col = ((pos.x - bounds.x0 - 8.0) / cell_w).floor() as isize;
                    let row = ((pos.y - bounds.y0 - 46.0) / 54.0).floor() as isize;
                    if (0..4).contains(&col) && (0..3).contains(&row) {
                        self.view_month = (row * 4 + col + 1) as u8;
                        self.mode = CalendarMode::Month;
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                }
                CalendarMode::Decade if pos.y >= bounds.y0 + 46.0 => {
                    let start = (self.view_year / 10) * 10;
                    let cell_w = (bounds.width() - 16.0) / 4.0;
                    let col = ((pos.x - bounds.x0 - 8.0) / cell_w).floor() as isize;
                    let row = ((pos.y - bounds.y0 - 46.0) / 54.0).floor() as isize;
                    if (0..4).contains(&col) && (0..3).contains(&row) {
                        self.view_year = start - 1 + (row * 4 + col) as i32;
                        self.mode = CalendarMode::Year;
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                }
                _ => {}
            }
        }
        Propagation::Continue
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Grid);
        node.set_value(self.cached.format_localized(self.locale.formats()));
        Some(node)
    }
}
