//! Indeterminate clock-animated circular loading spinner (`ProgressRing`).

use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::f64::consts::TAU;
use std::time::Duration;

pub struct ProgressRing {
    modifiers: sagui_core::tree::Modifiers,
    diameter: f64,
    active: Option<RwSignal<bool>>,
}

/// Indeterminate clock-animated circular loading spinner.
pub fn progress_ring() -> ProgressRing {
    ProgressRing {
        modifiers: Default::default(),
        diameter: 28.0,
        active: None,
    }
}

impl ProgressRing {
    pub fn size(mut self, diameter: impl Into<f64>) -> Self {
        let diameter = diameter.into();
        self.diameter = diameter.max(12.0);
        self
    }

    pub fn active(mut self, active: RwSignal<bool>) -> Self {
        self.active = Some(active);
        self
    }
}

struct ProgressRingWidget {
    diameter: f64,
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
        let next = (now.as_secs_f64() / 1.1).fract() * TAU;
        let changed = (next - self.phase).abs() > 1e-3;
        self.phase = next;
        (changed, true)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        Size::new(self.diameter, self.diameter)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if !self.cached_active {
            return;
        }
        let accent = cx.theme().colors.accent;
        let center = Point::new(
            bounds.x0 + bounds.width() * 0.5,
            bounds.y0 + bounds.height() * 0.5,
        );
        let ring_r = (self.diameter * 0.5 - 3.5).max(3.0);
        let dots = 8usize;
        for i in 0..dots {
            let frac = i as f64 / dots as f64;
            let angle = self.phase - frac * TAU;
            let x = center.x + angle.cos() * ring_r;
            let y = center.y + angle.sin() * ring_r;
            let alpha = ((1.0 - frac * 0.82) * 255.0).round() as u8;
            let dot_r = (self.diameter * 0.09 * (1.0 - frac * 0.35)).max(1.5);
            cx.fill_circle(
                Point::new(x, y),
                dot_r,
                Color::rgba(accent.r, accent.g, accent.b, alpha),
            );
        }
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
