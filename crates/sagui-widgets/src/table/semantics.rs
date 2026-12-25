//! What assistive technology and tests see: a grid with its headers, the rows
//! on screen, their cells and the totals.
use super::column::Kind;
use super::grid::{Inner, Line, Shown, TableWidget};
use super::header;
use crate::CheckState;
use sagui_core::{
    accesskit::{Action, Node, Role, SortDirection, Toggled},
    geometry::Rect,
    tree::{Cx, SemanticChild},
};

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub(crate) fn grid(table: &Inner) -> Node {
    let core = &table.core;
    let mut node = Node::new(Role::Grid);
    if table.model.multiple() {
        node.set_multiselectable();
    }
    // The header is a row too.
    node.set_row_count(core.total.unwrap_or(core.rows) + 1);
    node.set_column_count(core.shown.len());
    node
}

fn toggled(state: CheckState) -> Toggled {
    match state {
        CheckState::Checked => Toggled::True,
        CheckState::Unchecked => Toggled::False,
        CheckState::Mixed => Toggled::Mixed,
    }
}

pub(crate) fn children(table: &Inner) -> Vec<SemanticChild> {
    let core = &table.core;
    let mut nodes = Vec::new();
    for (index, &column) in core.shown.iter().enumerate() {
        let spec = &core.specs[column];
        let mut node = Node::new(Role::ColumnHeader);
        node.set_column_index(index);
        node.set_row_index(0);
        match spec.kind {
            Kind::Check => {
                node.set_label(core.words.select_all.clone());
                node.set_toggled(toggled(core.header_check));
            }
            _ => node.set_label(core.titles[column].clone()),
        }
        if let Some((_, descending)) = core.sorted(column) {
            node.set_sort_direction(if descending {
                SortDirection::Descending
            } else {
                SortDirection::Ascending
            });
        }
        if spec.kind != Kind::Expander && spec.sortable != Some(false) || spec.kind == Kind::Check {
            node.add_action(Action::Click);
        }
        if spec.kind == Kind::Data {
            use crate::reorder::actions::{NARROW, WIDEN, offer};
            offer(&mut node, WIDEN, &core.words.widen);
            offer(&mut node, NARROW, &core.words.narrow);
        }
        let bounds = header::cell(core, column).unwrap_or(Rect::ZERO);
        let mut child = SemanticChild::new(format!("h:{column}"), bounds, node);
        child.current = core.header_cursor == Some(column);
        nodes.push(child);
    }
    for shown in &table.frame {
        match core.line(shown.line) {
            Line::Row(row) => match shown.token {
                Some(token) => row_nodes(table, shown, row, token, &mut nodes),
                None => loading(table, shown, &mut nodes),
            },
            Line::More => loading(table, shown, &mut nodes),
            Line::Group(group) => {
                let name = &core.groups[group].1;
                let mut node = Node::new(Role::Row);
                node.set_label(name.to_string());
                node.set_expanded(!core.collapsed.contains(name));
                node.add_action(Action::Click);
                let mut child = SemanticChild::new(
                    format!("g:{group}"),
                    Rect::new(core.body.x0, shown.y0, core.body.x1, shown.y1).intersect(core.body),
                    node,
                );
                child.current = table.cursor_line() == Some(shown.line);
                nodes.push(child);
            }
        }
    }
    let footers = if core.rows > 0 {
        &core.footers[..]
    } else {
        &[]
    };
    for (column, total) in footers.iter().enumerate() {
        if let (Some((text, _)), Some((x0, x1))) = (total, core.span(column)) {
            let mut node = Node::new(Role::Label);
            node.set_value(text.clone());
            let bounds = Rect::new(x0, core.footer.y0, x1, core.footer.y1).intersect(core.footer);
            nodes.push(SemanticChild::new(format!("f:{column}"), bounds, node));
        }
    }
    let mut status = |key: &str, text: String, bounds: Rect| {
        let mut node = Node::new(Role::Status);
        node.set_label(text);
        nodes.push(SemanticChild::new(key, bounds, node));
    };
    if let Some((_, text)) = table.slot_text() {
        status("empty", text, core.body);
    }
    nodes
}

fn loading(table: &Inner, shown: &Shown, nodes: &mut Vec<SemanticChild>) {
    let core = &table.core;
    let mut node = Node::new(Role::Row);
    node.set_label(core.words.loading.clone());
    node.set_busy();
    let bounds = Rect::new(core.body.x0, shown.y0, core.body.x1, shown.y1).intersect(core.body);
    nodes.push(SemanticChild::new(
        format!("p:{}", shown.line),
        bounds,
        node,
    ));
}

fn row_nodes(table: &Inner, shown: &Shown, row: usize, token: u64, nodes: &mut Vec<SemanticChild>) {
    let core = &table.core;
    let id = format!("r:{token}");
    let selected = table.model.selected(row);
    let name = table.model.name(row).unwrap_or_default();
    let mut node = Node::new(Role::Row);
    node.set_label(name.clone());
    node.set_selected(selected);
    node.set_row_index(row + 1);
    node.set_position_in_set(row + 1);
    node.set_size_of_set(core.total.unwrap_or(core.rows));
    node.add_action(Action::Click);
    if core.specs.iter().any(|s| s.kind == Kind::Expander) {
        node.set_expanded(core.expanded.contains(&token));
    }
    if !table.model.enabled(row) {
        node.set_disabled();
    }
    let bounds = Rect::new(core.body.x0, shown.y0, core.body.x1, shown.y1).intersect(core.body);
    let current = core.cursor_is(Some(token)) || core.cursor.is_none() && selected;
    let mut child = SemanticChild::new(id.clone(), bounds, node);
    child.current = current && !core.cell_navigation && core.header_cursor.is_none();
    nodes.push(child);
    for (index, &column) in core.shown.iter().enumerate() {
        let Some((x0, x1)) = core.span(column) else {
            continue;
        };
        let (z0, z1) = core.zone(column);
        let kind = core.specs[column].kind;
        let mut node = Node::new(match kind {
            Kind::Check => Role::CheckBox,
            _ => Role::GridCell,
        });
        match kind {
            Kind::Check => {
                node.set_label(name.clone());
                node.set_toggled(toggled(if selected {
                    CheckState::Checked
                } else {
                    CheckState::Unchecked
                }));
            }
            Kind::Data => node.set_label(table.model.cell(row, column).unwrap_or_default()),
            Kind::Expander => node.set_expanded(core.expanded.contains(&token)),
        }
        node.set_row_index(row + 1);
        node.set_column_index(index);
        node.add_action(Action::Click);
        let bounds = Rect::new(x0.max(z0), shown.y0, x1.min(z1), shown.y1).intersect(core.body);
        let mut cell = SemanticChild::new(format!("{id}/{column}"), bounds, node);
        cell.parent = Some(id.clone());
        cell.current = current && core.cell_navigation && core.column == column;
        nodes.push(cell);
    }
}

pub(crate) fn action(widget: &mut TableWidget, cx: &mut Cx<'_>, key: &str, action: Action) {
    if action != Action::Click {
        return;
    }
    let table = &mut widget.inner;
    cx.request_layout();
    let Some((kind, rest)) = key.split_once(':') else {
        return;
    };
    let (first, column) = rest.split_once('/').unwrap_or((rest, ""));
    let Ok(number) = first.parse::<u64>() else {
        return;
    };
    let column = column.parse::<usize>().ok();
    match kind {
        "h" => header::activate(table, number as usize, false),
        "g" if (number as usize) < table.core.groups.len() => {
            table.core.toggle_group(number as usize);
        }
        "r" => {
            let Some(row) = table.model.row_of(number) else {
                return;
            };
            table.set_cursor_row(row);
            match column.map(|c| (c, table.core.specs[c].kind)) {
                Some((_, Kind::Check)) => table.model.toggle(row),
                Some((_, Kind::Expander)) => super::body::toggle_detail(table, number),
                column => {
                    if let Some((column, _)) = column {
                        table.core.column = column;
                    }
                    // As in a list: a screen reader has no Ctrl, so a multiple
                    // selection is ticked one by one.
                    table.model.choose(row, table.model.multiple(), false);
                    if table.core.opens {
                        table.model.activate(row);
                    }
                }
            }
        }
        _ => {}
    }
}

/// The lines of the rows with this name, shown or not.
pub(crate) fn find(table: &Inner, role: Role, name: &str) -> Vec<usize> {
    if role != Role::Row {
        return Vec::new();
    }
    (0..table.core.rows)
        .filter(|&row| table.model.name(row).is_some_and(|n| n == name))
        .filter_map(|row| table.core.line_of_row(row))
        .collect()
}
