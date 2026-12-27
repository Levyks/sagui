//! [`pull_to_refresh`]: loads again when content is pulled down from its start.

use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::event::{Event, Key, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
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
/// The state comes first and the content last, as in `busy_indicator` and `popup`.
///
/// `view` is usually something that scrolls, such as a list. F5 does the same where
/// something in it has the focus, and screen readers get a button.
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::{label, pull_to_refresh, scroll_viewer};
/// let busy = signal(false);
/// let view = pull_to_refresh(busy, move || busy.set(true), scroll_viewer(label("News")));
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn pull_to_refresh<V: View>(
    busy: impl IntoReactive<bool>,
    refresh: impl FnMut() + 'static,
    view: V,
) -> PullToRefresh {
    PullToRefresh {
        modifiers: Default::default(),
        view: view.into_child(),
        busy: busy.into_reactive(),
        refresh: BoxFn::new(Box::new(refresh)),
    }
}

/// The view made by [`pull_to_refresh`].
pub struct PullToRefresh {
    modifiers: sagui_core::tree::Modifiers,
    view: sagui_core::tree::AnyView,
    busy: ReactiveProp<bool>,
    refresh: BoxFn<dyn FnMut()>,
}

impl PullToRefresh {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for PullToRefresh {
    fn build(self, tree: &mut UiTree) -> NodeId {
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
                name: String::new(),
            },
            smallvec![child],
        );
        self.modifiers.apply(tree, id)
    }
}

struct Refresh {
    source: ReactiveProp<bool>,
    busy: bool,
    refresh: BoxFn<dyn FnMut()>,
    /// How far the mark has come down under the finger.
    pull: f64,
    held: bool,
    turn: f64,
    place: Transition,
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    name: String,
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
    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::default().pans([false, false, false, !self.busy])
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.name = localization.message(Message::Refresh).to_string();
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
        cx.measure_wrapped(children, c)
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
            Event::PointerPan {
                delta_x, delta_y, ..
            } if self.held || delta_y > delta_x.abs() && !self.busy && !cx.is_fling() => {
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
            Event::PointerCancel if self.held => {
                self.held = false;
                self.pull = 0.0;
                cx.request_paint();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::F(5),
                modifiers,
            } if modifiers.is_empty() && !self.busy => {
                (self.refresh)();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::Button);
        node.set_label(self.name.clone());
        if self.busy {
            node.set_busy();
        } else {
            node.add_action(Action::Click);
        }
        let place = Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y0 + 1.0);
        vec![sagui_core::tree::SemanticChild::new("refresh", place, node)]
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(&mut self, _: &mut Cx<'_>, _: &str, action: sagui_core::accesskit::Action) {
        if action == sagui_core::accesskit::Action::Click && !self.busy {
            (self.refresh)();
        }
    }
}
