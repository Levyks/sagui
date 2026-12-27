//! `on_reorder` of a table: its rows, as [`crate::row_drag`] sees them.
use super::column::Kind;
use super::grid::{Inner, Plugin};
use crate::drag::DropEdge;
use crate::engine::{AnyKey, Keyed};
use crate::reorder::Reorder;
use crate::row_drag::{RowDrag, Rows, group_of};
use sagui_core::held::RcFn;
use sagui_core::{
    event::{Event, Propagation},
    geometry::{Point, Rect},
    localization::Localization,
    render::PaintCx,
    tree::{Cx, NodeFlags, UiTree},
};

/// Makes the plugin. Only `on_reorder` names it, so other tables link no drag
/// and drop.
pub(crate) type Make = Box<dyn FnOnce(&mut UiTree, Keyed, bool) -> Box<dyn Plugin>>;

pub(crate) fn plugin(report: RcFn<dyn Fn(Reorder<AnyKey>)>) -> Make {
    Box::new(move |tree, engine, any_view| {
        tree.use_drag_and_drop();
        let mut drag = RowDrag::new(report);
        drag.localize(tree.localization());
        Box::new(TableReorder {
            engine,
            any_view,
            drag,
        })
    })
}

struct TableReorder {
    engine: Keyed,
    any_view: bool,
    drag: RowDrag<AnyKey>,
}

fn row_rect(table: &Inner, row: usize) -> Option<Rect> {
    let core = &table.core;
    let line = core.line_of_row(row)?;
    let top = core.line_top(line);
    let bottom = top + core.lines.height(line);
    Some(Rect::new(core.body.x0, top, core.body.x1, bottom))
}

/// The table's rows for the length of one call.
struct TableRows<'a> {
    table: &'a mut Inner,
    engine: &'a Keyed,
    any_view: bool,
}

impl Rows<AnyKey> for TableRows<'_> {
    fn len(&self) -> usize {
        self.engine.len()
    }
    fn key(&self, row: usize) -> Option<AnyKey> {
        self.engine.key(row)
    }
    fn position(&self, key: &AnyKey) -> Option<usize> {
        self.engine.position(*key)
    }
    fn selected(&self, row: usize) -> bool {
        self.table.model.selected(row)
    }
    fn multiple(&self) -> bool {
        self.table.model.multiple()
    }
    fn press_ticks(&self) -> bool {
        self.table.core.specs.iter().any(|s| s.kind == Kind::Check)
    }
    fn group(&self, row: usize) -> usize {
        group_of(self.engine, row)
    }
    fn name(&self, row: usize) -> String {
        self.table.model.name(row).unwrap_or_default()
    }
    /// A key says which row moves and where to, which it cannot when others have it.
    fn allowed(&self, moved: &[usize], target: usize, _edge: DropEdge) -> bool {
        !moved
            .iter()
            .chain([&target])
            .any(|&row| self.engine.repeated(row))
    }
    fn revision(&self) -> u64 {
        self.engine.revision()
    }
    fn movable(&self) -> bool {
        self.any_view || self.engine.in_source_order()
    }
    fn grip(&self, pos: Point) -> Option<usize> {
        let core = &self.table.core;
        let body = core.body;
        let on_bar = self
            .table
            .vbar
            .hit_track(body, pos, core.scroll.y, core.height_of_content())
            || self.table.hbar.hit_track(
                core.with_bar(),
                pos,
                core.scroll.x,
                body.width() + core.columns.max_scroll(),
            );
        // A press on a box or an arrow is for that.
        let on_control = core
            .column_at(pos)
            .is_some_and(|column| core.specs[column].kind != Kind::Data);
        if on_bar || on_control {
            return None;
        }
        match core.line(core.line_at(pos)?) {
            super::grid::Line::Row(row) if self.table.model.enabled(row) => Some(row),
            _ => None,
        }
    }
    fn body(&self) -> Rect {
        self.table.core.body
    }
    fn rect(&self, row: usize) -> Option<Rect> {
        row_rect(self.table, row)
    }
    fn row_at(&self, pos: Point) -> Option<usize> {
        let core = &self.table.core;
        let last = self.len().checked_sub(1)?;
        match core.line_at(pos) {
            Some(line) => match core.line(line) {
                super::grid::Line::Row(row) => Some(row),
                _ => None,
            },
            None => (pos.y >= self.rect(last)?.y1).then_some(last),
        }
    }
    fn offset(&self) -> Point {
        self.table.core.scroll
    }
    fn max_offset(&self) -> Point {
        self.table.core.max_offset()
    }
    fn scroll_to(&mut self, offset: Point) -> bool {
        self.table.scroll_by_user(offset)
    }
    fn cursor(&self) -> Option<usize> {
        // Not while the keyboard is up in the header.
        match self.table.core.header_cursor {
            Some(_) => None,
            None => self.table.cursor_row(),
        }
    }
    fn set_cursor(&mut self, row: usize) {
        self.table.set_cursor_row(row);
    }
    fn reveal(&mut self, row: usize) {
        if let Some(line) = self.table.core.line_of_row(row) {
            self.table.core.ensure_line(line);
        }
    }
}

/// Splits the plugin so that the rows can borrow the table next to the gesture.
macro_rules! rows {
    ($plugin:ident, $table:expr) => {
        TableRows {
            table: $table,
            engine: &$plugin.engine,
            any_view: $plugin.any_view,
        }
    };
}

impl Plugin for TableReorder {
    fn localize(&mut self, localization: &Localization) {
        self.drag.localize(localization);
    }

    #[cfg(feature = "a11y")]
    fn semantics(&self, _table: &Inner, nodes: &mut Vec<sagui_core::tree::SemanticChild>) {
        if self.any_view || self.engine.in_source_order() {
            // Rows, not their cells.
            for child in nodes {
                if child.key.starts_with("r:") && !child.key.contains('/') {
                    self.drag.offer(&mut child.node, false);
                }
            }
        }
    }

    fn sync(&mut self, table: &mut Inner) {
        self.drag.refreshed(&rows!(self, table));
    }

    fn event(
        &mut self,
        table: &mut Inner,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        let mut rows = rows!(self, table);
        self.drag.event(&mut rows, cx, event, state)
    }

    fn replay(&mut self) -> Option<Event> {
        self.drag.replay()
    }

    fn paint(&self, table: &Inner, cx: &mut PaintCx<'_>) {
        self.drag
            .paint(table.core.body, |row| row_rect(table, row), cx);
    }

    fn has_pending(&self) -> bool {
        self.drag.unsettled()
    }

    fn pending(&mut self, table: &mut Inner, cx: &mut Cx<'_>) {
        let mut rows = rows!(self, table);
        self.drag.settle(&mut rows, cx);
    }
}
