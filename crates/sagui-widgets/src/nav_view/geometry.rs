//! Where the rows, the header and the footer of the pane are, and scrolling.

use super::{BAR_PLACES, NavigationViewWidget, PaneDisplayMode, Room};
use crate::scroll::ScrollbarOutcome;
use sagui_core::event::Event;
use sagui_core::geometry::{Point, Rect, Vec2};
use sagui_core::id::NodeId;
use sagui_core::style::Theme;
use sagui_core::tree::Cx;

/// Sizes of the pane, from the theme.
#[derive(Clone, Copy, Default)]
pub(super) struct NavLook {
    pub row: f64,
    pub space: f64,
    pub margin: f64,
    pub pad_x: f64,
    pub gap: f64,
    pub icon: f64,
    pub collapsed: f64,
    pub pane: f64,
    pub inset: f64,
    /// Height of the bar along the bottom.
    pub bar: f64,
    /// Height of the title of a section, and of the gap it becomes. Most of it is above
    /// the text, which belongs to the rows below.
    pub section: f64,
    /// The same with nothing above to be set apart from.
    pub first_section: f64,
}

impl NavLook {
    pub fn new(theme: &Theme, compact: Option<f64>, wide: Option<f64>) -> Self {
        let m = theme.metrics;
        let control = f64::from(m.control_height);
        let margin = f64::from(theme.floating.padding);
        let pad_x = f64::from(theme.row.padding_x);
        let icon = f64::from(m.icon_size);
        let space = f64::from(m.gap_label) * 0.5;
        let pane = control * 5.5;
        let caption = f64::from(theme.typography.caption.line_height);
        let folded = compact.unwrap_or(icon + (pad_x + margin) * 2.0);
        Self {
            row: f64::from(m.row_height),
            space,
            margin,
            pad_x,
            gap: f64::from(theme.check.gap),
            icon,
            // Narrower than the pane with names, which is told apart by that.
            collapsed: folded.min(wide.unwrap_or(pane) - 1.0),
            pane,
            inset: f64::from(theme.container.padding),
            bar: f64::from(theme.bars.bottom_height),
            section: (caption + space * 9.0).round(),
            first_section: (caption + space * 3.0).round(),
        }
    }
}

/// How far a wheel notch moves the items.
const WHEEL_STEP: f64 = 36.0;

/// Something between the rows.
pub(super) enum Spot {
    /// The title of a section, from here to there below the top of the rows.
    Title(usize, f64, f64),
}

impl NavigationViewWidget {
    pub(super) fn full_width(&self) -> f64 {
        self.pane_width.unwrap_or(self.look.pane)
    }

    /// Width of the pane where it is going.
    pub(super) fn current_pane_w(&self) -> f64 {
        match self.room {
            Room::Wide if self.collapsed => self.look.collapsed,
            Room::Wide => self.full_width(),
            _ if self.open => self.full_width(),
            Room::Medium => self.look.collapsed,
            Room::Narrow | Room::Bar => 0.0,
        }
    }

    /// Whether the pane is going to show icons alone.
    pub(super) fn folded(&self) -> bool {
        match self.room {
            Room::Wide => self.collapsed,
            Room::Medium => !self.open,
            Room::Narrow | Room::Bar => false,
        }
    }

    /// Width the page leaves to the pane.
    pub(super) fn reserved(&self) -> f64 {
        match self.room {
            Room::Wide => self.current_pane_w(),
            Room::Medium => self.look.collapsed,
            Room::Narrow | Room::Bar => 0.0,
        }
    }

    /// Room beside the page. On a phone the page goes from edge to edge, or what scrolls
    /// would be cut off before it reaches the bar.
    pub(super) fn inset(&self) -> f64 {
        match self.room {
            Room::Bar => 0.0,
            _ => self.look.inset,
        }
    }

    /// Room above the page, which the pane button takes when there is no pane.
    pub(super) fn above_page(&self) -> f64 {
        match self.room {
            Room::Narrow => self.look.margin * 2.0 + self.look.row,
            _ => self.inset(),
        }
    }

    /// Room under the page, which the bar takes.
    pub(super) fn below_page(&self) -> f64 {
        match self.room {
            Room::Bar => self.look.bar,
            _ => self.inset(),
        }
    }

    /// Whether there are destinations to see.
    pub(super) fn pane_is_there(&self) -> bool {
        self.room != Room::Narrow || self.open
    }

    /// Whether the header and the footer can be seen and used.
    pub(super) fn parts_shown(&self) -> bool {
        match self.room {
            Room::Narrow | Room::Bar => self.open,
            Room::Wide | Room::Medium => true,
        }
    }

    /// The header, footer or backdrop at this child index.
    pub(super) fn part(&self, index: usize) -> Option<NodeId> {
        let at = index.checked_sub(self.page_count)?;
        let backdrop = self.shade.as_ref().map(|(id, _)| *id);
        let mut parts = backdrop.into_iter().chain(self.header).chain(self.footer);
        parts.nth(at)
    }

    pub(super) fn is_backdrop(&self, id: NodeId) -> bool {
        self.shade.as_ref().is_some_and(|(shade, _)| *shade == id)
    }

    /// Whether the child at `index`, a page, is the one to show.
    pub(super) fn is_page(&self, index: usize) -> bool {
        match self.choice {
            super::Choice::Pages(_) => self.cached_selected == Some(index),
            super::Choice::Outside { .. } => index == 0,
        }
    }

    pub(super) fn page_on_show(&self, children: &[NodeId]) -> Option<NodeId> {
        let pages = &children[..self.page_count.min(children.len())];
        let mut shown = pages.iter().enumerate().filter(|(i, _)| self.is_page(*i));
        shown.next().map(|(_, &id)| id)
    }

    pub(super) fn room_for(&self, width: f64, control: f64) -> Room {
        let narrow = if self.bottom_bar {
            Room::Bar
        } else {
            Room::Narrow
        };
        match self.display_mode {
            PaneDisplayMode::LeftMinimal => narrow,
            // About 1000 and 640 DIP with the usual control height.
            PaneDisplayMode::Auto if width < control * 20.0 => narrow,
            PaneDisplayMode::Auto if width < control * 31.5 => Room::Medium,
            _ => Room::Wide,
        }
    }

    pub(super) fn set_open(&mut self, cx: &mut Cx<'_>, open: bool) {
        if self.open != open {
            self.open = open;
            self.hovered_item = None;
            self.hover_toggle = false;
            self.tip.hide(cx);
            if open {
                self.reveal = self.cached_selected;
            }
            cx.request_layout();
        }
    }

    pub(super) fn row_rect(&self, bounds: Rect, top: f64) -> Rect {
        let margin = self.look.margin;
        // The pane button stays where it is when there is no pane.
        let width = self.current_pane_w().max(self.look.collapsed);
        Rect::new(
            bounds.x0 + margin,
            top,
            bounds.x0 + width - margin,
            top + self.look.row,
        )
    }

    /// Whether the bar is what the user chooses from now.
    pub(super) fn uses_bar(&self) -> bool {
        self.room == Room::Bar && !self.open
    }

    /// How many destinations the bar has, and whether a place for more follows.
    pub(super) fn bar_places(&self) -> (usize, bool) {
        match self.titles.len() {
            count if count <= BAR_PLACES => (count, false),
            _ => (BAR_PLACES - 1, true),
        }
    }

    /// Keeps the highlight on a place that the bar has.
    pub(super) fn settle_active(&mut self) {
        if !self.uses_bar() || self.titles.is_empty() {
            return;
        }
        let (count, more) = self.bar_places();
        if more {
            self.active = self.active.filter(|&at| at < count);
        } else {
            self.active = self.active.or(self.cached_selected);
        }
    }

    /// Where an arrow along the bar leads. The place for more is `None`.
    pub(super) fn along_bar(&self, forward: bool) -> Option<usize> {
        let (count, more) = self.bar_places();
        let enabled = |i: &usize| self.enabled[*i];
        let at = self.active.unwrap_or(count);
        if forward {
            let next = (at + 1..count).find(enabled);
            next.or(self.active.filter(|_| !more))
        } else {
            (0..at).rev().find(enabled).or(self.active)
        }
    }

    pub(super) fn bar_rect(&self, bounds: Rect) -> Rect {
        let top = (bounds.y1 - self.look.bar).max(bounds.y0);
        Rect::new(bounds.x0, top, bounds.x1, bounds.y1)
    }

    pub(super) fn bar_cell(&self, bounds: Rect, place: usize) -> Rect {
        let (count, more) = self.bar_places();
        let bar = self.bar_rect(bounds);
        let width = bar.width() / (count + usize::from(more)).max(1) as f64;
        let x = bar.x0 + width * place as f64;
        Rect::new(x, bar.y0, x + width, bar.y1)
    }

    pub(super) fn toggle_rect(&self, bounds: Rect) -> Rect {
        if self.uses_bar() {
            let (count, more) = self.bar_places();
            return if more {
                self.bar_cell(bounds, count)
            } else {
                Rect::ZERO
            };
        }
        let mut rect = self.row_rect(bounds, bounds.y0 + self.look.margin);
        if self.header_is_beside() {
            // As wide as when folded, so that the button stays where it is.
            rect.x1 = bounds.x0 + self.look.collapsed - self.look.margin;
            let down = (self.header_band() - rect.height()) / 2.0;
            rect = rect + Vec2::new(0.0, down);
        }
        rect
    }

    /// Whether the header is in the row of the pane button. Folded to icons there is
    /// no room for both, and it goes under the button.
    pub(super) fn header_is_beside(&self) -> bool {
        self.header_beside && self.header.is_some() && !self.folded()
    }

    /// Height of the row that the pane button and the header share.
    fn header_band(&self) -> f64 {
        self.look.row.max(self.header_h)
    }

    /// Width the header is laid out for.
    pub(super) fn header_width(&self) -> f64 {
        let before = if self.header_is_beside() {
            self.look.collapsed
        } else {
            self.look.margin
        };
        (self.part_width() - before - self.look.margin).max(0.0)
    }

    /// Finds the place of each scrolling row and title.
    pub(super) fn place_rows(&mut self) {
        let look = self.look;
        let mut y: f64 = 0.0;
        let mut before = None;
        self.tops.clear();
        for &section in self.sections.iter().take(self.footer_from) {
            if section != before {
                y += if section.is_some() {
                    self.title_height(self.tops.len())
                } else {
                    look.margin * 2.0
                };
                before = section;
            }
            self.tops.push(y);
            y += look.row + look.space;
        }
        self.content_h = (y - look.space).max(0.0);
    }

    /// Height of the title over the row at `index`.
    fn title_height(&self, index: usize) -> f64 {
        match index {
            0 if self.header.is_none() => self.look.first_section,
            _ => self.look.section,
        }
    }

    pub(super) fn titles_between_rows(&self) -> impl Iterator<Item = Spot> + '_ {
        let mut before = None;
        let rows = self.sections.iter().zip(&self.tops).enumerate();
        rows.filter_map(move |(row, (&section, &top))| {
            let first = section.filter(|_| section != before);
            before = section;
            first.map(|i| Spot::Title(i, top - self.title_height(row), top))
        })
    }

    fn footer_count(&self) -> usize {
        self.titles.len().saturating_sub(self.footer_from)
    }

    /// The height at which nothing has to scroll.
    pub(super) fn least_height(&self) -> f64 {
        let look = self.look;
        let rows = self.footer_count() as f64 * (look.row + look.space);
        let mut h = look.margin * 3.0 + look.row + self.content_h + look.space + rows;
        h += self.under_header();
        if self.header_is_beside() {
            h += self.header_band() - look.row - self.header_h - look.margin;
        }
        for part in [(self.header, self.header_h), (self.footer, self.footer_h)] {
            if part.0.is_some() {
                h += part.1 + look.margin;
            }
        }
        h
    }

    /// Width the header and the footer are laid out for.
    pub(super) fn part_width(&self) -> f64 {
        match self.room {
            // A pane that is leaving keeps them as they were.
            Room::Narrow | Room::Bar => self.full_width(),
            _ => self.current_pane_w(),
        }
    }

    /// Sets the first item off from the header as groups are set off from one
    /// another. A first item in a section has its title for that.
    fn under_header(&self) -> f64 {
        match self.sections.first() {
            Some(None) if self.header.is_some() => self.look.margin * 2.0,
            _ => 0.0,
        }
    }

    pub(super) fn part_rects(&self, bounds: Rect) -> (Rect, Rect) {
        let margin = self.look.margin;
        let (x0, x1) = (bounds.x0 + margin, bounds.x0 + self.part_width() - margin);
        let top = bounds.y0 + margin * 2.0 + self.look.row;
        let header = if self.header_is_beside() {
            let left = bounds.x0 + self.look.collapsed;
            let top = bounds.y0 + margin + (self.header_band() - self.header_h) / 2.0;
            Rect::new(left, top, left + self.header_width(), top + self.header_h)
        } else {
            Rect::new(x0, top, x1.max(x0), top + self.header_h)
        };
        let end = bounds.y1 - margin;
        let footer = Rect::new(x0, (end - self.footer_h).max(header.y1), x1.max(x0), end);
        (header, footer)
    }

    /// Where the footer items start.
    fn footer_rows_top(&self, bounds: Rect) -> f64 {
        let look = self.look;
        let mut end = bounds.y1 - look.margin;
        if self.footer.is_some() {
            end -= self.footer_h + look.margin;
        }
        let count = self.footer_count() as f64;
        end - (count * (look.row + look.space) - look.space).max(0.0)
    }

    /// The part of the pane in which the items scroll.
    pub(super) fn rows_area(&self, bounds: Rect) -> Rect {
        let look = self.look;
        let mut top = self.toggle_rect(bounds).y1 + look.margin;
        if self.header_is_beside() {
            top = bounds.y0 + look.margin * 2.0 + self.header_band() + self.under_header();
        } else if self.header.is_some() {
            top += self.header_h + look.margin + self.under_header();
        }
        let bottom = if self.footer_count() > 0 {
            self.footer_rows_top(bounds) - look.space
        } else if self.footer.is_some() {
            bounds.y1 - self.footer_h - look.margin * 2.0
        } else {
            bounds.y1
        };
        let width = self.current_pane_w().max(look.collapsed);
        Rect::new(bounds.x0, top, bounds.x0 + width, bottom.max(top))
    }

    pub(super) fn scroll_track(&self, bounds: Rect) -> Rect {
        let area = self.rows_area(bounds);
        Rect::new(area.x0, area.y0, area.x1 - 1.0, area.y1)
    }

    pub(super) fn max_offset(&self, bounds: Rect) -> f64 {
        (self.content_h - self.rows_area(bounds).height()).max(0.0)
    }

    /// Keeps the offset in range and brings the row that was asked for into view.
    pub(super) fn scroll_rows(&mut self, bounds: Rect) {
        if self.room == Room::Narrow && !self.open || self.uses_bar() {
            return;
        }
        let height = self.rows_area(bounds).height();
        if let Some(i) = self.reveal.take()
            && let Some(&top) = self.tops.get(i)
        {
            // The first of a section brings its title along.
            let titled = self.sections[i].is_some()
                && i.checked_sub(1)
                    .is_none_or(|b| self.sections[b] != self.sections[i]);
            let start = if titled {
                top - self.title_height(i)
            } else {
                top
            };
            self.offset = self.offset.max(top + self.look.row - height).min(start);
        }
        self.offset = self.offset.clamp(0.0, self.max_offset(bounds));
    }

    pub(super) fn item_rect(&self, bounds: Rect, idx: usize) -> Rect {
        if self.uses_bar() {
            return if idx < self.bar_places().0 {
                self.bar_cell(bounds, idx)
            } else {
                Rect::ZERO
            };
        }
        let top = match idx.checked_sub(self.footer_from) {
            Some(at) => {
                self.footer_rows_top(bounds) + at as f64 * (self.look.row + self.look.space)
            }
            None => {
                let place = self.tops.get(idx).copied().unwrap_or(0.0);
                self.rows_area(bounds).y0 + place - self.offset
            }
        };
        self.row_rect(bounds, top)
    }

    /// The row as it is painted, or the part of it that can be seen.
    pub(super) fn visible_row(&self, bounds: Rect, idx: usize) -> Rect {
        let rect = self.item_rect(bounds, idx);
        if self.uses_bar() || idx >= self.footer_from {
            return rect;
        }
        let area = self.rows_area(bounds);
        let y0 = rect.y0.clamp(area.y0, area.y1);
        Rect::new(rect.x0, y0, rect.x1, rect.y1.clamp(y0, area.y1))
    }

    /// A row of the pane at its full width.
    pub(super) fn full_row(&self, bounds: Rect, idx: usize) -> Rect {
        let rect = self.visible_row(bounds, idx);
        let end = bounds.x0 + self.current_pane_w() - self.look.margin;
        Rect::new(rect.x0, rect.y0, end.max(rect.x0), rect.y1)
    }

    pub(super) fn row_at(&self, bounds: Rect, pos: Point) -> Option<usize> {
        if !self.pane_is_there() {
            return None;
        }
        (0..self.titles.len()).find(|&i| self.visible_row(bounds, i).contains(pos))
    }

    /// The wheel, a finger and the scrollbar move the items. True if used.
    pub(super) fn scroll_event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect) -> bool {
        if !self.pane_is_there() {
            return false;
        }
        let track = self.scroll_track(bounds);
        match self
            .bar
            .handle_event(event, track, self.offset, self.content_h)
        {
            ScrollbarOutcome::Consumed(next) => {
                if let Some(next) = next {
                    self.offset = next;
                }
                self.tip.hide(cx);
                cx.request_paint();
                return true;
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            ScrollbarOutcome::Ignored => {}
        }
        let (Event::PointerWheel { pos, .. } | Event::PointerPan { pos, .. }) = *event else {
            return false;
        };
        let Some((_, dy)) = event.scroll_delta(WHEEL_STEP) else {
            return false;
        };
        if pos.x >= bounds.x0 + self.current_pane_w() {
            return false;
        }
        let next = (self.offset - dy).clamp(0.0, self.max_offset(bounds));
        if next == self.offset {
            return false;
        }
        self.offset = next;
        self.tip.hide(cx);
        // The row under the pointer changed.
        self.hovered_item = None;
        cx.request_paint();
        true
    }
}
