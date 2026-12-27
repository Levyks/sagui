//! Reordering by drag or keyboard: what a move is, and the index arithmetic that
//! lists, tables, trees and tabs share. The application owns the data, so a widget
//! only reports the move.

use crate::drag::DropEdge;
use crate::engine::{AnyKey, Names};
use sagui_core::held::RcFn;
use sagui_core::localization::{Localization, Message};
use std::{hash::Hash, rc::Rc};

/// Tells the application of a move in its own keys.
pub(crate) fn typed<K: Clone + Eq + Hash + 'static>(
    report: impl Fn(Reorder<K>) + 'static,
    names: &Names<K>,
) -> RcFn<dyn Fn(Reorder<AnyKey>)> {
    let names = names.clone();
    RcFn::new(Rc::new(move |reorder| {
        if let Some(target) = names.get(reorder.target) {
            let moved = reorder.moved.iter().filter_map(|&key| names.get(key));
            report(Reorder::new(moved.collect(), target, reorder.edge));
        }
    }))
}

/// A move the user asked for, in keys: put `moved` next to `target`.
///
/// Handed to `on_reorder`. Nothing has changed yet: apply it to your data, or ignore
/// it to refuse it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Reorder<K> {
    /// The keys to move, in the order they are shown in.
    pub moved: Vec<K>,
    /// The item they go next to. Never one of `moved`.
    pub target: K,
    /// Before or after `target`, or [`DropEdge::Into`] it, which only trees report.
    pub edge: DropEdge,
}

impl<K> Reorder<K> {
    /// The move of `moved` to the `edge` of `target`.
    pub fn new(moved: Vec<K>, target: K, edge: DropEdge) -> Self {
        Self {
            moved,
            target,
            edge,
        }
    }
}

impl<K: Eq + Hash> Reorder<K> {
    /// Applies the move to a flat list whose items are told apart by `key`. Returns
    /// whether it could: not for [`DropEdge::Into`], nor if the target is gone.
    pub fn apply<T>(&self, items: &mut Vec<T>, key: impl Fn(&T) -> K) -> bool {
        if self.edge == DropEdge::Into {
            return false;
        }
        let moved: sagui_core::map::Set<&K> = self.moved.iter().collect();
        if moved.contains(&self.target) || !items.iter().any(|i| key(i) == self.target) {
            return false;
        }
        let (mut taken, mut rest) = (Vec::new(), Vec::with_capacity(items.len()));
        for item in items.drain(..) {
            if moved.contains(&key(&item)) {
                taken.push(item);
            } else {
                rest.push(item);
            }
        }
        let at = rest.iter().position(|i| key(i) == self.target).unwrap_or(0)
            + usize::from(self.edge == DropEdge::After);
        rest.splice(at..at, taken);
        *items = rest;
        true
    }
}

/// The order after moving `moved` (ascending) next to `target`, as old positions.
/// `None` if nothing would change, or `target` is one of the moved.
pub(crate) fn order(
    len: usize,
    moved: &[usize],
    target: usize,
    edge: DropEdge,
) -> Option<Vec<usize>> {
    if edge == DropEdge::Into || target >= len || moved.binary_search(&target).is_ok() {
        return None;
    }
    let mut order: Vec<usize> = (0..len)
        .filter(|i| moved.binary_search(i).is_err())
        .collect();
    let at = order.iter().position(|&i| i == target)? + usize::from(edge == DropEdge::After);
    order.splice(at..at, moved.iter().copied());
    (!order.iter().copied().eq(0..len)).then_some(order)
}

/// Whether the source now shows a reported move: the positions of the moved items,
/// in the order reported, and of the target. Returns the position of the first.
pub(crate) fn landed(
    moved: &[Option<usize>],
    target: Option<usize>,
    edge: DropEdge,
) -> Option<usize> {
    let target = target?;
    let first = match edge {
        DropEdge::Before => target.checked_sub(moved.len())?,
        DropEdge::After => target + 1,
        DropEdge::Into => return None,
    };
    let there = moved
        .iter()
        .enumerate()
        .all(|(i, at)| *at == Some(first + i));
    (there && !moved.is_empty()).then_some(first)
}

/// Where one step of the keyboard takes `moved` (ascending): before the item above
/// them, or after the one below. Rows that are apart are gathered together.
pub(crate) fn step(len: usize, moved: &[usize], forward: bool) -> Option<(usize, DropEdge)> {
    let (&first, &last) = (moved.first()?, moved.last()?);
    let apart = |i: &usize| moved.binary_search(i).is_err();
    let found = if forward {
        (last + 1..len)
            .next()
            .map(|i| (i, DropEdge::After))
            .or_else(|| {
                (first..last)
                    .rev()
                    .find(apart)
                    .map(|i| (i, DropEdge::After))
            })
    } else {
        first
            .checked_sub(1)
            .map(|i| (i, DropEdge::Before))
            .or_else(|| (first..last).find(apart).map(|i| (i, DropEdge::Before)))
    };
    found.filter(|&(target, edge)| order(len, moved, target, edge).is_some())
}

/// A keyboard move of one tree node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TreeStep {
    Up,
    Down,
    /// To the level of the parent, just after it.
    Outdent,
    /// Into the sibling above.
    Indent,
}

/// Where `step` takes node `at`, among `len` nodes numbered in preorder.
pub(crate) fn tree_step(
    len: usize,
    at: usize,
    step: TreeStep,
    parent: impl Fn(usize) -> Option<usize>,
) -> Option<(usize, DropEdge)> {
    let sibling = |i: &usize| parent(*i) == parent(at);
    match step {
        TreeStep::Up => (0..at).rev().find(sibling).map(|i| (i, DropEdge::Before)),
        TreeStep::Down => (at + 1..len).find(sibling).map(|i| (i, DropEdge::After)),
        TreeStep::Outdent => parent(at).map(|i| (i, DropEdge::After)),
        TreeStep::Indent => (0..at).rev().find(sibling).map(|i| (i, DropEdge::Into)),
    }
}

/// Whether `node` is one of `moved` or under one, where nothing may be dropped.
pub(crate) fn within(
    node: usize,
    moved: &[usize],
    parent: impl Fn(usize) -> Option<usize>,
) -> bool {
    std::iter::successors(Some(node), |&i| parent(i)).any(|i| moved.contains(&i))
}

/// The sentences said after a move, in the app's language.
#[derive(Default)]
pub(crate) struct MoveWords {
    one: String,
    many: String,
    unnamed: String,
    into: String,
    many_into: String,
    #[cfg(feature = "a11y")]
    steps: [String; 4],
    #[cfg(feature = "a11y")]
    sideways: [String; 2],
}

impl MoveWords {
    pub(crate) fn localize(&mut self, localization: &Localization) {
        self.one = localization.message(Message::ReorderMoved).to_owned();
        self.many = localization.message(Message::ReorderMovedMany).to_owned();
        self.unnamed = localization
            .message(Message::ReorderMovedUnnamed)
            .to_owned();
        self.into = localization.message(Message::ReorderMovedInto).to_owned();
        self.many_into = localization
            .message(Message::ReorderMovedManyInto)
            .to_owned();
        #[cfg(feature = "a11y")]
        {
            self.steps = [
                Message::MoveUp,
                Message::MoveDown,
                Message::MoveOut,
                Message::MoveIntoAbove,
            ]
            .map(|message| localization.message(message).to_owned());
            self.sideways = [Message::MoveLeft, Message::MoveRight]
                .map(|message| localization.message(message).to_owned());
        }
    }

    /// Offers one place back or on for a tab header.
    #[cfg(feature = "a11y")]
    pub(crate) fn offer_tab(&self, node: &mut sagui_core::accesskit::Node, vertical: bool) {
        let (ids, names) = if vertical {
            ([actions::UP, actions::DOWN], &self.steps[..2])
        } else {
            ([actions::LEFT, actions::RIGHT], &self.sideways[..])
        };
        for (id, name) in ids.into_iter().zip(names) {
            actions::offer(node, id, name);
        }
    }

    /// Offers the moves of Alt and the arrows as custom actions on a row. With
    /// `levels`, those of a tree too.
    #[cfg(feature = "a11y")]
    pub(crate) fn offer(&self, node: &mut sagui_core::accesskit::Node, levels: bool) {
        let ids = [actions::UP, actions::DOWN, actions::OUT, actions::INTO];
        for (id, name) in ids.into_iter().zip(&self.steps) {
            if levels || id <= actions::DOWN {
                actions::offer(node, id, name);
            }
        }
    }

    /// For a move into another item, in a tree.
    pub(crate) fn moved_into(&self, name: &str, count: usize, target: &str) -> String {
        let template = if count == 1 {
            &self.into
        } else {
            &self.many_into
        };
        // The target last, so that braces in a name are left as they are.
        let (before, after) = template.split_once("{target}").unwrap_or((template, ""));
        let fill = |part: &str| {
            part.replace("{count}", &count.to_string())
                .replace("{name}", name)
        };
        format!("{}{target}{}", fill(before), fill(after))
    }

    /// `position` counts from one. `name` is used when a single item moved, and
    /// may be empty for one without a text.
    pub(crate) fn moved(&self, name: &str, count: usize, position: usize, total: usize) -> String {
        let template = match count {
            1 if name.is_empty() => &self.unnamed,
            1 => &self.one,
            _ => &self.many,
        };
        template
            .replace("{count}", &count.to_string())
            .replace("{position}", &position.to_string())
            .replace("{total}", &total.to_string())
            // Last, so that a name with braces in it is left as it is.
            .replace("{name}", name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DropEdge::{After, Before, Into};

    #[test]
    fn a_move_gathers_the_rows_next_to_the_target() {
        assert_eq!(order(5, &[0], 2, After), Some(vec![1, 2, 0, 3, 4]));
        assert_eq!(order(5, &[4], 0, Before), Some(vec![4, 0, 1, 2, 3]));
        assert_eq!(order(5, &[0, 3], 2, Before), Some(vec![1, 0, 3, 2, 4]));
        assert_eq!(order(5, &[1, 2], 4, After), Some(vec![0, 3, 4, 1, 2]));
    }

    #[test]
    fn a_move_that_changes_nothing_is_none() {
        assert_eq!(order(3, &[1], 0, After), None);
        assert_eq!(order(3, &[1], 2, Before), None);
        assert_eq!(order(3, &[1], 1, Before), None);
        assert_eq!(order(3, &[0, 1], 1, After), None);
        assert_eq!(order(3, &[], 1, After), None);
        assert_eq!(order(3, &[0], 3, After), None);
        assert_eq!(order(3, &[0], 1, Into), None);
    }

    #[test]
    fn a_move_has_landed_when_the_items_sit_next_to_the_target() {
        assert_eq!(landed(&[Some(3)], Some(2), After), Some(3));
        assert_eq!(landed(&[Some(0), Some(1)], Some(2), Before), Some(0));
        assert_eq!(landed(&[Some(3), Some(4)], Some(2), After), Some(3));
        // Ignored, applied elsewhere, gathered in another order, or gone.
        assert_eq!(landed(&[Some(0)], Some(2), After), None);
        assert_eq!(landed(&[Some(4), Some(3)], Some(2), After), None);
        assert_eq!(landed(&[None], Some(2), After), None);
        assert_eq!(landed(&[Some(1)], None, Before), None);
        assert_eq!(landed(&[Some(0)], Some(0), Before), None);
    }

    #[test]
    fn the_keyboard_moves_one_step_and_stops_at_the_ends() {
        assert_eq!(step(4, &[2], false), Some((1, Before)));
        assert_eq!(step(4, &[2], true), Some((3, After)));
        assert_eq!(step(4, &[1, 2], false), Some((0, Before)));
        assert_eq!(step(4, &[1, 2], true), Some((3, After)));
        assert_eq!(step(4, &[0], false), None);
        assert_eq!(step(4, &[3], true), None);
        assert_eq!(step(4, &[0, 1], false), None);
        assert_eq!(step(4, &[], true), None);
    }

    #[test]
    fn rows_that_are_apart_are_gathered_by_the_keyboard() {
        assert_eq!(step(5, &[2, 4], false), Some((1, Before)));
        assert_eq!(step(5, &[1, 3], true), Some((4, After)));
        // Already at the end: they close up there.
        assert_eq!(step(5, &[0, 2], false), Some((1, Before)));
        assert_eq!(step(5, &[2, 4], true), Some((3, After)));
    }

    /// 0 { 1 { 2 } 3 } 4
    fn parent(i: usize) -> Option<usize> {
        [None, Some(0), Some(1), Some(0), None][i]
    }

    #[test]
    fn tree_steps_stay_among_siblings_or_change_level() {
        use TreeStep::*;
        assert_eq!(tree_step(5, 3, Up, parent), Some((1, Before)));
        assert_eq!(tree_step(5, 1, Down, parent), Some((3, After)));
        assert_eq!(tree_step(5, 0, Down, parent), Some((4, After)));
        assert_eq!(tree_step(5, 1, Up, parent), None);
        assert_eq!(tree_step(5, 3, Down, parent), None);
        assert_eq!(tree_step(5, 2, Outdent, parent), Some((1, After)));
        assert_eq!(tree_step(5, 0, Outdent, parent), None);
        assert_eq!(tree_step(5, 3, Indent, parent), Some((1, Into)));
        assert_eq!(tree_step(5, 1, Indent, parent), None);
    }

    #[test]
    fn nothing_goes_into_itself_or_below() {
        assert!(within(1, &[1], parent));
        assert!(within(2, &[1], parent));
        assert!(within(2, &[0], parent));
        assert!(!within(3, &[1], parent));
        assert!(!within(0, &[1], parent));
    }

    #[test]
    fn a_reorder_applies_to_a_list_by_key() {
        let mut items = vec!["a", "b", "c", "d"];
        let gathered = Reorder {
            moved: vec!["a", "c"],
            target: "d",
            edge: After,
        };
        assert!(gathered.apply(&mut items, |s| *s));
        assert_eq!(items, ["b", "d", "a", "c"]);
        let inside = Reorder {
            moved: vec!["a"],
            target: "d",
            edge: Into,
        };
        assert!(!inside.apply(&mut items, |s| *s));
        let gone = Reorder {
            moved: vec!["a"],
            target: "z",
            edge: Before,
        };
        assert!(!gone.apply(&mut items, |s| *s));
        assert_eq!(items, ["b", "d", "a", "c"]);
    }

    #[cfg(feature = "locale-en")]
    #[test]
    fn a_move_is_said_in_words() {
        let mut words = MoveWords::default();
        words.localize(&sagui_core::localization::packs::english());
        assert_eq!(
            words.moved("Report", 1, 2, 5),
            "Moved Report to position 2 of 5"
        );
        assert_eq!(
            words.moved("Report", 3, 1, 5),
            "Moved 3 items to position 1 of 5"
        );
    }
}

/// The custom accessibility actions that controls offer for what otherwise
/// takes a drag or a key chord.
#[cfg(feature = "a11y")]
pub(crate) mod actions {
    use sagui_core::accesskit::{Action, CustomAction, Node};
    use sagui_core::event::{Event, Key, Modifiers};

    pub(crate) const UP: i32 = 1;
    pub(crate) const DOWN: i32 = 2;
    pub(crate) const OUT: i32 = 3;
    pub(crate) const INTO: i32 = 4;
    pub(crate) const LEFT: i32 = 5;
    pub(crate) const RIGHT: i32 = 6;
    pub(crate) const WIDEN: i32 = 7;
    pub(crate) const NARROW: i32 = 8;
    pub(crate) const CLOSE: i32 = 9;
    pub(crate) const NEXT_STRIP: i32 = 10;
    pub(crate) const PREVIOUS_STRIP: i32 = 11;

    pub(crate) fn offer(node: &mut Node, id: i32, name: &str) {
        let mut all = node.custom_actions().to_vec();
        all.push(CustomAction {
            id,
            description: name.into(),
        });
        node.set_custom_actions(all);
        node.add_action(Action::CustomAction);
    }

    /// The chord that does the same, for rows and column headers.
    pub(crate) fn key(id: i32) -> Option<Event> {
        let (key, modifiers) = match id {
            UP => (Key::Up, Modifiers::ALT),
            DOWN => (Key::Down, Modifiers::ALT),
            OUT => (Key::Left, Modifiers::ALT),
            INTO => (Key::Right, Modifiers::ALT),
            LEFT => (Key::Left, Modifiers::CTRL),
            RIGHT => (Key::Right, Modifiers::CTRL),
            WIDEN => (Key::Right, Modifiers::SHIFT),
            NARROW => (Key::Left, Modifiers::SHIFT),
            _ => return None,
        };
        Some(Event::KeyDown { key, modifiers })
    }
}
