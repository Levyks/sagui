//! [`zoomable`]: a view enlarged with two fingers.

use crate::chrome;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size, Vec2};
use sagui_core::id::NodeId;
use sagui_core::localization::{Localization, Message};
use sagui_core::render::PaintCx;
use sagui_core::tree::{ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

/// Lets two fingers enlarge `view` and one finger move it while it is enlarged. A double
/// tap or double click enlarges it there, and again brings it back; Ctrl and the wheel
/// work too. With the focus, `+` and `-` change the size, `0` brings it back and the
/// arrows move it. Give it a name for screen readers with `accessible_label`.
///
/// The view is given more room, not drawn larger, so this is for what fills the room it
/// gets: images, canvases, charts and maps. Text on it keeps its size.
///
/// ```ignore
/// zoomable(image_view(photo)).max_zoom(6.0)
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn zoomable<V: View>(view: V) -> Zoomable {
    Zoomable {
        modifiers: Default::default(),
        view: view.into_child(),
        max: 5.0,
    }
}

/// The view made by [`zoomable`].
pub struct Zoomable {
    modifiers: sagui_core::tree::Modifiers,
    view: sagui_core::tree::AnyView,
    max: f64,
}

impl Zoomable {
    /// The most it is enlarged. Default: 5 times.
    #[inline(never)]
    pub fn max_zoom(mut self, max: f64) -> Self {
        self.max = max.max(1.0);
        self
    }
}

impl Zoomable {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for Zoomable {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child = self.view.build(tree);
        tree.use_pinch();
        let id = tree.insert_widget(
            Zoom {
                max: self.max,
                scale: 1.0,
                offset: Vec2::ZERO,
                drag: None,
                name: String::new(),
            },
            smallvec![child],
        );
        self.modifiers.apply(tree, id)
    }
}

struct Zoom {
    max: f64,
    scale: f64,
    /// Of the enlarged view's corner from the corner of the bounds.
    offset: Vec2,
    /// A mouse moves it from here.
    drag: Option<Point>,
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    name: String,
}

/// One step of the keyboard and of screen readers.
const STEP: f64 = 1.25;

impl Zoom {
    /// Keys act on the middle.
    fn key(&mut self, bounds: Rect, key: Key, modifiers: Modifiers) -> bool {
        if modifiers.intersects(Modifiers::ALT | Modifiers::META) {
            return false;
        }
        let far = bounds.size() * 0.15;
        match key {
            Key::Char('+' | '=') => self.zoom(bounds, bounds.center(), STEP),
            Key::Char('-') => self.zoom(bounds, bounds.center(), 1.0 / STEP),
            Key::Char('0') => self.zoom(bounds, bounds.center(), 0.0),
            Key::Left => self.pan(bounds, Vec2::new(far.width, 0.0)),
            Key::Right => self.pan(bounds, Vec2::new(-far.width, 0.0)),
            Key::Up => self.pan(bounds, Vec2::new(0.0, far.height)),
            Key::Down => self.pan(bounds, Vec2::new(0.0, -far.height)),
            _ => false,
        }
    }

    fn is_zoomed(&self) -> bool {
        self.scale > 1.001
    }

    /// Keeps the view over all of its bounds. Returns whether it moved from `before`.
    fn settle(&mut self, bounds: Rect, before: (f64, Vec2)) -> bool {
        let room = |size: f64| size * (self.scale - 1.0);
        self.offset.x = self.offset.x.clamp(-room(bounds.width()), 0.0);
        self.offset.y = self.offset.y.clamp(-room(bounds.height()), 0.0);
        (self.scale, self.offset) != before
    }

    /// Enlarges by `factor`, keeping what is at `at` there.
    fn zoom(&mut self, bounds: Rect, at: Point, factor: f64) -> bool {
        let before = (self.scale, self.offset);
        let next = (self.scale * factor).clamp(1.0, self.max);
        let from = at - bounds.origin();
        self.offset = from - (from - self.offset) * (next / self.scale);
        self.scale = next;
        self.settle(bounds, before)
    }

    fn pan(&mut self, bounds: Rect, by: Vec2) -> bool {
        let before = (self.scale, self.offset);
        self.offset += by;
        self.settle(bounds, before)
    }
}

impl Widget for Zoom {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.name = localization.message(Message::Zoom).to_string();
    }

    fn touch_info(&self, bounds: Rect) -> sagui_core::tree::TouchInfo {
        let room = |size: f64| size * (self.scale - 1.0);
        let max = Point::new(room(bounds.width()), room(bounds.height()));
        sagui_core::tree::TouchInfo::default().at(Point::ORIGIN - self.offset, max)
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
        self.settle(bounds, (self.scale, self.offset));
        let size = bounds.size() * self.scale;
        if self.is_zoomed() {
            cx.measure_child(children[0], BoxConstraints::tight(size));
        }
        let origin = bounds.origin() + self.offset;
        cx.arrange_child(children[0], Rect::from_origin_size(origin, size));
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let radius = cx.theme().button.radius;
            chrome::focus_ring(cx, bounds.inset(-4.0), radius);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let changed = match *event {
            Event::Pinch {
                pos,
                scale,
                delta_x,
                delta_y,
            } => {
                let zoomed = self.zoom(bounds, pos, scale);
                let moved = self.pan(bounds, Vec2::new(delta_x, delta_y));
                if zoomed || moved {
                    cx.request_layout();
                }
                // Taken even at its limits, or the next movement would go elsewhere.
                return Propagation::Stop;
            }
            Event::PointerPan {
                delta_x, delta_y, ..
            } if self.is_zoomed() => self.pan(bounds, Vec2::new(delta_x, delta_y)),
            Event::PointerWheel {
                pos,
                delta_y,
                modifiers,
                ..
            } if modifiers.contains(Modifiers::CTRL) => {
                self.zoom(bounds, pos, 1.15_f64.powf(delta_y))
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                click_count,
                ..
            } => {
                if click_count == 2 {
                    let factor = if self.is_zoomed() {
                        0.0
                    } else {
                        2.5_f64.min(self.max)
                    };
                    self.zoom(bounds, pos, factor)
                } else {
                    self.drag = self.is_zoomed().then_some(pos);
                    return if self.drag.is_some() {
                        Propagation::Stop
                    } else {
                        Propagation::Continue
                    };
                }
            }
            // Keys that something inside had no use for are not meant for this.
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                self.key(bounds, key, modifiers)
            }
            Event::PointerMove { pos, .. } => match &mut self.drag {
                Some(last) => {
                    let by = pos - *last;
                    *last = pos;
                    self.pan(bounds, by)
                }
                None => false,
            },
            Event::PointerUp { .. } | Event::PointerCancel => {
                self.drag = None;
                false
            }
            _ => false,
        };
        if changed {
            cx.request_layout();
            return Propagation::Stop;
        }
        Propagation::Continue
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::Group);
        node.set_label(self.name.clone());
        node.set_value(format!("{:.0} %", self.scale * 100.0));
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        request: &sagui_core::accesskit::ActionRequest,
        bounds: Rect,
        _: NodeFlags,
    ) {
        use sagui_core::accesskit::Action;
        let factor = match request.action {
            Action::Increment => STEP,
            Action::Decrement => 1.0 / STEP,
            _ => return,
        };
        if self.zoom(bounds, bounds.center(), factor) {
            cx.request_layout();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_under_the_fingers_stays_there_and_nothing_uncovers_the_edge() {
        let bounds = Rect::new(10.0, 10.0, 110.0, 110.0);
        let mut zoom = Zoom {
            max: 4.0,
            scale: 1.0,
            offset: Vec2::ZERO,
            drag: None,
            name: String::new(),
        };
        assert!(zoom.zoom(bounds, Point::new(60.0, 60.0), 2.0));
        assert_eq!(zoom.offset, Vec2::new(-50.0, -50.0));
        zoom.pan(bounds, Vec2::new(500.0, -500.0));
        assert_eq!(zoom.offset, Vec2::new(0.0, -100.0));
        zoom.zoom(bounds, Point::new(60.0, 60.0), 100.0);
        assert_eq!(zoom.scale, 4.0);
        zoom.zoom(bounds, Point::new(60.0, 60.0), 0.0);
        assert_eq!((zoom.scale, zoom.offset), (1.0, Vec2::ZERO));
    }
}
