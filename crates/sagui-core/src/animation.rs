//! Clock-driven animations and easing curves (`Linear`, `EaseOutCubic`, `EaseInOutCubic`).
//!
//! Powered by `web_time::Duration` so live desktop apps and headless `VirtualClock` tests
//! drive identical deterministic interpolation with zero wall-clock sleeps.

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::render::PaintCx;
use std::cell::Cell;
use web_time::Duration;

/// Linear interpolation trait (equivalent to MewUI's `Lerp` / `TypeLerp`).
pub trait Lerp: Sized {
    fn lerp(&self, other: &Self, t: f64) -> Self;
}

impl Lerp for f64 {
    #[inline]
    fn lerp(&self, other: &Self, t: f64) -> Self {
        self + (other - self) * t
    }
}

impl Lerp for f32 {
    #[inline]
    fn lerp(&self, other: &Self, t: f64) -> Self {
        self + (other - self) * (t as f32)
    }
}

impl Lerp for Color {
    #[inline]
    fn lerp(&self, other: &Self, t: f64) -> Self {
        let mix = |a: u8, b: u8| ((a as f64) + (b as f64 - a as f64) * t).clamp(0.0, 255.0) as u8;
        Color::rgba(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
            mix(self.a, other.a),
        )
    }
}

impl Lerp for Point {
    #[inline]
    fn lerp(&self, other: &Self, t: f64) -> Self {
        Point::new(self.x.lerp(&other.x, t), self.y.lerp(&other.y, t))
    }
}

impl Lerp for Size {
    #[inline]
    fn lerp(&self, other: &Self, t: f64) -> Self {
        Size::new(
            self.width.lerp(&other.width, t),
            self.height.lerp(&other.height, t),
        )
    }
}

impl Lerp for Rect {
    #[inline]
    fn lerp(&self, other: &Self, t: f64) -> Self {
        Rect::new(
            self.x0.lerp(&other.x0, t),
            self.y0.lerp(&other.y0, t),
            self.x1.lerp(&other.x1, t),
            self.y1.lerp(&other.y1, t),
        )
    }
}

/// A single stop on a [`KeyframeTrack`] or [`DiscreteKeyframeTrack`].
#[derive(Debug, Clone)]
pub struct Keyframe<T> {
    pub at: f64,
    pub value: T,
    pub easing: Easing,
}

impl<T> Keyframe<T> {
    pub fn new(at: f64, value: T, easing: Easing) -> Self {
        Self {
            at: at.clamp(0.0, 1.0),
            value,
            easing,
        }
    }
}

/// Multi-stop smoothly interpolated keyframe track (equivalent to MewUI's `KeyframeTrack<T>`).
#[derive(Debug, Clone)]
pub struct KeyframeTrack<T> {
    frames: Vec<Keyframe<T>>,
}

impl<T: Lerp + Clone> KeyframeTrack<T> {
    pub fn new(mut frames: Vec<Keyframe<T>>) -> Self {
        frames.sort_by(|a, b| a.at.total_cmp(&b.at));
        Self { frames }
    }

    pub fn sample(&self, t: f64) -> Option<T> {
        let t = t.clamp(0.0, 1.0);
        let first = self.frames.first()?;
        if t <= first.at || self.frames.len() == 1 {
            return Some(first.value.clone());
        }
        let last = self.frames.last()?;
        if t >= last.at {
            return Some(last.value.clone());
        }
        for pair in self.frames.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if t >= a.at && t <= b.at {
                let span = (b.at - a.at).max(1e-9);
                let local_t = b.easing.apply((t - a.at) / span);
                return Some(a.value.lerp(&b.value, local_t));
            }
        }
        Some(last.value.clone())
    }
}

/// Multi-stop stepped keyframe track for non-interpolable values (equivalent to MewUI's `DiscreteKeyframeTrack<T>`).
#[derive(Debug, Clone)]
pub struct DiscreteKeyframeTrack<T> {
    frames: Vec<(f64, T)>,
}

impl<T: Clone> DiscreteKeyframeTrack<T> {
    pub fn new(mut frames: Vec<(f64, T)>) -> Self {
        frames.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { frames }
    }

    pub fn sample(&self, t: f64) -> Option<T> {
        let t = t.clamp(0.0, 1.0);
        let mut chosen = &self.frames.first()?.1;
        for (at, val) in &self.frames {
            if t >= *at {
                chosen = val;
            } else {
                break;
            }
        }
        Some(chosen.clone())
    }
}

/// Easing curve for interpolated transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Easing {
    Linear,
    #[default]
    EaseOutCubic,
    EaseInOutCubic,
}

impl Easing {
    #[inline]
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseOutCubic => {
                let inv = 1.0 - t;
                1.0 - inv * inv * inv
            }
            Self::EaseInOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let f = -2.0 * t + 2.0;
                    1.0 - (f * f * f) * 0.5
                }
            }
        }
    }
}

/// Smoothly animated `f64` value that interpolates toward a target over a fixed duration.
#[derive(Debug, Clone, Copy)]
pub struct AnimatedValue {
    current: f64,
    from: f64,
    target: f64,
    start_time: Option<Duration>,
    duration: Duration,
    easing: Easing,
    active: bool,
}

impl AnimatedValue {
    pub fn new(initial: f64, duration: Duration, easing: Easing) -> Self {
        Self {
            current: initial,
            from: initial,
            target: initial,
            start_time: None,
            duration,
            easing,
            active: false,
        }
    }

    /// Snaps immediately to `value` with no transition.
    pub fn snap(&mut self, value: f64) {
        self.current = value;
        self.from = value;
        self.target = value;
        self.start_time = None;
        self.active = false;
    }

    /// Starts (or retargets) an animation toward `target`.
    pub fn animate_to(&mut self, target: f64) {
        if (self.target - target).abs() <= f64::EPSILON {
            return;
        }
        self.from = self.current;
        self.target = target;
        self.start_time = None;
        self.active = self.duration > Duration::ZERO;
        if !self.active {
            self.current = target;
        }
    }

    /// Advances the animation to `now`. Returns `true` if `current` changed.
    pub fn tick(&mut self, now: Duration) -> bool {
        if !self.active {
            return false;
        }
        let start = *self.start_time.get_or_insert(now);
        let elapsed = now.saturating_sub(start);
        let dur_secs = self.duration.as_secs_f64();
        let raw_t = if dur_secs <= 0.0 {
            1.0
        } else {
            (elapsed.as_secs_f64() / dur_secs).clamp(0.0, 1.0)
        };
        let eased = self.easing.apply(raw_t);
        let next = self.from + (self.target - self.from) * eased;
        let changed = (next - self.current).abs() > 1e-5;
        self.current = next;
        if raw_t >= 1.0 {
            self.current = self.target;
            self.active = false;
            return true;
        }
        changed || raw_t == 0.0
    }

    #[inline]
    pub fn value(&self) -> f64 {
        self.current
    }

    #[inline]
    pub fn target(&self) -> f64 {
        self.target
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.active
    }
}

/// A value of a widget that moves to where it should be instead of jumping: a
/// hover fade, a switch thumb, an underline. Keep one in the widget and ask it
/// for the value while painting. Nothing runs outside painting, so a widget
/// that is removed or hidden leaves nothing behind, and with reduced motion the
/// value is always the target.
#[derive(Debug, Default)]
pub struct Transition {
    /// What the value belongs to. `None` before the first paint.
    key: Cell<Option<u32>>,
    from: Cell<f64>,
    shown: Cell<f64>,
    /// When the movement under way started. `None` at rest.
    since: Cell<Option<Duration>>,
}

impl Transition {
    /// The value to paint. A new `key` (the selected tab, or whether a switch
    /// is on) starts a movement from the value last shown to `target`, so an
    /// interrupted one continues from where it was. While the key stays the
    /// same the value follows `target`, so a resize does not animate. The first
    /// call returns `target`.
    pub fn toward(&self, cx: &mut PaintCx<'_>, key: u32, target: f64, duration: Duration) -> f64 {
        let before = self.key.replace(Some(key));
        // A first value has nowhere to move from.
        if before.is_some_and(|before| before != key) {
            self.from.set(self.shown.get());
            self.since.set(Some(cx.now()));
        }
        let mut value = target;
        if let Some(since) = self.since.get() {
            let t = if self.from.get() == target {
                1.0
            } else {
                cx.progress(since, duration)
            };
            if t < 1.0 {
                value = self.from.get().lerp(&target, Easing::EaseOutCubic.apply(t));
            } else {
                self.since.set(None);
            }
        }
        self.shown.set(value);
        value
    }

    /// The strength of a hover or press look, from 0 to 1: full as soon as
    /// `on` is true, and fading out over the theme's `motion.fade` afterwards.
    pub fn highlight(&self, cx: &mut PaintCx<'_>, on: bool) -> f64 {
        let duration = if on {
            Duration::ZERO
        } else {
            cx.theme().motion.fade
        };
        self.toward(cx, u32::from(on), f64::from(u8::from(on)), duration)
    }
}
