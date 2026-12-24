//! The context menu of a row.
use super::grid::{Inner, Line, Plugin};
use sagui_core::{
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::Point,
    tree::{Cx, NodeFlags},
};

pub(crate) struct RowMenu;

impl RowMenu {
    pub fn plugin() -> Box<dyn Plugin> {
        Box::new(Self)
    }

    /// Selects the row if it is not, and opens its menu at `at`.
    fn open(table: &mut Inner, cx: &mut Cx<'_>, row: usize, at: Point) -> Option<Propagation> {
        if !table.model.enabled(row) {
            return Some(Propagation::Stop);
        }
        // A menu on a selected row acts on the whole selection.
        if !table.model.selected(row) {
            table.model.choose(row, false, false);
        }
        table.set_cursor_row(row);
        cx.request_layout();
        let items = table.model.menu(row);
        if !items.is_empty() {
            cx.open_popup(at, crate::popup_menu(items));
        }
        Some(Propagation::Stop)
    }
}

impl Plugin for RowMenu {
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
                button: MouseButton::Right,
                ..
            } => match table.core.line(table.core.line_at(pos)?) {
                Line::Row(row) => Self::open(table, cx, row, pos),
                _ => None,
            },
            Event::KeyDown { key, modifiers }
                if state.contains(NodeFlags::FOCUSED)
                    && table.core.header_cursor.is_none()
                    && (key == Key::ContextMenu
                        || key == Key::F(10) && modifiers.contains(Modifiers::SHIFT)) =>
            {
                let row = table.cursor_row()?;
                let line = table.core.line_of_row(row)?;
                table.core.ensure_line(line);
                let at = Point::new(
                    table.core.body.x0 + table.core.look.row,
                    table.core.line_top(line) + table.core.lines.height(line),
                );
                Self::open(table, cx, row, at)
            }
            _ => None,
        }
    }
}
