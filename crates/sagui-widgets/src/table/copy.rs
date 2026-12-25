//! Ctrl+C: the selection as tab separated text that spreadsheets paste.
use super::column::Kind;
use super::grid::{Inner, Plugin};
use sagui_core::{
    event::{Event, Key, Modifiers, Propagation},
    tree::{Cx, NodeFlags},
};

pub(crate) struct Copy {
    pub headers: bool,
}

/// Quoted when the value would break the table, as spreadsheets expect.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
fn field(value: &str) -> String {
    if value.contains(['\t', '\n', '\r', '"']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

impl Copy {
    fn text(&self, table: &Inner) -> Option<String> {
        let core = &table.core;
        let mut rows: Vec<usize> = (0..core.rows)
            .filter(|&row| table.model.selected(row))
            .collect();
        let columns: Vec<usize> = core
            .shown
            .iter()
            .copied()
            .filter(|&c| core.specs[c].kind == Kind::Data)
            .collect();
        // With the cell cursor and one row, the copy is that cell.
        if core.cell_navigation && rows.len() <= 1 {
            let row = table.cursor_row()?;
            return table.model.cell(row, core.column);
        }
        if rows.is_empty() {
            rows.extend(table.cursor_row());
        }
        if rows.is_empty() {
            return None;
        }
        let mut lines = Vec::with_capacity(rows.len() + 1);
        if self.headers {
            let titles: Vec<String> = columns.iter().map(|&c| field(&core.titles[c])).collect();
            lines.push(titles.join("\t"));
        }
        for row in rows {
            // A row that is not loaded has nothing to give.
            if table.model.token(row).is_none() {
                continue;
            }
            let cells: Vec<String> = columns
                .iter()
                .map(|&c| field(&table.model.cell(row, c).unwrap_or_default()))
                .collect();
            lines.push(cells.join("\t"));
        }
        Some(lines.join("\n"))
    }
}

impl Plugin for Copy {
    fn event(
        &mut self,
        table: &mut Inner,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        let Event::KeyDown {
            key: Key::Char('c' | 'C'),
            modifiers,
        } = *event
        else {
            return None;
        };
        if !modifiers.intersects(Modifiers::CTRL | Modifiers::META)
            || !state.contains(NodeFlags::FOCUSED)
        {
            return None;
        }
        let text = self.text(table)?;
        cx.clipboard_set(&text);
        Some(Propagation::Stop)
    }
}
