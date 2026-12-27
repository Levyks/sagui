//! Accessibility (`accesskit`) tree builder and action dispatcher for `UiTree`.
//!
//! Enables Windows UI Automation (UIA), macOS VoiceOver, and Linux AT-SPI — making every
//! `sagui` widget inspectable and drivable by automation tools (Inspect.exe, FlaUI, pywinauto)
//! and screen readers.

use super::overlay::modal_floor;
use super::{NodeFlags, UiTree};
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

/// What the ancestors of a node have to do with its semantics.
#[derive(Default)]
struct Outer {
    /// Widgets with something to add, and whether one has been added to yet.
    decorators: Vec<(NodeId, bool)>,
    /// How many of them cover their children.
    covered: usize,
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
        // Nothing behind a modal popup exists for queries or assistive technology.
        self.semantics_from(modal_floor(&self.overlays))
    }

    /// Also what is behind a modal popup, for a developer tool.
    #[cfg(feature = "inspect")]
    pub fn semantics_of_all(&self) -> Vec<SemanticNode> {
        self.semantics_from(None)
    }

    fn semantics_from(&self, floor: Option<usize>) -> Vec<SemanticNode> {
        let mut nodes = Vec::new();
        let viewport =
            crate::geometry::Rect::from_origin_size(crate::geometry::Point::ORIGIN, self.viewport);
        if floor.is_none()
            && let Some(root) = self.root
        {
            let mut outer = Outer::default();
            self.collect_semantics(
                root,
                WINDOW_ROOT_ID,
                viewport,
                false,
                &mut outer,
                &mut nodes,
            );
        }
        for overlay in &self.overlays[floor.unwrap_or(0)..] {
            let mut outer = Outer::default();
            self.collect_semantics(
                overlay.node,
                WINDOW_ROOT_ID,
                viewport,
                true,
                &mut outer,
                &mut nodes,
            );
        }
        if floor.is_some() {
            for &id in &self.raised {
                if self.is_shown(id) {
                    self.collect_semantics(
                        id,
                        WINDOW_ROOT_ID,
                        viewport,
                        false,
                        &mut Outer::default(),
                        &mut nodes,
                    );
                }
            }
        }
        // A live region is said when it appears, so each message gets the other id.
        if let Some((count, text)) = &self.announcement
            && let Some(root) = self.root
        {
            let mut node = A11yNode::new(Role::Status);
            node.set_live(accesskit::Live::Polite);
            node.set_label(text.clone());
            let id = virtual_id(root, if count % 2 == 0 { "say-a" } else { "say-b" });
            nodes.push(SemanticNode {
                id,
                parent: WINDOW_ROOT_ID,
                owner: root,
                key: Some("announcement".into()),
                current: false,
                test_id: None,
                bounds: viewport,
                clip: viewport,
                check_bounds: None,
                disclosure_bounds: None,
                node,
            });
        }
        nodes
    }

    fn collect_semantics(
        &self,
        id: NodeId,
        parent: A11yId,
        clip: crate::geometry::Rect,
        popup_root: bool,
        outer: &mut Outer,
        out: &mut Vec<SemanticNode>,
    ) {
        let Some(n) = self.nodes.get(id) else { return };
        let Some(w) = &n.widget else { return };
        if !n.props.cached_visible || w.is_collapsed() {
            return;
        }
        let mut semantic = w.accessibility(n.bounds, n.flags);
        // A popup needs a node for its opener to point at.
        if semantic.is_none()
            && (popup_root || n.props.test_id.is_some() || n.props.accessible_label.is_some())
        {
            let named = n.props.accessible_label.is_some();
            let role = w.named_role().filter(|_| named);
            semantic = Some(A11yNode::new(role.unwrap_or(Role::Group)));
        }
        let mut parent = parent;
        let disabled = n.flags.contains(NodeFlags::DISABLED) || outer.covered > 0;
        if let Some(mut node) = semantic {
            if let Some(label) = &n.props.accessible_label {
                node.set_label(label.clone());
            }
            // What the tooltip would say, unless it only repeats the name.
            if node.description().is_none()
                && let Some(text) = n.props.tooltip_text.as_ref()
                && !text.is_empty()
                && node.label() != Some(text.as_str())
                && node.value() != Some(text.as_str())
            {
                node.set_description(text.clone());
            }
            let takes_focus = self.takes_focus(id);
            if takes_focus {
                for (owner, used) in &mut outer.decorators {
                    if let Some(w) = self.nodes.get(*owner).and_then(|n| n.widget.as_ref()) {
                        w.decorate_content(&mut node, !*used);
                        *used = true;
                    }
                }
            }
            if disabled {
                node.set_disabled();
            } else if takes_focus {
                node.add_action(Action::Focus);
            }
            let opened = self
                .overlays
                .iter()
                .find(|o| !o.is_passive() && o.opener() == Some(id));
            if let Some(popup) = opened {
                node.set_expanded(true);
                node.set_controls(vec![node_id_to_a11y(popup.node)]);
            } else if node.has_popup().is_some() {
                node.set_expanded(false);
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
        let virtual_start = out.len();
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
        if w.semantic_leaf() {
            return;
        }
        let virtual_end = out.len();
        let decorates = w.decorates_content();
        if decorates {
            outer.decorators.push((id, false));
        }
        let covers = usize::from(w.blocks_children());
        outer.covered += covers;
        for (i, &child) in n.children.iter().enumerate() {
            if !w.is_child_visible(i) {
                continue;
            }
            let child_clip = w
                .child_clip(n.bounds, i)
                .map(|c| c.rect)
                .or(n.props.cached_clip_to_bounds.then_some(n.bounds));
            // Only under a virtual node that exists now.
            let parent = w
                .semantic_parent(child)
                .map(|key| virtual_id(id, &key))
                .filter(|v| out[virtual_start..virtual_end].iter().any(|n| n.id == *v))
                .unwrap_or(parent);
            self.collect_semantics(
                child,
                parent,
                child_clip.map_or(clip, |r| clip.intersect(r)),
                false,
                outer,
                out,
            );
        }
        outer.covered -= covers;
        if decorates {
            outer.decorators.pop();
        }
    }

    /// The current virtual child of a widget, if it has one.
    fn semantics_current(&self, owner: NodeId) -> Option<A11yId> {
        let node = self.nodes.get(owner)?;
        let child = node.widget.as_ref()?.semantic_children(node.bounds);
        let current = child.into_iter().find(|child| child.current)?;
        Some(virtual_id(owner, &current.key))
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
        // How many there are of what each holds.
        let mut sizes = rustc_hash::FxHashMap::<A11yId, usize>::default();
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
            // Widgets count from one, and `accesskit` from zero, with the size on the parent.
            if let Some(place) = item.node.position_in_set() {
                item.node.set_position_in_set(place.saturating_sub(1));
                if let Some(size) = item.node.size_of_set() {
                    sizes.insert(item.parent, size);
                    item.node.clear_size_of_set();
                }
            }
            if let Some(level) = item.node.level() {
                item.node.set_level(level.saturating_sub(1));
            }
            parents.entry(item.parent).or_default().push(item.id);
            nodes.push((item.id, item.node));
        }
        // A field that keeps the focus while its popup takes the arrows, such as
        // a combo box, reports the highlighted item as its active descendant.
        if let Some(focused) = self.focused
            && let Some(popup) = self
                .overlays
                .iter()
                .find(|o| o.opener() == Some(focused) && !o.is_passive())
            && let Some(active) = self.semantics_current(popup.node)
            && let Some((_, node)) = nodes
                .iter_mut()
                .find(|(id, _)| *id == node_id_to_a11y(focused))
        {
            node.set_active_descendant(active);
        }
        for (id, n) in &mut nodes {
            if let Some(children) = parents.remove(id) {
                n.set_children(children);
            }
            if let Some(size) = sizes.remove(id) {
                n.set_size_of_set(size);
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
            self.reveal_focus = self.focused;
            // A virtual child is also told which of them it is.
            if target.key.is_none() {
                self.process_reactive_updates();
                return;
            }
        }
        // The same way as from the menu key, so that whatever holds the menu gets it.
        if req.action == Action::ShowContextMenu {
            self.set_focus(Some(id));
            let key = crate::event::Event::KeyDown {
                key: crate::event::Key::ContextMenu,
                modifiers: crate::event::Modifiers::empty(),
            };
            self.bubble_event(id, &key);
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

        let ((), requested_layout, requested_paint, pending_actions) =
            self.call_with_cx(id, |cx| {
                if let Some(key) = target.key {
                    match (req.action, &req.data) {
                        (Action::CustomAction, Some(accesskit::ActionData::CustomAction(id))) => {
                            widget.on_child_custom_action(cx, &key, *id);
                        }
                        _ => widget.on_child_action(cx, &key, req.action),
                    }
                } else {
                    widget.on_accessibility_action(cx, req, bounds, flags);
                }
            });

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
        self.finish_dispatch(id, requested_layout, requested_paint, pending_actions);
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
