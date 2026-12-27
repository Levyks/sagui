//! Two-pass measure and arrange layout engine for `UiTree`.

use super::{NodeFlags, TreeLayoutCx, UiTree};
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::NodeId;
use crate::reactive;

/// The range of sizes a node's content may take along one axis: measure lays it out
/// within it and arrange gives it the upper end, so the two cannot disagree.
///
/// `floor` and `room` are the least and the most the parent allows, margins taken off.
/// A fixed or maximum size wins over `floor`, a minimum wins over both, and nothing is
/// larger than `room`: content that does not fit then shows up as overflow.
#[inline]
pub(super) fn resolve_axis(
    floor: f64,
    room: f64,
    fixed: Option<f64>,
    min: Option<f64>,
    max: Option<f64>,
) -> (f64, f64) {
    let mut most = fixed.unwrap_or(room);
    if let Some(max) = max {
        most = most.min(max);
    }
    if let Some(min) = min {
        most = most.max(min);
    }
    most = most.min(room);
    let least = match fixed {
        Some(_) => most,
        None => floor.max(min.unwrap_or(0.0)).min(most),
    };
    (least, most)
}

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
        let layout_start = web_time::Instant::now();
        if self.viewport != viewport {
            self.viewport = viewport;
            self.needs_layout = true;
            self.full_repaint = true;
        }
        self.process_reactive_updates();
        // Writes after this point belong to the next frame so measure, arrange,
        // paint, hit testing, and accessibility all use one coherent snapshot.
        self.frozen_reactive_epoch = Some(reactive::current_epoch());
        if !self.needs_layout && self.reveal_focus.is_none() {
            self.diagnostics
                .record_layout(layout_start.elapsed().as_secs_f64() * 1000.0, false);
            return;
        }
        let mut layout_start = layout_start;
        self.second_pass = false;
        self.layout_pass(viewport);
        if std::mem::take(&mut self.second_pass) {
            self.frozen_reactive_epoch = None;
            self.process_reactive_updates();
            self.frozen_reactive_epoch = Some(reactive::current_epoch());
            if self.layout_is_dirty() {
                // Diagnostics describe the pass that gets painted.
                layout_start = web_time::Instant::now();
                self.layout_pass(viewport);
            }
        }
        if let Some(id) = self.reveal_focus.take() {
            self.reveal_focused(viewport, id);
        }
        if let Some(root) = self.root {
            // Overflow diagnostics (sagui addition — MewUI has no equivalent): count
            // visible arranged children whose bounds escape their parent's bounds in
            // containers that do not clip them. Clipped overflow is containerized by
            // contract and does not count. Cheap O(nodes) arithmetic, layout-time only.
            self.overflow.clear();
            let mut stack = vec![root];
            while let Some(id) = stack.pop() {
                let Some(node) = self.nodes.get(id) else {
                    continue;
                };
                if !node.props.cached_visible {
                    continue;
                }
                let parent_bounds = node.bounds;
                if node.widget.as_ref().is_some_and(|w| w.unfit_width() > 0.5) {
                    self.overflow.push((id, id));
                }
                for (idx, &child) in node.children.iter().enumerate() {
                    if node
                        .widget
                        .as_ref()
                        .is_some_and(|w| !w.is_child_visible(idx))
                    {
                        continue;
                    }
                    let Some(cn) = self.nodes.get(child) else {
                        continue;
                    };
                    if !cn.props.cached_visible
                        || cn.widget.as_ref().is_some_and(|child| child.is_collapsed())
                    {
                        continue;
                    }
                    stack.push(child);
                    let clipped = node
                        .widget
                        .as_ref()
                        .and_then(|w| w.child_clip(parent_bounds, idx))
                        .is_some()
                        || node.props.cached_clip_to_bounds;
                    if clipped {
                        continue;
                    }
                    let b = cn.bounds;
                    let escaping = b.x0 < parent_bounds.x0 - 0.5
                        || b.y0 < parent_bounds.y0 - 0.5
                        || b.x1 > parent_bounds.x1 + 0.5
                        || b.y1 > parent_bounds.y1 + 0.5;
                    if escaping {
                        self.overflow.push((id, child));
                    }
                }
            }
            let first = self.overflow.first().map(|&(parent, child)| {
                let p = self.nodes[parent].bounds;
                let c = self.nodes[child].bounds;
                (
                    child,
                    (p.x0 - c.x0).max(c.x1 - p.x1).max(0.),
                    (p.y0 - c.y0).max(c.y1 - p.y1).max(0.),
                )
            });
            self.diagnostics
                .record_overflow(self.overflow.len() as u32, first);
        }

        // Only the painted pass decides that an anchor is scrolled out of sight.
        if let Some(layer) = self.popups {
            (layer.close_clipped)(self);
        }
        // A request from the second pass is served by the next frame.
        self.needs_layout = std::mem::take(&mut self.second_pass);
        self.diagnostics
            .record_layout(layout_start.elapsed().as_secs_f64() * 1000.0, true);
    }

    /// Scrolls the areas around the focused field until its caret is within
    /// `visible`, the part of the window that can be seen, for example above an
    /// on-screen keyboard. What no area can bring there is left to the host.
    /// Returns whether the caret moved.
    pub fn reveal_ime_caret(&mut self, visible: Rect) -> bool {
        let before = self.ime_cursor_area();
        if let (Some(id), Some(_)) = (self.focused, before) {
            self.reveal_around(self.viewport, id, Some(visible));
        }
        self.ime_cursor_area() != before
    }

    /// Scrolls every area around the focused `id` to show it, innermost first,
    /// laying out between them so that each sees where the last one left it.
    fn reveal_focused(&mut self, viewport: Size, id: NodeId) {
        self.reveal_around(viewport, id, None);
    }

    /// Shows the focused node, or with `visible` its caret within that.
    fn reveal_around(&mut self, viewport: Size, id: NodeId, visible: Option<Rect>) {
        /// Room kept around the control, if the area has it to spare.
        const MARGIN: f64 = 8.0;
        fn inside(view: (f64, f64), span: (f64, f64)) -> bool {
            span.0 >= view.0 - 0.5 && span.1 <= view.1 + 0.5
        }
        /// What to ask for along one axis: a span already inside stays put.
        fn wanted(view: (f64, f64), span: (f64, f64)) -> (f64, f64) {
            if inside(view, span) {
                return span;
            }
            let room = (view.1 - view.0) - (span.1 - span.0);
            // Too big to fit: its start is what shows.
            let margin = if room < 0.0 {
                0.0
            } else {
                MARGIN.min(room / 2.0)
            };
            (span.0 - margin, span.1 + margin)
        }
        if self.focused != Some(id) {
            return;
        }
        let mut child = id;
        while let Some(parent) = self.nodes.get(child).and_then(|n| n.parent) {
            child = parent;
            let at = match visible {
                Some(_) => match self.ime_cursor_area() {
                    Some(caret) => caret,
                    None => return,
                },
                None => self.nodes[id].bounds,
            };
            let node = &mut self.nodes[parent];
            let view = match visible {
                Some(visible) => node.bounds.intersect(visible),
                None => node.bounds,
            };
            if view.width() <= 0.0 || view.height() <= 0.0 {
                continue;
            }
            let (across, down) = ((view.x0, view.x1), (view.y0, view.y1));
            if inside(across, (at.x0, at.x1)) && inside(down, (at.y0, at.y1)) {
                continue;
            }
            let x = wanted(across, (at.x0, at.x1));
            let y = wanted(down, (at.y0, at.y1));
            let target = Rect::new(x.0, y.0, x.1, y.1);
            if node
                .widget
                .as_mut()
                .is_some_and(|w| w.scroll_to_rect(view, target))
            {
                self.mark_layout_dirty(parent);
                self.mark_node_paint_dirty(parent);
                self.layout_pass(viewport);
            }
        }
    }

    /// Measures and arranges the root and the popup overlays once.
    fn layout_pass(&mut self, viewport: Size) {
        if let Some(root) = self.root {
            let constraints = BoxConstraints::tight(viewport);
            let _ = self.measure_node(root, constraints);
            self.arrange_node(root, Rect::from_origin_size(Point::ORIGIN, viewport));
        }

        if let Some(layer) = self.popups {
            (layer.layout)(self, viewport);
        }
    }

    /// Whether a change since the last arrange reached the root of the tree or a popup.
    fn layout_is_dirty(&self) -> bool {
        self.root
            .into_iter()
            .chain(self.overlays.iter().map(|overlay| overlay.node))
            .any(|id| {
                self.nodes
                    .get(id)
                    .is_some_and(|node| node.flags.contains(NodeFlags::NEEDS_LAYOUT))
            })
    }

    pub(super) fn measure_node(&mut self, id: NodeId, constraints: BoxConstraints) -> Size {
        let (
            mut widget,
            children,
            visible,
            margin,
            width,
            height,
            min_w,
            min_h,
            max_w,
            max_h,
            free_w,
            free_h,
        ) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return Size::ZERO;
            };
            if !node.props.cached_visible {
                node.last_constraints = Some(constraints);
                node.last_measured = Size::ZERO;
                return Size::ZERO;
            }
            if !node.flags.contains(NodeFlags::NEEDS_LAYOUT)
                && node.last_constraints == Some(constraints)
            {
                return constraints.constrain(node.last_measured);
            }
            let (free_w, free_h) = node.keeps_own_size();
            let Some(widget) = node.widget.take() else {
                return Size::ZERO;
            };
            (
                widget,
                node.children.clone(),
                node.props.cached_visible,
                node.props.margin,
                node.props.width,
                node.props.height,
                node.props.min_width,
                node.props.min_height,
                node.props.max_width,
                node.props.max_height,
                free_w,
                free_h,
            )
        };
        if !visible {
            return Size::ZERO;
        }

        let mh = margin.x_value();
        let mv = margin.y_value();
        // What is placed at a side of its slot need not be as large as the slot.
        let floor = |free: bool, least: f64| if free { 0.0 } else { least.max(0.0) };
        let (min_width, max_width) = resolve_axis(
            floor(free_w, constraints.min.width - mh),
            (constraints.max.width - mh).max(0.0),
            width,
            min_w,
            max_w,
        );
        let (min_height, max_height) = resolve_axis(
            floor(free_h, constraints.min.height - mv),
            (constraints.max.height - mv).max(0.0),
            height,
            min_h,
            max_h,
        );
        let inner_constraints = BoxConstraints::new(
            Size::new(min_width, min_height),
            Size::new(max_width, max_height),
        );

        // A width of its own is all for what is inside.
        let in_line = self.in_line;
        self.in_line &= width.is_none();
        let size = {
            let mut cx = TreeLayoutCx {
                tree: self,
                current: id,
            };
            widget.measure(&mut cx, &children, inner_constraints)
        };
        self.in_line = in_line;

        let measured = inner_constraints.constrain(size);
        let total = Size::new(measured.width + mh, measured.height + mv);
        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
            node.last_constraints = Some(constraints);
            node.last_measured = total;
        }
        constraints.constrain(total)
    }

    pub(super) fn arrange_node(&mut self, id: NodeId, bounds: Rect) {
        let (mut widget, children, moved_rects, inner_bounds) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            if !node.props.cached_visible {
                let prev = node.bounds;
                node.prev_bounds = prev;
                node.bounds = Rect::ZERO;
                node.flags.remove(NodeFlags::NEEDS_LAYOUT);
                if prev.width() > 0.0 && prev.height() > 0.0 {
                    let r = node
                        .widget
                        .as_ref()
                        .map_or_else(|| prev.inflate(4., 4.), |w| w.paint_bounds(prev));
                    self.add_dirty_rect(r);
                }
                return;
            }

            let m = node.props.margin;
            let own = node.last_measured;
            let (free_w, free_h) = node.keeps_own_size();
            let avail = Rect::new(
                bounds.x0 + m.x0,
                bounds.y0 + m.y0,
                (bounds.x1 - m.x1).max(bounds.x0 + m.x0),
                (bounds.y1 - m.y1).max(bounds.y0 + m.y0),
            );
            // The slot is both what the parent wants filled and all the room there is.
            let p = &node.props;
            let room = |free: bool, slot: f64, own: f64| if free { own.min(slot) } else { slot };
            let (_, target_w) = resolve_axis(
                avail.width(),
                room(free_w, avail.width(), own.width - m.x_value()),
                p.width,
                p.min_width,
                p.max_width,
            );
            let (_, target_h) = resolve_axis(
                avail.height(),
                room(free_h, avail.height(), own.height - m.y_value()),
                p.height,
                p.min_height,
                p.max_height,
            );

            let x0 = match node.props.h_align {
                crate::style::Alignment::Start | crate::style::Alignment::Stretch => avail.x0,
                crate::style::Alignment::Center => avail.x0 + (avail.width() - target_w) * 0.5,
                crate::style::Alignment::End => avail.x1 - target_w,
            };
            let y0 = match node.props.v_align {
                crate::style::Alignment::Start | crate::style::Alignment::Stretch => avail.y0,
                crate::style::Alignment::Center => avail.y0 + (avail.height() - target_h) * 0.5,
                crate::style::Alignment::End => avail.y1 - target_h,
            };
            let inner = Rect::from_origin_size(Point::new(x0, y0), Size::new(target_w, target_h));

            let prev = node.bounds;
            let moved = (prev.x0 - inner.x0).abs() > 0.01
                || (prev.y0 - inner.y0).abs() > 0.01
                || (prev.x1 - inner.x1).abs() > 0.01
                || (prev.y1 - inner.y1).abs() > 0.01;
            node.prev_bounds = prev;
            node.bounds = inner;
            node.flags.remove(NodeFlags::NEEDS_LAYOUT);
            let Some(widget) = node.widget.take() else {
                return;
            };
            let moved_rects = if moved {
                node.flags.insert(NodeFlags::NEEDS_PAINT);
                Some((widget.paint_bounds(prev), widget.paint_bounds(inner)))
            } else {
                None
            };
            (widget, node.children.clone(), moved_rects, inner)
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
            let mut cx = TreeLayoutCx {
                tree: self,
                current: id,
            };
            widget.arrange(&mut cx, &children, inner_bounds);
        }

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
    }
}
