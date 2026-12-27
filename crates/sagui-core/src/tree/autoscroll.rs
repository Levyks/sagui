//! [`Cx::autoscroll_while_held`]: scrolling under a selection drag.

use super::{Cx, PendingAction, UiTree};
use crate::event::Event;
use crate::geometry::Point;
use crate::id::NodeId;
use std::time::Duration;

/// How far the pointer moves before a press counts as a drag.
const SLOP: f64 = 4.0;

#[derive(Clone, Copy)]
pub(super) struct Autoscroll {
    node: NodeId,
    origin: Point,
    moved: bool,
    /// Something answered the last [`Event::DragScroll`], so another follows.
    scrolling: bool,
    last: Option<Duration>,
    /// The pointer moved (`None`) or a frame passed. Returns whether another
    /// frame is wanted. A function, so that a program that never asks for this
    /// does not carry it.
    pub(super) run: fn(&mut UiTree, Option<Duration>) -> bool,
}

impl Cx<'_> {
    /// In [`Event::PointerDown`], for a widget that selects by dragging: once the
    /// pointer has moved, and for as long as it is held, the widget is sent
    /// [`Event::DragScroll`] where the pointer is, frame by frame while something
    /// scrolls. The event bubbles on, so that a scroll view around the widget
    /// scrolls near its edges, with [`Event::drag_scroll`]: extend the selection
    /// and return [`Propagation::Continue`](crate::event::Propagation::Continue).
    /// A widget that scrolls itself does it there and returns
    /// [`Propagation::Stop`](crate::event::Propagation::Stop).
    ///
    /// It also does what [`keep_pointer`](Self::keep_pointer) does.
    ///
    /// ```
    /// # use sagui_core::{event::Event, tree::Cx};
    /// fn event(cx: &mut Cx<'_>, event: &Event) {
    ///     if let Event::PointerDown { .. } = event {
    ///         cx.autoscroll_while_held();
    ///     }
    /// }
    /// ```
    pub fn autoscroll_while_held(&mut self) {
        self.keep_pointer();
        super::act(&mut self.pending_actions, PendingAction::Autoscroll(run));
    }
}

impl UiTree {
    pub(super) fn start_autoscroll(
        &mut self,
        node: NodeId,
        run: fn(&mut UiTree, Option<Duration>) -> bool,
    ) {
        self.autoscroll = Some(Autoscroll {
            node,
            origin: self.pointer,
            moved: false,
            scrolling: false,
            last: None,
            run,
        });
    }
}

fn run(tree: &mut UiTree, now: Option<Duration>) -> bool {
    let Some(mut held) = tree.autoscroll else {
        return false;
    };
    // Released, cancelled, or the press went to something else.
    if tree.pressed.is_none() {
        tree.autoscroll = None;
        return false;
    }
    let pos = tree.pointer;
    let seconds = match now {
        // The pointer moved: look whether anything would scroll there.
        None => {
            held.moved |= (pos - held.origin).hypot() > SLOP;
            if !held.moved {
                tree.autoscroll = Some(held);
                return false;
            }
            0.0
        }
        Some(now) => {
            if !held.scrolling {
                held.last = None;
                tree.autoscroll = Some(held);
                return false;
            }
            // A stalled frame must not jump.
            held.last
                .replace(now)
                .map_or(0.0, |then| now.saturating_sub(then).as_secs_f64().min(0.1))
        }
    };
    tree.autoscroll = Some(held);
    let used = tree.bubble_event(held.node, &Event::DragScroll { pos, seconds });
    if let Some(held) = &mut tree.autoscroll {
        held.scrolling = used == crate::event::Propagation::Stop;
    }
    // One more frame, so that the next one sees what was scrolled.
    tree.needs_paint = true;
    used == crate::event::Propagation::Stop
}
