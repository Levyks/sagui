//! Two-pass measure and arrange layout engine for `UiTree`.

use super::{NodeFlags, TreeLayoutCx, UiTree};
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::NodeId;

impl UiTree {
    /// Measures the root node's natural desired size under loose `max` constraints.
    pub fn measure_desired(&mut self, max: Size) -> Size {
        self.process_reactive_updates();
        let Some(root) = self.root else {
            return Size::ZERO;
        };
        self.measure_node(root, BoxConstraints::loose(max))
    }

    /// Runs two-pass measure & arrange from the root and any open popup overlays.
    pub fn layout(&mut self, viewport: Size) {
        if self.viewport != viewport {
            self.viewport = viewport;
            self.full_repaint = true;
        }
        self.process_reactive_updates();
        if let Some(root) = self.root {
            let constraints = BoxConstraints::tight(viewport);
            let _ = self.measure_node(root, constraints);
            self.arrange_node(root, Rect::from_origin_size(Point::ORIGIN, viewport));
        }

        let overlay_count = self.overlays.len();
        for i in 0..overlay_count {
            let (node, origin) = (self.overlays[i].node, self.overlays[i].origin);
            let desired = self.measure_node(node, BoxConstraints::loose(viewport));
            // Keep popup inside the viewport; if it overflows the bottom, flip above the anchor
            // when there is more room above than below so it doesn't cover the trigger input.
            let x = origin
                .x
                .min((viewport.width - desired.width - 6.0).max(0.0))
                .max(0.0);
            let y = if origin.y + desired.height <= viewport.height - 4.0 {
                origin.y.max(0.0)
            } else {
                let flipped = origin.y - 38.0 - desired.height;
                if flipped >= 4.0 {
                    flipped
                } else {
                    (viewport.height - desired.height - 4.0).max(0.0)
                }
            };
            self.arrange_node(node, Rect::from_origin_size(Point::new(x, y), desired));
        }
        self.needs_layout = false;
    }

    pub(super) fn measure_node(&mut self, id: NodeId, constraints: BoxConstraints) -> Size {
        let (mut widget, children) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return Size::ZERO;
            };
            let Some(widget) = node.widget.take() else {
                return Size::ZERO;
            };
            (widget, node.children.clone())
        };

        let size = {
            let mut cx = TreeLayoutCx { tree: self };
            widget.measure(&mut cx, &children, constraints)
        };

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
        constraints.constrain(size)
    }

    pub(super) fn arrange_node(&mut self, id: NodeId, bounds: Rect) {
        let (mut widget, children, moved_rects) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            let prev = node.bounds;
            let moved = (prev.x0 - bounds.x0).abs() > 0.01
                || (prev.y0 - bounds.y0).abs() > 0.01
                || (prev.x1 - bounds.x1).abs() > 0.01
                || (prev.y1 - bounds.y1).abs() > 0.01;
            node.prev_bounds = prev;
            node.bounds = bounds;
            node.flags.remove(NodeFlags::NEEDS_LAYOUT);
            let moved_rects = if moved {
                node.flags.insert(NodeFlags::NEEDS_PAINT);
                Some((prev.inflate(4.0, 4.0), bounds.inflate(4.0, 4.0)))
            } else {
                None
            };
            let Some(widget) = node.widget.take() else {
                return;
            };
            (widget, node.children.clone(), moved_rects)
        };

        if let Some((old_r, new_r)) = moved_rects {
            if old_r.width() > 0.0 && old_r.height() > 0.0 {
                self.add_dirty_rect(old_r);
            }
            if new_r.width() > 0.0 && new_r.height() > 0.0 {
                self.add_dirty_rect(new_r);
            }
        }

        {
            let mut cx = TreeLayoutCx { tree: self };
            widget.arrange(&mut cx, &children, bounds);
        }

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
    }
}
