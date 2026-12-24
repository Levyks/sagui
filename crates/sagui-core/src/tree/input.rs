//! Hit-testing, event routing, bubbling, and pending action execution for `UiTree`.

use super::{Cx, ExternalPopupRequest, NodeFlags, PendingAction, UiTree, WindowCommand};
use crate::event::{Event, Key, Modifiers, MouseButton, Propagation};
use crate::geometry::Point;
use crate::id::NodeId;
use smallvec::SmallVec;

impl UiTree {
    /// Hit-tests the deepest node containing `point` (checking overlays first, respecting clip rects).
    pub fn hit_test(&self, point: Point) -> Option<NodeId> {
        self.visual_hit(point).filter(|&id| self.can_interact(id))
    }

    // Disabled widgets occlude anything behind them. Only passive events such
    // as scrolling or tooltip movement can continue to an enabled ancestor.
    fn visual_hit(&self, point: Point) -> Option<NodeId> {
        self.hit_test_overlays(point)
            .or_else(|| self.hit_test_node(self.root?, point))
    }

    fn passive_hit(&self, point: Point) -> Option<NodeId> {
        let mut hit = self.visual_hit(point)?;
        while self.nodes[hit].flags.contains(NodeFlags::DISABLED) {
            hit = self.nodes[hit].parent?;
        }
        Some(hit)
    }

    fn hit_test_overlays(&self, point: Point) -> Option<NodeId> {
        (0..self.overlays.len())
            .rev()
            .find_map(|index| self.hit_test_overlay_at(index, point))
    }

    /// A popup is a surface even when its content paints nothing, so a press on its
    /// empty space must not count as outside it. Passive bubbles opt out.
    fn hit_test_overlay_at(&self, index: usize, point: Point) -> Option<NodeId> {
        let id = self.overlays[index].node;
        self.hit_test_node(id, point).or_else(|| {
            let node = self.nodes.get(id)?;
            let surface = node.props.cached_visible
                && node.bounds.contains(point)
                && node
                    .widget
                    .as_ref()
                    .is_some_and(|w| w.blocks_outside_press());
            surface.then_some(id)
        })
    }

    fn hit_test_node(&self, id: NodeId, point: Point) -> Option<NodeId> {
        let node = self.nodes.get(id)?;
        if !node.props.cached_visible {
            return None;
        }
        if node
            .widget
            .as_ref()
            .is_some_and(|w| w.hit_test_overlay(node.bounds, point))
        {
            return Some(id);
        }
        // Children are traversed regardless of whether the point is inside this node's
        // own bounds: painting does not implicitly clip children, so hit-testing must
        // not either — otherwise visible overflow content becomes impossible to click,
        // and paint/hit-test disagree (MewUI has the same contract: elements overflow
        // their parents unless explicitly clipped, and hit-testing follows the visual).
        // The ONLY hit-test clipping is the explicit per-child clip below.
        // Per-child clips must agree with painting: a point outside the child's clip
        // cannot hit that child (MewUI enforces the same per control, e.g. ScrollViewer
        // rejects points outside the viewport even when children extend beyond it).
        for (idx, &child) in node.children.iter().enumerate().rev() {
            if !node.widget.as_ref().is_none_or(|w| w.is_child_visible(idx)) {
                continue;
            }
            let child_allowed = node
                .widget
                .as_ref()
                .and_then(|w| w.child_clip(node.bounds, idx))
                .map(|c| c.rect)
                .or(if node.props.cached_clip_to_bounds {
                    Some(node.bounds)
                } else {
                    None
                })
                .is_none_or(|clip| clip.contains(point));
            if child_allowed && let Some(hit) = self.hit_test_node(child, point) {
                return Some(hit);
            }
        }
        // The node itself can only be the hit target when the point is inside its own
        // bounds (children above may still be hit outside them). A widget that paints
        // nothing opts out, unless the node carries a cursor or tooltip of its own.
        let passes_through = node.widget.as_ref().is_some_and(|w| !w.hit_test_visible())
            && node.props.cursor.is_none()
            && node.props.tooltip_text.is_none();
        if passes_through || !node.bounds.contains(point) {
            return None;
        }
        Some(id)
    }

    /// Applies pending reactive and layout changes, so input hits what is current.
    fn prepare_dispatch(&mut self) {
        self.process_reactive_updates();
        if self.needs_layout && self.viewport != crate::geometry::Size::ZERO {
            self.layout(self.viewport);
        }
    }

    /// Routes an input event through hit-testing, focus/hover/press tracking, and bubbling.
    pub fn dispatch_event(&mut self, event: &Event) {
        self.prepare_dispatch();

        match *event {
            Event::PointerMove { pos, .. } => {
                let hit = self.passive_hit(pos);
                self.set_hovered(hit);
                // If a node is currently pressed (pointer capture), route drags to it even outside its bounds.
                if let Some(target) = self.pressed.or(hit) {
                    self.bubble_event(target, event);
                }
            }
            Event::PointerDown { pos, button, .. } => {
                // Clicking outside open popups dismisses them first, from the top
                // down to the one under the pointer.
                if self.dismiss_popups_outside(pos) {
                    self.cancel_pointer_capture();
                    return;
                }
                let hit = self.hit_test(pos);
                if button == MouseButton::Left {
                    if let Some(old) = self.pressed.take() {
                        if let Some(node) = self.nodes.get_mut(old) {
                            node.flags.remove(NodeFlags::PRESSED);
                        }
                        self.mark_node_paint_dirty(old);
                    }
                    if let Some(target) = hit {
                        if let Some(node) = self.nodes.get_mut(target) {
                            node.flags.insert(NodeFlags::PRESSED);
                        }
                        self.mark_node_paint_dirty(target);
                        self.pressed = Some(target);
                        if let Some(focusable) = self.nearest_focusable(target) {
                            self.set_focus(Some(focusable));
                        }
                    }
                    self.needs_paint = true;
                } else if button == MouseButton::Right
                    && let Some(focusable) = hit.and_then(|id| self.nearest_focusable(id))
                {
                    // Keyboard shortcuts must act on what the context menu acts on.
                    self.set_focus(Some(focusable));
                }
                if let Some(target) = hit {
                    self.bubble_event(target, event);
                }
            }
            Event::PointerUp { pos, button, .. } => {
                let hit = self.hit_test(pos);
                let target = if button == MouseButton::Left {
                    let prev_pressed = self.pressed.take();
                    if let Some(old) = prev_pressed {
                        if let Some(node) = self.nodes.get_mut(old) {
                            node.flags.remove(NodeFlags::PRESSED);
                        }
                        self.mark_node_paint_dirty(old);
                        self.needs_paint = true;
                    }
                    // A release never starts a new gesture. If another target
                    // now covers the pressed point, cancel instead of activating.
                    if let Some(old) = prev_pressed
                        && hit != Some(old)
                        && self.nodes[old].bounds.contains(pos)
                    {
                        self.pressed = Some(old);
                        self.cancel_pointer_capture();
                        None
                    } else {
                        prev_pressed
                    }
                } else {
                    hit
                };
                if let Some(target) = target {
                    self.bubble_event(target, event);
                }
            }
            Event::PointerWheel { pos, .. } | Event::PointerPan { pos, .. } => {
                if let Some(target) = self.passive_hit(pos) {
                    self.bubble_event(target, event);
                }
            }
            Event::KeyDown { key, modifiers } => {
                if key == Key::Escape && !self.overlays.is_empty() {
                    self.trim_popups(self.popup_count().saturating_sub(1));
                    self.process_reactive_updates();
                    return;
                }
                if let crate::command::InputMapMatch::Matched(cmd_id) = self
                    .input_map
                    .feed(crate::command::KeyChord::new(key, modifiers))
                    && self.command_router.execute(&cmd_id)
                {
                    self.process_reactive_updates();
                    return;
                }
                let popups = self.popup_count();
                if let Some(overlay) = self.overlays[..popups].last()
                    && self.bubble_event(overlay.node, event) == Propagation::Stop
                {
                    self.process_reactive_updates();
                    return;
                }
                let chord = crate::command::KeyChord::new(key, modifiers);
                // Explicit command bindings win. Otherwise choose the first
                // eligible owner in this focus scope, preferring the focused one.
                if self.popup_count() == 0
                    && let Some((_, action)) = self
                        .action_bindings
                        .iter()
                        .filter(|(id, action)| {
                            self.can_interact(*id)
                                && self
                                    .focus_scopes
                                    .last()
                                    .is_none_or(|(root, _)| self.is_descendant_of(*id, *root))
                                && action.is_enabled()
                                && action.key() == Some(chord)
                        })
                        .min_by_key(|(id, _)| Some(*id) != self.focused)
                    && action.invoke()
                {
                    self.process_reactive_updates();
                    return;
                }
                let start = self.focused.or(self.root);
                let handled = start
                    .map(|id| self.bubble_event(id, event) == Propagation::Stop)
                    .unwrap_or(false);
                if !handled && key == Key::Tab {
                    if modifiers.contains(Modifiers::SHIFT) {
                        self.focus_prev();
                    } else {
                        self.focus_next();
                    }
                }
            }
            Event::KeyUp { .. } | Event::TextInput(_) | Event::Ime(_) => {
                if let Some(start) = self.focused.or(self.root) {
                    self.bubble_event(start, event);
                }
            }
            Event::PointerCancel => self.cancel_pointer_capture(),
            // The pointer left the window, or a finger was lifted.
            Event::PointerLeave => self.set_hovered(None),
            Event::PendingChange | Event::FocusGained | Event::FocusLost | Event::DragLeave => {}
            Event::DragStart { pos, .. }
            | Event::DragOver { pos, .. }
            | Event::Drop { pos, .. } => {
                if let Some(target) = self.hit_test(pos) {
                    self.bubble_event(target, event);
                }
            }
            Event::FileDropped(_) => {
                if let Some(root) = self.root {
                    self.dispatch_direct(root, event);
                }
            }
        }

        self.process_reactive_updates();
    }

    /// Closes the popups a press at `pos` is outside of. Returns whether the press
    /// was used up doing so.
    fn dismiss_popups_outside(&mut self, pos: Point) -> bool {
        let count = self.popup_count();
        let keep = (0..count)
            .rev()
            .find(|&i| self.hit_test_overlay_at(i, pos).is_some())
            .map_or(0, |i| i + 1);
        let mut blocking = self.overlays[keep..count].iter().any(|o| {
            self.nodes[o.node]
                .widget
                .as_ref()
                .is_some_and(|w| w.blocks_outside_press())
        });
        // A popup opened by the clicked popup itself (a submenu) lets the press
        // through to its parent.
        if blocking && keep > 0 {
            blocking = self.overlays[keep].owner != Some(self.overlays[keep - 1].node);
        }
        // Also dismisses a tooltip.
        self.trim_popups(keep);
        blocking
    }

    /// Moves the hover to `hit`, telling every node that lost it.
    fn set_hovered(&mut self, hit: Option<NodeId>) {
        if hit == self.hovered {
            return;
        }
        let old_path = self
            .hovered
            .map(|id| self.ancestor_path(id))
            .unwrap_or_default();
        let new_path = hit.map(|id| self.ancestor_path(id)).unwrap_or_default();
        if let Some(old) = self.hovered {
            if let Some(node) = self.nodes.get_mut(old) {
                node.flags.remove(NodeFlags::HOVERED);
            }
            self.mark_node_paint_dirty(old);
        }
        if let Some(new) = hit {
            if let Some(node) = self.nodes.get_mut(new) {
                node.flags.insert(NodeFlags::HOVERED);
            }
            self.mark_node_paint_dirty(new);
        }
        self.hovered = hit;
        for id in old_path {
            if !new_path.contains(&id) {
                self.dispatch_direct(id, &Event::PointerLeave);
                // A tooltip ends when the pointer leaves the widget showing it.
                if self
                    .overlays
                    .last()
                    .is_some_and(|o| o.passive && o.owner == Some(id))
                {
                    self.trim_popups(self.overlays.len() - 1);
                }
            }
        }
        self.needs_paint = true;
    }

    /// Pans the content under `target` (the node hit when the pan began) by a finger movement
    /// in DIPs. Returns whether anything scrolled.
    pub fn dispatch_pan(&mut self, target: NodeId, pos: Point, delta_x: f64, delta_y: f64) -> bool {
        self.prepare_dispatch();
        let event = Event::PointerPan {
            pos,
            delta_x,
            delta_y,
        };
        // Virtualized or dynamic content may have been replaced since the pan began.
        let target = Some(target)
            .filter(|&id| self.can_interact(id))
            .or_else(|| self.hit_test(pos));
        let scrolled = target.is_some_and(|id| self.bubble_event(id, &event) == Propagation::Stop);
        self.process_reactive_updates();
        scrolled
    }

    /// Whether a widget at `pos` wants a finger drag starting there for itself (see
    /// [`Widget::claims_touch_drag`](super::Widget::claims_touch_drag)).
    pub fn claims_touch_drag(&self, pos: Point, dx: f64, dy: f64) -> bool {
        self.hit_test(pos).is_some_and(|hit| {
            self.ancestor_path(hit).into_iter().any(|id| {
                self.nodes.get(id).is_some_and(|node| {
                    node.widget
                        .as_ref()
                        .is_some_and(|w| w.claims_touch_drag(pos, dx, dy, node.bounds))
                })
            })
        })
    }

    fn ancestor_path(&self, start: NodeId) -> SmallVec<[NodeId; 16]> {
        let mut path = SmallVec::new();
        let mut cur = Some(start);
        while let Some(id) = cur {
            path.push(id);
            cur = self.nodes.get(id).and_then(|n| n.parent);
        }
        path
    }

    fn nearest_focusable(&self, start: NodeId) -> Option<NodeId> {
        let mut cur = Some(start);
        while let Some(id) = cur {
            let node = self.nodes.get(id)?;
            if node.flags.contains(NodeFlags::FOCUSABLE)
                && !node.flags.contains(NodeFlags::DISABLED)
            {
                return Some(id);
            }
            cur = node.parent;
        }
        None
    }

    pub(super) fn dispatch_direct(&mut self, id: NodeId, event: &Event) -> Propagation {
        let (mut widget, bounds, flags) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return Propagation::Continue;
            };
            let Some(widget) = node.widget.take() else {
                return Propagation::Continue;
            };
            (widget, node.bounds, node.flags)
        };

        let popup_depth = self.popup_depth_of(id);
        let mut pending_actions = Vec::new();
        let mut requested_paint = false;
        let mut requested_layout = false;
        let prop = {
            let mut cx = Cx {
                interaction: Some(super::Interaction {
                    nodes: &self.nodes,
                    root: self.root,
                    overlays: &self.overlays,
                }),
                needs_layout: &mut requested_layout,
                needs_paint: &mut requested_paint,
                close_requested: &mut self.close_requested,
                pending_actions: &mut pending_actions,
                clipboard: self.clipboard.as_mut(),
                text_measurer: self.text_measurer.as_ref(),
                popup_depth,
            };
            widget.event(&mut cx, event, bounds, flags)
        };

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
        self.finish_dispatch(id, requested_layout, requested_paint, pending_actions);
        prop
    }

    pub(super) fn finish_dispatch(
        &mut self,
        id: NodeId,
        requested_layout: bool,
        requested_paint: bool,
        pending_actions: Vec<PendingAction>,
    ) {
        if requested_layout {
            // Dirty the node and its ancestors so `measure_node` doesn't return the
            // cached size: widgets that rebuild text metrics in `measure` must re-run.
            self.mark_layout_dirty(id);
            self.mark_node_paint_dirty(id);
        } else if requested_paint {
            self.mark_node_paint_dirty(id);
        }
        for action in pending_actions {
            match action {
                PendingAction::Focus(target) => self.set_focus(target),
                PendingAction::OpenPopup {
                    origin,
                    builder,
                    keep_depth,
                } => {
                    if self.external_popups {
                        self.external_popup_requests
                            .push(ExternalPopupRequest::Open {
                                keep_depth,
                                origin,
                                builder,
                            });
                    } else {
                        let node = self.mount(builder);
                        self.push_overlay(node, origin, Some(id), keep_depth);
                    }
                }
                PendingAction::TrimPopups(depth) => {
                    if self.external_popups {
                        self.external_popup_requests
                            .push(ExternalPopupRequest::Trim(depth));
                    } else {
                        self.trim_popups(depth);
                    }
                }
                PendingAction::ClosePopups => {
                    if self.external_popups {
                        self.external_popup_requests
                            .push(ExternalPopupRequest::CloseAll);
                    } else {
                        self.close_popups();
                    }
                }
                PendingAction::Window(cmd) => {
                    if cmd == WindowCommand::Close {
                        self.close_requested = true;
                    }
                    self.window_commands.push(cmd);
                }
                PendingAction::OpenWindow(req) => {
                    self.new_window_requests.push(req);
                }
            }
        }
    }

    pub(super) fn bubble_event(&mut self, start: NodeId, event: &Event) -> Propagation {
        let mut path: SmallVec<[NodeId; 16]> = SmallVec::new();
        let mut cur = Some(start);
        while let Some(id) = cur {
            path.push(id);
            cur = self.nodes.get(id).and_then(|n| n.parent);
        }

        for id in path {
            if self.can_interact(id) && self.dispatch_direct(id, event) == Propagation::Stop {
                return Propagation::Stop;
            }
        }
        Propagation::Continue
    }
}
