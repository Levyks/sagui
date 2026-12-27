//! `on_reorder` of a tree: its nodes, as [`crate::row_drag`] sees them.
//!
//! A row number here is an entry of the model, in preorder, so that selected
//! nodes in closed branches move with the rest.
use super::widget::TreeWidget;
use crate::drag::{DropEdge, drop_edge};
use crate::reorder::{MoveWords, Reorder, TreeStep, landed, order, tree_step, within};
use crate::row_drag::{RowDrag, Rows};
use sagui_core::held::RcFn;
use sagui_core::{
    event::{Event, Key, Propagation},
    geometry::{Point, Rect},
    localization::Localization,
    render::PaintCx,
    tree::{Cx, NodeFlags, UiTree, Widget},
};
use std::{hash::Hash, rc::Rc};

pub(super) type CanDrop<K> = Rc<Allow<K>>;
type Allow<K> = dyn Fn(&Reorder<K>) -> bool;

/// What `on_reorder` adds to the widget.
pub(super) trait TreeReorder {
    fn localize(&mut self, localization: &Localization);
    /// The nodes were walked again.
    fn sync(&mut self, tree: &mut TreeWidget);
    /// `Some` when the event was for reordering and goes no further.
    fn event(
        &mut self,
        tree: &mut TreeWidget,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Option<Propagation>;
    fn paint(&self, tree: &TreeWidget, cx: &mut PaintCx<'_>, bounds: Rect);
    fn unsettled(&self) -> bool;
    fn settle(&mut self, tree: &mut TreeWidget, cx: &mut Cx<'_>);
    #[cfg(feature = "a11y")]
    fn offer(&self, tree: &TreeWidget, node: &mut sagui_core::accesskit::Node);
}

/// Makes it. Only `on_reorder` names it, so other trees link no drag and drop.
pub(super) type Make<K> =
    Box<dyn FnOnce(&mut UiTree, Option<CanDrop<K>>, bool) -> Box<dyn TreeReorder>>;

pub(super) fn plugin<K: Clone + Eq + Hash + 'static>(report: RcFn<dyn Fn(Reorder<K>)>) -> Make<K> {
    Box::new(move |tree, can_drop, any_view| {
        tree.use_drag_and_drop();
        let mut drag = RowDrag::new(report);
        drag.localize(tree.localization());
        Box::new(Plugin {
            drag,
            can_drop,
            any_view,
        })
    })
}

struct Plugin<K: 'static> {
    drag: RowDrag<K>,
    can_drop: Option<CanDrop<K>>,
    any_view: bool,
}

/// The tree's nodes for the length of one call.
struct Nodes<'a, K: 'static> {
    tree: &'a mut TreeWidget,
    can_drop: Option<&'a Allow<K>>,
    any_view: bool,
    /// Empty where nothing asks for geometry.
    bounds: Rect,
}

impl<K> Nodes<'_, K> {
    fn parent(&self, i: usize) -> Option<usize> {
        let e = &self.tree.model.entries[i];
        // A note is nobody's sibling.
        if e.note.is_some() {
            Some(usize::MAX)
        } else {
            e.parent
        }
    }

    fn siblings(&self, of: Option<usize>) -> Vec<usize> {
        (0..self.tree.model.entries.len())
            .filter(|&i| self.parent(i) == of)
            .collect()
    }

    /// Whether a node can have others dropped into it: a branch, or any node
    /// when the application says which with `can_drop`.
    fn holds(&self, i: usize) -> bool {
        self.tree.model.entries[i].branch(i) || self.can_drop.is_some()
    }

    /// Not into its own subtree, and not where it already is.
    fn changes(&self, moved: &[usize], target: usize, edge: DropEdge) -> bool {
        let entries = &self.tree.model.entries;
        if entries[target].note.is_some() || within(target, moved, |i| entries[i].parent) {
            return false;
        }
        let new_parent = match edge {
            DropEdge::Into => Some(target),
            _ => entries[target].parent,
        };
        if moved.iter().any(|&i| entries[i].parent != new_parent) {
            return true;
        }
        if edge == DropEdge::Into {
            return false;
        }
        let siblings = self.siblings(new_parent);
        let at = |i: usize| siblings.binary_search(&i).ok();
        let places: Vec<usize> = moved.iter().filter_map(|&i| at(i)).collect();
        at(target).is_some_and(|target| order(siblings.len(), &places, target, edge).is_some())
    }

    fn label(&self, i: usize) -> &str {
        &self.tree.model.entries[i].label
    }

    fn inside(&self, pos: usize) -> Rect {
        let i = self.tree.model.flat[pos];
        let depth = self.tree.model.entries[i].depth;
        let parts = self.tree.parts(self.bounds, pos, depth, false);
        // The line starts where the level does.
        Rect::new(parts.arrow.x0, parts.row.y0, parts.row.x1, parts.row.y1)
    }
}

impl<K: Clone + Eq + Hash + 'static> Rows<K> for Nodes<'_, K> {
    fn len(&self) -> usize {
        self.tree.model.entries.len()
    }
    fn key(&self, row: usize) -> Option<K> {
        self.tree.items.key_ref(row)?.downcast_ref().cloned()
    }
    fn position(&self, key: &K) -> Option<usize> {
        self.tree.items.index_of(key)
    }
    fn selected(&self, row: usize) -> bool {
        self.tree.model.entries[row].note.is_none() && self.tree.items.is_selected(row)
    }
    fn multiple(&self) -> bool {
        self.tree.items.is_multiple()
    }
    fn press_ticks(&self) -> bool {
        self.tree.options.toggle_on_label_click && self.tree.has_checks()
    }
    fn name(&self, row: usize) -> String {
        self.label(row).to_owned()
    }
    fn revision(&self) -> u64 {
        self.tree.items.revision()
    }
    fn movable(&self) -> bool {
        self.any_view || !(self.tree.items.is_remote() || self.tree.is_filtering())
    }
    fn grip(&self, pos: Point) -> Option<usize> {
        let tree = &self.tree;
        if tree.on_scrollbar(self.bounds, pos) {
            return None;
        }
        let row = tree.row_at(self.bounds, pos.y)?;
        let &i = tree.model.flat.get(row)?;
        let e = &tree.model.entries[i];
        let parts = tree.parts(self.bounds, row, e.depth, e.icon.is_some());
        // A press on the arrow or the box is for that.
        let on_control = parts.arrow.contains(pos) && e.branch(i) || parts.check.contains(pos);
        (e.enabled && e.note.is_none() && !on_control).then_some(i)
    }
    fn body(&self) -> Rect {
        self.bounds
    }
    fn rect(&self, row: usize) -> Option<Rect> {
        Some(self.inside(self.tree.row_position(row)?))
    }
    fn row_at(&self, pos: Point) -> Option<usize> {
        let tree = &self.tree;
        let last = tree.model.flat.len().checked_sub(1)?;
        let row = match tree.row_at(self.bounds, pos.y) {
            Some(row) => row,
            None if pos.y >= self.inside(last).y1 => last,
            None => return None,
        };
        tree.model.flat.get(row).copied()
    }
    fn offset(&self) -> Point {
        Point::new(0., self.tree.scroll)
    }
    fn max_offset(&self) -> Point {
        self.tree.max_offset()
    }
    fn scroll_to(&mut self, offset: Point) -> bool {
        self.tree.scroll_by_user(offset.y)
    }
    fn cursor(&self) -> Option<usize> {
        self.tree.current
    }
    fn set_cursor(&mut self, row: usize) {
        self.tree.current = Some(row);
    }
    fn reveal(&mut self, row: usize) {
        if let Some(pos) = self.tree.row_position(row) {
            self.tree.scroll_to_show(pos);
        }
    }

    fn moved_with(&self, row: usize) -> Vec<usize> {
        if !(self.multiple() && self.selected(row)) {
            return vec![row];
        }
        let entries = &self.tree.model.entries;
        let chosen: Vec<usize> = (0..entries.len()).filter(|&i| self.selected(i)).collect();
        // A node takes what is under it: only the topmost are moved.
        chosen
            .iter()
            .copied()
            .filter(|&i| {
                !entries[i]
                    .parent
                    .is_some_and(|p| within(p, &chosen, |i| entries[i].parent))
            })
            .collect()
    }

    fn aim(&self, pos: Point, moved: &[usize]) -> Option<(usize, DropEdge)> {
        let mut target = self.row_at(pos)?;
        let mut edge = drop_edge(pos.y, self.rect(target)?, self.holds(target));
        // Just below an open branch is its first child, not after its subtree.
        if edge == DropEdge::After {
            let row = self.tree.row_position(target)?;
            if let Some(&next) = self.tree.model.flat.get(row + 1)
                && self.tree.model.entries[next].parent == Some(target)
                && self.tree.model.entries[next].note.is_none()
            {
                (target, edge) = (next, DropEdge::Before);
            }
        }
        self.changes(moved, target, edge).then_some((target, edge))
    }

    fn moves_with(&self, key: Key) -> bool {
        matches!(key, Key::Up | Key::Down | Key::Left | Key::Right)
    }

    fn step(&self, moved: &[usize], key: Key) -> Option<(usize, DropEdge)> {
        let (&first, &last) = (moved.first()?, moved.last()?);
        let (at, step) = match key {
            Key::Up => (first, TreeStep::Up),
            Key::Down => (last, TreeStep::Down),
            Key::Left => (first, TreeStep::Outdent),
            _ => (first, TreeStep::Indent),
        };
        let (target, edge) = tree_step(self.len(), at, step, |i| self.parent(i))?;
        if edge == DropEdge::Into && !self.holds(target) {
            return None;
        }
        self.changes(moved, target, edge).then_some((target, edge))
    }

    fn allowed(&self, moved: &[usize], target: usize, edge: DropEdge) -> bool {
        // A key says which node moves and where to, which it cannot when others
        // have it.
        let items = &self.tree.items;
        if moved.iter().chain([&target]).any(|&i| items.repeated(i)) {
            return false;
        }
        let Some(can_drop) = self.can_drop else {
            return true;
        };
        let moved = moved.iter().filter_map(|&i| self.key(i)).collect();
        self.key(target).is_some_and(|target| {
            can_drop(&Reorder {
                moved,
                target,
                edge,
            })
        })
    }

    fn outcome(
        &self,
        words: &MoveWords,
        at: &[Option<usize>],
        target: Option<usize>,
        edge: DropEdge,
        name: &str,
    ) -> Option<String> {
        let target = target?;
        let entries = &self.tree.model.entries;
        if edge == DropEdge::Into {
            let inside = at
                .iter()
                .all(|at| at.is_some_and(|i| entries[i].parent == Some(target)));
            return inside.then(|| words.moved_into(name, at.len(), self.label(target)));
        }
        let siblings = self.siblings(entries[target].parent);
        let place = |i: usize| siblings.binary_search(&i).ok();
        let places: Vec<_> = at.iter().map(|at| at.and_then(place)).collect();
        let first = landed(&places, place(target), edge)?;
        Some(words.moved(name, at.len(), first + 1, siblings.len()))
    }

    /// Opens what the node is in now, so that it is seen.
    fn follow(&mut self, row: usize, _edge: DropEdge) {
        let mut above = self.tree.model.entries[row].parent;
        while let Some(i) = above {
            if !self.tree.model.entries[i].open {
                self.tree.set_open(i, true);
            }
            above = self.tree.model.entries[i].parent;
        }
        self.tree.current = Some(row);
        self.reveal(row);
    }
}

/// Lets the nodes borrow the widget next to the gesture.
macro_rules! nodes {
    ($plugin:ident, $tree:expr, $bounds:expr) => {
        Nodes {
            tree: $tree,
            can_drop: $plugin.can_drop.as_deref(),
            any_view: $plugin.any_view,
            bounds: $bounds,
        }
    };
}

impl<K: Clone + Eq + Hash + 'static> TreeReorder for Plugin<K> {
    #[cfg(feature = "a11y")]
    fn offer(&self, tree: &TreeWidget, node: &mut sagui_core::accesskit::Node) {
        if self.any_view || !(tree.items.is_remote() || tree.is_filtering()) {
            self.drag.offer(node, true);
        }
    }

    fn localize(&mut self, localization: &Localization) {
        self.drag.localize(localization);
    }

    fn sync(&mut self, tree: &mut TreeWidget) {
        self.drag.refreshed(&nodes!(self, tree, Rect::ZERO));
    }

    fn event(
        &mut self,
        tree: &mut TreeWidget,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Option<Propagation> {
        let mut nodes = nodes!(self, tree, bounds);
        let taken = self.drag.event(&mut nodes, cx, event, state);
        if taken.is_none()
            && let Some(press) = self.drag.replay()
        {
            // The tree has no plugin meanwhile, which would hold it back again.
            tree.event(cx, &press, bounds, state);
        }
        taken
    }

    fn paint(&self, tree: &TreeWidget, cx: &mut PaintCx<'_>, bounds: Rect) {
        self.drag.paint(
            bounds,
            |i| {
                let pos = tree.row_position(i)?;
                let depth = tree.model.entries[i].depth;
                let parts = tree.parts(bounds, pos, depth, false);
                Some(Rect::new(
                    parts.arrow.x0,
                    parts.row.y0,
                    parts.row.x1,
                    parts.row.y1,
                ))
            },
            cx,
        );
    }

    fn unsettled(&self) -> bool {
        self.drag.unsettled()
    }

    fn settle(&mut self, tree: &mut TreeWidget, cx: &mut Cx<'_>) {
        let mut nodes = nodes!(self, tree, Rect::ZERO);
        self.drag.settle(&mut nodes, cx);
    }
}
