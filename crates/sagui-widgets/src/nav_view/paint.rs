//! How the pane and the bar look.

use super::{NavigationViewWidget, Room, Spot};
use crate::chrome;
use sagui_core::color::Color;
use sagui_core::geometry::{Point, Rect};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::NodeFlags;

impl NavigationViewWidget {
    fn badge_colors(&self, theme: &Theme, i: usize) -> (Color, Color) {
        match (&self.items[i].tone, self.tones[i]) {
            (Some((_, colors)), Some(tone)) => colors(tone, theme),
            _ => (theme.colors.pill, theme.colors.on_pill),
        }
    }

    fn paint_bar(&self, cx: &mut PaintCx<'_>, bounds: Rect, keyboard: bool) {
        let theme = *cx.theme();
        let (c, look, style) = (theme.colors, self.look, theme.typography.caption);
        let bar = self.bar_rect(bounds);
        cx.fill_rect(bar, c.surface);
        let edge = [Point::new(bar.x0, bar.y0), Point::new(bar.x1, bar.y0)];
        cx.draw_line(edge[0], edge[1], c.hairline, 1.0);
        let (count, more) = self.bar_places();
        for place in 0..count + usize::from(more) {
            let cell = self.bar_cell(bounds, place);
            let is_more = place == count;
            let selected = if is_more {
                self.cached_selected.is_some_and(|at| at >= count)
            } else {
                self.cached_selected == Some(place)
            };
            let ink = if !is_more && !self.enabled[place] {
                c.disabled_text
            } else if selected {
                c.accent_ink
            } else {
                c.muted
            };
            let text = f64::from(style.line_height);
            let top = cell.center().y - (look.icon + 8.0 + text) * 0.5;
            let middle = Point::new(cell.center().x, top + 3.0 + look.icon * 0.5);
            let square = Rect::from_center_size(middle, (look.icon, look.icon));
            // The chosen one's icon sits on a pill.
            if selected {
                let pill = square.inflate(14.0, 3.0);
                cx.fill_rounded_rect(
                    chrome::rounded(pill, pill.height() as f32 * 0.5),
                    c.selection,
                );
            }
            let title = if is_more {
                crate::icons::draw_hamburger(cx, square.x0, middle.y, look.icon, ink);
                None
            } else {
                match &self.items[place].icon {
                    Some(icon) => icon.paint(cx, square, ink),
                    None => {
                        let initial: String = self.titles[place].chars().take(1).collect();
                        let style = theme.typography.label;
                        chrome::text(cx, initial, middle.x - 4.0, middle.y, style, ink);
                    }
                }
                Some(place)
            };
            let focused = if is_more {
                self.active.is_none()
            } else {
                self.active == Some(place)
            };
            if keyboard && focused && !self.open {
                chrome::focus_ring(cx, cell.inset(-4.0), theme.row.radius);
            }
            let Some(i) = title else { continue };
            let width = self.title_widths[i].min(cell.width() - 4.0);
            let line = Rect::new(cell.x0 + 2.0, cell.y0, cell.x1 - 2.0, cell.y1);
            cx.with_clip(line, |cx| {
                let y = top + look.icon + 8.0 + text * 0.5;
                let x = cell.center().x - width * 0.5;
                chrome::text(cx, self.titles[i].clone(), x, y, style, ink);
            });
            if !self.badges[i].is_empty() {
                let (w, h) = (self.badge_widths[i], look.icon * 0.85);
                let left = middle.x + look.icon * 0.35;
                let pill = Rect::new(left, square.y0 - 4.0, left + w, square.y0 - 4.0 + h);
                let (fill, on) = self.badge_colors(&theme, i);
                cx.fill_rounded_rect(chrome::rounded(pill, pill.height() as f32 * 0.5), fill);
                let x = pill.x0 + look.space * 2.0;
                let y = pill.center().y;
                chrome::text(cx, self.badges[i].clone(), x, y, style, on);
            }
        }
    }

    pub(super) fn paint_pane(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let look = self.look;
        let narrow = matches!(self.room, Room::Narrow | Room::Bar);
        let keyboard = state.contains(NodeFlags::FOCUS_VISIBLE);
        let highlight = |cx: &mut PaintCx<'_>, rect: Rect| {
            cx.fill_rounded_rect(chrome::rounded(rect, theme.row.radius), c.hover);
        };
        let labels_of = |row: Rect| row.width() > look.collapsed - look.margin * 2.0 + 0.5;
        let button = |cx: &mut PaintCx<'_>, toggle: Rect| {
            if self.hover_toggle {
                highlight(cx, toggle);
            }
            if keyboard && self.active.is_none() {
                chrome::focus_ring(cx, toggle, theme.row.radius);
            }
            let x = if self.compact_width.is_some() && !labels_of(toggle) {
                toggle.center().x - look.icon * 0.5
            } else {
                toggle.x0 + look.pad_x
            };
            crate::icons::draw_hamburger(cx, x, toggle.center().y, look.icon, c.text);
        };
        if self.room == Room::Bar {
            self.paint_bar(cx, bounds, keyboard);
            if !self.open && self.shown_w <= 0.5 {
                return;
            }
        }
        if narrow && !self.open && self.shown_w <= 0.5 {
            button(cx, self.toggle_rect(bounds));
            return;
        }
        let pane_w = self.shown_w;
        // A pane coming out of nowhere slides in; one that folds loses its names
        // when there is no room for them.
        let row_w = if narrow { self.full_width() } else { pane_w };
        let labels = row_w > look.collapsed + 0.5;
        // With a header or a footer, a child under them paints this.
        if self.shade.is_none() {
            if self.open {
                cx.fill_rect(bounds, c.scrim);
            }
            let pane = Rect::new(bounds.x0, bounds.y0, bounds.x0 + pane_w, bounds.y1);
            cx.fill_rect(pane, c.surface);
            cx.draw_line(
                Point::new(pane.x1, bounds.y0),
                Point::new(pane.x1, bounds.y1),
                c.hairline,
                1.0,
            );
        }

        let rows_end = bounds.x0 + if narrow { pane_w.max(row_w) } else { pane_w };
        let widened = |rect: Rect| Rect::new(rect.x0, rect.y0, rows_end - look.margin, rect.y1);
        let toggle = self.toggle_rect(bounds);
        // The rest of the row is the header's.
        let beside = self.header_is_beside();
        button(cx, if beside { toggle } else { widened(toggle) });

        // One icon column for all, so that the names line up.
        let icons = self.items.iter().any(|item| item.icon.is_some());
        let area = self.rows_area(bounds);
        let clip = Rect::new(area.x0, area.y0, bounds.x0 + pane_w, area.y1);
        let row = |cx: &mut PaintCx<'_>, i: usize| {
            let title = &self.titles[i];
            let rect = widened(self.item_rect(bounds, i));
            let enabled = self.enabled.get(i).copied().unwrap_or(false);
            let selected = self.cached_selected == Some(i);
            let hovered = enabled && self.hovered_item == Some(i);
            // The row under the pointer shows as strongly as a menu row does.
            if hovered && !selected {
                highlight(cx, rect);
            }
            chrome::row(cx, rect, true, selected, false);
            if keyboard && self.active == Some(i) {
                chrome::focus_ring(cx, rect, theme.row.radius);
            }
            let color = if !enabled { c.disabled_text } else { c.text };
            let mid = rect.center().y;
            let mut x = if !labels && self.compact_width.is_some() {
                rect.center().x - look.icon * 0.5
            } else {
                rect.x0 + look.pad_x
            };
            let square = Rect::new(
                x,
                mid - look.icon * 0.5,
                x + look.icon,
                mid + look.icon * 0.5,
            );
            let tint = if selected && enabled {
                c.accent_ink
            } else {
                color
            };
            if let Some(icon) = &self.items[i].icon {
                icon.paint(cx, square, tint);
            } else if !labels {
                let initial: String = title.chars().take(1).collect();
                chrome::text(cx, initial, x, mid, theme.typography.label, tint);
            }
            if icons {
                x += look.icon + look.gap;
            }
            if !labels {
                return;
            }
            let badge = self.badge_widths.get(i).copied().unwrap_or(0.0);
            let end = rect.x1 - look.pad_x;
            let text_end = if badge > 0.0 {
                end - badge - look.gap
            } else {
                end
            };
            cx.with_clip(Rect::new(x, rect.y0, text_end.max(x), rect.y1), |cx| {
                chrome::text(cx, title.clone(), x, mid, theme.typography.body, color);
            });
            if badge > 0.0 && end - badge >= x {
                let pill = Rect::new(
                    end - badge,
                    mid - look.icon * 0.5,
                    end,
                    mid + look.icon * 0.5,
                );
                let (fill, on) = self.badge_colors(&theme, i);
                cx.fill_rounded_rect(chrome::rounded(pill, theme.button.radius), fill);
                chrome::text(
                    cx,
                    self.badges[i].clone(),
                    pill.x0 + look.space * 2.0,
                    mid,
                    theme.typography.caption,
                    on,
                );
            }
        };
        let main = self.footer_from.min(self.titles.len());
        cx.with_clip(clip, |cx| {
            if labels {
                for Spot::Title(at, top, end) in self.titles_between_rows() {
                    let y = area.y0 + top - self.offset;
                    let rect = Rect::new(
                        bounds.x0 + look.margin + look.pad_x,
                        y,
                        (rows_end - look.margin - look.pad_x).max(bounds.x0),
                        area.y0 + end - self.offset,
                    );
                    if let Some(section) = self.items[..main]
                        .iter()
                        .zip(&self.sections)
                        .find(|(_, s)| **s == Some(at))
                        .and_then(|(item, _)| item.section.as_ref())
                    {
                        (section.paint)(cx, rect, &self.section_titles[at]);
                    }
                }
            }
            for i in 0..main {
                row(cx, i);
            }
        });
        for i in main..self.titles.len() {
            row(cx, i);
        }
        let track = self.scroll_track(bounds);
        if self.content_h > area.height() + 0.5 {
            // Lines where rows pass under what stays.
            let mut edges = [None, None];
            edges[0] = self.header.map(|_| area.y0);
            edges[1] = (self.footer.is_some() || main < self.titles.len()).then_some(area.y1);
            for y in edges.into_iter().flatten() {
                let ends = [Point::new(bounds.x0, y), Point::new(bounds.x0 + pane_w, y)];
                cx.draw_line(ends[0], ends[1], c.hairline, 1.0);
            }
        }
        self.bar.paint(cx, track, self.offset, self.content_h);
    }
}
