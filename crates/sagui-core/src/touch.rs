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

/// Two fingers, reached through a pointer that a widget for them sets: others do not
/// link it.
pub(crate) struct Pinch {
    begin: fn(&mut TouchGesture, &mut UiTree, u64, u64, Point),
    go_on: fn(&mut TouchGesture, &mut UiTree, TouchPhase, u64, Point),
}

pub(crate) static PINCH: Pinch = Pinch {
    begin: TouchGesture::begin_pinch,
    go_on: TouchGesture::go_on_pinching,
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
        let before = tree.set_touching(true, false);
        self.one_touch(tree, phase, finger, pos, now, modifiers);
        tree.set_touching(before, false);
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
        if let State::Pinching { .. } = self.state {
            if let Some(pinch) = tree.pinch_driver() {
                (pinch.go_on)(self, tree, phase, finger, pos);
            }
            return;
        }
        let active = match self.state {
            State::Pressed { finger, .. }
            | State::Panning { finger, .. }
            | State::Dragging { finger, .. }
            | State::Handle { finger } => Some(finger),
            State::Idle | State::Flinging { .. } | State::Pinching { .. } => None,
        };
        if phase == TouchPhase::Started {
            if let Some(first) = active.filter(|&f| f != finger) {
                if let Some(pinch) = tree.pinch_driver() {
                    (pinch.begin)(self, tree, first, finger, pos);
                }
                return;
            }
            // The same finger going down again means that its release got lost.
            let stopped_fling = self.is_flinging();
            self.cancel(tree);
            tree.finger_down();
            if tree.grab_text_handle(pos) {
                self.state = State::Handle { finger };
                return;
            }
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

    /// Finger `second` came down at `pos`, next to `first`.
    fn begin_pinch(&mut self, tree: &mut UiTree, first: u64, second: u64, pos: Point) {
        let at = match self.state {
            State::Pressed { start, .. } => start,
            State::Panning { last, .. } => last,
            _ => return,
        };
        if let Some(target) = tree.pinch(None, at.midpoint(pos), 1.0, Vec2::ZERO) {
            tree.disarm_long_press();
            tree.end_pan((0.0, 0.0));
            self.state = State::Pinching {
                target,
                fingers: [(first, at), (second, pos)],
            };
        }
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
        match state {
            State::Handle { .. } => tree.release_text_handle(),
            State::Panning { .. } => {
                tree.end_pan((0.0, 0.0));
            }
            _ => {}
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
        let before = tree.set_touching(false, true);
        let scrolled = tree.dispatch_pan(*target, *start, velocity.0 * travel, velocity.1 * travel);
        tree.set_touching(before, false);
        if !scrolled {
            tree.hit_end(*target, *velocity);
        }
        *velocity = (velocity.0 * decay, velocity.1 * decay);
        if !scrolled || velocity.0.hypot(velocity.1) < MIN_FLING_SPEED {
            self.state = State::Idle;
        }
    }

    fn moved(&mut self, tree: &mut UiTree, pos: Point, now: Duration, modifiers: Modifiers) {
        if let State::Handle { .. } = self.state {
            tree.drag_text_handle(pos);
            return;
        }
        if let State::Pressed { finger, start, .. } = self.state
            && let Some(follows) = tree.finger_held()
        {
            // Holding already did something. Only what took it hears of the rest.
            if !follows {
                return;
            }
            self.state = State::Dragging {
                finger,
                last: start,
            };
        }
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
                samples.push_back((now, pos));
                while samples
                    .front()
                    .is_some_and(|(t, _)| now.saturating_sub(*t) > VELOCITY_WINDOW)
                {
                    samples.pop_front();
                }
                // A pull past the end is taken back before anything scrolls.
                let (dx, dy) = tree.relax_overscroll(dx, dy);
                if dx != 0.0 || dy != 0.0 {
                    let moved = tree.dispatch_pan(*target, *start, dx, dy);
                    *scrolled |= moved;
                    if !moved {
                        tree.pull_past_end(*target, dx, dy);
                    }
                }
            }
            _ => {}
        }
    }

    fn released(&mut self, tree: &mut UiTree, now: Duration, modifiers: Modifiers) {
        tree.disarm_long_press();
        if let State::Handle { .. } = self.state {
            self.state = State::Idle;
            tree.release_text_handle();
            return;
        }
        if let State::Pressed { start, .. } = self.state {
            let held = tree.finger_held();
            if held == Some(true) || tree.is_dragging() {
                self.state = State::Idle;
                release(tree, start, modifiers);
                if held.is_some() {
                    tree.finger_in_text(start, true);
                }
                return;
            }
            if held.is_some() {
                self.state = State::Idle;
                return;
            }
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
                let tools = tree.on_text_tools(start).then(|| tree.text_selection());
                press(tree, start, clicks, modifiers);
                release(tree, start, modifiers);
                match tools {
                    Some(before) => tree.text_tool_used(before),
                    None => tree.finger_in_text(start, false),
                }
            }
            State::Dragging { last, .. } => {
                release(tree, last, modifiers);
                if tree.finger_held().is_some() {
                    tree.finger_in_text(last, true);
                }
            }
            State::Panning {
                target,
                start,
                axes,
                samples,
                ..
            } => {
                let velocity = release_velocity(&samples, axes, now);
                if tree.end_pan(velocity.unwrap_or_default()) {
                    return;
                }
                if let Some(velocity) = velocity {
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
