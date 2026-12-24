//! A press belongs to what was pressed. While the pointer has not moved since, what
//! it does is measured from the pressed nodes, wherever layout has put them.

use super::UiTree;
use crate::event::{Event, MouseButton};
use crate::geometry::{Point, Rect};
use crate::id::NodeId;
use smallvec::SmallVec;

/// How far the pointer may wander before it counts as moved, as before a drag.
pub(super) const SLOP: f64 = 4.0;

#[derive(Debug, Clone)]
pub(crate) struct Press {
    pub(super) button: MouseButton,
    pub(super) pos: Point,
    /// The pressed node and its ancestors, with their bounds at the press.
    path: SmallVec<[(NodeId, Rect); 8]>,
    /// Neither the pointer has moved nor has anything been scrolled.
    pub(super) rested: bool,
}

impl Press {
    pub(super) fn target(&self) -> NodeId {
        self.path[0].0
    }
}

impl UiTree {
    pub(super) fn press_on(&self, target: NodeId, pos: Point, button: MouseButton) -> Press {
        let path = self
            .ancestor_path(target)
            .into_iter()
            .map(|id| (id, self.nodes[id].bounds))
            .collect();
        Press {
            button,
            pos,
            path,
            rested: true,
        }
    }

    /// What is under a finger that came down at `pos`, to send its tap or long press to.
    pub(crate) fn touch_press(&mut self, pos: Point) -> Option<Press> {
        self.prepare_dispatch();
        let hit = self.hit_test(pos)?;
        Some(self.press_on(hit, pos, MouseButton::Left))
    }

    /// Where the pressed point is now, or `None` if its node went, was hidden or
    /// can no longer be used.
    pub(crate) fn pressed_point(&mut self, press: &Press) -> Option<Point> {
        self.prepare_dispatch();
        let id = press.target();
        (self.can_interact(id) && self.is_shown(id)).then(|| self.moved_with(press, id, press.pos))
    }

    /// `pos` as node `id` is to see it: where it would be had the node stayed put.
    /// Inside a node that was pressed inside, also when that node shrank.
    fn moved_with(&self, press: &Press, id: NodeId, pos: Point) -> Point {
        let Some(&(_, was)) = press.path.iter().find(|(node, _)| *node == id) else {
            return pos;
        };
        let Some(now) = self.nodes.get(id).map(|node| node.bounds) else {
            return pos;
        };
        if now == was {
            return pos;
        }
        let mut at = pos + (now.origin() - was.origin());
        if was.contains(press.pos) && !now.contains(at) {
            at.x = at.x.min(now.x1 - 0.01).max(now.x0);
            at.y = at.y.min(now.y1 - 0.01).max(now.y0);
        }
        at
    }

    /// The click a press on `press` counts as, given the host's `count`: a second or
    /// third click needs the node of the one before. When that node was rebuilt, a
    /// press within its parent will do.
    pub(super) fn click_count(&self, press: &Press, count: u8) -> u8 {
        // With no press before, there is only the host's word to go by.
        let Some((last, before)) = &self.last_click else {
            return count;
        };
        let same = if self.nodes.contains_key(last.target()) {
            press.target() == last.target()
        } else {
            last.path
                .get(1)
                .is_some_and(|&(parent, _)| press.path.iter().any(|&(node, _)| node == parent))
        };
        if same {
            count.min(before.saturating_add(1))
        } else {
            1
        }
    }

    /// The event as node `id` is to see it.
    pub(super) fn pressed_event(&self, press: &Press, id: NodeId, event: &Event) -> Event {
        let mut event = event.clone();
        if let Event::PointerMove { pos, .. } | Event::PointerUp { pos, .. } = &mut event {
            *pos = self.moved_with(press, id, *pos);
        }
        event
    }
}
