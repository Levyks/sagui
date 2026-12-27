//! The table widget: state shared by its parts, and how the pieces react to
//! the source, the layout and input. Not generic.
use super::column::Marks;
use super::column::{Kind, Spec, Width};
use super::layout::{Columns, Lines, Wish, Zone};
use super::model::{Model, Mounted};
use super::state::{Saved, TableState};
use crate::CheckState;
use crate::engine::Status;
use crate::rich_text::{Cutter, TextTrimming};
use crate::scroll::{Reveal, ScrollLink, Scrollbar, ScrollbarOutcome, reveal_offset};
use rustc_hash::FxHashSet;
use sagui_core::{
    color::Color,
    event::{Event, Propagation},
    geometry::{BoxConstraints, Point, Rect, RoundedRect, RoundedRectRadii, Size},
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    reactive::{self, RwSignal},
    render::PaintCx,
    style::{FontFamily, FontSpec, FontWeight, TextStyle, Theme},
    tree::{AnyView, ChildClip, CursorType, Cx, NodeFlags, Side, TreeLayoutCx, Widget},
};
use std::rc::Rc;

/// One line of the body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Line {
    Row(usize),
    /// The header of a group.
    Group(usize),
    /// Room for the page on its way.
    More,
}

/// Where the keyboard is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum At {
    Row { row: usize, token: Option<u64> },
    Group(Rc<str>),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) enum Hover {
    #[default]
    None,
    Line(usize),
    Header(usize),
}

/// Sizes taken from the theme at the last layout.
#[derive(Clone, Copy, Default)]
pub(crate) struct Look {
    pub row: f64,
    pub header: f64,
    /// Room for the horizontal scroll bar.
    pub bar: f64,
    /// Inside a cell, left and right.
    pub pad: f64,
    /// The measured height of one line of cell text.
    pub text: f64,
    /// Between the frame and the rows.
    pub inset: f64,
    /// The corners of the frame, inside its line.
    pub corner: f64,
    pub check: f64,
    pub icon: f64,
    pub font: f64,
    pub line: f64,
    pub heading: f64,
    pub heading_line: f64,
    pub heading_weight: FontWeight,
}

impl Look {
    /// The face of the column titles.
    pub fn heading_face(&self) -> FontSpec {
        FontSpec::new(FontFamily::System, self.heading_weight)
    }

    fn of(theme: &Theme, heading: Option<TextStyle>, padding: Option<f64>) -> Self {
        let header = f64::from(theme.table.header_height);
        let title = heading.unwrap_or(theme.typography.label);
        Self {
            row: f64::from(theme.row.height),
            // A larger style of the table's own needs more room.
            header: heading.map_or(header, |style| {
                header.max(f64::from(style.line_height) + 8.)
            }),
            bar: Scrollbar::HIT_WIDTH.max(crate::chrome::scrollbar_gutter(theme)),
            pad: padding.unwrap_or(f64::from(theme.row.padding_x)),
            text: f64::from(theme.typography.body.line_height),
            inset: f64::from(theme.floating.padding),
            corner: (f64::from(theme.container.radius) - 1.).max(0.),
            check: f64::from(theme.check.size),
            icon: f64::from(theme.metrics.icon_size),
            font: f64::from(theme.typography.body.size),
            line: f64::from(theme.typography.body.line_height),
            heading: f64::from(title.size),
            heading_line: f64::from(title.line_height),
            heading_weight: heading.map_or(FontWeight::Semibold, |style| style.weight),
        }
    }

    /// Half the width of the area that grabs a column divider.
    pub fn grip(&self) -> f64 {
        self.row / 8.
    }
}

/// Built-in strings. A tree without a locale shows none.
#[derive(Default)]
pub(crate) struct Words {
    pub empty: String,
    pub loading: String,
    pub failed: String,
    /// Names of the custom actions on a column header.
    #[cfg(feature = "a11y")]
    pub move_left: String,
    #[cfg(feature = "a11y")]
    pub move_right: String,
    #[cfg(feature = "a11y")]
    pub widen: String,
    #[cfg(feature = "a11y")]
    pub narrow: String,
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    pub select_all: String,
}

impl Words {
    pub fn read(localization: &Localization) -> Self {
        let text = |message| localization.message(message).to_owned();
        Self {
            empty: text(Message::NoItems),
            loading: text(Message::Loading),
            failed: text(Message::LoadFailed),
            select_all: text(Message::SelectAll),
            #[cfg(feature = "a11y")]
            move_left: text(Message::MoveLeft),
            #[cfg(feature = "a11y")]
            move_right: text(Message::MoveRight),
            #[cfg(feature = "a11y")]
            widen: text(Message::WidenColumn),
            #[cfg(feature = "a11y")]
            narrow: text(Message::NarrowColumn),
        }
    }
}

/// What to show instead of rows.
#[derive(Default)]
pub(crate) struct Slots {
    pub empty: Option<Rc<dyn Fn() -> AnyView>>,
    pub loading: Option<Rc<dyn Fn() -> AnyView>>,
    #[allow(clippy::type_complexity)]
    pub failed: Option<Rc<dyn Fn(String, Rc<dyn Fn()>) -> AnyView>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SlotState {
    Empty,
    Loading,
    Failed(String),
}

/// A string shortened or wrapped for a width.
pub(crate) struct Fitted {
    pub full: String,
    pub avail: f64,
    /// One entry unless the column wraps.
    pub lines: Vec<(String, f64)>,
    pub cut: bool,
}

/// One realized line, ready to paint.
pub(crate) struct Shown {
    pub line: usize,
    pub row: Option<usize>,
    pub token: Option<u64>,
    /// Top and bottom in window coordinates, without the detail.
    pub y0: f64,
    pub y1: f64,
    pub bottom: f64,
    pub cells: Vec<(usize, Rc<Fitted>)>,
}

/// The weight of titles, group names and totals.
pub(crate) const SEMIBOLD: FontSpec = FontSpec::new(FontFamily::System, FontWeight::Semibold);

/// The face of a column's totals.
pub(crate) fn total_font(cells: &FontSpec) -> FontSpec {
    let mut font = SEMIBOLD;
    font.tabular = cells.tabular;
    font.spacing = cells.spacing;
    font
}

pub(crate) const DETAIL: usize = usize::MAX;

/// Draws a line of a cell in its own way. `false` to draw it as usual.
pub(crate) type Highlight =
    Rc<dyn Fn(&mut PaintCx<'_>, &str, Point, f64, &FontSpec, Color) -> bool>;

/// Everything but the model, the plugins and the realized cells.
pub(crate) struct Core {
    /// The table's node, known once it is inserted.
    pub id: std::rc::Rc<std::cell::Cell<NodeId>>,
    pub specs: Vec<Spec>,
    /// Fixed when the table is built.
    pub ids: Vec<String>,
    pub titles: Vec<String>,
    pub state: TableState,
    pub saved: Saved,
    /// Visible columns in screen order.
    pub shown: Vec<usize>,
    /// Columns that the width of the table leaves out, see
    /// [`Column::hide_below`](crate::Column::hide_below).
    pub narrow: Vec<usize>,
    pub columns: Columns,
    /// Measured widths of auto columns.
    pub auto: Vec<Option<f64>>,
    /// A column to size to its content at the next layout.
    pub fit: Option<usize>,
    pub look: Look,
    pub words: Words,

    pub scroll: Point,
    pub link: ScrollLink,
    pub lines: Lines,
    /// Lines of a grouped table. Without groups, line = row.
    pub display: Option<Vec<Line>>,
    pub groups: Vec<(usize, Rc<str>)>,
    pub collapsed: crate::collapse::Closed,
    pub expanded: sagui_core::map::Set<u64>,
    pub detail_heights: sagui_core::map::Map<u64, f64>,
    pub wrapped: sagui_core::map::Map<u64, f64>,
    pub rows: usize,
    pub total: Option<usize>,
    pub status: Status,
    pub has_more: bool,
    pub revision: u64,
    pub header_check: CheckState,
    pub has_footer: bool,
    pub footers: Vec<Total>,
    pub group_footers: Vec<Vec<Total>>,
    /// Width of the built-in text over an empty body.
    pub slot_width: f64,

    pub cursor: Option<At>,
    /// The declared column of the cell cursor.
    pub column: usize,
    pub header_cursor: Option<usize>,
    pub cell_navigation: bool,
    pub row_lines: bool,
    /// `.row_height()`, over the theme's.
    pub row_height: Option<f64>,
    pub hover: Hover,
    /// The line under a press that ended an edit moved: the pointer is still on
    /// it. Where it was on screen, top and bottom, and where it is in the content.
    pub pin: Option<(f64, f64, f64)>,
    /// The row height `lines` was built with, when rows have their own: while it
    /// holds, the application is not asked of every row again.
    pub measured: Option<f64>,
    /// A divider being dragged: column, pointer start, width then, and which
    /// way widens it.
    pub resizing: Option<(usize, f64, f64, f64)>,
    pub pressed_header: Option<usize>,
    /// The pointer is on a divider, or drags one.
    pub on_divider: bool,

    pub bounds: Rect,
    pub header: Rect,
    pub body: Rect,
    /// Height under the body that the horizontal scrollbar takes while there is
    /// one.
    pub bar_room: f64,
    /// Under the rows, for a later page that failed.
    pub strip: Rect,
    pub marks: Rc<std::cell::Cell<Marks>>,
    pub footer: Rect,
    /// A click on a row activates it.
    pub opens: bool,
    /// The width of the frame: 0 without one.
    pub border: f64,
    pub header_style: Option<TextStyle>,
    pub cell_padding: Option<f64>,
    /// `.edge_padding()`, over the frame's.
    pub edge_padding: Option<f64>,
    /// `.corner_radii()`, over the frame's.
    pub corners: Option<RoundedRectRadii>,
    pub tone: Option<super::tone::Tint>,
}

/// A footer text and its measured width.
pub(crate) type Total = Option<(String, f64)>;

impl Core {
    pub fn cursor_is(&self, token: Option<u64>) -> bool {
        matches!(&self.cursor, Some(At::Row { token: at, .. }) if at.is_some() && *at == token)
    }

    pub fn line_count(&self) -> usize {
        match &self.display {
            Some(lines) => lines.len(),
            None => self.rows + usize::from(self.more_line()),
        }
    }

    /// Whether a line stands for rows still to come.
    fn more_line(&self) -> bool {
        self.has_more && self.total.is_none() && self.rows > 0
    }

    pub fn line(&self, index: usize) -> Line {
        match &self.display {
            Some(lines) => lines[index],
            None if index < self.rows => Line::Row(index),
            None => Line::More,
        }
    }

    pub fn line_of_row(&self, row: usize) -> Option<usize> {
        let Some(display) = &self.display else {
            return (row < self.rows).then_some(row);
        };
        // A group header sorts just before the first row of its group.
        let order = |line: &Line| match *line {
            Line::Row(row) => (row, 1),
            Line::Group(group) => (self.groups[group].0, 0),
            Line::More => (usize::MAX, 0),
        };
        display.binary_search_by_key(&(row, 1), order).ok()
    }

    /// The rows of one group.
    pub fn group_rows(&self, group: usize) -> std::ops::Range<usize> {
        let end = self.groups.get(group + 1).map_or(self.rows, |g| g.0);
        self.groups[group].0..end
    }

    pub fn rebuild_display(&mut self) {
        self.measured = None;
        if self.groups.is_empty() {
            self.display = None;
            return;
        }
        let mut display = Vec::new();
        for group in 0..self.groups.len() {
            display.push(Line::Group(group));
            if !self.collapsed.contains(&self.groups[group].1) {
                display.extend(self.group_rows(group).map(Line::Row));
            }
        }
        self.display = Some(display);
    }

    pub fn toggle_group(&mut self, group: usize) {
        let name = self.groups[group].1.clone();
        self.collapsed.toggle(&name);
        self.rebuild_display();
    }

    pub fn height_of_content(&self) -> f64 {
        self.lines.total()
    }

    /// Inside the frame: what the fills of rows and headers reach.
    pub fn edge(&self) -> Rect {
        self.bounds.inset(-self.border)
    }

    /// `rect` with the padding left and right of the columns, where it reaches it.
    #[inline(never)]
    pub fn to_edges(&self, rect: Rect) -> Rect {
        let edge = self.edge();
        let x0 = if rect.x0 <= self.body.x0 {
            edge.x0
        } else {
            rect.x0
        };
        let x1 = if rect.x1 >= self.body.x1 {
            edge.x1
        } else {
            rect.x1
        };
        Rect::new(x0, rect.y0, x1, rect.y1)
    }

    /// Which corners of the table `rect` lies in, from the top left clockwise, and
    /// their radius.
    fn round_corners(&self, rect: Rect) -> ([bool; 4], f64) {
        let edge = self.edge();
        let radii = self.corners.unwrap_or_else(|| {
            RoundedRectRadii::from_single_radius(if self.border > 0. {
                self.look.corner
            } else {
                0.
            })
        });
        let (left, right) = (rect.x0 < edge.x0 + 0.5, rect.x1 > edge.x1 - 0.5);
        let (top, bottom) = (rect.y0 < edge.y0 + 0.5, rect.y1 > edge.y1 - 0.5);
        let corners = [
            (left && top, radii.top_left),
            (right && top, radii.top_right),
            (right && bottom, radii.bottom_right),
            (left && bottom, radii.bottom_left),
        ]
        .map(|(there, radius)| if there { radius } else { 0. });
        let radius = corners.into_iter().fold(0., f64::max);
        (corners.map(|corner| corner > 0.), radius)
    }

    /// Fills all of a row or header, square but in the corners of the table.
    #[inline(never)]
    pub fn fill(&self, cx: &mut PaintCx<'_>, rect: Rect, color: Color) {
        let rect = rect.intersect(self.edge());
        let ([tl, tr, br, bl], radius) = self.round_corners(rect);
        if radius <= 0. {
            cx.fill_rect(rect, color);
            return;
        }
        // Renderers know one radius for all corners: the square ones are cut off.
        let past = |round: bool| if round { 0. } else { radius };
        let whole = Rect::new(
            rect.x0 - past(tl || bl),
            rect.y0 - past(tl || tr),
            rect.x1 + past(tr || br),
            rect.y1 + past(bl || br),
        );
        cx.with_clip(rect, |cx| {
            cx.fill_rounded_rect(RoundedRect::from_rect(whole, radius), color);
        });
    }

    /// The keyboard's ring inside a row, cell or header.
    #[inline(never)]
    pub fn ring(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let theme = cx.theme();
        let (color, width) = (theme.colors.focus_ring, f64::from(theme.button.focus_width));
        let (_, radius) = self.round_corners(rect);
        let shape = RoundedRect::from_rect(rect.inset(-width * 0.5), radius);
        cx.stroke_rounded_rect(shape, color, width);
    }

    /// The body with the horizontal scrollbar's strip, which is its track.
    pub fn with_bar(&self) -> Rect {
        let body = self.body;
        Rect::new(body.x0, body.y0, body.x1, body.y1 + self.bar_room)
    }

    pub fn max_offset(&self) -> Point {
        let y = self.height_of_content() - self.body.height();
        // Less than the scroll bar shows is rounding, and must not take the wheel.
        Point::new(self.columns.max_scroll(), if y > 0.5 { y } else { 0. })
    }

    pub fn clamp(&self, offset: Point) -> Point {
        let max = self.max_offset();
        Point::new(offset.x.clamp(0., max.x), offset.y.clamp(0., max.y))
    }

    /// Rows that fit the body, for page keys.
    pub fn page(&self) -> usize {
        (self.body.height() / self.look.row).floor().max(1.) as usize
    }

    pub fn ensure_line(&mut self, line: usize) {
        let (top, height) = (self.lines.top(line), self.lines.height(line));
        let visible = self.body.height();
        self.scroll.y = self
            .scroll
            .y
            .min(top)
            .max(top + height.min(visible) - visible);
        self.scroll = self.clamp(self.scroll);
        // Following stops if that left the end.
        let max = self.max_offset();
        self.link.moved(self.scroll, max);
    }

    pub fn ensure_column(&mut self, column: usize) {
        self.scroll.x = self.columns.reveal(column, self.scroll.x);
    }

    /// The left and right edge of a placed column, in window coordinates.
    pub fn span(&self, column: usize) -> Option<(f64, f64)> {
        let placed = self.columns.find(column)?;
        let (x0, x1) = self.columns.span(placed, self.scroll.x);
        Some((self.body.x0 + x0, self.body.x0 + x1))
    }

    /// What a column shows through, in window coordinates.
    pub fn zone(&self, column: usize) -> (f64, f64) {
        let zone = self
            .columns
            .find(column)
            .map_or(Zone::Center, |placed| placed.zone);
        let (x0, x1) = self.columns.zone_span(zone);
        (self.body.x0 + x0, self.body.x0 + x1)
    }

    pub fn line_top(&self, line: usize) -> f64 {
        self.body.y0 + self.lines.top(line) - self.scroll.y
    }

    /// Where a point of the body is in the content.
    pub fn content_y(&self, position: Point) -> f64 {
        match self.pin {
            Some((top, bottom, at)) if position.y >= top && position.y < bottom => {
                at + position.y - top
            }
            _ => position.y - self.body.y0 + self.scroll.y,
        }
    }

    /// Moves the hover, redrawing only where it was and where it is.
    pub fn set_hover(&mut self, cx: &mut Cx<'_>, hover: Hover) {
        if self.hover == hover {
            return;
        }
        for hover in [self.hover, hover] {
            match hover {
                Hover::None => {}
                Hover::Line(line) => {
                    let (y, height) = (self.line_top(line), self.lines.height(line));
                    let edge = self.edge();
                    cx.request_paint_in(Rect::new(edge.x0, y, edge.x1, y + height));
                }
                Hover::Header(_) => cx.request_paint_in(self.to_edges(self.header)),
            }
        }
        self.hover = hover;
    }

    pub fn line_at(&self, position: Point) -> Option<usize> {
        if !self.to_edges(self.body).contains(position) {
            return None;
        }
        let y = self.content_y(position);
        (y < self.lines.total() && self.line_count() > 0).then(|| self.lines.at(y))
    }

    pub fn column_at(&self, position: Point) -> Option<usize> {
        // The padding at an edge belongs to the column beside it.
        let x = position.x - self.body.x0;
        self.columns
            .at(x.min(self.body.width() - 0.01).max(0.), self.scroll.x)
            .map(|placed| placed.column)
    }

    /// The first column that shows data, for the name of a row and the start of
    /// the cell cursor.
    pub fn first_data_column(&self) -> Option<usize> {
        self.shown
            .iter()
            .copied()
            .find(|&c| self.specs[c].kind == Kind::Data)
    }

    pub fn sorted(&self, column: usize) -> Option<(usize, bool)> {
        self.saved
            .sort
            .iter()
            .position(|sort| sort.column == self.ids[column])
            .map(|at| (at, self.saved.sort[at].descending))
    }

    /// Orders and filters the declared columns as saved.
    pub fn arrange_order(&mut self) {
        let mut order: Vec<usize> = self
            .saved
            .order
            .iter()
            .filter_map(|id| self.ids.iter().position(|i| i == id))
            .collect();
        for column in 0..self.specs.len() {
            if !order.contains(&column) {
                // After the column declared before it.
                let at = (0..column)
                    .rev()
                    .find_map(|before| order.iter().position(|&c| c == before))
                    .map_or(0, |at| at + 1);
                order.insert(at, column);
            }
        }
        let hidden = self.saved.hidden.as_deref().unwrap_or_default();
        order.retain(|&c| !hidden.contains(&self.ids[c]) && !self.narrow.contains(&c));
        let zone = |c: usize| match self.specs[c].pin {
            Some(Side::Left) => 0u8,
            Some(Side::Right) => 2u8,
            _ => 1u8,
        };
        let mut shown = Vec::with_capacity(order.len());
        for z in 0..3u8 {
            shown.extend(order.iter().copied().filter(|&c| zone(c) == z));
        }
        self.shown = shown;
    }

    /// The limits of a column's width.
    pub fn limits(&self, column: usize) -> (f64, f64) {
        let spec = &self.specs[column];
        if spec.kind != Kind::Data {
            let own = self.look.check + 2. * self.look.pad;
            return (own, own);
        }
        let min = spec.min.unwrap_or(match spec.width {
            Width::Flex(_) => self.look.row * 2.5,
            _ => self.look.row.min(self.look.check + 2. * self.look.pad),
        });
        (min, spec.max.unwrap_or(f64::INFINITY).max(min))
    }

    fn wishes(&self) -> Vec<Wish> {
        self.shown
            .iter()
            .map(|&column| {
                let spec = &self.specs[column];
                let (min, max) = self.limits(column);
                let saved = self
                    .saved
                    .widths
                    .iter()
                    .find(|(id, _)| *id == self.ids[column])
                    .map(|(_, width)| *width);
                let (flex, width) = match (spec.kind, saved, spec.width) {
                    (Kind::Check | Kind::Expander, ..) => {
                        (None, self.look.check + 2. * self.look.pad)
                    }
                    (_, Some(width), _) => (None, width),
                    (_, None, Width::Fixed(width)) => (None, width),
                    (_, None, Width::Auto) => {
                        (None, self.auto[column].unwrap_or(self.look.row * 3.))
                    }
                    (_, None, Width::Flex(weight)) => (Some(weight), 0.),
                };
                Wish {
                    column,
                    zone: match spec.pin {
                        Some(Side::Left) => Zone::Left,
                        Some(Side::Right) => Zone::Right,
                        _ => Zone::Center,
                    },
                    flex,
                    width,
                    min,
                    max,
                }
            })
            .collect()
    }

    pub fn solve_columns(&mut self) {
        self.body.y1 += std::mem::take(&mut self.bar_room);
        self.fit_columns();
        if self.columns.max_scroll() > 0.5 {
            // The rows end where the scrollbar begins.
            self.bar_room = self.look.bar.min(self.body.height().max(0.));
            self.body.y1 -= self.bar_room;
            self.fit_columns();
        }
    }

    fn fit_columns(&mut self) {
        // Keeps the text of the last column clear of the scrollbar.
        let bar = if self.height_of_content() > self.body.height() {
            self.look.pad
        } else {
            0.
        };
        let width = (self.body.width() - bar).max(0.);
        self.columns = Columns::solve(&self.wishes(), width, self.look.row * 3.);
    }

    /// What is shown instead of rows.
    pub fn slot(&self) -> Option<SlotState> {
        if self.rows > 0 {
            return None;
        }
        Some(match &self.status {
            Status::Loading | Status::LoadingMore => SlotState::Loading,
            Status::Failed(message) => SlotState::Failed(message.clone()),
            Status::Idle | Status::Ready => SlotState::Empty,
        })
    }

    pub fn failure(&self) -> Option<String> {
        match &self.status {
            Status::Failed(message) if message.is_empty() => Some(self.words.failed.clone()),
            Status::Failed(message) => Some(message.clone()),
            _ => None,
        }
    }
}

/// Behaviour that a table only has when asked for, so that applications that do
/// not ask for it do not link it.
pub(crate) trait Plugin {
    /// Runs before the table reads the source, tracked.
    fn sync(&mut self, _table: &mut Inner) {}
    /// `Some` ends the handling of the event.
    fn event(
        &mut self,
        _table: &mut Inner,
        _cx: &mut Cx<'_>,
        _event: &Event,
        _state: NodeFlags,
    ) -> Option<Propagation> {
        None
    }
    /// Starts editing a cell. `false` if this plugin does not edit it.
    fn begin(&mut self, _table: &mut Inner, _cx: &mut Cx<'_>, _row: usize, _column: usize) -> bool {
        false
    }
    /// Runs before the table is laid out `width` wide.
    fn fit(&mut self, _table: &mut Inner, _width: f64) {}
    fn arrange(&mut self, _table: &mut Inner, _cx: &mut TreeLayoutCx<'_>) {}
    fn paint(&self, _table: &Inner, _cx: &mut PaintCx<'_>) {}
    #[cfg(feature = "a11y")]
    fn semantics(&self, _table: &Inner, _nodes: &mut Vec<sagui_core::tree::SemanticChild>) {}
    /// The cell a view this plugin mounted is in.
    #[cfg(feature = "a11y")]
    fn cell_of(&self, _node: NodeId) -> Option<(u64, usize)> {
        None
    }
    fn has_pending(&self) -> bool {
        false
    }
    /// A press the plugin kept and now gives to the rows.
    fn replay(&mut self) -> Option<Event> {
        None
    }
    fn localize(&mut self, _localization: &Localization) {}
    /// The height the table asks for, if this plugin decides it.
    fn height(&self, _table: &Inner, _theme: &Theme) -> Option<f64> {
        None
    }
    /// The cursor over what the pointer is on.
    fn cursor(&self) -> Option<CursorType> {
        None
    }
    fn pending(&mut self, _table: &mut Inner, _cx: &mut Cx<'_>) {}
}

pub(crate) struct Inner {
    pub core: Core,
    /// Written to wake `update_reactive` from a layout or a timer.
    pub waker: RwSignal<u64>,
    pub model: Box<dyn Model>,
    pub mounted: sagui_core::map::Map<(u64, usize), Mounted>,
    /// Cells kept mounted off screen after the data moved their rows.
    retained: sagui_core::map::Set<(u64, usize)>,
    /// Children and their clips, in the order given to the tree.
    pub children: Vec<(NodeId, Rect)>,
    fitted: sagui_core::map::Map<(u64, usize), Rc<Fitted>>,
    pub headings: Vec<Fitted>,
    pub frame: Vec<Shown>,
    text_probe: Size,
    /// Rows the view is held by, with where each started.
    anchor: Vec<(u64, f64)>,
    reanchor: bool,
    pub slots: Slots,
    /// Set by a search, to mark what it found.
    pub highlight: Option<Highlight>,
    slot_view: Option<(SlotState, NodeId)>,
    pub vbar: Scrollbar,
    pub hbar: Scrollbar,
    /// The height of the view standing for the state, 0 without one.
    pub slot_height: f64,
}

pub(crate) struct TableWidget {
    pub inner: Inner,
    pub plugins: Vec<Box<dyn Plugin>>,
    pub(crate) clicks: crate::clicks::Clicks,
}

impl Inner {
    pub fn new(core: Core, model: Box<dyn Model>, slots: Slots, waker: RwSignal<u64>) -> Self {
        Self {
            core,
            waker,
            model,
            mounted: sagui_core::map::Map::default(),
            retained: Default::default(),
            children: Vec::new(),
            fitted: sagui_core::map::Map::default(),
            headings: Vec::new(),
            frame: Vec::new(),
            text_probe: Size::ZERO,
            anchor: Vec::new(),
            reanchor: false,
            slots,
            highlight: None,
            slot_view: None,
            vbar: Scrollbar::default(),
            hbar: Scrollbar::horizontal(),
            slot_height: 0.,
        }
    }

    /// Reads the source and the saved layout, tracked.
    pub fn sync(&mut self) {
        let core = &mut self.core;
        let saved = core.state.saved.with(|saved| saved.0.clone());
        if saved.retries != core.saved.retries {
            self.model.retry();
        }
        let resorted = saved.sort != core.saved.sort;
        core.saved = saved;
        if resorted {
            apply_sort(core, &mut *self.model);
            core.scroll.y = 0.;
            core.hover = Hover::None;
            self.anchor.clear();
            self.retained.clear();
        }
        core.arrange_order();
        let synced = self.model.sync();
        let changed = synced.revision != core.revision;
        core.revision = synced.revision;
        core.rows = synced.rows;
        core.total = synced.total;
        core.status = synced.status;
        core.has_more = synced.has_more;
        for token in synced.removed {
            core.expanded.remove(&token);
            core.detail_heights.remove(&token);
            core.wrapped.remove(&token);
        }
        if changed {
            self.reanchor = !resorted;
            if synced.updated {
                for cell in self.mounted.values() {
                    (cell.touch)();
                }
            }
        }
        core.groups = self.model.groups();
        core.rebuild_display();
        core.header_check = if core.specs.iter().any(|s| s.kind == Kind::Check) {
            self.model.header_check()
        } else {
            CheckState::Unchecked
        };
        for (title, spec) in core.titles.iter_mut().zip(&core.specs) {
            *title = spec.title.eval();
        }
        // A formatter may read signals. Reading one row subscribes to them.
        if core.rows > 0 {
            for &column in &core.shown {
                let _ = self.model.cell(0, column);
            }
        }
        core.footers.clear();
        core.group_footers.clear();
        if core.has_footer {
            for column in 0..core.specs.len() {
                let text = self.model.footer(column, None);
                core.footers.push(text.map(|t| (t, 0.)));
            }
            for group in 0..core.groups.len() {
                let rows = core.group_rows(group);
                let texts = (0..core.specs.len())
                    .map(|column| {
                        let text = self.model.footer(column, Some(rows.clone()));
                        text.map(|t| (t, 0.))
                    })
                    .collect();
                core.group_footers.push(texts);
            }
        }
    }

    /// Makes the table read everything again.
    pub fn wake(&self) {
        self.waker.update(|n| *n += 1);
    }

    pub fn row_token_line(&self, token: u64) -> Option<usize> {
        self.core.line_of_row(self.model.row_of(token)?)
    }

    /// The row of the keyboard cursor, followed by token when the rows moved.
    pub fn cursor_row(&self) -> Option<usize> {
        match self.core.cursor.as_ref()? {
            At::Row { row, token } => match token {
                Some(token) => self.model.row_of(*token),
                None => (*row < self.core.rows).then_some(*row),
            },
            At::Group(_) => None,
        }
    }

    pub fn cursor_line(&self) -> Option<usize> {
        match self.core.cursor.as_ref()? {
            At::Row { .. } => self.core.line_of_row(self.cursor_row()?),
            At::Group(name) => (0..self.core.line_count()).find(|&line| {
                matches!(self.core.line(line), Line::Group(g) if self.core.groups[g].1 == *name)
            }),
        }
    }

    pub fn set_cursor_row(&mut self, row: usize) {
        self.core.cursor = Some(At::Row {
            row,
            token: self.model.token(row),
        });
        self.core.header_cursor = None;
    }

    pub fn scroll_by_user(&mut self, next: Point) -> bool {
        let next = self.core.clamp(next);
        if next == self.core.scroll {
            return false;
        }
        self.core.scroll = next;
        self.core.hover = Hover::None;
        self.retained.clear();
        let max = self.core.max_offset();
        self.core.link.user_scrolled(next, max);
        true
    }

    fn rebuild_lines(&mut self) {
        let core = &mut self.core;
        let count = core.line_count();
        let base = core.look.row;
        if !self.model.has_row_heights() {
            core.lines = Lines::uniform(count, base);
        } else if core.measured == Some(base) {
            // What wraps and what is open is added again below.
            core.lines.grow(Vec::new());
        } else {
            core.lines = Lines::each((0..count).map(|line| match core.line(line) {
                Line::Row(row) => self.model.row_height(row).unwrap_or(base).max(1.),
                _ => base,
            }));
            core.measured = Some(base);
        }
        let mut extra: sagui_core::map::Map<usize, f64> = sagui_core::map::Map::default();
        for (&token, &height) in &core.wrapped {
            if let Some(row) = self.model.row_of(token)
                && let Some(line) = core.line_of_row(row)
            {
                *extra.or_default(line) += (height - core.lines.height(line)).max(0.);
            }
        }
        for &token in &core.expanded {
            if let Some(&height) = core.detail_heights.get(&token)
                && let Some(row) = self.model.row_of(token)
                && let Some(line) = core.line_of_row(row)
            {
                *extra.or_default(line) += height;
            }
        }
        core.lines.grow(extra.into_iter().collect());
    }

    /// Keeps the first row on screen where it is when rows above it changed,
    /// or the next one that is left.
    fn keep_position(&mut self) {
        if !std::mem::take(&mut self.reanchor) || self.core.scroll.y <= 0. {
            return;
        }
        let found = self.anchor.iter().find_map(|&(token, start)| {
            let top = self.core.lines.top(self.row_token_line(token)?);
            Some((token, start, top))
        });
        if let Some((token, start, top)) = found {
            self.core.scroll.y += top - start;
            // A second round only adds what changed since.
            self.anchor = vec![(token, top)];
        }
    }

    fn save_position(&mut self) {
        let lines = &self.core.lines;
        let start = lines.at(self.core.scroll.y);
        self.anchor = self
            .frame
            .iter()
            .filter(|shown| shown.line >= start)
            .filter_map(|shown| Some((shown.token?, lines.top(shown.line))))
            .collect();
        // Some far below, should all of those be removed.
        let mut ahead = self.frame.len().max(1);
        let count = self.core.line_count();
        let mut far = Vec::new();
        while start + ahead < count {
            far.push(start + ahead);
            ahead *= 2;
        }
        // And the last one, which outlives anything dropped from the front.
        if count > start + self.frame.len() {
            far.push(count - 1);
        }
        for line in far {
            if let Line::Row(row) = self.core.line(line)
                && let Some(token) = self.model.token(row)
            {
                self.anchor.push((token, self.core.lines.top(line)));
            }
        }
    }

    fn areas(&mut self, bounds: Rect, slot_height: f64) {
        let core = &mut self.core;
        let inner = bounds.inset(-core.border);
        // Without a frame the rows go to the edges of what is around.
        let inset = match core.edge_padding {
            Some(padding) => padding,
            None if core.border > 0. => core.look.inset,
            None => 0.,
        };
        let inset = inset.min(inner.width() / 2.);
        let top = (inner.y0 + core.look.header).min(inner.y1);
        // Totals of no rows are only an empty strip.
        let footer = if core.has_footer && core.rows > 0 {
            (inner.y1 - core.look.row).max(top)
        } else {
            inner.y1
        };
        let strip = if core.rows > 0 && slot_height > 0. {
            (footer - slot_height - 2. * core.look.pad).max(top)
        } else {
            footer
        };
        core.bounds = bounds;
        core.header = Rect::new(inner.x0 + inset, inner.y0, inner.x1 - inset, top);
        core.body = Rect::new(inner.x0 + inset, top, inner.x1 - inset, strip);
        core.bar_room = 0.;
        core.strip = Rect::new(inner.x0 + inset, strip, inner.x1 - inset, footer);
        core.footer = Rect::new(inner.x0 + inset, footer, inner.x1 - inset, inner.y1);
    }

    /// Shortens or wraps `text` for a column, reusing the last result.
    #[allow(clippy::too_many_arguments)]
    fn fit(
        cx: &TreeLayoutCx<'_>,
        previous: Option<Rc<Fitted>>,
        full: String,
        avail: f64,
        size: f64,
        font: &FontSpec,
        wrap: bool,
        cut_as: Option<(TextTrimming, Cutter)>,
    ) -> Rc<Fitted> {
        if let Some(fitted) = previous
            && fitted.avail == avail
            && fitted.full == full
        {
            return fitted;
        }
        let measure = |s: &str| cx.measure_text_styled(s, size, font).width;
        let mut lines = Vec::new();
        let mut cut = false;
        if wrap {
            for part in full.split('\n') {
                let joined = crate::rich_text::collapsed(part);
                let ranges = sagui_core::line_break::wrap(&joined, true, &|s| measure(s) <= avail);
                lines.extend(ranges.into_iter().map(|r| joined[r].to_string()));
            }
        } else {
            lines.push(full.replace('\n', " "));
        }
        let lines = lines
            .into_iter()
            .map(|line| {
                let shown = match cut_as {
                    Some((trimming, shorten)) => shorten(&line, avail, trimming, &measure),
                    None => crate::rich_text::trim_line(
                        &line,
                        avail,
                        TextTrimming::CharacterEllipsis,
                        &measure,
                    ),
                };
                let width = measure(&shown);
                // Also what is only clipped, for the tip.
                cut |= shown != line || cut_as.is_some() && width > avail + 0.5;
                (shown, width)
            })
            .collect();
        Rc::new(Fitted {
            full,
            avail,
            lines,
            cut,
        })
    }

    /// The width a column's header and first rows need.
    fn content_width(&self, cx: &mut TreeLayoutCx<'_>, column: usize) -> f64 {
        let look = self.core.look;
        // Titles are drawn in semibold, which can be much wider.
        let title = cx.measure_text_styled(
            &self.core.titles[column],
            look.heading,
            &look.heading_face(),
        );
        // Room for the sort chevron.
        let mut width = title.width + look.icon;
        let first = self.frame.first().map_or(0, |s| s.row.unwrap_or(0));
        for row in first..self.core.rows.min(first + self.core.page() + 1) {
            if let Some(cell) = self
                .model
                .token(row)
                .and_then(|token| self.mounted.get(&(token, column)))
            {
                let loose = BoxConstraints::loose(Size::new(f64::INFINITY, look.row));
                width = width.max(cx.measure_child(cell.node, loose).width);
            } else if let Some(text) = self.model.cell(row, column) {
                let font = &self.core.specs[column].font;
                width = width.max(cx.measure_text_styled(&text, look.font, font).width);
            }
        }
        (width + 2. * look.pad).ceil()
    }

    fn measure_columns(&mut self, cx: &mut TreeLayoutCx<'_>) -> bool {
        let mut changed = false;
        for i in 0..self.core.shown.len() {
            let column = self.core.shown[i];
            if self.core.specs[column].width == Width::Auto
                && self.core.auto[column].is_none()
                && self.core.rows > 0
            {
                self.core.auto[column] = Some(self.content_width(cx, column));
                changed = true;
            }
        }
        if let Some(column) = self.core.fit.take() {
            let (min, max) = self.core.limits(column);
            let width = self.content_width(cx, column).min(max).max(min);
            self.core.state.set_width(&self.core.ids[column], width);
            cx.request_second_pass();
        }
        changed
    }

    /// Builds what is on screen. Returns whether a measured height or width
    /// changed, which needs another round.
    fn realize(&mut self, cx: &mut TreeLayoutCx<'_>) -> bool {
        let look = self.core.look;
        let body = self.core.body;
        let mut previous = std::mem::take(&mut self.mounted);
        let mut old_text = std::mem::take(&mut self.fitted);
        self.frame.clear();
        self.children.clear();
        let mut changed = false;
        let count = self.core.line_count();
        let first = if count == 0 {
            0
        } else {
            self.core.lines.at(self.core.scroll.y)
        };
        // Columns on screen. The rest are neither built nor read.
        let visible: Vec<usize> = self
            .core
            .shown
            .iter()
            .copied()
            .filter(|&column| {
                let (Some((x0, x1)), (z0, z1)) = (self.core.span(column), self.core.zone(column))
                else {
                    return false;
                };
                x1 > z0 && x0 < z1
            })
            .collect();
        for line in first..count {
            let y0 = self.core.line_top(line);
            if y0 >= body.y1 {
                break;
            }
            let bottom = y0 + self.core.lines.height(line);
            let row = match self.core.line(line) {
                Line::Row(row) => Some(row),
                _ => None,
            };
            let token = row.and_then(|row| self.model.token(row));
            let detail = token
                .filter(|t| self.core.expanded.contains(t))
                .and_then(|t| self.core.detail_heights.get(&t))
                .copied()
                .unwrap_or(0.);
            let mut shown = Shown {
                line,
                row,
                token,
                y0,
                y1: bottom - detail,
                bottom,
                cells: Vec::new(),
            };
            if let (Some(row), Some(token)) = (row, token) {
                let mut wrapped = 0f64;
                for &column in &visible {
                    let spec = &self.core.specs[column];
                    if spec.kind != Kind::Data {
                        continue;
                    }
                    let (x0, x1) = self.core.span(column).unwrap_or_default();
                    let avail = (x1 - x0 - 2. * look.pad).max(0.);
                    let cell = match previous.remove(&(token, column)) {
                        Some(cell) => Some(cell),
                        None => self.model.mount_cell(cx, row, column),
                    };
                    if let Some(cell) = cell {
                        let zone = self.core.zone(column);
                        let clip =
                            Rect::new(x0.max(zone.0), y0, x1.min(zone.1), shown.y1).intersect(body);
                        let height = place(cx, cell.node, spec, &look, x0, x1, y0, shown.y1);
                        if spec.wrap {
                            wrapped = wrapped.max(height.ceil() + 2.);
                        }
                        self.children.push((cell.node, positive(clip)));
                        self.mounted.insert((token, column), cell);
                    } else if let Some(text) = self.model.cell(row, column) {
                        let fitted = Self::fit(
                            cx,
                            old_text.remove(&(token, column)),
                            text,
                            avail,
                            look.font,
                            &spec.font,
                            spec.wrap,
                            spec.cut,
                        );
                        if spec.wrap {
                            let extra = (look.row - look.line).max(0.);
                            wrapped = wrapped.max(fitted.lines.len() as f64 * look.line + extra);
                        }
                        self.fitted.insert((token, column), fitted.clone());
                        shown.cells.push((column, fitted));
                    }
                }
                let taller = wrapped > look.row;
                if taller && self.core.wrapped.get(&token) != Some(&wrapped) {
                    self.core.wrapped.insert(token, wrapped);
                    changed = true;
                } else if !taller && self.core.wrapped.remove(&token).is_some() {
                    changed = true;
                }
                if self.core.expanded.contains(&token) {
                    let cell = match previous.remove(&(token, DETAIL)) {
                        Some(cell) => Some(cell),
                        None => self.model.mount_detail(cx, row),
                    };
                    if let Some(cell) = cell {
                        let width = (body.width() - 2. * look.pad).max(0.);
                        let loose = BoxConstraints::loose(Size::new(width, f64::INFINITY));
                        let height = cx.measure_child(cell.node, loose).height + 2. * look.pad;
                        if self.core.detail_heights.get(&token) != Some(&height) {
                            self.core.detail_heights.insert(token, height);
                            changed = true;
                        }
                        let top = shown.y1 + look.pad;
                        cx.arrange_child(
                            cell.node,
                            Rect::new(
                                body.x0 + look.pad,
                                top,
                                body.x1 - look.pad,
                                top + height - 2. * look.pad,
                            ),
                        );
                        self.children.push((
                            cell.node,
                            positive(body.intersect(cx_rect(body, shown.y1, bottom))),
                        ));
                        self.mounted.insert((token, DETAIL), cell);
                    }
                }
            }
            self.frame.push(shown);
        }
        self.keep_offscreen(cx, previous);
        changed
    }

    /// Cells whose rows the data moved out of view stay, so an input being
    /// typed in does not vanish when its value changes the order. Scrolling
    /// drops them.
    fn keep_offscreen(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        previous: sagui_core::map::Map<(u64, usize), Mounted>,
    ) {
        let limit = 2 * (self.frame.len() + 1) * self.core.shown.len().max(1);
        let mut kept = sagui_core::map::Set::default();
        for (key, cell) in previous {
            let (token, column) = key;
            let stays = (self.reanchor || self.retained.contains(&key))
                && column != DETAIL
                && kept.len() < limit
                && self.core.shown.contains(&column);
            let Some(line) = stays.then(|| self.row_token_line(token)).flatten() else {
                continue;
            };
            let y0 = self.core.line_top(line);
            let (x0, x1) = self.core.span(column).unwrap_or_default();
            let y1 = y0 + self.core.look.row;
            place(
                cx,
                cell.node,
                &self.core.specs[column],
                &self.core.look,
                x0,
                x1,
                y0,
                y1,
            );
            let clip = Rect::new(x0, y0, x1, y1).intersect(self.core.body);
            self.children.push((cell.node, positive(clip)));
            kept.insert(key);
            self.mounted.insert(key, cell);
        }
        self.retained = kept;
    }

    /// Mounts and measures the view that stands for the state, if there is one.
    fn prepare_slot(&mut self, cx: &mut TreeLayoutCx<'_>, bounds: Rect) -> Option<(NodeId, Size)> {
        // Rows that are there stay; a later page that failed goes under them.
        let state = self.core.slot().or_else(|| {
            matches!(self.core.status, Status::Failed(_))
                .then(|| SlotState::Failed(self.core.failure().unwrap_or_default()))
        });
        let previous = self.slot_view.take();
        let state = state?;
        let node = match previous {
            Some((old, node)) if old == state => Some(node),
            _ => match &state {
                SlotState::Empty => self.slots.empty.as_ref().map(|view| {
                    let view = view.clone();
                    cx.mount_child(|| view())
                }),
                SlotState::Loading => self.slots.loading.as_ref().map(|view| {
                    let view = view.clone();
                    cx.mount_child(|| view())
                }),
                SlotState::Failed(_) => {
                    let view = self.slots.failed.clone();
                    let message = self.core.failure().unwrap_or_default();
                    let table = self.core.state;
                    let retry: Rc<dyn Fn()> = Rc::new(move || table.retry());
                    Some(match view {
                        Some(view) => cx.mount_child(|| view(message, retry)),
                        None => crate::status::mount_default_failed(cx, message, retry),
                    })
                }
            },
        }?;
        let size = cx.measure_child(node, BoxConstraints::loose(bounds.size()));
        self.slot_view = Some((state, node));
        Some((node, size))
    }

    fn arrange_slot(&mut self, cx: &mut TreeLayoutCx<'_>, slot: Option<(NodeId, Size)>) {
        let Some((node, size)) = slot else {
            return;
        };
        // In the body, or in the strip below the rows.
        let area = if self.core.rows == 0 {
            self.core.body
        } else {
            self.core.strip
        };
        let origin = Point::new(
            area.center().x - size.width / 2.,
            area.center().y - size.height / 2.,
        );
        cx.arrange_child(node, Rect::from_origin_size(origin, size));
        self.children.push((node, area));
    }

    /// Whether the built-in text for an empty body is drawn.
    pub fn slot_text(&self) -> Option<(SlotState, String)> {
        if self.slot_view.is_some() {
            return None;
        }
        let state = self.core.slot()?;
        let text = match &state {
            SlotState::Empty => self.core.words.empty.clone(),
            SlotState::Loading => self.core.words.loading.clone(),
            SlotState::Failed(_) => return None,
        };
        Some((state, text))
    }

    fn headings(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let look = self.core.look;
        self.headings = (0..self.core.specs.len())
            .map(|column| {
                let width = self.core.columns.find(column).map_or(0., |p| p.width);
                let icon = if self.core.sorted(column).is_some() {
                    look.icon
                } else {
                    0.
                };
                let avail = (width - 2. * look.pad - icon).max(0.);
                let fitted = Self::fit(
                    cx,
                    None,
                    self.core.titles[column].clone(),
                    avail,
                    look.heading,
                    &look.heading_face(),
                    false,
                    None,
                );
                Rc::into_inner(fitted).expect("not shared yet")
            })
            .collect();
    }

    /// Measures the texts painted outside the cells.
    fn measure_extras(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let core = &mut self.core;
        let totals = std::iter::once(&mut core.footers).chain(core.group_footers.iter_mut());
        for totals in totals {
            for (total, spec) in totals.iter_mut().zip(&core.specs) {
                if let Some((text, width)) = total {
                    let font = total_font(&spec.font);
                    *width = cx.measure_text_styled(text, core.look.font, &font).width;
                }
            }
        }
        let message = self.slot_text().map(|(_, text)| text);
        self.core.slot_width =
            message.map_or(0., |t| cx.measure_text(&t, self.core.look.font).width);
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, bounds: Rect) {
        self.core.look = Look::of(cx.theme(), self.core.header_style, self.core.cell_padding);
        if let Some(row) = self.core.row_height {
            self.core.look.row = row;
        }
        let probe = cx.measure_text("Ag...", self.core.look.font);
        if probe != self.text_probe {
            self.text_probe = probe;
            self.fitted.clear();
            self.core.auto.iter_mut().for_each(|w| *w = None);
        }
        self.core.look.text = probe.height;
        let slot = self.prepare_slot(cx, bounds);
        self.slot_height = slot.map_or(0., |(_, size)| size.height);
        self.areas(bounds, self.slot_height);
        let before = self.core.scroll;
        let restored = self.core.link.restore(&mut self.core.scroll);
        let reanchor = self.reanchor;
        // A second round places what the first one measured.
        for round in 0..3 {
            self.core.solve_columns();
            self.rebuild_lines();
            // The lines may have brought or removed the scrollbar.
            let width = self.core.columns.viewport;
            self.core.solve_columns();
            if width != self.core.columns.viewport {
                self.rebuild_lines();
            }
            if round == 0 {
                self.keep_position();
            }
            self.core.scroll = self.core.clamp(self.core.scroll);
            if round == 0 && !restored {
                self.scroll_to_request(cx);
            }
            if self.core.link.following() {
                self.core.scroll.y = self.core.max_offset().y;
            }
            self.reanchor = reanchor;
            let mut changed = self.realize(cx);
            self.reanchor = false;
            changed |= self.measure_columns(cx);
            if !changed {
                break;
            }
            self.reanchor = reanchor;
            self.keep_position();
        }
        if restored && self.core.rows == 0 && self.core.status == Status::Loading {
            // Nothing to restore against yet.
            self.core.link.restore_again();
        } else if restored {
            self.scroll_to_request(cx);
        }
        self.save_position();
        self.headings(cx);
        self.arrange_slot(cx, slot);
        self.measure_extras(cx);
        self.want_rows();
        let max = self.core.max_offset();
        if !restored || self.core.rows > 0 {
            self.core.link.publish(self.core.scroll, max);
            self.core.link.publish_viewport(self.core.body.size());
        }
        if before != self.core.scroll {
            cx.request_paint();
        }
    }

    /// Carries out a waiting request of the scroll handle.
    fn scroll_to_request(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let (offset, max) = (self.core.scroll, self.core.max_offset());
        let mut link = std::mem::take(&mut self.core.link);
        let next = link.requested(offset, max, |reveal| match reveal {
            Reveal::View(node) => cx
                .descendant_bounds(node)
                .map(|target| reveal_offset(offset, self.core.body, target)),
            Reveal::Key(key) => {
                let line = self.core.line_of_row(self.model.find_key(key)?)?;
                Some(Point::new(offset.x, self.core.lines.top(line)))
            }
        });
        self.core.link = link;
        if let Some(next) = next {
            self.core.scroll = self.core.clamp(next);
            self.anchor.clear();
            self.retained.clear();
        }
    }

    /// Asks a remote source for the rows on screen.
    fn want_rows(&mut self) {
        let mut rows = self.frame.iter().filter_map(|s| s.row);
        if self.core.total.is_some() {
            if let (Some(first), Some(last)) = (rows.clone().next(), rows.next_back()) {
                self.model.ensure_range(first..last + 1);
            }
        } else if self.core.has_more
            && self
                .frame
                .last()
                .is_some_and(|s| s.line + 1 + self.core.page() / 2 >= self.core.line_count())
        {
            self.model.load_more();
        }
    }
}

pub(crate) fn apply_sort(core: &mut Core, model: &mut dyn Model) {
    let mut columns = Vec::new();
    let mut ids = Vec::new();
    for sort in &core.saved.sort {
        if let Some(column) = core.ids.iter().position(|id| *id == sort.column) {
            columns.push((column, sort.descending));
            ids.push(sort.column.clone());
        }
    }
    model.set_sort(&columns, &ids);
}

fn cx_rect(body: Rect, y0: f64, y1: f64) -> Rect {
    Rect::new(body.x0, y0, body.x1, y1)
}

/// A clip that hides everything instead of an inside out rectangle.
fn positive(rect: Rect) -> Rect {
    if rect.width() > 0. && rect.height() > 0. {
        rect
    } else {
        Rect::new(rect.x0, rect.y0, rect.x0, rect.y0)
    }
}

/// Puts a cell view where plain text would start, centred in its row.
#[allow(clippy::too_many_arguments)]
fn place(
    cx: &mut TreeLayoutCx<'_>,
    node: NodeId,
    spec: &Spec,
    look: &Look,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
) -> f64 {
    use sagui_core::style::Alignment;
    let left = x0 + look.pad;
    let area = Rect::new(
        left,
        y0 + 1.,
        (x1 - look.pad).max(left),
        (y1 - 1.).max(y0 + 1.),
    );
    let mut room = area.size();
    if spec.wrap {
        // As tall as it likes: the row grows to it.
        room.height = f64::INFINITY;
    }
    let limits = BoxConstraints::loose(room);
    let size = match spec.squeeze {
        Some(squeeze) => cx.measure_squeezed(node, limits, squeeze),
        None => cx.measure_child(node, limits),
    };
    let y = (y0 + y1 - size.height) * 0.5;
    // A field fills its cell. Anything else is as wide as its content, so that
    // a badge stays a pill and a button lines up with the text of other cells.
    let own = if cx.preferred_fill_width(node) {
        area.width()
    } else {
        size.width.min(area.width())
    };
    let (x, width) = match spec.align {
        Alignment::Start => (area.x0, own),
        Alignment::Stretch => (area.x0, area.width()),
        Alignment::Center => (area.x0 + (area.width() - size.width) * 0.5, size.width),
        Alignment::End => (area.x1 - size.width, size.width),
    };
    cx.arrange_child(node, Rect::new(x, y, x + width, y + size.height));
    size.height
}

impl TableWidget {
    /// Starts editing, if some plugin edits the cell.
    pub fn begin(
        inner: &mut Inner,
        plugins: &mut [Box<dyn Plugin>],
        cx: &mut Cx<'_>,
        row: usize,
        column: usize,
    ) -> bool {
        plugins.iter_mut().any(|p| p.begin(inner, cx, row, column))
    }

    fn scrollbars(&mut self, cx: &mut Cx<'_>, event: &Event) -> bool {
        let inner = &mut self.inner;
        let body = inner.core.body;
        let with_bar = inner.core.with_bar();
        for vertical in [true, false] {
            let (scroll, content) = if vertical {
                (inner.core.scroll.y, inner.core.height_of_content())
            } else {
                (
                    inner.core.scroll.x,
                    body.width() + inner.core.columns.max_scroll(),
                )
            };
            let bar = if vertical {
                &mut inner.vbar
            } else {
                &mut inner.hbar
            };
            let track = if vertical { body } else { with_bar };
            match bar.handle_event(event, track, scroll, content) {
                ScrollbarOutcome::Consumed(next) => {
                    if matches!(event, Event::PointerDown { .. }) {
                        cx.keep_pointer();
                    }
                    if let Some(next) = next {
                        let mut to = inner.core.scroll;
                        if vertical {
                            to.y = next;
                        } else {
                            to.x = next;
                        }
                        if inner.scroll_by_user(to) {
                            cx.request_layout();
                        }
                    }
                    cx.request_paint();
                    return true;
                }
                ScrollbarOutcome::VisualChanged => cx.request_paint(),
                ScrollbarOutcome::Ignored => {}
            }
        }
        false
    }

    fn wheel(&mut self, cx: &mut Cx<'_>, event: &Event) -> Option<Propagation> {
        let (mut dx, mut dy) = event.scroll_delta(self.inner.core.look.row * 2.)?;
        if let Event::PointerWheel { modifiers, .. } = event
            && modifiers.contains(sagui_core::event::Modifiers::SHIFT)
            && dx == 0.
        {
            (dx, dy) = (dy, 0.);
        }
        let from = self.inner.core.scroll;
        Some(
            if self
                .inner
                .scroll_by_user(Point::new(from.x - dx, from.y - dy))
            {
                cx.request_layout();
                Propagation::Stop
            } else {
                Propagation::Continue
            },
        )
    }
}

impl Widget for TableWidget {
    fn scrolls_when_short(&self) -> bool {
        true
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<CursorType> {
        let asked = self.plugins.iter().find_map(|p| p.cursor());
        asked.or(self.inner.core.on_divider.then_some(CursorType::ResizeEW))
    }

    fn debug_name(&self) -> &'static str {
        "Table"
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.inner.core.words = Words::read(localization);
        self.inner.core.marks.set(Marks::of(localization));
        self.inner.fitted.clear();
        for plugin in &mut self.plugins {
            plugin.localize(localization);
        }
    }

    fn child_clip(&self, _: Rect, index: usize) -> Option<ChildClip> {
        self.inner
            .children
            .get(index)
            .map(|&(_, clip)| ChildClip::rect(clip))
    }

    fn hit_test_overlay(&self, _: Rect, p: Point) -> bool {
        let inner = &self.inner;
        let body = inner.core.body;
        inner
            .vbar
            .hit_track(body, p, inner.core.scroll.y, inner.core.height_of_content())
            || inner.hbar.hit_track(
                inner.core.with_bar(),
                p,
                inner.core.scroll.x,
                body.width() + inner.core.columns.max_scroll(),
            )
    }

    fn keeps_focus_on_press(&self, p: Point, _: Rect) -> bool {
        let inner = &self.inner;
        let body = inner.core.body;
        inner
            .vbar
            .hit_track(body, p, inner.core.scroll.y, inner.core.height_of_content())
            || inner.hbar.hit_track(
                inner.core.with_bar(),
                p,
                inner.core.scroll.x,
                body.width() + inner.core.columns.max_scroll(),
            )
    }

    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        let max = self.inner.core.max_offset();
        sagui_core::tree::TouchInfo::scrolls(self.inner.core.body, max.x > 0.5, max.y > 0.5)
            .at(self.inner.core.scroll, max)
    }

    fn claims_touch_drag(&self, p: Point, _: f64, _: f64, _: Rect) -> bool {
        let inner = &self.inner;
        let body = inner.core.body;
        super::header::divider_at(&inner.core, p).is_some()
            || inner
                .vbar
                .hit_thumb(body, p, inner.core.scroll.y, inner.core.height_of_content())
            || inner.hbar.hit_thumb(
                inner.core.with_bar(),
                p,
                inner.core.scroll.x,
                body.width() + inner.core.columns.max_scroll(),
            )
            || super::header::divider_at(&inner.core, p).is_some()
    }

    fn scroll_to_rect(&mut self, _: Rect, target: Rect) -> bool {
        let core = &self.inner.core;
        let next = reveal_offset(core.scroll, core.body, target);
        self.inner.scroll_by_user(next)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (_, mut deps) = reactive::track_reads(|| {
            let _ = self.inner.waker.get();
            for plugin in &mut self.plugins {
                plugin.sync(&mut self.inner);
            }
            self.inner.sync();
        });
        let (_, more) = self.inner.core.link.poll();
        deps.extend(more);
        (true, deps)
    }

    fn has_pending_change(&self) -> bool {
        self.plugins.iter().any(|p| p.has_pending())
    }

    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        let theme = cx.theme();
        let row = f64::from(theme.row.height);
        let height = self
            .plugins
            .iter()
            .find_map(|p| p.height(&self.inner, theme));
        c.constrain(Size::new(row * 15., height.unwrap_or(row * 6.25)))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        for plugin in &mut self.plugins {
            plugin.fit(&mut self.inner, bounds.width());
        }
        self.inner.arrange(cx, bounds);
        for plugin in &mut self.plugins {
            plugin.arrange(&mut self.inner, cx);
        }
        cx.realize(self.inner.children.iter().map(|&(node, _)| node));
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        super::body::paint(&self.inner, cx, bounds, state);
        super::header::paint(&self.inner, cx, state);
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, _: Rect, state: NodeFlags) {
        super::body::paint_overlay(&self.inner, cx, state);
        for plugin in &self.plugins {
            plugin.paint(&self.inner, cx);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, state: NodeFlags) -> Propagation {
        if matches!(event, Event::PendingChange) {
            for plugin in &mut self.plugins {
                if plugin.has_pending() {
                    plugin.pending(&mut self.inner, cx);
                }
            }
            return Propagation::Stop;
        }
        let core = &mut self.inner.core;
        match *event {
            Event::PointerDown { click_count: 1, .. }
            | Event::PointerWheel { .. }
            | Event::DragStart
            | Event::KeyDown { .. } => core.pin = None,
            Event::PointerMove { pos, .. } => {
                core.pin = core.pin.filter(|p| pos.y >= p.0 && pos.y < p.1);
            }
            _ => {}
        }
        for plugin in &mut self.plugins {
            if let Some(result) = plugin.event(&mut self.inner, cx, event, state) {
                return result;
            }
        }
        if let Some(press) = self.plugins.iter_mut().find_map(|p| p.replay()) {
            return super::body::event(self, cx, &press);
        }
        if self.scrollbars(cx, event) {
            return Propagation::Stop;
        }
        if let Some(result) = self.wheel(cx, event) {
            return result;
        }
        if let Some(result) = super::header::event(&mut self.inner, cx, event) {
            return result;
        }
        match event {
            Event::KeyDown { key, modifiers } => {
                super::keyboard::key(self, cx, *key, *modifiers, state)
            }
            _ => super::body::event(self, cx, event),
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        Some(super::semantics::grid(&self.inner))
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        let mut nodes = super::semantics::children(&self.inner);
        for plugin in &self.plugins {
            plugin.semantics(&self.inner, &mut nodes);
        }
        nodes
    }

    #[cfg(feature = "a11y")]
    fn semantic_parent(&self, child: NodeId) -> Option<String> {
        let cell = self
            .inner
            .mounted
            .iter()
            .find_map(|(&cell, mounted)| (mounted.node == child).then_some(cell))
            .or_else(|| self.plugins.iter().find_map(|p| p.cell_of(child)));
        cell.map(|(token, column)| match column {
            DETAIL => format!("r:{token}"),
            column => format!("r:{token}/{column}"),
        })
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        super::semantics::action(self, cx, key, action);
    }

    #[cfg(feature = "a11y")]
    fn on_child_custom_action(&mut self, cx: &mut Cx<'_>, key: &str, id: i32) {
        let Some(chord) = crate::reorder::actions::key(id) else {
            return;
        };
        // Put the cursor where the chord would be used, then use it.
        match key.split_once(':') {
            Some(("h", column)) => {
                let Ok(column) = column.parse() else { return };
                self.inner.core.header_cursor = Some(column);
                self.inner.core.column = column;
            }
            Some(("r", token)) => {
                let row = token.parse().ok().and_then(|t| self.inner.model.row_of(t));
                let Some(row) = row else { return };
                self.inner.core.header_cursor = None;
                self.inner.set_cursor_row(row);
            }
            _ => return,
        }
        self.event(cx, &chord, Rect::ZERO, NodeFlags::FOCUSED);
    }

    #[cfg(feature = "a11y")]
    fn find_virtual_items(&self, role: sagui_core::accesskit::Role, name: &str) -> Vec<usize> {
        super::semantics::find(&self.inner, role, name)
    }

    #[cfg(feature = "a11y")]
    fn reveal_virtual_item(&mut self, line: usize) {
        self.inner.core.ensure_line(line);
    }
}
