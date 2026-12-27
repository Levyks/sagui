//! Indeterminate circular loading spinner (`ProgressRing`), also used by busy buttons.

use rustc_hash::FxHashSet;
use sagui_core::color::{Color, StrokeLineCap, StrokeStyle};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::{PaintCx, PathGeometry};
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

/// Turns the spinner has made within its 1.1 second revolution.
pub(crate) fn spinner_phase(now: Duration) -> f64 {
    (now.as_secs_f64() / 1.1).fract()
}

/// The stroke of a spinner of `radius`: whole DIPs at 16, 24 and 32.
fn spinner_width(radius: f64) -> f64 {
    (radius * 0.25).round().max(1.0)
}

/// Three quarters of a circle of outer radius `radius`, starting `phase` turns
/// past 3 o'clock.
pub(crate) fn spinner(cx: &mut PaintCx<'_>, center: Point, radius: f64, phase: f64, color: Color) {
    let width = spinner_width(radius);
    let r = radius - width * 0.5;
    let at = |angle: f64| Point::new(center.x + angle.cos() * r, center.y + angle.sin() * r);
    let tangent = |angle: f64| {
        let k = 4.0 / 3.0 * (FRAC_PI_2 * 0.25).tan() * r;
        (-angle.sin() * k, angle.cos() * k)
    };
    let mut angle = phase * TAU;
    let mut path = PathGeometry::new().move_to(at(angle));
    for _ in 0..3 {
        let next = angle + FRAC_PI_2;
        let (from, to) = (at(angle), at(next));
        let (a, b) = (tangent(angle), tangent(next));
        path = path.cubic_to(
            Point::new(from.x + a.0, from.y + a.1),
            Point::new(to.x - b.0, to.y - b.1),
            to,
        );
        angle = next;
    }
    let mut style = StrokeStyle::solid(width);
    style.cap = StrokeLineCap::Round;
    cx.stroke_path(path, color, style);
}

pub struct ProgressRing {
    modifiers: sagui_core::tree::Modifiers,
    /// `None` is one and a half times the theme's icon size.
    diameter: Option<f64>,
    active: Option<RwSignal<bool>>,
}

/// An arc turning over a faint track, 24 DIP unless [`size`](ProgressRing::size)
/// says otherwise.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn progress_ring() -> ProgressRing {
    ProgressRing {
        modifiers: Default::default(),
        diameter: None,
        active: None,
    }
}

impl ProgressRing {
    #[inline(never)]
    pub fn size(mut self, diameter: impl Into<f64>) -> Self {
        let diameter = diameter.into();
        self.diameter = Some(diameter.max(12.0));
        self
    }

    #[inline(never)]
    pub fn active(mut self, active: RwSignal<bool>) -> Self {
        self.active = Some(active);
        self
    }
}

struct ProgressRingWidget {
    diameter: Option<f64>,
    /// The diameter of the last layout.
    side: f64,
    active: Option<RwSignal<bool>>,
    cached_active: bool,
    phase: f64,
}

impl ProgressRing {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for ProgressRing {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let cached_active = self.active.map(|s| s.get()).unwrap_or(true);

            tree.insert_widget(
                ProgressRingWidget {
                    diameter: self.diameter,
                    side: 0.0,
                    active: self.active,
                    cached_active,
                    phase: 0.0,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ProgressRingWidget {
    fn reactive_invalidation(&self) -> sagui_core::tree::ReactiveInvalidation {
        sagui_core::tree::ReactiveInvalidation::PaintOnly
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        if let Some(sig) = self.active {
            let (next, deps) = reactive::track_reads(|| sig.get());
            let changed = next != self.cached_active;
            self.cached_active = next;
            (changed, deps)
        } else {
            (false, FxHashSet::default())
        }
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        if !self.cached_active {
            return (false, false);
        }
        let next = spinner_phase(now);
        let changed = (next - self.phase).abs() > 1e-3;
        self.phase = next;
        (changed, true)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        self.side = self
            .diameter
            .unwrap_or_else(|| f64::from(cx.theme().metrics.icon_size) * 1.5);
        Size::new(self.side, self.side)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if !self.cached_active {
            return;
        }
        let colors = cx.theme().colors;
        let radius = self.side.min(bounds.width()).min(bounds.height()) * 0.5;
        let width = spinner_width(radius);
        cx.stroke_circle(bounds.center(), radius - width * 0.5, colors.track, width);
        spinner(cx, bounds.center(), radius, self.phase, colors.accent);
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::ProgressIndicator,
        ))
    }
}
