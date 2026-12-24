//! Drawing the rows and describing them to assistive technology.

#[cfg(feature = "a11y")]
use super::CheckState;
use super::{
    model::Note,
    widget::{Parts, TreeWidget},
};
use sagui_core::{
    animation::RevealFrame,
    color::{Color, StrokeStyle},
    geometry::{Point, Rect, Vec2},
    render::{Icon, PaintCx, PathGeometry},
    style::{FontSpec, Theme},
    tree::NodeFlags,
};

/// What every row of one paint is drawn with. The theme is large, so it is
/// copied out once.
#[derive(Clone, Copy)]
struct Look<'a> {
    theme: &'a Theme,
    state: NodeFlags,
}

/// Where in the layout a painted row is.
#[derive(Clone, Copy)]
struct Place {
    /// The pointer is on the row, and whether on its check box.
    hovered: Option<bool>,
    /// The share of its branch that shows, while that moves.
    turning: Option<f64>,
}

/// What rows painted together leave to be drawn over all of them.
#[derive(Default)]
struct Pass {
    /// The straight parts of the connector lines, and their rounded corners.
    /// Rectangles are native to every backend; a path is not, and one path
    /// for all the lines would cover the whole height of the tree.
    lines: Vec<Rect>,
    corners: Vec<PathGeometry>,
    ring: Option<Rect>,
}

impl Pass {
    /// A vertical line, joined to the one that ends where it starts.
    fn down(&mut self, line: Rect) {
        let above = |r: &&mut Rect| r.x0 == line.x0 && r.x1 == line.x1 && r.y1 == line.y0;
        match self.lines.iter_mut().rev().find(above) {
            Some(run) => run.y1 = line.y1,
            None => self.lines.push(line),
        }
    }

    fn finish(self, cx: &mut PaintCx<'_>, t: &Theme) {
        for line in self.lines {
            cx.fill_rect(line, t.colors.tree_line);
        }
        // As wide as the rectangles: a whole number of device pixels.
        let scale = cx.dpi_scale();
        let width = scale.round().max(1.) / scale;
        for corner in self.corners {
            cx.stroke_path(corner, t.colors.tree_line, StrokeStyle::solid(width));
        }
        // After the lines, which cross the edge of a row.
        if let Some(row) = self.ring {
            let width = f64::from(t.button.focus_width);
            cx.stroke_rounded_rect(
                crate::chrome::rounded(row.inset(-width / 2.), t.row.radius),
                t.colors.focus_ring,
                width,
            );
        }
    }
}

// Chevrons on the 24 unit icon grid, in tenths.
const CLOSED: Icon = Icon::from_data(&[0, 90, 60, 1, 150, 120, 1, 90, 180]);
const OPEN: Icon = Icon::from_data(&[0, 60, 90, 1, 120, 150, 1, 180, 90]);

impl TreeWidget {
    pub(super) fn paint_rows(&self, cx: &mut PaintCx<'_>, b: Rect, state: NodeFlags) {
        let t = *cx.theme();
        let frame = crate::chrome::rounded(b, t.container.radius);
        cx.fill_rounded_rect(frame, t.colors.surface);
        cx.stroke_rounded_rect(frame, t.colors.hairline, 1.);
        cx.with_clip(b.inset(-1.), |cx| {
            let frame = self.motion.reveal.frame(cx);
            // Rows that move are drawn after the others, under one clip.
            let still = frame.map_or(usize::MAX, |frame| frame.first);
            let range = self.range();
            let look = Look { theme: &t, state };
            let mut pass = Pass::default();
            for pos in range.clone().take_while(|&pos| pos < still) {
                self.paint_row(cx, look, b, pos, frame, &mut pass);
            }
            pass.finish(cx, &t);
            let Some(frame) = frame else {
                return;
            };
            // The views in the rows move with them.
            cx.move_children();
            let mut clip = b.inset(-1.);
            clip.y0 = clip.y0.max(self.moving_top(b, &frame));
            cx.with_clip(clip, |cx| {
                let mut pass = Pass::default();
                let rows = range.clone().chain(self.displaced(&frame));
                for pos in rows.filter(|&pos| pos >= frame.first) {
                    let moved = b + Vec2::new(0., frame.offset(pos));
                    self.paint_row(cx, look, moved, pos, Some(frame), &mut pass);
                }
                // Rows that have left, from where they were below their parent.
                let parent = frame.first.saturating_sub(1);
                for (k, &i) in self.motion.ghosts.iter().enumerate() {
                    let y = (k + 1) as f64 * self.geo.row + frame.ghost_offset();
                    let e = &self.model.entries[i];
                    let parts = self.parts(b + Vec2::new(0., y), parent, e.depth, e.icon.is_some());
                    self.paint_item(cx, look, i, parts, None, &mut pass);
                }
                pass.finish(cx, &t);
            });
        });
    }

    /// The row at `pos` of the layout, `b` being moved if the row is.
    fn paint_row(
        &self,
        cx: &mut PaintCx<'_>,
        look: Look<'_>,
        b: Rect,
        pos: usize,
        frame: Option<RevealFrame>,
        pass: &mut Pass,
    ) {
        let Some(&i) = self.model.flat.get(pos) else {
            if let Some(note) = &self.footer {
                self.paint_note(cx, self.parts(b, pos, 0, false), note);
            }
            return;
        };
        let t = look.theme;
        let entry = &self.model.entries[i];
        let parts = self.parts(b, pos, entry.depth, entry.icon.is_some());
        if self.model.dividers.binary_search(&pos).is_ok() {
            let y = (parts.row.y0 - self.geo.gap / 2.).floor();
            let x = self.geo.inset;
            cx.fill_rect(
                Rect::new(parts.row.x0 + x, y, parts.row.x1 - x, y + 1.),
                t.colors.hairline,
            );
        }
        // How open the branch above the moving rows is.
        let turning = frame
            .filter(|frame| pos + 1 == frame.first && self.motion.travel > 0.)
            .map(|frame| frame.shown / self.motion.travel);
        let hovered = self.hovered.filter(|h| h.0 == pos).map(|h| h.1);
        let at = Place { hovered, turning };
        self.paint_item(cx, look, i, parts, Some(at), pass);
    }

    /// The item `i` in `parts`. Without `at` it has left the layout.
    fn paint_item(
        &self,
        cx: &mut PaintCx<'_>,
        look: Look<'_>,
        i: usize,
        parts: Parts,
        at: Option<Place>,
        pass: &mut Pass,
    ) {
        let Look { theme: t, state } = look;
        let entry = &self.model.entries[i];
        let disabled = !entry.enabled || state.contains(NodeFlags::DISABLED);
        let selected = entry.note.is_none() && self.items.is_selected(i);
        let hovered = at.and_then(|at| at.hovered);
        crate::chrome::row(
            cx,
            parts.row,
            state.contains(NodeFlags::FOCUSED),
            selected,
            hovered.is_some() && entry.enabled,
        );
        if self.options.lines {
            self.add_lines(cx.dpi_scale(), t.row.radius, &parts, i, pass);
        }
        if let Some(note) = &entry.note {
            self.paint_note(cx, parts, note);
            return;
        }
        if at.is_some() && state.contains(NodeFlags::FOCUS_VISIBLE) && self.current == Some(i) {
            pass.ring = Some(parts.row);
        }
        let ink = if disabled {
            t.colors.disabled_text
        } else {
            t.colors.muted
        };
        if entry.branch(i) {
            match at.and_then(|at| at.turning) {
                Some(open) => crate::icons::disclosure_turning(cx, parts.arrow.center(), open, ink),
                None => {
                    let icon = if entry.open { OPEN } else { CLOSED };
                    cx.draw_icon(icon, self.square(parts.arrow), ink);
                }
            }
        }
        if let Some(value) = self.mark(i) {
            let over = hovered.is_some_and(|on_check| on_check) && !disabled;
            crate::chrome::check_box(cx, parts.check.center(), value, disabled, over);
        }
        if let Some(icon) = entry.icon {
            cx.draw_icon(icon, self.square(parts.icon), ink);
        }
        // A row of the application's own draws itself, on its way out too.
        if !self.options.has_row || at.is_none() && !self.has_view(i) {
            // A label that changed without a layout is drawn whole.
            let text = self
                .fitted
                .get(&i)
                .filter(|fit| fit.matches(&entry.label))
                .map_or(&entry.label, |fit| &fit.shown);
            let color = if disabled {
                t.colors.disabled_text
            } else {
                t.colors.text
            };
            let font = self.font(t, entry.depth);
            self.paint_text(cx, parts.label, text.clone(), font, color);
        }
    }

    fn square(&self, slot: Rect) -> Rect {
        Rect::from_center_size(slot.center(), (self.geo.icon, self.geo.icon))
    }

    fn paint_text(
        &self,
        cx: &mut PaintCx<'_>,
        area: Rect,
        text: String,
        font: FontSpec,
        color: Color,
    ) {
        let style = cx.theme().typography.body;
        let y = area.center().y - f64::from(style.line_height) / 2.;
        cx.with_clip(area, |cx| {
            cx.draw_text_styled(
                text,
                Point::new(area.x0, y),
                f64::from(style.size),
                font,
                color,
            )
        });
    }

    /// The words of a state row, without the retry action.
    pub(super) fn note_text<'a>(&'a self, note: &'a Note) -> &'a str {
        match note {
            Note::Loading => &self.strings.loading,
            Note::Empty => &self.strings.empty,
            Note::Failed(message) if message.is_empty() => &self.strings.failed,
            Note::Failed(message) => message,
        }
    }

    fn paint_note(&self, cx: &mut PaintCx<'_>, parts: Parts, note: &Note) {
        let t = *cx.theme();
        let area = Rect::new(
            parts.arrow.x1,
            parts.row.y0,
            parts.row.x1 - self.geo.pad,
            parts.row.y1,
        );
        let text = self.note_text(note).to_owned();
        let font = FontSpec::default();
        if let Note::Failed(_) = note {
            // The action keeps its room when the message is long.
            let retry = self.strings.retry.clone();
            let width = self.retry_width;
            let message = Rect::new(area.x0, area.y0, (area.x1 - width).max(area.x0), area.y1);
            self.paint_text(cx, message, text, font.clone(), t.colors.danger);
            let action = Rect::new(message.x1, area.y0, area.x1, area.y1);
            self.paint_text(cx, action, retry, font, t.colors.accent_ink);
        } else {
            self.paint_text(cx, area, text, font, t.colors.muted);
        }
    }

    /// The connector lines of one row, on whole device pixels.
    fn add_lines(&self, scale: f64, radius: f32, parts: &Parts, i: usize, pass: &mut Pass) {
        let entries = &self.model.entries;
        let depth = entries[i].depth;
        if depth == 0 {
            return;
        }
        let width = scale.round().max(1.);
        // The first device pixel of a line centred at `at`.
        let first = |at: f64| (at * scale).floor() - ((width - 1.) / 2.).floor();
        let px = |at: f64| (at * scale).round();
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
            Rect::new(x0 / scale, y0 / scale, x1 / scale, y1 / scale)
        };
        let radius = f64::from(radius) * scale;
        let (top, bottom) = (px(parts.row.y0), px(parts.row.y1));
        let middle = first(parts.row.center().y);
        let end = px(self.connector_end(parts, i));
        // From the row's own level up to the top one.
        let (mut at, mut own) = (i, true);
        while let Some(parent) = entries[at].parent {
            let level = entries[at].depth - 1;
            let arrow = parts.arrow.x0 - (depth - level) as f64 * self.geo.slot;
            let x = first(arrow + self.geo.slot / 2.);
            let more = !entries[at].last;
            if own && !more {
                if radius > 0. {
                    let (cx, cy) = (x + width / 2., middle + width / 2.);
                    let (from, to) = ((cy - radius).round(), (cx + radius).round());
                    let point = |x: f64, y: f64| Point::new(x / scale, y / scale);
                    pass.down(rect(x, top, x + width, from));
                    pass.corners.push(
                        PathGeometry::new()
                            .move_to(point(cx, from))
                            .quad_to(point(cx, cy), point(to, cy)),
                    );
                    pass.lines.push(rect(to, middle, end, middle + width));
                } else {
                    pass.down(rect(x, top, x + width, middle + width));
                    pass.lines
                        .push(rect(x + width, middle, end, middle + width));
                }
            } else if more {
                pass.down(rect(x, top, x + width, bottom));
                if own {
                    pass.lines
                        .push(rect(x + width, middle, end, middle + width));
                }
            }
            at = parent;
            own = false;
        }
    }

    /// Where the line into a row stops: short of its chevron, or else across
    /// the empty column, up to whatever the row starts with.
    fn connector_end(&self, parts: &Parts, i: usize) -> f64 {
        let (e, g) = (&self.model.entries[i], self.geo);
        if e.note.is_some() {
            return parts.arrow.x1 - g.label_gap;
        }
        if e.branch(i) {
            // A chevron reaches a quarter of the icon left of its centre.
            return parts.arrow.center().x - g.icon * 0.25 - 3.;
        }
        let start = if self.mark(i).is_some() {
            parts.check.center().x - g.check / 2.
        } else if e.icon.is_some() {
            parts.icon.center().x - g.icon / 2.
        } else {
            parts.label.x0
        };
        start - g.label_gap
    }

    #[cfg(feature = "a11y")]
    pub(super) fn describe(&self, b: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::{
            accesskit::{Action, Node, Role, Toggled},
            tree::SemanticChild,
        };
        let note_node = |note: &Note| {
            let failed = matches!(note, Note::Failed(_));
            let mut node = Node::new(if failed { Role::Button } else { Role::Label });
            if failed {
                node.set_label(self.strings.retry.clone());
                node.set_description(self.note_text(note).to_owned());
                node.add_action(Action::Click);
            } else {
                node.set_label(self.note_text(note).to_owned());
            }
            node
        };
        let range = self.range();
        let first = self.model.flat.get(range.start).copied().unwrap_or(0);
        range
            .filter_map(|pos| {
                let Some(&i) = self.model.flat.get(pos) else {
                    let note = self.footer.as_ref()?;
                    let rect = self.parts(b, pos, 0, false).row;
                    return Some(SemanticChild::new("footer", rect, note_node(note)));
                };
                let e = &self.model.entries[i];
                let parts = self.parts(b, pos, e.depth, e.icon.is_some());
                let parent = e
                    .parent
                    .filter(|&parent| parent >= first)
                    .map(|p| self.model.entries[p].identity.to_string());
                if let Some(note) = &e.note {
                    let key = format!("s{}", e.identity);
                    let mut child = SemanticChild::new(key, parts.row, note_node(note));
                    child.parent = parent;
                    return Some(child);
                }
                let r = self.row(i);
                let mut node = Node::new(Role::TreeItem);
                node.set_label(r.label);
                node.set_level(e.depth + 1);
                node.set_selected(r.selected);
                if r.disabled {
                    node.set_disabled();
                } else {
                    node.add_action(Action::Click);
                }
                if r.branch {
                    node.set_expanded(r.expanded);
                    node.add_action(if r.expanded {
                        Action::Collapse
                    } else {
                        Action::Expand
                    });
                }
                if let Some(value) = r.checked {
                    node.set_toggled(match value {
                        CheckState::Checked => Toggled::True,
                        CheckState::Mixed => Toggled::Mixed,
                        CheckState::Unchecked => Toggled::False,
                    });
                }
                if let Some(reorder) = &self.reorder {
                    reorder.offer(self, &mut node);
                }
                let mut child = SemanticChild::new(e.identity.to_string(), parts.row, node);
                child.current = r.current;
                child.parent = parent;
                child.check_bounds = r.checked.map(|_| parts.check);
                child.disclosure_bounds = r.branch.then_some(parts.arrow);
                Some(child)
            })
            .collect()
    }
}
