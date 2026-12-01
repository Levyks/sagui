//! Hit-testing, event routing, bubbling, and pending action execution for `UiTree`.

use super::{Cx, ExternalPopupRequest, NodeFlags, Overlay, PendingAction, UiTree, WindowCommand};
use crate::event::{Event, Key, Modifiers, MouseButton, Propagation};
use crate::geometry::Point;
use crate::id::NodeId;
use smallvec::SmallVec;

impl UiTree {
    /// Hit-tests the deepest node containing `point` (checking overlays first, respecting clip rects).
    pub fn hit_test(&self, point: Point) -> Option<NodeId> {
        for overlay in self.overlays.iter().rev() {
            if let Some(hit) = self.hit_test_node(overlay.node, point) {
                return Some(hit);
            }
        }
        let root = self.root?;
        self.hit_test_node(root, point)
    }

    fn hit_test_overlays(&self, point: Point) -> Option<NodeId> {
        for overlay in self.overlays.iter().rev() {
            if let Some(hit) = self.hit_test_node(overlay.node, point) {
                return Some(hit);
            }
        }
        None
    }

    fn hit_test_node(&self, id: NodeId, point: Point) -> Option<NodeId> {
        let node = self.nodes.get(id)?;
        if !node.bounds.contains(point) {
            return None;
        }
        let children_allowed = node
            .widget
            .as_ref()
            .and_then(|w| w.child_clip_rect(node.bounds))
            .is_none_or(|clip| clip.contains(point));

        if children_allowed {
            for (idx, &child) in node.children.iter().enumerate().rev() {
                if node
                    .widget
                    .as_ref()
                    .is_none_or(|w| w.is_child_visible(idx))
                {
                    if let Some(hit) = self.hit_test_node(child, point) {
                        return Some(hit);
                    }
                }
            }
        }
        Some(id)
    }

    /// Routes an input event through hit-testing, focus/hover/press tracking, and bubbling.
    pub fn dispatch_event(&mut self, event: &Event) {
        match *event {
            Event::PointerMove { pos, .. } => {
                let hit = self.hit_test(pos);
                if hit != self.hovered {
                    let old_path = self.hovered.map(|id| self.ancestor_path(id)).unwrap_or_default();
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
                        }
                    }
                    self.needs_paint = true;
                }
                // If a node is currently pressed (pointer capture), route drags to it even outside its bounds.
                if let Some(target) = self.pressed.or(hit) {
                    self.bubble_event(target, event);
                }
            }
            Event::PointerDown { pos, button, .. } => {
                // Clicking outside open popups dismisses them first.
                if !self.overlays.is_empty() && self.hit_test_overlays(pos).is_none() {
                    self.close_popups();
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
                    prev_pressed.or(hit)
                } else {
                    hit
                };
                if let Some(target) = target {
                    self.bubble_event(target, event);
                }
            }
            Event::PointerWheel { pos, .. } => {
                if let Some(target) = self.hit_test(pos) {
                    self.bubble_event(target, event);
                }
            }
            Event::KeyDown { key, modifiers } => {
                if key == Key::Escape && !self.overlays.is_empty() {
                    self.close_popups();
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
            Event::KeyUp { .. } | Event::TextInput(_) => {
                if let Some(start) = self.focused.or(self.root) {
                    self.bubble_event(start, event);
                }
            }
            Event::FocusGained | Event::FocusLost | Event::PointerLeave => {}
            Event::FileDropped(_) => {
                if let Some(root) = self.root {
                    self.dispatch_direct(root, event);
                }
            }
        }

        self.process_reactive_updates();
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
            if node.flags.contains(NodeFlags::FOCUSABLE) && !node.flags.contains(NodeFlags::DISABLED)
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

        let mut pending_actions = Vec::new();
        let mut requested_paint = false;
        let mut requested_layout = false;
        let prop = {
            let mut cx = Cx {
                needs_layout: &mut requested_layout,
                needs_paint: &mut requested_paint,
                close_requested: &mut self.close_requested,
                pending_actions: &mut pending_actions,
                clipboard: self.clipboard.as_mut(),
                text_measurer: self.text_measurer.as_ref(),
            };
            widget.event(&mut cx, event, bounds, flags)
        };

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
        if requested_layout {
            self.needs_layout = true;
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
                        self.external_popup_requests.push(ExternalPopupRequest::Open {
                            keep_depth,
                            origin,
                            builder,
                        });
                    } else {
                        self.trim_popups(keep_depth);
                        let popup_id = builder(self);
                        self.overlays.push(Overlay {
                            node: popup_id,
                            origin,
                        });
                        self.needs_layout = true;
                        self.needs_paint = true;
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
        prop
    }

    fn bubble_event(&mut self, start: NodeId, event: &Event) -> Propagation {
        let mut path: SmallVec<[NodeId; 16]> = SmallVec::new();
        let mut cur = Some(start);
        while let Some(id) = cur {
            path.push(id);
            cur = self.nodes.get(id).and_then(|n| n.parent);
        }

        for id in path {
            if self.dispatch_direct(id, event) == Propagation::Stop {
                return Propagation::Stop;
            }
        }
        Propagation::Continue
    }
}
