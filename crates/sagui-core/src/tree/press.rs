//! A press belongs to what was pressed. While the pointer has not moved since, what
//! it does goes to the pressed node, moved along with that node wherever layout has
//! put it.

use super::UiTree;
use crate::event::MouseButton;
use crate::geometry::{Point, Rect};
use crate::id::NodeId;

/// How far the pointer may wander before it counts as moved, as before a drag.
pub(super) const SLOP: f64 = 4.0;

#[derive(Clone, Copy)]
pub(super) struct Press {
    pub(super) button: MouseButton,
    pub(super) pos: Point,
    pub(super) target: NodeId,
    /// The target's parent and bounds at the press.
    pub(super) parent: Option<NodeId>,
    was: Rect,
    /// Neither the pointer has moved nor has anything been scrolled.
    pub(super) rested: bool,
}

impl UiTree {
    pub(super) fn press_on(&self, target: NodeId, pos: Point, button: MouseButton) -> Press {
        let node = &self.nodes[target];
        Press {
            button,
            pos,
            target,
            parent: node.parent,
            was: node.bounds,
            rested: true,
        }
    }

    /// A finger came down at `pos`: its tap or long press goes to what is there.
    pub(crate) fn touch_press(&mut self, pos: Point) {
        self.prepare_dispatch();
        self.press = self
            .hit_test(pos)
            .map(|hit| self.press_on(hit, pos, MouseButton::Left));
    }

    /// What was pressed and where that point is now, or `None` if it went, was
    /// hidden or can no longer be used. With nothing pressed it is `pos` still.
    pub(crate) fn pressed_point(&mut self, pos: Point) -> Option<(Option<NodeId>, Point)> {
        self.prepare_dispatch();
        let Some(press) = self.press else {
            return Some((None, pos));
        };
        let id = press.target;
        (self.can_interact(id) && self.is_shown(id))
            .then(|| (Some(id), self.moved_with(&press, press.pos)))
    }

    /// `pos` moved by as much as the pressed node has moved since the press. It stays
    /// inside the node, which was pressed inside, also when the node shrank.
    #[inline(never)]
    pub(super) fn moved_with(&self, press: &Press, pos: Point) -> Point {
        let Some(now) = self.nodes.get(press.target).map(|node| node.bounds) else {
            return pos;
        };
        let mut at = pos + (now.origin() - press.was.origin());
        at.x = at.x.min(now.x1 - 0.01).max(now.x0);
        at.y = at.y.min(now.y1 - 0.01).max(now.y0);
        at
    }

    /// The click a press on `press` counts as, given the host's `count`: a second or
    /// third click needs the node of the one before. When that node was rebuilt, a
    /// press within its parent will do.
    pub(super) fn click_count(&self, press: &Press, count: u8) -> u8 {
        // With no press before, there is only the host's word to go by.
        let Some((target, parent, before)) = self.last_click else {
            return count;
        };
        let same = if self.nodes.contains_key(target) {
            press.target == target
        } else {
            parent.is_some_and(|parent| self.is_descendant_of(press.target, parent))
        };
        if same {
            count.min(before.saturating_add(1))
        } else {
            1
        }
    }
}
