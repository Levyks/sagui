//! Turns raw touches into taps, content panning (with momentum) and widget drags.
//!
//! Platform hosts own one [`TouchGesture`] per window, forward every touch to
//! [`TouchGesture::touch`] and call [`TouchGesture::tick`] once per frame while
//! [`TouchGesture::is_flinging`].

use crate::event::{ClickTracker, Event, Modifiers, MouseButton};
use crate::geometry::{Point, Vec2};
use crate::id::NodeId;
use crate::tree::UiTree;
use std::collections::VecDeque;
use std::time::Duration;

/// Distance (DIPs) a finger may wander and still count as a tap.
const SLOP: f64 = 8.0;
/// Two taps this close (DIPs) and quick enough make a double tap.
const DOUBLE_TAP_DISTANCE: f64 = 24.0;
/// A pan locks to one axis unless it starts closer to diagonal than this ratio.
const AXIS_LOCK_RATIO: f64 = 1.5;
/// Only movement this recent contributes to the release velocity.
const VELOCITY_WINDOW: Duration = Duration::from_millis(100);
/// A finger resting this long before lifting does not fling.
const REST_TIME: Duration = Duration::from_millis(50);
/// Time constant (seconds) of the exponential momentum decay.
const FLING_DECAY: f64 = 0.325;
/// Release speeds (DIPs per second) below this do not fling, and a fling ends below it.
const MIN_FLING_SPEED: f64 = 40.0;
/// Redraws closer together than this share one momentum step. A smaller step could move
/// too little for widgets to notice, which would look like the end of the content.
const MIN_TICK: Duration = Duration::from_millis(1);
const MAX_FLING_SPEED: f64 = 8000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    /// The platform took the touch over; nothing may be clicked.
    Cancelled,
}

/// Sees a touch before anything else does. `true` if that was all.
type First = fn(&mut TouchGesture, &mut UiTree, TouchPhase, u64, Point, Modifiers) -> bool;

/// Two fingers, reached through a pointer that a widget for them sets: others do not
/// link it.
pub(crate) struct Pinch(First);

pub(crate) static PINCH: Pinch = Pinch(TouchGesture::pinch_touch);

/// What a finger does beyond taps, scrolling and dragging, reached through the pointer
/// that `UiTree::use_touch_screen` sets: other programs do not link it.
pub(crate) struct Extra {
    first: First,
    /// Follows every touch.
    last: fn(&mut UiTree),
    pan: fn(&mut UiTree, NodeId, Point, f64, f64) -> bool,
}

pub(crate) static EXTRA: Extra = Extra {
    first: TouchGesture::extra_touch,
    last: UiTree::after_touch,
    pan: UiTree::pan_or_pull,
};

#[derive(Debug, Default)]
enum State {
    #[default]
    Idle,
    /// Finger down, still within [`SLOP`] of `start`.
    Pressed {
        finger: u64,
        start: Point,
        /// The touch stopped a fling, so lifting the finger must not click.
        stopped_fling: bool,
    },
    Panning {
        finger: u64,
        /// Node under the finger when the pan began. Latched, because content moves.
        target: NodeId,
        start: Point,
        last: Point,
        /// Which of (x, y) may scroll.
        axes: (bool, bool),
        samples: VecDeque<(Duration, Point)>,
        scrolled: bool,
    },
    /// A widget claimed the drag and receives ordinary pointer events.
    Dragging { finger: u64, last: Point },
    /// It holds a handle of selected text.
    Handle { finger: u64 },
    /// Two fingers, taken by `target`.
    Pinching {
        target: NodeId,
        fingers: [(u64, Point); 2],
    },
    Flinging {
        target: NodeId,
        start: Point,
        velocity: (f64, f64),
        last_tick: Duration,
    },
}

/// Touch gesture recognizer following one finger at a time; see the [module docs](self).
#[derive(Debug, Default)]
pub struct TouchGesture {
    state: State,
    taps: ClickTracker,
}

impl TouchGesture {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the finger that is down has turned out to be the application's: it
    /// drags something, or has scrolled something. `None` while it has not moved
    /// enough to tell. A host that shares the screen can give the others away.
    pub fn claim(&self) -> Option<bool> {
        match self.state {
            State::Pressed { .. } => None,
            State::Dragging { .. } | State::Handle { .. } | State::Pinching { .. } => Some(true),
            State::Panning { scrolled, .. } => Some(scrolled),
            State::Idle | State::Flinging { .. } => Some(false),
        }
    }

    /// `true` while momentum keeps scrolling and [`tick`](Self::tick) wants to be called.
    pub fn is_flinging(&self) -> bool {
        matches!(self.state, State::Flinging { .. })
    }

    /// Handles one touch of `finger` at `pos` (DIPs). `now` must share its epoch with
    /// [`tick`](Self::tick). A second finger is ignored unless a widget takes
    /// [`Event::Pinch`], and further ones always.
    pub fn touch(
        &mut self,
        tree: &mut UiTree,
        phase: TouchPhase,
        finger: u64,
        pos: Point,
        now: Duration,
        modifiers: Modifiers,
    ) {
        tree.set_touching(true);
        self.one_touch(tree, phase, finger, pos, now, modifiers);
        if let Some(extra) = tree.touch_extra() {
            (extra.last)(tree);
        }
        tree.set_touching(false);
    }

    fn one_touch(
        &mut self,
        tree: &mut UiTree,
        phase: TouchPhase,
        finger: u64,
        pos: Point,
        now: Duration,
        modifiers: Modifiers,
    ) {
        let extra = tree.touch_extra().map(|extra| extra.first);
        let pinch = tree.pinch_driver().map(|pinch| pinch.0);
        for first in [pinch, extra].into_iter().flatten() {
            if first(self, tree, phase, finger, pos, modifiers) {
                return;
            }
        }
        let active = self.finger();
        if phase == TouchPhase::Started {
            if active.is_some_and(|f| f != finger) {
                return;
            }
            // The same finger going down again means that its release got lost.
            let stopped_fling = self.is_flinging();
            self.cancel(tree);
            tree.finger_down();
            self.state = State::Pressed {
                finger,
                start: pos,
                stopped_fling,
            };
            tree.touch_press(pos);
            if !stopped_fling {
                tree.arm_long_press(pos);
            }
            return;
        }
        if active != Some(finger) {
            return;
        }
        if phase == TouchPhase::Cancelled {
            self.cancel(tree);
            return;
        }
        self.moved(tree, pos, now, modifiers);
        if phase == TouchPhase::Ended {
            self.released(tree, now, modifiers);
        }
    }

    /// The one finger that is followed.
    fn finger(&self) -> Option<u64> {
        match self.state {
            State::Pressed { finger, .. }
            | State::Panning { finger, .. }
            | State::Dragging { finger, .. }
            | State::Handle { finger } => Some(finger),
            State::Idle | State::Flinging { .. } | State::Pinching { .. } => None,
        }
    }

    /// See [`Extra`]. When a finger comes down, it may take a handle of selected text.
    /// Later, holding it may already have done something.
    fn extra_touch(
        &mut self,
        tree: &mut UiTree,
        phase: TouchPhase,
        finger: u64,
        pos: Point,
        modifiers: Modifiers,
    ) -> bool {
        if self.finger().is_some_and(|f| f != finger) {
            return false;
        }
        if phase == TouchPhase::Started {
            let took = tree.grab_text_handle(pos);
            if took {
                self.cancel(tree);
                tree.finger_down();
                self.state = State::Handle { finger };
            }
            return took;
        }
        let over = phase != TouchPhase::Moved;
        match self.state {
            State::Handle { .. } => {
                if phase != TouchPhase::Cancelled {
                    tree.drag_text_handle(pos);
                }
                if over {
                    self.state = State::Idle;
                    tree.release_text_handle();
                }
                true
            }
            State::Pressed { start: at_rest, .. } | State::Dragging { last: at_rest, .. } => {
                let Some(follows) = tree.finger_held() else {
                    let tap = phase == TouchPhase::Ended
                        && matches!(
                            self.state,
                            State::Pressed {
                                stopped_fling: false,
                                ..
                            }
                        )
                        && pos.distance(at_rest) < SLOP;
                    if tap {
                        tree.before_tap(at_rest);
                    }
                    return false;
                };
                // Only what took the press hears of the rest.
                if over {
                    self.state = State::Idle;
                }
                if !follows {
                    return true;
                }
                if phase == TouchPhase::Cancelled {
                    tree.dispatch_event(&Event::PointerCancel);
                } else if pos != at_rest {
                    tree.dispatch_event(&Event::PointerMove { pos, modifiers });
                }
                if phase == TouchPhase::Moved {
                    self.state = State::Dragging { finger, last: pos };
                }
                if phase == TouchPhase::Ended {
                    release(tree, pos, modifiers);
                    tree.finger_in_text(pos, true);
                }
                true
            }
            _ => false,
        }
    }

    /// See [`Pinch`]: begins with a second finger, and then has them both.
    fn pinch_touch(
        &mut self,
        tree: &mut UiTree,
        phase: TouchPhase,
        finger: u64,
        pos: Point,
        _: Modifiers,
    ) -> bool {
        if let State::Pinching { .. } = self.state {
            self.go_on_pinching(tree, phase, finger, pos);
            return true;
        }
        let (first, at) = match self.state {
            State::Pressed { finger, start, .. } => (finger, start),
            State::Panning { finger, last, .. } => (finger, last),
            _ => return false,
        };
        if phase != TouchPhase::Started || first == finger {
            return false;
        }
        // What the first finger is on decides, wherever the second one lands.
        if let Some(target) = tree.pinch(None, at, 1.0, Vec2::ZERO) {
            tree.disarm_long_press();
            tree.end_pan(None);
            self.state = State::Pinching {
                target,
                fingers: [(first, at), (finger, pos)],
            };
        }
        true
    }

    fn go_on_pinching(&mut self, tree: &mut UiTree, phase: TouchPhase, finger: u64, pos: Point) {
        let State::Pinching { target, fingers } = &mut self.state else {
            return;
        };
        let Some(at) = fingers.iter().position(|(id, _)| *id == finger) else {
            return;
        };
        if phase != TouchPhase::Moved {
            // The finger that is left does nothing more.
            self.state = State::Idle;
            return;
        }
        let [a, b] = fingers.map(|(_, pos)| pos);
        fingers[at].1 = pos;
        let [c, d] = fingers.map(|(_, pos)| pos);
        // Fingers on top of each other would give any scale.
        let scale = c.distance(d).max(1.0) / a.distance(b).max(1.0);
        let middle = c.midpoint(d);
        let target = *target;
        tree.pinch(Some(target), middle, scale, middle - a.midpoint(b));
    }

    /// Drops the current gesture or momentum without clicking anything.
    pub fn cancel(&mut self, tree: &mut UiTree) {
        tree.disarm_long_press();
        let state = std::mem::take(&mut self.state);
        if let State::Panning { .. } = state {
            tree.end_pan(None);
        }
        if matches!(state, State::Dragging { .. }) || tree.is_dragging() {
            tree.dispatch_event(&Event::PointerCancel);
            tree.dispatch_event(&Event::PointerLeave);
        }
    }

    /// Advances momentum scrolling to `now`. It ends by itself once it has decayed or
    /// there is nothing left to scroll.
    pub fn tick(&mut self, tree: &mut UiTree, now: Duration) {
        let State::Flinging {
            target,
            start,
            velocity,
            last_tick,
        } = &mut self.state
        else {
            return;
        };
        let dt = now.saturating_sub(*last_tick);
        if dt < MIN_TICK {
            return;
        }
        let dt = dt.as_secs_f64();
        *last_tick = now;
        let decay = (-dt / FLING_DECAY).exp();
        let travel = FLING_DECAY * (1.0 - decay);
        let scrolled = tree.dispatch_pan(*target, *start, velocity.0 * travel, velocity.1 * travel);
        if !scrolled {
            tree.hit_end(*target, *velocity);
        }
        *velocity = (velocity.0 * decay, velocity.1 * decay);
        if !scrolled || velocity.0.hypot(velocity.1) < MIN_FLING_SPEED {
            self.state = State::Idle;
        }
    }

    fn moved(&mut self, tree: &mut UiTree, pos: Point, now: Duration, modifiers: Modifiers) {
        if let State::Pressed { finger, start, .. } = self.state
            && tree.is_dragging()
        {
            // A long press picked something up: the finger carries it from here.
            self.state = State::Dragging {
                finger,
                last: start,
            };
        }
        if let State::Pressed { finger, start, .. } = self.state {
            let (dx, dy) = (pos.x - start.x, pos.y - start.y);
            if dx.hypot(dy) < SLOP {
                return;
            }
            tree.disarm_long_press();
            self.state = if tree.claims_touch_drag(start, dx, dy) {
                press(tree, start, 1, modifiers);
                State::Dragging {
                    finger,
                    last: start,
                }
            } else if let Some(target) = tree.hit_test(start) {
                State::Panning {
                    finger,
                    target,
                    start,
                    last: start,
                    axes: (
                        dx.abs() * AXIS_LOCK_RATIO > dy.abs(),
                        dy.abs() * AXIS_LOCK_RATIO > dx.abs(),
                    ),
                    samples: VecDeque::new(),
                    scrolled: false,
                }
            } else {
                State::Idle
            };
        }
        match &mut self.state {
            State::Dragging { last, .. } if *last != pos => {
                *last = pos;
                tree.dispatch_event(&Event::PointerMove { pos, modifiers });
            }
            State::Panning {
                target,
                start,
                last,
                axes,
                samples,
                scrolled,
                ..
            } if *last != pos => {
                let dx = if axes.0 { pos.x - last.x } else { 0.0 };
                let dy = if axes.1 { pos.y - last.y } else { 0.0 };
                *last = pos;
                tree.set_pan_start(samples.is_empty());
                samples.push_back((now, pos));
                while samples
                    .front()
                    .is_some_and(|(t, _)| now.saturating_sub(*t) > VELOCITY_WINDOW)
                {
                    samples.pop_front();
                }
                *scrolled |= match tree.touch_extra() {
                    Some(extra) => (extra.pan)(tree, *target, *start, dx, dy),
                    None => tree.dispatch_pan(*target, *start, dx, dy),
                };
            }
            _ => {}
        }
    }

    fn released(&mut self, tree: &mut UiTree, now: Duration, modifiers: Modifiers) {
        tree.disarm_long_press();
        if let State::Pressed { start, .. } = self.state
            && tree.is_dragging()
        {
            self.state = State::Idle;
            release(tree, start, modifiers);
            return;
        }
        match std::mem::take(&mut self.state) {
            State::Pressed {
                start,
                stopped_fling: false,
                ..
            } => {
                // The tap goes to what the finger came down on, if that is still there.
                let Some((_, start)) = tree.pressed_point(start) else {
                    return;
                };
                let button = MouseButton::Left;
                let clicks = self.taps.press(now, start, button, DOUBLE_TAP_DISTANCE);
                press(tree, start, clicks, modifiers);
                release(tree, start, modifiers);
            }
            State::Dragging { last, .. } => release(tree, last, modifiers),
            State::Panning {
                target,
                start,
                axes,
                samples,
                ..
            } => {
                let velocity = release_velocity(&samples, axes, now);
                if tree.end_pan(Some(velocity.unwrap_or_default())) {
                    return;
                }
                if let Some(velocity) = velocity {
                    tree.set_fling();
                    self.state = State::Flinging {
                        target,
                        start,
                        velocity,
                        last_tick: now,
                    };
                }
            }
            _ => {}
        }
    }
}

fn press(tree: &mut UiTree, pos: Point, click_count: u8, modifiers: Modifiers) {
    tree.dispatch_event(&Event::PointerMove { pos, modifiers });
    tree.dispatch_event(&Event::PointerDown {
        pos,
        button: MouseButton::Left,
        click_count,
        modifiers,
    });
}

/// Releases the pointer and takes it away: a lifted finger does not hover.
fn release(tree: &mut UiTree, pos: Point, modifiers: Modifiers) {
    tree.dispatch_event(&Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers,
    });
    tree.dispatch_event(&Event::PointerLeave);
}

/// Velocity (DIPs per second) to fling with, or `None` if the finger was (nearly) at rest.
fn release_velocity(
    samples: &VecDeque<(Duration, Point)>,
    axes: (bool, bool),
    now: Duration,
) -> Option<(f64, f64)> {
    let ((t0, p0), (t1, p1)) = (samples.front()?, samples.back()?);
    if now.saturating_sub(*t1) > REST_TIME {
        return None;
    }
    let dt = t1.saturating_sub(*t0).as_secs_f64();
    if dt <= 0.0 {
        return None;
    }
    let vx = if axes.0 { (p1.x - p0.x) / dt } else { 0.0 };
    let vy = if axes.1 { (p1.y - p0.y) / dt } else { 0.0 };
    let speed = vx.hypot(vy);
    if speed < MIN_FLING_SPEED {
        return None;
    }
    let scale = (MAX_FLING_SPEED / speed).min(1.0);
    Some((vx * scale, vy * scale))
}
