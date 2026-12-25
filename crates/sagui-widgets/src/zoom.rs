//! [`zoomable`]: a view enlarged with two fingers.

use sagui_core::event::{Event, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size, Vec2};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

/// Lets two fingers enlarge `view` and one finger move it while it is enlarged. A double
/// tap or double click enlarges it there, and again brings it back; Ctrl and the wheel
/// work too.
///
/// The view is given more room, not drawn larger, so this is for what fills the room it
/// gets: images, canvases, charts and maps. Text on it keeps its size.
///
/// ```ignore
/// zoomable(image_view(photo)).max_zoom(6.0)
/// ```
pub fn zoomable<V: View>(view: V) -> Zoomable<V> {
    Zoomable {
        modifiers: Default::default(),
        view,
        max: 5.0,
    }
}

/// The view made by [`zoomable`].
pub struct Zoomable<V> {
    modifiers: sagui_core::tree::Modifiers,
    view: V,
    max: f64,
}

impl<V> Zoomable<V> {
    /// The most it is enlarged. Default: 5 times.
    pub fn max_zoom(mut self, max: f64) -> Self {
        self.max = max.max(1.0);
        self
    }
}

impl<V: View> Zoomable<V> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl<V: View> View for Zoomable<V> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let child = self.view.build(tree);
        tree.use_pinch();
        let id = tree.insert_widget(
            Zoom {
                max: self.max,
                scale: 1.0,
                offset: Vec2::ZERO,
                drag: None,
            },
            smallvec![child],
        );
        modifiers.apply(tree, id)
    }
}

struct Zoom {
    max: f64,
    scale: f64,
    /// Of the enlarged view's corner from the corner of the bounds.
    offset: Vec2,
    /// A mouse moves it from here.
    drag: Option<Point>,
}

impl Zoom {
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

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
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
