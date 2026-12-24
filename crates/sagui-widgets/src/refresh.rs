//! [`pull_to_refresh`]: loads again when content is pulled down from its start.

use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::event::{Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{ChildClip, Cx, Haptic, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;
use std::time::Duration;

/// How far the mark must come down to load.
const ENOUGH: f64 = 64.0;
/// Where it waits while loading.
const REST: f64 = 52.0;
const RADIUS: f64 = 18.0;

/// Runs `refresh` when a finger pulls the content of `view` down past its start and
/// lets go. `busy` says that loading is under way: the mark turns until it is `false`.
///
/// `view` is usually something that scrolls, such as a list. A mouse cannot do this, and
/// neither can a screen reader: offer a button as well.
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::{label, pull_to_refresh, scroll_viewer};
/// let busy = signal(false);
/// let view = pull_to_refresh(scroll_viewer(label("News")), busy, move || busy.set(true));
/// ```
pub fn pull_to_refresh<V: View>(
    view: V,
    busy: impl IntoReactive<bool>,
    refresh: impl FnMut() + 'static,
) -> PullToRefresh<V> {
    PullToRefresh {
        modifiers: Default::default(),
        view,
        busy: busy.into_reactive(),
        refresh: Box::new(refresh),
    }
}

/// The view made by [`pull_to_refresh`].
pub struct PullToRefresh<V> {
    modifiers: sagui_core::tree::Modifiers,
    view: V,
    busy: ReactiveProp<bool>,
    refresh: Box<dyn FnMut()>,
}

impl<V: View> PullToRefresh<V> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl<V: View> View for PullToRefresh<V> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let child = self.view.build(tree);
        let id = tree.insert_widget(
            Refresh {
                source: self.busy,
                busy: false,
                refresh: self.refresh,
                pull: 0.0,
                held: false,
                turn: 0.0,
                place: Default::default(),
            },
            smallvec![child],
        );
        modifiers.apply(tree, id)
    }
}

struct Refresh {
    source: ReactiveProp<bool>,
    busy: bool,
    refresh: Box<dyn FnMut()>,
    /// How far the mark has come down under the finger.
    pull: f64,
    held: bool,
    turn: f64,
    place: Transition,
}

impl Refresh {
    fn target(&self) -> f64 {
        match (self.held, self.busy) {
            (true, _) => self.pull,
            (false, true) => REST,
            (false, false) => 0.0,
        }
    }
}

impl Widget for Refresh {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| self.source.update(&mut self.busy))
    }

    fn child_clip(&self, bounds: Rect, _: usize) -> Option<ChildClip> {
        Some(ChildClip::rect(bounds))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        cx.measure_child(children[0], c)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        cx.arrange_child(children[0], bounds);
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        if self.busy {
            self.turn = (now.as_secs_f64() / 0.9).fract() * std::f64::consts::TAU;
        }
        (self.busy, self.busy)
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = *cx.theme();
        let key = u32::from(self.held) | u32::from(self.busy) << 1;
        // Under the finger it does not lag behind.
        let at = if self.held {
            self.place.jump(key, self.pull);
            self.pull
        } else {
            self.place
                .toward(cx, key, self.target(), theme.motion.slide)
        };
        if at < 1.0 {
            return;
        }
        let center = Point::new(bounds.center().x, bounds.y0 + at - RADIUS);
        cx.with_clip(bounds, |cx| {
            cx.fill_circle(center, RADIUS + 0.5, theme.colors.hairline);
            cx.fill_circle(center, RADIUS, theme.colors.surface_raised);
            let ready = at >= ENOUGH || self.busy;
            let color = if ready {
                theme.colors.accent
            } else {
                theme.colors.muted
            };
            // Drawn further round the further it is pulled.
            let round = if self.busy {
                0.75
            } else {
                (at / ENOUGH).min(1.0) * 0.85
            };
            let (r, steps) = (RADIUS * 0.45, 28);
            let from = self.turn - std::f64::consts::FRAC_PI_2;
            let point = |step: usize| {
                let angle =
                    from + std::f64::consts::TAU * round * step as f64 / f64::from(steps as u32);
                Point::new(center.x + angle.cos() * r, center.y + angle.sin() * r)
            };
            for step in 0..steps {
                cx.draw_line(point(step), point(step + 1), color, 2.2);
            }
        });
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        match *event {
            // What the content under it had no use for, being at its start.
            Event::PointerPan { delta_y, .. }
                if self.held || delta_y > 0.0 && !self.busy && !cx.is_fling() =>
            {
                if !self.held {
                    self.held = true;
                    cx.capture_pan();
                }
                let before = self.pull;
                // Harder to pull the further it is.
                let give = (1.0 - self.pull / (ENOUGH * 2.0)).max(0.1);
                let moved = if delta_y > 0.0 {
                    delta_y * give
                } else {
                    delta_y
                };
                self.pull = (self.pull + moved).max(0.0);
                if (before >= ENOUGH) != (self.pull >= ENOUGH) {
                    cx.haptic(Haptic::Tick);
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::PanEnd { .. } if self.held => {
                let enough = self.pull >= ENOUGH;
                self.held = false;
                self.pull = 0.0;
                if enough {
                    cx.haptic(Haptic::Confirm);
                    (self.refresh)();
                }
                cx.request_paint();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
