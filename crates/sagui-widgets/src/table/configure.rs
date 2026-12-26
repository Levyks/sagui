//! Letting the user arrange the columns: drag a header to move it, or choose
//! from its context menu which ones show. Keys do the same on the header
//! cursor: Ctrl+arrows move the column and the menu key opens the menu.
use super::column::Kind;
use super::grid::{Inner, Plugin};
use super::header;
use crate::MenuItem;
use sagui_core::{
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{Point, Rect},
    reactive::{RwSignal, signal},
    render::PaintCx,
    tree::{Cx, NodeFlags},
};

pub(crate) struct Configure {
    /// Visibility of each column as the menu shows it, and as last applied.
    checks: Vec<(RwSignal<bool>, bool)>,
    /// The column under a press, where it started, and whether it is moving.
    drag: Option<(usize, Point, bool)>,
    /// Where the dragged column would go: before this place in the shown order.
    target: Option<usize>,
}

impl Configure {
    /// Create inside the table's scope.
    pub fn new(columns: usize) -> Self {
        Self {
            checks: (0..columns).map(|_| (signal(true), true)).collect(),
            drag: None,
            target: None,
        }
    }

    fn movable(table: &Inner, column: usize) -> bool {
        table.core.specs[column].kind == Kind::Data
    }

    /// The place nearest to `place` that `column` can reach: within its own
    /// pins and without crossing a column that does not move.
    fn reachable(table: &Inner, column: usize, place: usize) -> usize {
        let core = &table.core;
        let Some(from) = core.shown.iter().position(|&c| c == column) else {
            return place;
        };
        let pin = core.specs[column].pin;
        let wall = |&c: &usize| {
            let spec = &core.specs[c];
            spec.pin != pin || spec.kind != Kind::Data || !spec.movable
        };
        let low = core.shown[..from]
            .iter()
            .rposition(wall)
            .map_or(0, |i| i + 1);
        let high = core.shown[from + 1..]
            .iter()
            .position(wall)
            .map_or(core.shown.len(), |i| from + 1 + i);
        place.clamp(low, high)
    }

    /// Puts `column` before the shown column at `place`, as far as it can go.
    fn move_to(table: &mut Inner, column: usize, place: usize) {
        let place = Self::reachable(table, column, place);
        let core = &table.core;
        let mut shown = core.shown.clone();
        let Some(from) = shown.iter().position(|&c| c == column) else {
            return;
        };
        shown.remove(from);
        let place = if place > from { place - 1 } else { place };
        shown.insert(place, column);
        // Hidden columns keep their place next to their neighbours.
        let order = shown.iter().map(|&c| core.ids[c].clone()).collect();
        core.state.set_order(order);
    }

    /// The place in the shown order that a pointer at `x` points to.
    fn place_at(table: &Inner, x: f64) -> usize {
        table
            .core
            .shown
            .iter()
            .position(|&c| {
                table
                    .core
                    .span(c)
                    .is_some_and(|(x0, x1)| x < (x0 + x1) * 0.5)
            })
            .unwrap_or(table.core.shown.len())
    }

    fn menu(&self, table: &Inner) -> Vec<MenuItem> {
        (0..table.core.specs.len())
            .filter(|&c| Self::movable(table, c) && !table.core.narrow.contains(&c))
            .map(|c| MenuItem::checkable(table.core.titles[c].clone(), self.checks[c].0))
            .collect()
    }
}

impl Plugin for Configure {
    #[cfg(feature = "a11y")]
    fn semantics(&self, table: &Inner, nodes: &mut Vec<sagui_core::tree::SemanticChild>) {
        use crate::reorder::actions::{LEFT, RIGHT, offer};
        for child in nodes {
            let column = child.key.strip_prefix("h:").and_then(|c| c.parse().ok());
            if column.is_some_and(|column| Self::movable(table, column)) {
                offer(&mut child.node, LEFT, &table.core.words.move_left);
                offer(&mut child.node, RIGHT, &table.core.words.move_right);
            }
        }
    }

    fn sync(&mut self, table: &mut Inner) {
        let state = table.core.state;
        let hidden = state.hidden();
        let visible = (0..table.core.specs.len())
            .filter(|&c| {
                Self::movable(table, c)
                    && !hidden.contains(&table.core.ids[c])
                    && !table.core.narrow.contains(&c)
            })
            .count();
        for (column, (check, applied)) in self.checks.iter_mut().enumerate() {
            let id = &table.core.ids[column];
            let shown = !hidden.contains(id);
            if check.get() != *applied {
                // The menu changed it. The last column stays.
                let mut hidden = hidden.clone();
                if check.get_untracked() {
                    hidden.retain(|h| h != id);
                    state.set_hidden(hidden);
                } else if visible > 1 {
                    hidden.push(id.clone());
                    state.set_hidden(hidden);
                } else {
                    check.set(true);
                }
                *applied = check.get_untracked();
            } else if shown != *applied {
                *applied = shown;
                check.set(shown);
            }
        }
    }

    fn event(
        &mut self,
        table: &mut Inner,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.drag = None;
                if header::divider_at(&table.core, pos).is_none()
                    && let Some(column) = header::column_at(&table.core, pos)
                    && Self::movable(table, column)
                    && table.core.specs[column].movable
                {
                    self.drag = Some((column, pos, false));
                }
                None
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Right,
                ..
            } if table.core.to_edges(table.core.header).contains(pos) => {
                cx.open_popup(pos, crate::popup_menu(self.menu(table)));
                Some(Propagation::Stop)
            }
            Event::PointerMove { pos, .. } => {
                let (column, from, moving) = self.drag?;
                if !moving && (pos.x - from.x).abs() <= table.core.look.grip() {
                    return None;
                }
                self.drag = Some((column, from, true));
                // A drag is not a click.
                table.core.pressed_header = None;
                let place = Self::place_at(table, pos.x);
                self.target = Some(Self::reachable(table, column, place));
                cx.request_paint();
                Some(Propagation::Stop)
            }
            Event::PointerUp { .. } => {
                let (column, _, moving) = self.drag.take()?;
                let target = self.target.take();
                if !moving {
                    return None;
                }
                if let Some(place) = target {
                    Self::move_to(table, column, place);
                }
                cx.request_layout();
                Some(Propagation::Stop)
            }
            Event::PointerCancel => {
                self.drag = None;
                self.target = None;
                None
            }
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                let column = table.core.header_cursor?;
                let at = table.core.shown.iter().position(|&c| c == column)?;
                match key {
                    Key::Left | Key::Right
                        if modifiers.intersects(Modifiers::CTRL | Modifiers::META) =>
                    {
                        if Self::movable(table, column) && table.core.specs[column].movable {
                            let place = if key == Key::Left {
                                at.saturating_sub(1)
                            } else {
                                at + 2
                            };
                            Self::move_to(table, column, place);
                        }
                    }
                    Key::ContextMenu => self.open_at(table, cx, column),
                    Key::F(10) if modifiers.contains(Modifiers::SHIFT) => {
                        self.open_at(table, cx, column)
                    }
                    _ => return None,
                }
                cx.request_layout();
                Some(Propagation::Stop)
            }
            _ => None,
        }
    }

    fn paint(&self, table: &Inner, cx: &mut PaintCx<'_>) {
        let Some(place) = self.target else {
            return;
        };
        let core = &table.core;
        let x = match core.shown.get(place) {
            Some(&column) => core.span(column).map(|s| s.0),
            None => core.shown.last().and_then(|&c| core.span(c)).map(|s| s.1),
        };
        if let Some(x) = x {
            let x = x.clamp(core.body.x0 + 1., core.body.x1 - 1.);
            let color = cx.theme().colors.accent;
            cx.fill_rect(
                Rect::new(x - 1., core.header.y0, x + 1., core.header.y1),
                color,
            );
        }
    }
}

impl Configure {
    fn open_at(&self, table: &Inner, cx: &mut Cx<'_>, column: usize) {
        if let Some(cell) = header::cell(&table.core, column) {
            let at = Point::new(cell.x0, cell.y1);
            cx.open_popup(at, crate::popup_menu(self.menu(table)));
        }
    }
}
