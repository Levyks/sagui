//! Drawing the rows and describing them to assistive technology.

#[cfg(feature = "a11y")]
use super::CheckState;
use super::{
    model::Note,
    widget::{Parts, TreeWidget},
};
use sagui_core::{
    color::{Color, StrokeStyle},
    geometry::{Point, Rect},
    render::{Icon, PaintCx, PathGeometry, PathOp},
    style::FontSpec,
    tree::NodeFlags,
};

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
            // The lines of all rows are one path, so their number costs nothing.
            let mut lines = PathGeometry::new();
            if self.options.lines {
                // A branch and a few levels above it, for each row.
                lines.ops.reserve(self.range().len() * 6);
            }
            let mut ring = None;
            for pos in self.range() {
                let Some(&i) = self.model.flat.get(pos) else {
                    if let Some(note) = &self.footer {
                        self.paint_note(cx, self.parts(b, pos, 0, false), note);
                    }
                    continue;
                };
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
                let disabled = !entry.enabled || state.contains(NodeFlags::DISABLED);
                let selected = entry.note.is_none() && self.items.is_selected(i);
                let hovered = self.hovered.filter(|h| h.0 == pos);
                crate::chrome::row(
                    cx,
                    parts.row,
                    state.contains(NodeFlags::FOCUSED),
                    selected,
                    hovered.is_some() && entry.enabled,
                );
                if self.options.lines {
                    self.add_lines(cx.dpi_scale(), t.row.radius, &parts, i, &mut lines);
                }
                if let Some(note) = &entry.note {
                    self.paint_note(cx, parts, note);
                    continue;
                }
                if state.contains(NodeFlags::FOCUS_VISIBLE) && self.current == Some(i) {
                    ring = Some(parts.row);
                }
                let ink = if disabled {
                    t.colors.disabled_text
                } else {
                    t.colors.muted
                };
                if entry.branch(i) {
                    let icon = if entry.open { OPEN } else { CLOSED };
                    cx.draw_icon(icon, self.square(parts.arrow), ink);
                }
                if let Some(value) = self.mark(i) {
                    let over = hovered.is_some_and(|h| h.1) && !disabled;
                    crate::chrome::check_box(cx, parts.check.center(), value, disabled, over);
                }
                if let Some(icon) = entry.icon {
                    cx.draw_icon(icon, self.square(parts.icon), ink);
                }
                if !self.options.has_row {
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
                    let font = self.font(&t, entry.depth);
                    self.paint_text(cx, parts.label, text.clone(), font, color);
                }
            }
            if !lines.ops.is_empty() {
                cx.stroke_path(lines, t.colors.tree_line, StrokeStyle::solid(1.));
            }
            // After the lines, which cross the edge of a row.
            if let Some(row) = ring {
                let width = f64::from(t.button.focus_width);
                cx.stroke_rounded_rect(
                    crate::chrome::rounded(row.inset(-width / 2.), t.row.radius),
                    t.colors.focus_ring,
                    width,
                );
            }
        });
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

    fn add_lines(&self, scale: f64, radius: f32, parts: &Parts, i: usize, path: &mut PathGeometry) {
        let entries = &self.model.entries;
        let depth = entries[i].depth;
        if depth == 0 {
            return;
        }
        let snap = |v: f64| ((v * scale).floor() + 0.5) / scale;
        let radius = f64::from(radius);
        let (top, bottom) = (parts.row.y0, parts.row.y1);
        let middle = snap(parts.row.center().y);
        let end = self.connector_end(parts, i);
        // From the row's own level up to the top one.
        let (mut at, mut own) = (i, true);
        while let Some(parent) = entries[at].parent {
            let level = entries[at].depth - 1;
            let arrow = parts.arrow.x0 - (depth - level) as f64 * self.geo.slot;
            let x = snap(arrow + self.geo.slot / 2.);
            let more = !entries[at].last;
            if own && !more {
                path.ops.extend([
                    PathOp::MoveTo(Point::new(x, top)),
                    PathOp::LineTo(Point::new(x, middle - radius)),
                    PathOp::QuadTo(Point::new(x, middle), Point::new(x + radius, middle)),
                    PathOp::LineTo(Point::new(end, middle)),
                ]);
            } else if more {
                path.ops.extend([
                    PathOp::MoveTo(Point::new(x, top)),
                    PathOp::LineTo(Point::new(x, bottom)),
                ]);
                if own {
                    path.ops.extend([
                        PathOp::MoveTo(Point::new(x, middle)),
                        PathOp::LineTo(Point::new(end, middle)),
                    ]);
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
