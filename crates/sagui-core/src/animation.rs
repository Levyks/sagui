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
        crate::sort_slice_by(&mut frames, &mut |a, b| a.at.total_cmp(&b.at));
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
        crate::sort_slice_by(&mut frames, &mut |a, b| a.0.total_cmp(&b.0));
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
#[non_exhaustive]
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

/// The time a [`Transition`] runs on: a paint context, or a layout context for a
/// value that changes sizes.
pub trait FrameClock {
    /// The time on the tree's clock.
    fn now(&self) -> Duration;

    /// How far a movement that started at `since` and lasts `duration` has got,
    /// from 0 to 1. Below 1 the widget is painted, or laid out, again on the
    /// next frame. It is always 1 with reduced motion.
    fn progress(&mut self, since: Duration, duration: Duration) -> f64;
}

impl FrameClock for PaintCx<'_> {
    fn now(&self) -> Duration {
        PaintCx::now(self)
    }

    fn progress(&mut self, since: Duration, duration: Duration) -> f64 {
        PaintCx::progress(self, since, duration)
    }
}

/// A value of a widget that moves to where it should be instead of jumping: a
/// hover fade, a switch thumb, the height of an expander. Keep one in the widget
/// and ask it for the value while painting or laying out. Nothing runs outside
/// those, so a widget that is removed or hidden leaves nothing behind, and with
/// reduced motion the value is always the target.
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
    pub fn toward<C: FrameClock>(
        &self,
        cx: &mut C,
        key: u32,
        target: f64,
        duration: Duration,
    ) -> f64 {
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

    /// Whether the last value asked for was still on its way.
    pub fn is_moving(&self) -> bool {
        self.since.get().is_some()
    }

    /// Puts the value at `value`, at rest. The next new key moves from there.
    pub fn jump(&self, key: u32, value: f64) {
        self.key.set(Some(key));
        self.shown.set(value);
        self.since.set(None);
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

/// A block of rows opening or closing inside a list of rows, such as a branch of
/// a tree. The list is laid out once, as it ends up; while this runs, the block
/// and the rows after it are only painted at an offset that goes to zero, so the
/// cost does not depend on how many rows the block has. Input and accessibility
/// use the final layout from the start.
///
/// Rows are known by their index in the final layout, and distances are in DIPs.
/// Paint moved rows clipped to below the top of row `first`: the block down to
/// [`RevealFrame::shown`] below it, the rows after the block from there on.
///
/// While a block opens, the rows after it are drawn higher than they were laid
/// out, so paint the ones that were in view before it opened as well as the ones
/// in view now.
#[derive(Debug, Default)]
pub struct RowReveal {
    slide: Transition,
    run: Cell<u32>,
    first: Cell<usize>,
    count: Cell<usize>,
    height: Cell<f64>,
    visible: Cell<f64>,
    opening: Cell<bool>,
    running: Cell<bool>,
}

/// Where the rows are in one frame of a [`RowReveal`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RevealFrame {
    /// The first row below the one being opened or closed.
    pub first: usize,
    /// Rows in the block when it is opening. When closing the block is no longer
    /// in the layout and this is 0.
    pub count: usize,
    /// How much of the block shows, from the top of row `first`.
    pub shown: f64,
    height: f64,
    visible: f64,
    opening: bool,
}

impl RowReveal {
    /// The `count` rows from `first` have just appeared and are `height` tall
    /// together. `visible` is the height of the viewport: no more than that of
    /// the block is ever moved.
    pub fn open(&self, first: usize, count: usize, height: f64, visible: f64) {
        self.start(true, first, count, height, visible);
    }

    /// Rows of `height` in total have just gone from before row `first`. The
    /// caller keeps the ones that were in view, at most `visible` worth, and
    /// paints them at [`RevealFrame::ghost_offset`] from where they were.
    pub fn close(&self, first: usize, height: f64, visible: f64) {
        self.start(false, first, 0, height, visible);
    }

    fn start(&self, opening: bool, first: usize, count: usize, height: f64, visible: f64) {
        let visible = height.min(visible);
        // Turning round in the middle carries on from where the rows are.
        let turning = self.running.get() && self.first.get() == first;
        let run = self.run.get().wrapping_add(2);
        self.run.set(run);
        let from = if turning {
            self.slide.shown.get().min(visible)
        } else if opening {
            0.0
        } else {
            visible
        };
        self.slide.jump(run, from);
        self.first.set(first);
        self.count.set(count);
        self.height.set(height);
        self.visible.set(visible);
        self.opening.set(opening);
        self.running.set(true);
    }

    /// Ends the movement where it is going. Call it for changes that should not
    /// move: several branches at once, filtering, new data, or a key repeating
    /// faster than the rows move.
    pub fn stop(&self) {
        self.running.set(false);
    }

    pub fn is_running(&self) -> bool {
        self.running.get()
    }

    /// The frame last returned by [`RowReveal::frame`], for what has to agree
    /// with what the widget painted: the clips and offsets of its children.
    pub fn painted(&self) -> Option<RevealFrame> {
        self.running.get().then(|| RevealFrame {
            first: self.first.get(),
            count: self.count.get(),
            shown: self.slide.shown.get(),
            height: self.height.get(),
            visible: self.visible.get(),
            opening: self.opening.get(),
        })
    }

    /// The rows of this frame, or `None` once they are in place.
    pub fn frame(&self, cx: &mut PaintCx<'_>) -> Option<RevealFrame> {
        if !self.running.get() {
            return None;
        }
        let visible = self.visible.get();
        let opening = self.opening.get();
        let target = if opening { visible } else { 0.0 };
        let duration = cx.theme().motion.slide;
        let key = self.run.get().wrapping_add(1);
        self.slide.toward(cx, key, target, duration);
        if !self.slide.is_moving() {
            self.running.set(false);
            return None;
        }
        self.painted()
    }
}

impl RevealFrame {
    /// What to add to the top of the row at `index` of the final layout.
    pub fn offset(&self, index: usize) -> f64 {
        if index < self.first {
            0.0
        } else if !self.opening {
            self.shown
        } else if index < self.first + self.count {
            self.shown - self.visible
        } else {
            self.shown - self.height
        }
    }

    /// What to add to the former top of a row that has gone.
    pub fn ghost_offset(&self) -> f64 {
        self.shown - self.visible
    }
}

#[cfg(test)]
mod reveal_tests {
    use super::*;
    use crate::render::RenderList;
    use crate::style::Theme;

    fn frame(reveal: &RowReveal, ms: u64) -> Option<RevealFrame> {
        let (mut list, theme) = (RenderList::new(), Theme::sagui());
        let mut cx =
            PaintCx::with_theme(&mut list, 1.0, &theme).with_clock(Duration::from_millis(ms), true);
        reveal.frame(&mut cx)
    }

    #[test]
    fn rows_open_from_under_their_parent_and_close_back() {
        let reveal = RowReveal::default();
        reveal.open(3, 2, 40.0, 500.0);
        let start = frame(&reveal, 1000).unwrap();
        assert_eq!((start.shown, start.offset(2)), (0.0, 0.0));
        assert_eq!((start.offset(3), start.offset(5)), (-40.0, -40.0));
        let mid = frame(&reveal, 1060).unwrap();
        assert!(mid.shown > 0.0 && mid.shown < 40.0);
        assert_eq!(mid.offset(4), mid.shown - 40.0);

        // Closed again half way: it goes back from where it is.
        reveal.close(3, 40.0, 500.0);
        let back = frame(&reveal, 1060).unwrap();
        assert_eq!(back.shown, mid.shown);
        assert_eq!(back.offset(3), back.shown);
        assert_eq!(back.ghost_offset(), back.shown - 40.0);
        assert!(frame(&reveal, 1100).unwrap().shown < back.shown);
        assert_eq!(frame(&reveal, 2000), None);
        assert!(!reveal.is_running());
    }

    #[test]
    fn a_block_taller_than_the_view_moves_by_the_view_only() {
        let reveal = RowReveal::default();
        reveal.open(1, 10_000, 200_000.0, 300.0);
        let start = frame(&reveal, 1000).unwrap();
        assert_eq!(start.offset(1), -300.0);
        assert_eq!(start.offset(10_001), -200_000.0);
        reveal.stop();
        assert_eq!(frame(&reveal, 1001), None);
    }
}
