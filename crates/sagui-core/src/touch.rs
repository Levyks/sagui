//! Turns raw touches into taps, content panning (with momentum) and widget drags.
//!
//! Platform hosts own one [`TouchGesture`] per window, forward every touch to
//! [`TouchGesture::touch`] and call [`TouchGesture::tick`] once per frame while
//! [`TouchGesture::is_flinging`].

use crate::event::{ClickTracker, Event, Modifiers, MouseButton};
use crate::geometry::Point;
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
        /// What was under the finger as it came down.
        press: Option<Box<crate::tree::Press>>,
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
            State::Dragging { .. } => Some(true),
            State::Panning { scrolled, .. } => Some(scrolled),
            State::Idle | State::Flinging { .. } => Some(false),
        }
    }

    /// `true` while momentum keeps scrolling and [`tick`](Self::tick) wants to be called.
    pub fn is_flinging(&self) -> bool {
        matches!(self.state, State::Flinging { .. })
    }

    /// Handles one touch of `finger` at `pos` (DIPs). `now` must share its epoch with
    /// [`tick`](Self::tick). Additional fingers are ignored.
    pub fn touch(
        &mut self,
        tree: &mut UiTree,
        phase: TouchPhase,
        finger: u64,
        pos: Point,
        now: Duration,
        modifiers: Modifiers,
    ) {
        let active = match self.state {
            State::Pressed { finger, .. }
            | State::Panning { finger, .. }
            | State::Dragging { finger, .. } => Some(finger),
            State::Idle | State::Flinging { .. } => None,
        };
        if phase == TouchPhase::Started {
            if active.is_some_and(|f| f != finger) {
                return;
            }
            // The same finger going down again means that its release got lost.
            let stopped_fling = self.is_flinging();
            self.cancel(tree);
            self.state = State::Pressed {
                finger,
                start: pos,
                stopped_fling,
                press: tree.touch_press(pos).map(Box::new),
            };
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

    /// Drops the current gesture or momentum without clicking anything.
    pub fn cancel(&mut self, tree: &mut UiTree) {
        tree.disarm_long_press();
        let state = std::mem::take(&mut self.state);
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
                samples.push_back((now, pos));
                while samples
                    .front()
                    .is_some_and(|(t, _)| now.saturating_sub(*t) > VELOCITY_WINDOW)
                {
                    samples.pop_front();
                }
                *scrolled |= tree.dispatch_pan(*target, *start, dx, dy);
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
                press: under,
                ..
            } => {
                // The tap goes to what the finger came down on, if that is still there.
                let start = match under {
                    Some(under) => match tree.pressed_point(&under) {
                        Some(now) => now,
                        None => return,
                    },
                    None => start,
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
                if let Some(velocity) = release_velocity(&samples, axes, now) {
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
