//! `on_reorder` of a list: its rows, as [`crate::row_drag`] sees them.
use crate::engine::Engine;
use crate::list::ListModel;
use crate::reorder::Reorder;
use crate::row_drag::{RowDrag, Rows, group_of};
use crate::virtual_rows::VirtualRows;
use sagui_core::{
    event::{Event, Propagation},
    geometry::{Point, Rect},
    localization::Localization,
    render::PaintCx,
    tree::{Cx, NodeFlags, UiTree},
};
use std::{hash::Hash, rc::Rc};

/// What `on_reorder` adds to a pane.
pub(crate) trait PaneReorder {
    fn localize(&mut self, localization: &Localization);
    /// The rows were read again.
    fn sync(&mut self, model: &mut dyn ListModel, rows: &mut VirtualRows);
    /// `Some` when the event was for reordering and goes no further.
    fn event(
        &mut self,
        model: &mut dyn ListModel,
        rows: &mut VirtualRows,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation>;
    fn paint(&self, rows: &VirtualRows, cx: &mut PaintCx<'_>);
    fn unsettled(&self) -> bool;
    fn settle(&mut self, model: &mut dyn ListModel, rows: &mut VirtualRows, cx: &mut Cx<'_>);
    #[cfg(feature = "a11y")]
    fn offer(&self, node: &mut sagui_core::accesskit::Node);
}

/// Makes it. Only `on_reorder` names it, so other lists link no drag and drop.
pub(crate) type Make<T, K> =
    Box<dyn FnOnce(&mut UiTree, Engine<T, K>, bool) -> Box<dyn PaneReorder>>;

pub(crate) fn plugin<T: 'static, K: Clone + Eq + Hash + 'static>(
    report: Rc<dyn Fn(Reorder<K>)>,
) -> Make<T, K> {
    Box::new(move |tree, engine, any_view| {
        tree.use_drag_and_drop();
        let mut drag = RowDrag::new(report);
        drag.localize(tree.localization());
        Box::new(ListReorder {
            engine,
            any_view,
            drag,
        })
    })
}

struct ListReorder<T: 'static, K: 'static> {
    engine: Engine<T, K>,
    any_view: bool,
    drag: RowDrag<K>,
}

/// The pane's rows for the length of one call.
struct PaneRows<'a, T: 'static, K: 'static> {
    model: &'a mut dyn ListModel,
    rows: &'a mut VirtualRows,
    engine: &'a Engine<T, K>,
    any_view: bool,
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Rows<K> for PaneRows<'_, T, K> {
    fn len(&self) -> usize {
        self.model.len()
    }
    fn key(&self, row: usize) -> Option<K> {
        self.engine.with(|rows| rows.key(row).cloned())
    }
    fn position(&self, key: &K) -> Option<usize> {
        self.engine.with(|rows| rows.position(key))
    }
    fn selected(&self, row: usize) -> bool {
        self.model.selected(row)
    }
    fn multiple(&self) -> bool {
        self.model.multiple()
    }
    fn group(&self, row: usize) -> usize {
        group_of(self.engine, row)
    }
    fn name(&self, row: usize) -> String {
        self.model.label(row).unwrap_or_default()
    }
    fn revision(&self) -> u64 {
        self.engine.revision()
    }
    fn movable(&self) -> bool {
        self.any_view || self.engine.in_source_order()
    }
    fn grip(&self, pos: Point) -> Option<usize> {
        if self.rows.on_scrollbar(pos) {
            return None;
        }
        self.rows
            .item_at(pos)
            .filter(|&row| self.model.enabled(row))
    }
    fn body(&self) -> Rect {
        self.rows.viewport
    }
    fn rect(&self, row: usize) -> Option<Rect> {
        (row < self.model.len()).then(|| self.rows.item_rect(row))
    }
    fn row_at(&self, pos: Point) -> Option<usize> {
        let last = self.model.len().checked_sub(1)?;
        self.rows
            .item_at(pos)
            .or_else(|| (pos.y >= self.rows.item_rect(last).y1).then_some(last))
    }
    fn offset(&self) -> Point {
        Point::new(0., self.rows.offset())
    }
    fn max_offset(&self) -> Point {
        Point::new(0., self.rows.max_scroll())
    }
    fn scroll_to(&mut self, offset: Point) -> bool {
        self.rows.scroll_to(offset.y)
    }
    fn cursor(&self) -> Option<usize> {
        self.model.cursor()
    }
    fn set_cursor(&mut self, row: usize) {
        self.model.set_cursor(row);
    }
    fn choose(&mut self, row: usize) {
        self.model.choose(row, false, false);
    }
    fn reveal(&mut self, row: usize) {
        self.rows.reveal(row);
    }
}

/// Lets the rows borrow the pane next to the gesture.
macro_rules! pane {
    ($plugin:ident, $model:expr, $rows:expr) => {
        PaneRows {
            model: $model,
            rows: $rows,
            engine: &$plugin.engine,
            any_view: $plugin.any_view,
        }
    };
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> PaneReorder for ListReorder<T, K> {
    fn localize(&mut self, localization: &Localization) {
        self.drag.localize(localization);
    }

    #[cfg(feature = "a11y")]
    fn offer(&self, node: &mut sagui_core::accesskit::Node) {
        if self.any_view || self.engine.in_source_order() {
            self.drag.offer(node, false);
        }
    }

    fn sync(&mut self, model: &mut dyn ListModel, rows: &mut VirtualRows) {
        self.drag.refreshed(&pane!(self, model, rows));
    }

    fn event(
        &mut self,
        model: &mut dyn ListModel,
        rows: &mut VirtualRows,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        let mut pane = pane!(self, model, rows);
        self.drag.event(&mut pane, cx, event, state)
    }

    fn paint(&self, rows: &VirtualRows, cx: &mut PaintCx<'_>) {
        self.drag
            .paint(rows.viewport, |row| Some(rows.item_rect(row)), cx);
    }

    fn unsettled(&self) -> bool {
        self.drag.unsettled()
    }

    fn settle(&mut self, model: &mut dyn ListModel, rows: &mut VirtualRows, cx: &mut Cx<'_>) {
        let mut pane = pane!(self, model, rows);
        self.drag.settle(&mut pane, cx);
    }
}
