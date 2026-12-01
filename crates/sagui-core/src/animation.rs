//! Clock-driven animations and easing curves (`Linear`, `EaseOutCubic`, `EaseInOutCubic`).
//!
//! Powered by `web_time::Duration` so live desktop apps and headless `VirtualClock` tests
//! drive identical deterministic interpolation with zero wall-clock sleeps.

use web_time::Duration;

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
