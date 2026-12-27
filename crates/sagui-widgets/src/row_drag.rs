//! Reordering rows by drag and by keyboard, for the widgets that show one item a
//! row. A widget describes its rows through [`Rows`]; this holds the gesture, the
//! drop mark and what is said afterwards. Only `on_reorder` creates it.

use crate::drag::{DropEdge, drop_edge, paint_drop_mark};
use crate::engine::Keyed;
use crate::reorder::{MoveWords, Reorder, landed, order, step};
use sagui_core::{
    event::{DragDropEffects, DragEvent, Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{Point, Rect},
    localization::Localization,
    render::PaintCx,
    tree::{Cx, DragSource, NodeFlags},
};
use std::{hash::Hash, rc::Rc};

/// The rows of a widget, numbered from the top. The defaults are those of a flat
/// list; a tree overrides them.
pub(crate) trait Rows<K> {
    fn len(&self) -> usize;
    fn key(&self, row: usize) -> Option<K>;
    fn position(&self, key: &K) -> Option<usize>;
    fn selected(&self, row: usize) -> bool;
    fn multiple(&self) -> bool;
    fn name(&self, row: usize) -> String;
    /// Changes when the rows do.
    fn revision(&self) -> u64;
    /// Whether rows can be moved at all now.
    fn movable(&self) -> bool;
    /// The enabled row under `pos`, if a press there may pick it up.
    fn grip(&self, pos: Point) -> Option<usize>;
    /// Where the rows show.
    fn body(&self) -> Rect;
    /// Where a row is drawn, on screen or not.
    fn rect(&self, row: usize) -> Option<Rect>;
    /// The row at this height, or the last one below them all.
    fn row_at(&self, pos: Point) -> Option<usize>;
    fn offset(&self) -> Point;
    fn max_offset(&self) -> Point;
    fn scroll_to(&mut self, offset: Point) -> bool;
    fn cursor(&self) -> Option<usize>;
    /// Puts the cursor on a row, leaving the selection.
    fn set_cursor(&mut self, row: usize);
    /// Scrolls a row into view.
    fn reveal(&mut self, row: usize);

    /// The group a row is in, for a list shown in groups.
    fn group(&self, _row: usize) -> usize {
        0
    }
    /// Whether a drop would change anything: the order, or the group, which a
    /// drop at the edge between two groups changes without passing a row.
    fn changes(&self, moved: &[usize], target: usize, edge: DropEdge) -> bool {
        order(self.len(), moved, target, edge).is_some()
            || !moved.contains(&target)
                && moved
                    .iter()
                    .any(|&row| self.group(row) != self.group(target))
    }
    /// Whether a plain press ticks or unticks, which a drag must not do.
    fn press_ticks(&self) -> bool {
        false
    }
    /// The row and what goes with it: the selection, if it is part of it.
    fn moved_with(&self, row: usize) -> Vec<usize> {
        if self.multiple() && self.selected(row) {
            (0..self.len()).filter(|&r| self.selected(r)).collect()
        } else {
            vec![row]
        }
    }
    /// Where a drop at `pos` would put `moved` (ascending), if that changes
    /// anything.
    fn aim(&self, pos: Point, moved: &[usize]) -> Option<(usize, DropEdge)> {
        let target = self.row_at(pos)?;
        let edge = drop_edge(pos.y, self.rect(target)?, false);
        self.changes(moved, target, edge).then_some((target, edge))
    }
    /// Whether this arrow with Alt moves rows.
    fn moves_with(&self, key: Key) -> bool {
        matches!(key, Key::Up | Key::Down)
    }
    /// Where that takes `moved`.
    fn step(&self, moved: &[usize], key: Key) -> Option<(usize, DropEdge)> {
        step(self.len(), moved, key == Key::Down)
    }
    /// Whether the application takes this move.
    fn allowed(&self, _moved: &[usize], _target: usize, _edge: DropEdge) -> bool {
        true
    }
    /// What to say of a move, if the rows now show it: `at` is where the moved
    /// ones are, in the order reported.
    fn outcome(
        &self,
        words: &MoveWords,
        at: &[Option<usize>],
        target: Option<usize>,
        edge: DropEdge,
        name: &str,
    ) -> Option<String> {
        let first = landed(at, target, edge)?;
        // Next to the target is not enough if it is across a group's edge.
        let group = self.group(target?);
        if at
            .iter()
            .any(|at| at.is_none_or(|row| self.group(row) != group))
        {
            return None;
        }
        Some(words.moved(name, at.len(), first + 1, self.len()))
    }
    /// Keeps a row that has just moved in view.
    fn follow(&mut self, row: usize, _edge: DropEdge) {
        self.reveal(row);
    }
}

/// Which of the engine's groups a row is in.
pub(crate) fn group_of<K>(engine: &Keyed<K>, row: usize) -> usize
where
    K: Clone + Eq + Hash + 'static,
{
    engine.with_groups(|groups| groups.partition_point(|&(first, _)| first <= row))
}

/// The rows being dragged. `owner` keeps one widget from taking another's.
struct Held<K> {
    owner: Rc<()>,
    keys: Vec<K>,
}

/// A move handed to the application and not yet seen in the rows.
struct Awaiting<K> {
    moved: Vec<K>,
    target: K,
    edge: DropEdge,
    name: String,
    revision: u64,
}

pub(crate) struct RowDrag<K> {
    owner: Rc<()>,
    words: MoveWords,
    mark: Option<(usize, DropEdge)>,
    report: Rc<dyn Fn(Reorder<K>)>,
    awaiting: Option<Awaiting<K>>,
    say: Option<String>,
    /// The first of the rows that just arrived, to scroll to.
    follow: Option<(K, DropEdge)>,
    /// A press kept from the widget, with the row it was on: it is the widget's
    /// when released without a drag.
    held: Option<(K, Event)>,
    replay: Option<Event>,
    dragging: bool,
}

impl<K: Clone + Eq + Hash + 'static> RowDrag<K> {
    #[cfg(feature = "a11y")]
    pub(crate) fn offer(&self, node: &mut sagui_core::accesskit::Node, levels: bool) {
        self.words.offer(node, levels);
    }

    pub fn new(report: Rc<dyn Fn(Reorder<K>)>) -> Self {
        Self {
            owner: Rc::new(()),
            words: MoveWords::default(),
            mark: None,
            report,
            awaiting: None,
            say: None,
            follow: None,
            held: None,
            replay: None,
            dragging: false,
        }
    }

    pub fn localize(&mut self, localization: &Localization) {
        self.words.localize(localization);
    }

    /// Starts a drag from the row at `pos`. Returns it.
    fn pick_up(&mut self, rows: &dyn Rows<K>, cx: &mut Cx<'_>, pos: Point) -> Option<usize> {
        if !rows.movable() {
            return None;
        }
        let row = rows.grip(pos)?;
        let moved = rows.moved_with(row);
        let keys: Vec<K> = moved.iter().filter_map(|&r| rows.key(r)).collect();
        let mut label = rows.name(row);
        match keys.len() {
            1 => {}
            n if label.is_empty() => label = n.to_string(),
            n => label = format!("{label} +{}", n - 1),
        }
        let held = Held {
            owner: self.owner.clone(),
            keys,
        };
        cx.start_drag(
            DragSource::new(held)
                .label(label)
                .effects(DragDropEffects::MOVE),
        );
        Some(row)
    }

    /// Whether `drag` is one of this widget's, over its rows.
    fn mine(&self, rows: &dyn Rows<K>, drag: &DragEvent) -> bool {
        rows.movable()
            && rows.body().contains(drag.pos)
            && drag
                .data
                .get::<Held<K>>()
                .is_some_and(|held| Rc::ptr_eq(&held.owner, &self.owner))
    }

    /// The moved rows and where a drop at `drag` would put them, if that changes
    /// anything.
    fn aim(&self, rows: &dyn Rows<K>, drag: &DragEvent) -> Option<(Vec<usize>, usize, DropEdge)> {
        let held = drag.data.get::<Held<K>>()?;
        let mut moved: Vec<usize> = held.keys.iter().filter_map(|k| rows.position(k)).collect();
        sagui_core::sort_usize(&mut moved);
        let (target, edge) = rows.aim(drag.pos, &moved)?;
        // A row still on its way has no key to report.
        rows.key(target)?;
        rows.allowed(&moved, target, edge)
            .then_some((moved, target, edge))
    }

    /// Reports a move to the application.
    fn report(
        &mut self,
        rows: &dyn Rows<K>,
        cx: &mut Cx<'_>,
        moved: &[usize],
        target: usize,
        edge: DropEdge,
    ) {
        let keys: Vec<K> = moved.iter().filter_map(|&r| rows.key(r)).collect();
        let (Some(target), Some(&first)) = (rows.key(target), moved.first()) else {
            return;
        };
        self.awaiting = Some(Awaiting {
            moved: keys.clone(),
            target: target.clone(),
            edge,
            name: rows.name(first),
            revision: rows.revision(),
        });
        // Last: it may write what the widget reads.
        (self.report)(Reorder {
            moved: keys,
            target,
            edge,
        });
        cx.request_layout();
    }

    /// `Some` when the event was for reordering and goes no further.
    pub fn event(
        &mut self,
        rows: &mut dyn Rows<K>,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                click_count,
                modifiers,
            } if modifiers.is_empty() => {
                self.held = None;
                let row = self.pick_up(rows, cx, *pos)?;
                // Pressing a selection must not narrow it before it can be
                // dragged, and a second press must not open what is then
                // dragged: both wait for the release.
                if *click_count > 1 || rows.press_ticks() || rows.multiple() && rows.selected(row) {
                    self.held = rows.key(row).map(|key| (key, event.clone()));
                    rows.set_cursor(row);
                    cx.request_layout();
                    return Some(Propagation::Stop);
                }
                None
            }
            Event::PointerUp { pos, .. } => {
                let (key, press) = self.held.take()?;
                rows.grip(*pos)
                    .filter(|&r| rows.position(&key) == Some(r))?;
                self.replay = Some(press);
                cx.request_layout();
                None
            }
            Event::LongPress { pos } => self.pick_up(rows, cx, *pos).map(|_| Propagation::Stop),
            Event::DragStart => {
                self.held = None;
                self.dragging = true;
                None
            }
            Event::DragOver(drag) => {
                if !self.mine(rows, drag) {
                    return None;
                }
                let mark = self.aim(rows, drag).map(|(_, row, edge)| (row, edge));
                if mark != self.mark {
                    self.mark = mark;
                    cx.request_paint();
                }
                cx.allow_drop(drag.effect);
                Some(Propagation::Stop)
            }
            Event::Drop(drag) => {
                self.mark = None;
                cx.request_paint();
                if !self.mine(rows, drag) {
                    return None;
                }
                if let Some((moved, target, edge)) = self.aim(rows, drag) {
                    self.report(rows, cx, &moved, target, edge);
                }
                Some(Propagation::Stop)
            }
            Event::DragLeave => {
                self.mark = None;
                cx.request_paint();
                None
            }
            Event::DragEnd { .. } => {
                self.dragging = false;
                self.mark = None;
                cx.request_paint();
                None
            }
            Event::DragScroll { pos, .. } => {
                if !self.dragging || !rows.body().contains(*pos) {
                    return None;
                }
                let next = event.drag_scroll(rows.body(), rows.offset(), rows.max_offset())?;
                if rows.scroll_to(next) {
                    cx.request_layout();
                }
                Some(Propagation::Stop)
            }
            Event::KeyDown { key, modifiers }
                if *modifiers == Modifiers::ALT
                    && state.contains(NodeFlags::FOCUSED)
                    && rows.moves_with(*key) =>
            {
                let cursor = rows.cursor()?;
                if !rows.movable() {
                    return None;
                }
                let moved = rows.moved_with(cursor);
                if let Some((target, edge)) = rows
                    .step(&moved, *key)
                    .filter(|&(target, edge)| rows.allowed(&moved, target, edge))
                {
                    self.report(rows, cx, &moved, target, edge);
                }
                Some(Propagation::Stop)
            }
            _ => None,
        }
    }

    /// The press the last event released, for the widget to handle as its own.
    pub fn replay(&mut self) -> Option<Event> {
        self.replay.take()
    }

    /// The rows were read again: note whether a reported move is in them.
    pub fn refreshed(&mut self, rows: &dyn Rows<K>) {
        if self
            .awaiting
            .as_ref()
            .is_none_or(|wait| wait.revision == rows.revision())
        {
            return;
        }
        let Some(wait) = self.awaiting.take() else {
            return;
        };
        let at: Vec<_> = wait.moved.iter().map(|k| rows.position(k)).collect();
        let target = rows.position(&wait.target);
        self.say = rows.outcome(&self.words, &at, target, wait.edge, &wait.name);
        if self.say.is_some() {
            self.follow = wait.moved.into_iter().next().map(|key| (key, wait.edge));
        }
    }

    /// Whether [`Self::settle`] has something to do.
    pub fn unsettled(&self) -> bool {
        self.say.is_some() || self.follow.is_some()
    }

    /// Once the widget has laid the new rows out: keeps the moved ones in view and
    /// says where they went.
    pub fn settle(&mut self, rows: &mut dyn Rows<K>, cx: &mut Cx<'_>) {
        if let Some((key, edge)) = self.follow.take()
            && let Some(row) = rows.position(&key)
        {
            rows.follow(row, edge);
            cx.request_layout();
        }
        if let Some(say) = self.say.take() {
            cx.announce(say);
        }
    }

    /// Draws where a drop would go, given the rows' area and where a row is.
    pub fn paint(
        &self,
        body: Rect,
        rect: impl FnOnce(usize) -> Option<Rect>,
        cx: &mut PaintCx<'_>,
    ) {
        let Some((row, edge)) = self.mark else {
            return;
        };
        let Some(rect) = rect(row) else {
            return;
        };
        // Whole at the very top and bottom of the rows, too.
        let room = f64::from(cx.theme().button.focus_width) * 0.5;
        let y0 = rect.y0.max(body.y0 + room);
        let row = Rect::new(rect.x0, y0, rect.x1, rect.y1.min(body.y1 - room).max(y0));
        cx.with_clip(body, |cx| paint_drop_mark(cx, row, edge));
    }
}
