//! Keys: moving by row or by cell, the header, selection and activation.
use super::body::toggle_detail;
use super::column::Kind;
use super::grid::{At, Line, TableWidget};
use super::header;
use super::layout::Zone;
use crate::engine::{Move, step};
use sagui_core::{
    event::{Key, Modifiers, Propagation},
    geometry::Point,
    tree::{Cx, NodeFlags},
};

pub(crate) fn key(
    widget: &mut TableWidget,
    cx: &mut Cx<'_>,
    key: Key,
    modifiers: Modifiers,
    state: NodeFlags,
) -> Propagation {
    if !state.contains(NodeFlags::FOCUSED) {
        // From a view in a cell: Escape comes back to the table.
        return if key == Key::Escape {
            cx.focus(widget.inner.core.id.get());
            Propagation::Stop
        } else {
            Propagation::Continue
        };
    }
    if let Some(column) = widget.inner.core.header_cursor
        && header_key(widget, cx, column, key, modifiers)
    {
        cx.request_layout();
        return Propagation::Stop;
    }
    let handled = body_key(widget, cx, key, modifiers);
    if handled {
        cx.request_layout();
        Propagation::Stop
    } else {
        Propagation::Continue
    }
}

/// The columns the header cursor and the cell cursor walk.
fn step_column(widget: &TableWidget, from: usize, by: isize) -> usize {
    let shown = &widget.inner.core.shown;
    let at = shown.iter().position(|&c| c == from);
    let next = at.map_or(0, |at| {
        at.saturating_add_signed(by)
            .min(shown.len().saturating_sub(1))
    });
    shown.get(next).copied().unwrap_or(from)
}

fn header_key(
    widget: &mut TableWidget,
    cx: &mut Cx<'_>,
    column: usize,
    key: Key,
    modifiers: Modifiers,
) -> bool {
    let table = &mut widget.inner;
    let resizing = modifiers.intersects(Modifiers::SHIFT | Modifiers::ALT);
    match key {
        Key::Left | Key::Right if resizing => {
            if let Some(placed) = table.core.columns.find(column) {
                let wider = (key == Key::Right) != (placed.zone == Zone::Right);
                let by = table.core.look.pad * if wider { 1. } else { -1. };
                let spec = &table.core.specs[column];
                if spec.kind == Kind::Data && spec.resizable {
                    header::resize(&table.core, column, placed.width + by);
                }
            }
        }
        Key::Left | Key::Right => {
            let next = step_column(widget, column, if key == Key::Left { -1 } else { 1 });
            widget.inner.core.header_cursor = Some(next);
            widget.inner.core.column = next;
            widget.inner.core.ensure_column(next);
        }
        Key::Home | Key::End => {
            let shown = &table.core.shown;
            let next = if key == Key::Home {
                shown.first()
            } else {
                shown.last()
            };
            if let Some(&next) = next {
                table.core.header_cursor = Some(next);
                table.core.column = next;
                table.core.ensure_column(next);
            }
        }
        Key::Enter | Key::Space => {
            header::activate(table, column, modifiers.contains(Modifiers::SHIFT));
        }
        Key::Down | Key::Escape => {
            table.core.header_cursor = None;
            if table.cursor_line().is_none() {
                move_to(widget, Move::Home, Modifiers::empty());
            }
        }
        Key::Up => {}
        _ => return false,
    }
    cx.request_paint();
    true
}

/// Puts the cursor on the selected row if it is not already on one.
fn find_cursor(widget: &mut TableWidget) {
    let table = &mut widget.inner;
    let at = table.cursor_row();
    let stale = match at {
        Some(row) => !table.model.multiple() && !table.model.selected(row),
        None => !matches!(table.core.cursor, Some(At::Group(_))),
    };
    if stale && let Some(row) = (0..table.core.rows).find(|&row| table.model.selected(row)) {
        table.set_cursor_row(row);
    }
}

/// Moves the cursor over the lines, selecting the row it lands on. `false` if
/// there is nowhere to go.
fn move_to(widget: &mut TableWidget, by: Move, modifiers: Modifiers) -> bool {
    find_cursor(widget);
    let table = &mut widget.inner;
    let current = table.cursor_line();
    let core = &table.core;
    let target = step(
        current,
        by,
        core.page(),
        core.line_count(),
        |line| match core.line(line) {
            Line::Row(row) => table.model.token(row).is_none() || table.model.enabled(row),
            Line::Group(_) => true,
            Line::More => false,
        },
    );
    let Some(line) = target else {
        return false;
    };
    if Some(line) == current && matches!(by, Move::Up) {
        return false;
    }
    let toggle = modifiers.intersects(Modifiers::CTRL | Modifiers::META);
    let range = modifiers.contains(Modifiers::SHIFT);
    match table.core.line(line) {
        Line::Row(row) => {
            table.set_cursor_row(row);
            // Ctrl moves over a multiple selection without changing it.
            if !(toggle && !range && table.model.multiple()) {
                table.model.choose(row, toggle, range);
            }
        }
        Line::Group(group) => {
            table.core.cursor = Some(At::Group(table.core.groups[group].1.clone()));
        }
        Line::More => {}
    }
    table.core.ensure_line(line);
    true
}

fn body_key(widget: &mut TableWidget, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> bool {
    let command = modifiers.intersects(Modifiers::CTRL | Modifiers::META);
    let cells = widget.inner.core.cell_navigation;
    let first = widget.inner.core.first_data_column();
    // The cell cursor starts on the first column of data.
    if !widget.inner.core.shown.contains(&widget.inner.core.column)
        && let Some(column) = first
    {
        widget.inner.core.column = column;
    }
    if widget.inner.core.line_count() == 0 {
        // Only the header is there to go to.
        if key == Key::Up {
            widget.inner.core.header_cursor = widget.inner.core.shown.first().copied();
            return true;
        }
        return false;
    }
    let by = match key {
        Key::Up => Some(Move::Up),
        Key::Down => Some(Move::Down),
        Key::PageUp => Some(Move::PageUp),
        Key::PageDown => Some(Move::PageDown),
        Key::Home if !cells || command => Some(Move::Home),
        Key::End if !cells || command => Some(Move::End),
        _ => None,
    };
    if let Some(by) = by {
        // Home and End with Ctrl go to the ends without toggling.
        let modifiers = if matches!(key, Key::Home | Key::End) && cells {
            modifiers - (Modifiers::CTRL | Modifiers::META)
        } else {
            modifiers
        };
        if !move_to(widget, by, modifiers)
            && by == Move::Up
            && !modifiers.contains(Modifiers::SHIFT)
        {
            let column = widget.inner.core.column;
            widget.inner.core.header_cursor = Some(column);
        }
        return true;
    }
    find_cursor(widget);
    let table = &mut widget.inner;
    let line = table.cursor_line();
    let group = line.and_then(|line| match table.core.line(line) {
        Line::Group(group) => Some(group),
        _ => None,
    });
    let row = table.cursor_row();
    let token = row.and_then(|row| table.model.token(row));
    let column = table.core.column;
    match key {
        Key::Left | Key::Right => {
            let right = key == Key::Right;
            if let Some(group) = group {
                if table.core.collapsed.contains(&table.core.groups[group].1) == right {
                    table.core.toggle_group(group);
                }
            } else if cells {
                let next = step_column(widget, column, if right { 1 } else { -1 });
                widget.inner.core.column = next;
                widget.inner.core.ensure_column(next);
                if let Some(line) = line {
                    widget.inner.core.ensure_line(line);
                }
            } else if let Some(token) = token.filter(|t| {
                table.core.specs.iter().any(|s| s.kind == Kind::Expander)
                    && table.core.expanded.contains(t) != right
            }) {
                toggle_detail(table, token);
            } else {
                let by = table.core.look.row * if right { 1. } else { -1. };
                let from = table.core.scroll;
                return table.scroll_by_user(Point::new(from.x + by, from.y));
            }
            true
        }
        Key::Home | Key::End => {
            let next = if key == Key::Home {
                widget.inner.core.shown.first()
            } else {
                widget.inner.core.shown.last()
            };
            if let Some(&next) = next {
                widget.inner.core.column = next;
                widget.inner.core.ensure_column(next);
            }
            true
        }
        Key::Char('a') if command && table.model.multiple() => {
            table.model.select_all();
            true
        }
        Key::Escape => table.model.multiple() && table.model.clear_selection(),
        Key::Space => {
            if let Some(group) = group {
                table.core.toggle_group(group);
            } else if let (Some(row), Some(token)) = (row, token) {
                if cells && table.core.specs[column].kind == Kind::Expander {
                    toggle_detail(table, token);
                } else if table.model.multiple() {
                    table.model.toggle(row);
                } else {
                    table.model.choose(row, false, false);
                }
            }
            true
        }
        Key::Enter => {
            if let Some(group) = group {
                table.core.toggle_group(group);
                return true;
            }
            let (Some(row), Some(token)) = (row, token) else {
                return true;
            };
            if cells {
                return enter_cell(widget, cx, row, token, column);
            }
            if !table.model.selected(row) {
                table.model.choose(row, false, false);
            }
            if table.model.has_activate() {
                table.model.activate(row);
            } else if !edit_first(widget, cx, row)
                && widget
                    .inner
                    .core
                    .specs
                    .iter()
                    .any(|s| s.kind == Kind::Expander)
            {
                toggle_detail(&mut widget.inner, token);
            }
            true
        }
        Key::F(2) => {
            let Some(row) = row else {
                return false;
            };
            (cells && TableWidget::begin(&mut widget.inner, &mut widget.plugins, cx, row, column))
                || edit_first(widget, cx, row)
        }
        _ => false,
    }
}

/// Edits the first column of the row that can be edited.
fn edit_first(widget: &mut TableWidget, cx: &mut Cx<'_>, row: usize) -> bool {
    let column = widget
        .inner
        .core
        .shown
        .iter()
        .copied()
        .find(|&c| widget.inner.model.editable(c));
    column.is_some_and(|column| {
        TableWidget::begin(&mut widget.inner, &mut widget.plugins, cx, row, column)
    })
}

/// Enter on the cell cursor.
fn enter_cell(
    widget: &mut TableWidget,
    cx: &mut Cx<'_>,
    row: usize,
    token: u64,
    column: usize,
) -> bool {
    match widget.inner.core.specs[column].kind {
        Kind::Check => widget.inner.model.toggle(row),
        Kind::Expander => toggle_detail(&mut widget.inner, token),
        Kind::Data => {
            if !TableWidget::begin(&mut widget.inner, &mut widget.plugins, cx, row, column) {
                match widget.inner.mounted.get(&(token, column)) {
                    Some(cell) => cx.focus(cell.node),
                    None => widget.inner.model.activate(row),
                }
            }
        }
    }
    true
}
