//! Arena-based UI tree, two-pass layout, retained paint, focus/Tab navigation, and event dispatch.


#[cfg(feature = "a11y")]
mod a11y;
mod input;
mod layout;
mod paint;

#[cfg(feature = "a11y")]
pub use a11y::{WINDOW_ROOT_ID, a11y_to_node_id, node_id_to_a11y};

use crate::event::{Event, Propagation};
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::{NodeId, SignalId};
use crate::platform::{Clipboard, MemoryClipboard};
use crate::reactive::{self, RwSignal};
use crate::render::{ApproximateTextMeasurer, PaintCx, RenderList, TextMeasurer};
use crate::style::Theme;
use bitflags::bitflags;
use rustc_hash::{FxHashMap, FxHashSet};
use slotmap::SlotMap;
use smallvec::SmallVec;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct NodeFlags: u8 {
        const NEEDS_LAYOUT = 1 << 0;
        const NEEDS_PAINT  = 1 << 1;
        const HOVERED      = 1 << 2;
        const PRESSED      = 1 << 3;
        const FOCUSABLE     = 1 << 4;
        const FOCUSED       = 1 << 5;
        const DISABLED      = 1 << 6;
        /// Set alongside `FOCUSED` only when focus arrived via keyboard (like CSS `:focus-visible`).
        const FOCUS_VISIBLE = 1 << 7;
    }
}

/// Window-level chrome command requested by widgets (for custom title bars and window controls).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCommand {
    Minimize,
    ToggleMaximize,
    DragMove,
    Close,
}

/// Request to spawn a secondary top-level window via `Cx::open_window`.
pub struct NewWindowRequest {
    pub title: String,
    pub size: Size,
    pub builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
}

/// Deferred structural actions queued through `Cx` during event dispatch.
pub enum PendingAction {
    Focus(Option<NodeId>),
    OpenPopup {
        origin: Point,
        builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
        /// Keeps overlays at indices `0..keep_depth` open (0 replaces all popups).
        keep_depth: usize,
    },
    TrimPopups(usize),
    ClosePopups,
    Window(WindowCommand),
    OpenWindow(NewWindowRequest),
}

/// Context passed into widget `event` and user event callbacks.
pub struct Cx<'a> {
    needs_layout: &'a mut bool,
    needs_paint: &'a mut bool,
    close_requested: &'a mut bool,
    pending_actions: &'a mut Vec<PendingAction>,
    clipboard: &'a mut dyn Clipboard,
    text_measurer: &'a dyn TextMeasurer,
}

impl<'a> Cx<'a> {
    pub fn request_layout(&mut self) {
        *self.needs_layout = true;
        *self.needs_paint = true;
    }

    pub fn request_paint(&mut self) {
        *self.needs_paint = true;
    }

    pub fn close_window(&mut self) {
        *self.close_requested = true;
        self.pending_actions
            .push(PendingAction::Window(WindowCommand::Close));
    }

    pub fn minimize_window(&mut self) {
        self.pending_actions
            .push(PendingAction::Window(WindowCommand::Minimize));
    }

    pub fn toggle_maximize_window(&mut self) {
        self.pending_actions
            .push(PendingAction::Window(WindowCommand::ToggleMaximize));
    }

    /// Initiates a native OS window drag (supports Windows Snap Assist & native move).
    pub fn drag_window(&mut self) {
        self.pending_actions
            .push(PendingAction::Window(WindowCommand::DragMove));
    }

    /// Requests the platform host to spawn a new secondary top-level window.
    pub fn open_window<V: View + 'static>(&mut self, title: impl Into<String>, size: Size, view: V) {
        self.pending_actions
            .push(PendingAction::OpenWindow(NewWindowRequest {
                title: title.into(),
                size,
                builder: Box::new(move |tree| view.build(tree)),
            }));
    }

    pub fn focus(&mut self, id: NodeId) {
        self.pending_actions.push(PendingAction::Focus(Some(id)));
    }

    pub fn clear_focus(&mut self) {
        self.pending_actions.push(PendingAction::Focus(None));
    }

    /// Opens a floating popup overlay at `origin` (replaces any currently open popup).
    pub fn open_popup<V: View + 'static>(&mut self, origin: Point, view: V) {
        self.pending_actions.push(PendingAction::OpenPopup {
            origin,
            builder: Box::new(move |tree| view.build(tree)),
            keep_depth: 0,
        });
    }

    /// Opens a nested child popup overlay at `origin`, keeping parent overlays `0..keep_depth` open.
    pub fn open_child_popup<V: View + 'static>(&mut self, keep_depth: usize, origin: Point, view: V) {
        self.pending_actions.push(PendingAction::OpenPopup {
            origin,
            builder: Box::new(move |tree| view.build(tree)),
            keep_depth,
        });
    }

    /// Closes any child popups deeper than `keep_depth`.
    pub fn trim_popups(&mut self, keep_depth: usize) {
        self.pending_actions
            .push(PendingAction::TrimPopups(keep_depth));
    }

    /// Closes all currently open popup overlays.
    pub fn close_popups(&mut self) {
        self.pending_actions.push(PendingAction::ClosePopups);
    }

    pub fn clipboard_get(&mut self) -> Option<String> {
        self.clipboard.get_text()
    }

    pub fn clipboard_set(&mut self, text: &str) {
        self.clipboard.set_text(text);
    }

    pub fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.text_measurer.measure_text(text, font_size)
    }
}

/// Context passed into `Widget::measure` and `Widget::arrange`.
pub struct TreeLayoutCx<'a> {
    tree: &'a mut UiTree,
}

impl<'a> TreeLayoutCx<'a> {
    pub fn measure_child(&mut self, child: NodeId, constraints: BoxConstraints) -> Size {
        self.tree.measure_node(child, constraints)
    }

    pub fn arrange_child(&mut self, child: NodeId, bounds: Rect) {
        self.tree.arrange_node(child, bounds);
    }

    pub fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.tree.text_measurer.measure_text(text, font_size)
    }

    pub fn dpi_scale(&self) -> f64 {
        self.tree.dpi_scale
    }
}

/// Core retained widget trait implemented by panels and controls.
pub trait Widget: 'static {
    /// Initial flags for this widget (e.g. `NodeFlags::FOCUSABLE`).
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::empty()
    }

    /// Optional clip rectangle applied to children during painting and hit-testing.
    fn child_clip_rect(&self, _bounds: Rect) -> Option<Rect> {
        None
    }

    /// Returns whether child at `index` is visible for painting, hit-testing, and Tab focus.
    fn is_child_visible(&self, _index: usize) -> bool {
        true
    }

    /// Re-evaluates any reactive signal dependencies; returns `(changed, deps)`.
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        (false, FxHashSet::default())
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size;

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        for &child in children {
            cx.arrange_child(child, bounds);
        }
    }

    /// Paints this widget's background / content before its children are painted.
    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags);

    /// Optional overlay paint pass run *after* children (e.g. scrollbars, focus rings, borders).
    fn paint_overlay(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn event(
        &mut self,
        _cx: &mut Cx<'_>,
        _event: &Event,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        Propagation::Continue
    }

    /// Optional accessibility node describing this widget to OS UI Automation (UIA / VoiceOver / AT-SPI).
    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<accesskit::Node> {
        None
    }

    /// Handles an incoming accessibility action (e.g. `Action::Click` or `Action::SetValue` from UIA).
    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        _cx: &mut Cx<'_>,
        _req: &accesskit::ActionRequest,
        _bounds: Rect,
        _state: NodeFlags,
    ) {
    }

    /// Advances any widget-local animations to `now`.
    /// Returns `(visual_changed, still_active)`.
    fn tick(&mut self, _now: web_time::Duration) -> (bool, bool) {
        (false, false)
    }
}

/// Builder trait for constructing UI trees with fluent Rust code.
pub trait View {
    fn build(self, tree: &mut UiTree) -> NodeId;
}

/// Tuple helper so `.children((a, b, c))` or `vstack((a, b))` works without boxing.
pub trait ViewTuple {
    fn build_all(self, tree: &mut UiTree) -> SmallVec<[NodeId; 8]>;
}

impl<V: View> ViewTuple for Vec<V> {
    fn build_all(self, tree: &mut UiTree) -> SmallVec<[NodeId; 8]> {
        self.into_iter().map(|v| v.build(tree)).collect()
    }
}

macro_rules! impl_view_tuple {
    ($($idx:tt : $T:ident),+) => {
        impl<$($T: View),+> ViewTuple for ($($T,)+) {
            fn build_all(self, tree: &mut UiTree) -> SmallVec<[NodeId; 8]> {
                let mut ids = SmallVec::new();
                $(ids.push(self.$idx.build(tree));)+
                ids
            }
        }
    };
}

impl_view_tuple!(0: V0);
impl_view_tuple!(0: V0, 1: V1);
impl_view_tuple!(0: V0, 1: V1, 2: V2);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3, 4: V4);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3, 4: V4, 5: V5);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3, 4: V4, 5: V5, 6: V6);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3, 4: V4, 5: V5, 6: V6, 7: V7);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3, 4: V4, 5: V5, 6: V6, 7: V7, 8: V8);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3, 4: V4, 5: V5, 6: V6, 7: V7, 8: V8, 9: V9);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3, 4: V4, 5: V5, 6: V6, 7: V7, 8: V8, 9: V9, 10: V10);
impl_view_tuple!(0: V0, 1: V1, 2: V2, 3: V3, 4: V4, 5: V5, 6: V6, 7: V7, 8: V8, 9: V9, 10: V10, 11: V11);

struct Node {
    widget: Option<Box<dyn Widget>>,
    parent: Option<NodeId>,
    children: SmallVec<[NodeId; 8]>,
    bounds: Rect,
    prev_bounds: Rect,
    flags: NodeFlags,
    /// Per-node retained draw commands (regenerated only when `NEEDS_PAINT` is set).
    cached_paint: RenderList,
    cached_overlay: RenderList,
}

/// External OS-level popup request emitted when `UiTree::set_external_popups(true)` is enabled.
pub enum ExternalPopupRequest {
    Open {
        keep_depth: usize,
        origin: Point,
        builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
    },
    Trim(usize),
    CloseAll,
}

struct Overlay {
    node: NodeId,
    origin: Point,
}

/// Arena-backed widget tree that owns all nodes, bounds, focus, overlays, signal subscriptions, and input state.
pub struct UiTree {
    nodes: SlotMap<NodeId, Node>,
    root: Option<NodeId>,
    overlays: Vec<Overlay>,
    external_popups: bool,
    external_popup_requests: Vec<ExternalPopupRequest>,
    viewport: Size,
    signal_subs: FxHashMap<SignalId, SmallVec<[NodeId; 4]>>,
    hovered: Option<NodeId>,
    pressed: Option<NodeId>,
    focused: Option<NodeId>,
    dpi_scale: f64,
    theme: Theme,
    theme_signal: Option<RwSignal<Theme>>,
    last_reactive_epoch: u64,
    needs_layout: bool,
    needs_paint: bool,
    full_repaint: bool,
    dirty_rect: Option<Rect>,
    close_requested: bool,
    window_commands: Vec<WindowCommand>,
    new_window_requests: Vec<NewWindowRequest>,
    text_measurer: Box<dyn TextMeasurer>,
    clipboard: Box<dyn Clipboard>,
}

impl Default for UiTree {
    fn default() -> Self {
        Self::new()
    }
}

impl UiTree {
    pub fn new() -> Self {
        Self {
            nodes: SlotMap::with_key(),
            root: None,
            overlays: Vec::new(),
            external_popups: false,
            external_popup_requests: Vec::new(),
            viewport: Size::ZERO,
            signal_subs: FxHashMap::default(),
            hovered: None,
            pressed: None,
            focused: None,
            dpi_scale: 1.0,
            theme: Theme::LIGHT,
            theme_signal: None,
            last_reactive_epoch: reactive::current_epoch(),
            needs_layout: true,
            needs_paint: true,
            full_repaint: true,
            dirty_rect: None,
            close_requested: false,
            window_commands: Vec::new(),
            new_window_requests: Vec::new(),
            text_measurer: Box::new(ApproximateTextMeasurer),
            clipboard: Box::new(MemoryClipboard::new()),
        }
    }

    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn set_theme(&mut self, theme: Theme) {
        if self.theme != theme {
            self.theme = theme;
            self.invalidate_all_paint();
        }
    }

    /// Binds the tree's active `Theme` to a reactive `RwSignal<Theme>`.
    pub fn bind_theme(&mut self, signal: RwSignal<Theme>) {
        self.theme = signal.get();
        self.theme_signal = Some(signal);
        self.invalidate_all_paint();
    }

    /// Marks every node's cached `RenderList` dirty and forces a full-viewport repaint.
    pub fn invalidate_all_paint(&mut self) {
        for (_, node) in self.nodes.iter_mut() {
            node.flags.insert(NodeFlags::NEEDS_PAINT);
        }
        self.full_repaint = true;
        self.dirty_rect = None;
        self.needs_paint = true;
    }

    fn mark_node_paint_dirty(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.flags.insert(NodeFlags::NEEDS_PAINT);
            let rect = node.bounds.inflate(4.0, 4.0);
            if rect.width() > 0.0 && rect.height() > 0.0 {
                self.add_dirty_rect(rect);
            }
        }
        self.needs_paint = true;
    }

    fn add_dirty_rect(&mut self, rect: Rect) {
        if self.full_repaint {
            return;
        }
        self.dirty_rect = Some(match self.dirty_rect {
            Some(acc) => acc.union(rect),
            None => rect,
        });
    }

    /// Returns the dirty region for the upcoming frame (`None` means full-frame repaint),
    /// and resets the dirty accumulator.
    pub fn take_dirty_region(&mut self) -> Option<Rect> {
        let full = std::mem::replace(&mut self.full_repaint, false);
        let rect = self.dirty_rect.take();
        if full { None } else { rect }
    }

    pub fn has_open_popups(&self) -> bool {
        !self.overlays.is_empty()
    }

    /// When enabled, `Cx::open_child_popup` / `trim_popups` / `close_popups` are queued as
    /// `ExternalPopupRequest`s so the host can spawn sibling OS popup windows (e.g. tray submenus).
    pub fn set_external_popups(&mut self, enabled: bool) {
        self.external_popups = enabled;
    }

    pub fn take_external_popup_requests(&mut self) -> Vec<ExternalPopupRequest> {
        std::mem::take(&mut self.external_popup_requests)
    }

    pub fn close_popups(&mut self) {
        self.trim_popups(0);
    }

    pub fn trim_popups(&mut self, keep_depth: usize) {
        if self.overlays.len() <= keep_depth {
            return;
        }
        let removed: Vec<Overlay> = self.overlays.drain(keep_depth..).collect();
        for overlay in removed {
            self.remove_subtree(overlay.node);
        }
        self.needs_paint = true;
    }

    fn remove_subtree(&mut self, id: NodeId) {
        let Some(node) = self.nodes.remove(id) else {
            return;
        };
        if node.bounds.width() > 0.0 && node.bounds.height() > 0.0 {
            self.add_dirty_rect(node.bounds.inflate(4.0, 4.0));
        }
        if node.prev_bounds.width() > 0.0 && node.prev_bounds.height() > 0.0 {
            self.add_dirty_rect(node.prev_bounds.inflate(4.0, 4.0));
        }
        if self.hovered == Some(id) {
            self.hovered = None;
        }
        if self.pressed == Some(id) {
            self.pressed = None;
        }
        if self.focused == Some(id) {
            self.focused = None;
        }
        for child in node.children {
            self.remove_subtree(child);
        }
    }

    pub fn set_clipboard(&mut self, clipboard: impl Clipboard + 'static) {
        self.clipboard = Box::new(clipboard);
    }

    pub fn clipboard_mut(&mut self) -> &mut dyn Clipboard {
        self.clipboard.as_mut()
    }

    pub fn set_text_measurer(&mut self, measurer: impl TextMeasurer + 'static) {
        self.text_measurer = Box::new(measurer);
        self.needs_layout = true;
        self.invalidate_all_paint();
    }

    pub fn set_dpi_scale(&mut self, dpi_scale: f64) {
        if (self.dpi_scale - dpi_scale).abs() > f64::EPSILON {
            self.dpi_scale = dpi_scale;
            self.needs_layout = true;
            self.invalidate_all_paint();
        }
    }

    pub fn dpi_scale(&self) -> f64 {
        self.dpi_scale
    }

    pub fn set_root(&mut self, root: NodeId) {
        self.root = Some(root);
        self.needs_layout = true;
        self.invalidate_all_paint();
    }

    pub fn root(&self) -> Option<NodeId> {
        self.root
    }

    pub fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    pub fn insert_widget(
        &mut self,
        mut widget: impl Widget,
        children: SmallVec<[NodeId; 8]>,
    ) -> NodeId {
        let initial_flags = widget.initial_flags();
        let (_changed, deps) = widget.update_reactive();
        let id = self.nodes.insert(Node {
            widget: Some(Box::new(widget)),
            parent: None,
            children: children.clone(),
            bounds: Rect::ZERO,
            prev_bounds: Rect::ZERO,
            flags: NodeFlags::NEEDS_LAYOUT | NodeFlags::NEEDS_PAINT | initial_flags,
            cached_paint: RenderList::new(),
            cached_overlay: RenderList::new(),
        });

        for child in children {
            if let Some(node) = self.nodes.get_mut(child) {
                node.parent = Some(id);
            }
        }

        for sig in deps {
            self.signal_subs.entry(sig).or_default().push(id);
        }

        self.needs_layout = true;
        self.needs_paint = true;
        id
    }

    pub fn bounds(&self, id: NodeId) -> Option<Rect> {
        self.nodes.get(id).map(|n| n.bounds)
    }

    pub fn center_of(&self, id: NodeId) -> Option<Point> {
        self.bounds(id).map(|r| r.center())
    }

    pub fn needs_redraw(&self) -> bool {
        self.needs_layout
            || self.needs_paint
            || reactive::current_epoch() > self.last_reactive_epoch
    }

    pub fn close_requested(&self) -> bool {
        self.close_requested
    }

    /// Drains any queued `WindowCommand`s (minimize, toggle maximize, drag move, close).
    pub fn take_window_commands(&mut self) -> Vec<WindowCommand> {
        std::mem::take(&mut self.window_commands)
    }

    /// Drains any queued requests to open secondary OS windows (`Cx::open_window`).
    pub fn take_new_window_requests(&mut self) -> Vec<NewWindowRequest> {
        std::mem::take(&mut self.new_window_requests)
    }

    /// Sets keyboard focus to `target` (must be `FOCUSABLE` and not `DISABLED`) or clears focus.
    pub fn set_focus(&mut self, target: Option<NodeId>) {
        self.set_focus_inner(target, false);
    }

    fn set_focus_inner(&mut self, target: Option<NodeId>, keyboard_visible: bool) {
        let target = target.filter(|&id| {
            self.nodes.get(id).is_some_and(|n| {
                n.flags.contains(NodeFlags::FOCUSABLE) && !n.flags.contains(NodeFlags::DISABLED)
            })
        });

        if self.focused == target {
            if let Some(id) = target {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.flags.set(NodeFlags::FOCUS_VISIBLE, keyboard_visible);
                }
                self.needs_paint = true;
            }
            return;
        }

        let prev = self.focused.take();
        if let Some(old) = prev {
            if let Some(node) = self.nodes.get_mut(old) {
                node.flags.remove(NodeFlags::FOCUSED | NodeFlags::FOCUS_VISIBLE);
            }
            self.mark_node_paint_dirty(old);
            self.dispatch_direct(old, &Event::FocusLost);
        }

        self.focused = target;
        if let Some(new) = target {
            if let Some(node) = self.nodes.get_mut(new) {
                node.flags.insert(NodeFlags::FOCUSED);
                node.flags.set(NodeFlags::FOCUS_VISIBLE, keyboard_visible);
            }
            self.mark_node_paint_dirty(new);
            self.dispatch_direct(new, &Event::FocusGained);
        }
        self.needs_paint = true;
    }

    /// Moves focus to the next focusable widget in tree order (wrapping around).
    pub fn focus_next(&mut self) {
        let order = self.focusable_nodes();
        if order.is_empty() {
            return;
        }
        let next = match self.focused.and_then(|f| order.iter().position(|&id| id == f)) {
            Some(idx) => order[(idx + 1) % order.len()],
            None => order[0],
        };
        self.set_focus_inner(Some(next), true);
    }

    /// Moves focus to the previous focusable widget in tree order (wrapping around).
    pub fn focus_prev(&mut self) {
        let order = self.focusable_nodes();
        if order.is_empty() {
            return;
        }
        let prev = match self.focused.and_then(|f| order.iter().position(|&id| id == f)) {
            Some(idx) => order[(idx + order.len() - 1) % order.len()],
            None => *order.last().unwrap(),
        };
        self.set_focus_inner(Some(prev), true);
    }

    fn focusable_nodes(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        if let Some(root) = self.root {
            self.collect_focusable(root, &mut out);
        }
        out
    }

    fn collect_focusable(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.flags.contains(NodeFlags::FOCUSABLE) && !node.flags.contains(NodeFlags::DISABLED) {
            out.push(id);
        }
        for (idx, &child) in node.children.iter().enumerate() {
            if node
                .widget
                .as_ref()
                .is_none_or(|w| w.is_child_visible(idx))
            {
                self.collect_focusable(child, out);
            }
        }
    }

    /// Re-evaluates any widget whose subscribed signals changed since this tree's last seen epoch.
    pub fn process_reactive_updates(&mut self) {
        if let Some(sig) = self.theme_signal {
            let next = sig.get();
            if next != self.theme {
                self.theme = next;
                self.invalidate_all_paint();
            }
        }
        let (epoch, dirty) = reactive::dirty_signals_since(self.last_reactive_epoch);
        self.last_reactive_epoch = epoch;
        if dirty.is_empty() {
            return;
        }

        let mut affected: FxHashSet<NodeId> = FxHashSet::default();
        for sig in dirty {
            if let Some(subs) = self.signal_subs.get(&sig) {
                for &node_id in subs {
                    affected.insert(node_id);
                }
            }
        }

        for node_id in affected {
            let Some(mut widget) = self.nodes.get_mut(node_id).and_then(|n| n.widget.take()) else {
                continue;
            };
            let (changed, new_deps) = widget.update_reactive();
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.widget = Some(widget);
                if changed {
                    node.flags
                        .insert(NodeFlags::NEEDS_LAYOUT | NodeFlags::NEEDS_PAINT);
                    let rect = node.bounds.inflate(4.0, 4.0);
                    self.needs_layout = true;
                    self.needs_paint = true;
                    if rect.width() > 0.0 && rect.height() > 0.0 {
                        self.add_dirty_rect(rect);
                    }
                }
            }
            for sig in new_deps {
                let entry = self.signal_subs.entry(sig).or_default();
                if !entry.contains(&node_id) {
                    entry.push(node_id);
                }
            }
        }
    }

    /// Advances all widget animations to `now`. Returns `true` if any animation is still active.
    pub fn tick_animations(&mut self, now: web_time::Duration) -> bool {
        let ids: SmallVec<[NodeId; 32]> = self.nodes.keys().collect();
        let mut any_active = false;
        for id in ids {
            let (changed, active) = {
                let Some(node) = self.nodes.get_mut(id) else {
                    continue;
                };
                let Some(widget) = node.widget.as_mut() else {
                    continue;
                };
                widget.tick(now)
            };
            if changed {
                self.mark_node_paint_dirty(id);
            }
            if active {
                any_active = true;
            }
        }
        any_active
    }
}
