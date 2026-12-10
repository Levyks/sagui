//! Accessibility (`accesskit`) tree builder and action dispatcher for `UiTree`.
//!
//! Enables Windows UI Automation (UIA), macOS VoiceOver, and Linux AT-SPI — making every
//! `sagui` widget inspectable and drivable by automation tools (Inspect.exe, FlaUI, pywinauto)
//! and screen readers.

use super::{Cx, ExternalPopupRequest, NodeFlags, Overlay, PendingAction, UiTree, WindowCommand};
use crate::id::NodeId;
use accesskit::{
    Action, ActionRequest, Node as A11yNode, NodeId as A11yId, Rect as A11yRect, Role, TreeId,
    TreeInfo, TreeUpdate,
};
use slotmap::{Key, KeyData};

/// Reserved `accesskit::NodeId` for the synthetic top-level `Role::Window` node.
///
/// `slotmap` keys always have a non-zero version in their upper 32 bits (`>= 1 << 32`),
/// so `1` can never collide with any live `NodeId`.
pub const WINDOW_ROOT_ID: A11yId = A11yId(1);

#[inline]
pub fn node_id_to_a11y(id: NodeId) -> A11yId {
    A11yId(id.data().as_ffi())
}

#[inline]
pub fn a11y_to_node_id(id: A11yId) -> NodeId {
    NodeId::from(KeyData::from_ffi(id.0))
}

impl UiTree {
    /// Builds a full `accesskit::TreeUpdate` snapshot for the current UI tree and overlays.
    pub fn build_accessibility_update(&self, window_title: &str) -> TreeUpdate {
        let mut nodes: Vec<(A11yId, A11yNode)> = Vec::new();
        let mut root_children: Vec<A11yId> = Vec::new();

        if let Some(root) = self.root {
            self.collect_a11y_node(root, &mut nodes, &mut root_children);
        }
        for overlay in &self.overlays {
            self.collect_a11y_node(overlay.node, &mut nodes, &mut root_children);
        }

        let scale = self.dpi_scale;
        let mut win_node = A11yNode::new(Role::Window);
        if !window_title.is_empty() {
            win_node.set_label(window_title.to_owned());
        }
        if let Some(language) = self.language_tag() {
            win_node.set_language(language);
        }
        win_node.set_bounds(A11yRect::new(
            0.0,
            0.0,
            self.viewport.width * scale,
            self.viewport.height * scale,
        ));
        win_node.set_children(root_children);

        // Put root window first, followed by collected widget nodes.
        let mut all_nodes = Vec::with_capacity(nodes.len() + 1);
        all_nodes.push((WINDOW_ROOT_ID, win_node));
        all_nodes.extend(nodes);

        let focus = self
            .focused
            .filter(|&id| self.nodes.contains_key(id))
            .map(node_id_to_a11y)
            .filter(|a11y_id| all_nodes.iter().any(|(nid, _)| nid == a11y_id))
            .unwrap_or(WINDOW_ROOT_ID);

        TreeUpdate {
            nodes: all_nodes,
            tree: Some(TreeInfo::new(WINDOW_ROOT_ID)),
            tree_id: TreeId::ROOT,
            focus,
        }
    }

    fn collect_a11y_node(
        &self,
        id: NodeId,
        out_nodes: &mut Vec<(A11yId, A11yNode)>,
        parent_children: &mut Vec<A11yId>,
    ) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if !node.props.cached_visible {
            return;
        }

        let mut child_ids: Vec<A11yId> = Vec::new();
        for (idx, &child) in node.children.iter().enumerate() {
            let visible = node.widget.as_ref().is_none_or(|w| w.is_child_visible(idx));
            if visible {
                self.collect_a11y_node(child, out_nodes, &mut child_ids);
            }
        }

        let semantic = node
            .widget
            .as_ref()
            .and_then(|w| w.accessibility(node.bounds, node.flags));

        if let Some(mut a11y) = semantic {
            let scale = self.dpi_scale;
            a11y.set_bounds(A11yRect::new(
                node.bounds.x0 * scale,
                node.bounds.y0 * scale,
                node.bounds.x1 * scale,
                node.bounds.y1 * scale,
            ));
            if node.flags.contains(NodeFlags::FOCUSABLE)
                && !node.flags.contains(NodeFlags::DISABLED)
            {
                a11y.add_action(Action::Focus);
            }
            if node.flags.contains(NodeFlags::DISABLED) {
                a11y.set_disabled();
            }
            if !child_ids.is_empty() {
                a11y.set_children(child_ids);
            }
            let a11y_id = node_id_to_a11y(id);
            out_nodes.push((a11y_id, a11y));
            parent_children.push(a11y_id);
        } else {
            // Transparent layout container: hoist its semantic children directly to the parent
            // so the UIA tree stays flat, clean, and easy to traverse.
            parent_children.extend(child_ids);
        }
    }

    /// Dispatches an incoming `accesskit::ActionRequest` (e.g. from Windows UIA / Inspect.exe).
    pub fn handle_accessibility_action(&mut self, req: &ActionRequest) {
        if req.target_node == WINDOW_ROOT_ID {
            return;
        }
        self.process_reactive_updates();
        let id = a11y_to_node_id(req.target_node);
        if !self.can_interact(id) {
            return;
        }
        if req.action == Action::Focus {
            self.set_focus(Some(id));
            self.process_reactive_updates();
            return;
        }

        let (mut widget, bounds, flags) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            let Some(widget) = node.widget.take() else {
                return;
            };
            (widget, node.bounds, node.flags)
        };

        let mut pending_actions = Vec::new();
        let mut requested_paint = false;
        let mut requested_layout = false;
        {
            let mut cx = Cx {
                needs_layout: &mut requested_layout,
                needs_paint: &mut requested_paint,
                close_requested: &mut self.close_requested,
                pending_actions: &mut pending_actions,
                clipboard: self.clipboard.as_mut(),
                text_measurer: self.text_measurer.as_ref(),
            };
            widget.on_accessibility_action(&mut cx, req, bounds, flags);
        }

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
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
                        self.trim_popups(keep_depth);
                        let popup_id = builder(self);
                        self.overlays.push(Overlay {
                            node: popup_id,
                            origin,
                            owner: Some(id),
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

        self.process_reactive_updates();
    }
}
