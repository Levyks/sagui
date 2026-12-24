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

/// Virtual child in logical coordinates. Keys are stable within their owner.
pub struct SemanticChild {
    pub key: String,
    pub current: bool,
    pub parent: Option<String>,
    pub bounds: crate::geometry::Rect,
    pub node: A11yNode,
    pub check_bounds: Option<crate::geometry::Rect>,
    pub disclosure_bounds: Option<crate::geometry::Rect>,
}
impl SemanticChild {
    pub fn new(key: impl Into<String>, bounds: crate::geometry::Rect, node: A11yNode) -> Self {
        Self {
            key: key.into(),
            current: false,
            parent: None,
            bounds,
            node,
            check_bounds: None,
            disclosure_bounds: None,
        }
    }
}

/// On-demand logical description shared by headless inspection and the host adapter.
#[derive(Debug, Clone)]
pub struct SemanticNode {
    pub id: A11yId,
    pub parent: A11yId,
    pub owner: NodeId,
    pub key: Option<String>,
    pub current: bool,
    pub test_id: Option<String>,
    pub bounds: crate::geometry::Rect,
    pub clip: crate::geometry::Rect,
    pub check_bounds: Option<crate::geometry::Rect>,
    pub disclosure_bounds: Option<crate::geometry::Rect>,
    pub node: A11yNode,
}
impl SemanticNode {
    pub fn visible_bounds(&self) -> crate::geometry::Rect {
        self.bounds.intersect(self.clip)
    }
    pub fn name(&self) -> &str {
        self.node
            .label()
            .or_else(|| {
                if self.node.role() == Role::Label {
                    self.node.value()
                } else {
                    None
                }
            })
            .unwrap_or("")
    }
}

fn virtual_id(owner: NodeId, key: &str) -> A11yId {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    (owner, key).hash(&mut h);
    // Real slotmap versions are odd, so bit 32 distinguishes native nodes.
    A11yId((h.finish() & !(1 << 32)) | (1 << 63))
}

impl UiTree {
    pub fn semantics(&self) -> Vec<SemanticNode> {
        let mut nodes = Vec::new();
        let viewport =
            crate::geometry::Rect::from_origin_size(crate::geometry::Point::ORIGIN, self.viewport);
        for root in self
            .root
            .into_iter()
            .chain(self.overlays.iter().map(|o| o.node))
        {
            self.collect_semantics(root, WINDOW_ROOT_ID, viewport, &mut nodes);
        }
        nodes
    }

    fn collect_semantics(
        &self,
        id: NodeId,
        parent: A11yId,
        clip: crate::geometry::Rect,
        out: &mut Vec<SemanticNode>,
    ) {
        let Some(n) = self.nodes.get(id) else { return };
        let Some(w) = &n.widget else { return };
        if !n.props.cached_visible || w.is_collapsed() {
            return;
        }
        let mut semantic = w.accessibility(n.bounds, n.flags);
        if semantic.is_none() && (n.props.test_id.is_some() || n.props.accessible_label.is_some()) {
            semantic = Some(A11yNode::new(Role::Group));
        }
        let mut parent = parent;
        let disabled = n.flags.contains(NodeFlags::DISABLED);
        if let Some(mut node) = semantic {
            if let Some(label) = &n.props.accessible_label {
                node.set_label(label.clone());
            }
            if disabled {
                node.set_disabled();
            } else if n.flags.contains(NodeFlags::FOCUSABLE) {
                node.add_action(Action::Focus);
            }
            let own = node_id_to_a11y(id);
            out.push(SemanticNode {
                id: own,
                parent,
                owner: id,
                key: None,
                current: false,
                test_id: n.props.test_id.clone(),
                bounds: n.bounds,
                clip,
                check_bounds: None,
                disclosure_bounds: None,
                node,
            });
            parent = own;
        }
        for mut child in w.semantic_children(n.bounds) {
            if disabled {
                child.node.set_disabled();
            }
            out.push(SemanticNode {
                id: virtual_id(id, &child.key),
                parent: child.parent.as_ref().map_or(parent, |k| virtual_id(id, k)),
                owner: id,
                key: Some(child.key),
                current: child.current,
                test_id: None,
                bounds: child.bounds,
                clip: clip.intersect(n.bounds),
                check_bounds: child.check_bounds,
                disclosure_bounds: child.disclosure_bounds,
                node: child.node,
            });
        }
        for (i, &child) in n.children.iter().enumerate() {
            if !w.is_child_visible(i) {
                continue;
            }
            let child_clip = w
                .child_clip(n.bounds, i)
                .map(|c| c.rect)
                .or(n.props.cached_clip_to_bounds.then_some(n.bounds));
            self.collect_semantics(
                child,
                parent,
                child_clip.map_or(clip, |r| clip.intersect(r)),
                out,
            );
        }
    }

    pub fn build_accessibility_update(&self, window_title: &str) -> TreeUpdate {
        let scale = self.dpi_scale;
        let mut window = A11yNode::new(Role::Window);
        if !window_title.is_empty() {
            window.set_label(window_title.to_owned());
        }
        if let Some(lang) = self.language_tag() {
            window.set_language(lang);
        }
        window.set_bounds(A11yRect::new(
            0.,
            0.,
            self.viewport.width * scale,
            self.viewport.height * scale,
        ));
        let mut nodes = vec![(WINDOW_ROOT_ID, window)];
        let mut parents = rustc_hash::FxHashMap::<A11yId, Vec<A11yId>>::default();
        let mut focus = WINDOW_ROOT_ID;
        for mut item in self.semantics() {
            let b = item.bounds;
            item.node.set_bounds(A11yRect::new(
                b.x0 * scale,
                b.y0 * scale,
                b.x1 * scale,
                b.y1 * scale,
            ));
            if self.focused == Some(item.owner) && (item.key.is_none() || item.current) {
                focus = item.id;
            }
            parents.entry(item.parent).or_default().push(item.id);
            nodes.push((item.id, item.node));
        }
        for (id, n) in &mut nodes {
            if let Some(children) = parents.remove(id) {
                n.set_children(children);
            }
        }
        TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(WINDOW_ROOT_ID)),
            tree_id: TreeId::ROOT,
            focus,
        }
    }

    /// Dispatches an incoming `accesskit::ActionRequest` (e.g. from Windows UIA / Inspect.exe).
    pub fn handle_accessibility_action(&mut self, req: &ActionRequest) {
        if req.target_node == WINDOW_ROOT_ID {
            return;
        }
        self.process_reactive_updates();
        let Some(target) = self
            .semantics()
            .into_iter()
            .find(|n| n.id == req.target_node)
        else {
            return;
        };
        if target.node.is_disabled() {
            return;
        }
        let id = target.owner;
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
            };
            if let Some(key) = target.key {
                widget.on_child_action(&mut cx, &key, req.action);
            } else {
                widget.on_accessibility_action(&mut cx, req, bounds, flags);
            }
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

impl UiTree {
    /// Reveal a unique virtual item. Returns the match count and never picks
    /// one arbitrarily when multiple rows have the same name.
    pub fn reveal_virtual(&mut self, role: Role, name: &str, within: Option<NodeId>) -> usize {
        let mut hits = Vec::new();
        for (id, n) in self.nodes.iter() {
            if !self.can_interact(id) || within.is_some_and(|root| !self.is_descendant_of(id, root))
            {
                continue;
            }
            if let Some(w) = &n.widget {
                hits.extend(
                    w.find_virtual_items(role, name)
                        .into_iter()
                        .map(|pos| (id, pos)),
                );
            }
        }
        if let [(id, index)] = hits[..] {
            self.nodes[id]
                .widget
                .as_mut()
                .unwrap()
                .reveal_virtual_item(index);
            self.mark_layout_dirty(id);
            self.mark_node_paint_dirty(id);
        }
        hits.len()
    }

    pub fn reveal(&mut self, owner: NodeId, bounds: crate::geometry::Rect) {
        let mut cursor = owner;
        while let Some(parent) = self.nodes.get(cursor).and_then(|n| n.parent) {
            let n = &mut self.nodes[parent];
            if n.widget
                .as_mut()
                .is_some_and(|w| w.scroll_to_rect(n.bounds, bounds))
            {
                self.mark_layout_dirty(parent);
                self.mark_node_paint_dirty(parent);
                break;
            }
            cursor = parent;
        }
    }
}
