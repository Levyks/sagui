//! The popup layer: overlays, their anchors, placement, focus and dismissal,
//! plus the focus scopes that keyboard traversal follows.
//!
//! Open popups form a tree. A popup opened by a widget inside another popup is its
//! child; opening one closes its siblings (and their children), never its ancestors,
//! and closing one closes its children. See `crates/sagui/docs/popups.md`.

use super::{Cx, NodeFlags, PendingAction, UiTree, View};
use crate::event::{Key, Modifiers};
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::NodeId;
use slotmap::SlotMap;
use smallvec::SmallVec;
use std::sync::atomic::{AtomicU64, Ordering};

/// Gap between the window edge and a popup.
const MARGIN: f64 = 4.0;
/// A popup is not shrunk below this to keep its anchor uncovered.
const MIN_SHRUNK: f64 = 48.0;

/// Names one popup, from the moment it is requested. It stays unique after the popup
/// has closed, so closing it twice does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PopupHandle(u64);

impl PopupHandle {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// What a popup is placed against.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Anchor {
    /// A widget. The popup follows it as it moves or resizes, and closes when it is
    /// scrolled or clipped completely out of view.
    Node(NodeId),
    /// A fixed rectangle in window coordinates.
    Rect(Rect),
    /// A fixed point, such as the pointer position.
    Point(Point),
}

impl From<NodeId> for Anchor {
    fn from(id: NodeId) -> Self {
        Self::Node(id)
    }
}
impl From<Rect> for Anchor {
    fn from(rect: Rect) -> Self {
        Self::Rect(rect)
    }
}
impl From<Point> for Anchor {
    fn from(point: Point) -> Self {
        Self::Point(point)
    }
}

/// The side of the anchor a popup prefers. It flips to the opposite side when only
/// that one has room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

/// How a popup lines up with its anchor along the other axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// Left edges (or top edges, beside the anchor) line up.
    #[default]
    Start,
    Center,
    End,
}

/// Where keyboard focus is while a popup is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PopupFocus {
    /// Focus stays on the opener. A key goes to the popup first (its `on_key`
    /// handler, then its root widget) and, if the popup does not take it, to the
    /// focused widget. A text field can keep typing while the popup handles arrows.
    /// A press inside the popup does not move focus either, except onto a text
    /// field, which needs it to be typed into.
    #[default]
    KeepOwner,
    /// Focus moves to the first focusable widget inside and returns to where it was
    /// when the popup closes. Tab walks the popup's controls; past the last one (or
    /// Shift+Tab before the first) it closes the popup and moves on from the opener.
    /// A modal or [`Dismiss::Manual`] popup wraps around instead.
    MoveInside,
    /// A passive bubble such as a tooltip. It takes no keys and no focus, closes
    /// nothing, never consumes a press and is replaced by the next popup.
    None,
}

/// Which user gestures close a popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Dismiss {
    /// Escape and a press outside it.
    #[default]
    Light,
    /// Escape only. A press outside goes through, unless the popup is modal.
    Escape,
    /// Neither. Escape is delivered to the popup like any other key.
    Manual,
}

/// Why a popup closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CloseReason {
    Escape,
    /// The pointer was pressed outside the popup.
    OutsidePress,
    /// The opener or the anchor was removed, hidden, disabled or scrolled away.
    OwnerGone,
    /// The user picked something in it (`Cx::choose_popup`, `Cx::choose_popup_of`).
    Chosen,
    /// Closed by code, replaced by a sibling popup, or left with Tab.
    Closed,
}

type CloseHandler = Box<dyn FnOnce(CloseReason)>;
type KeyHandler = Box<dyn FnMut(&mut Cx<'_>, Key, Modifiers) -> bool>;

/// How a popup is placed, focused and dismissed.
///
/// Defaults: below the anchor, left edges aligned, 4 DIP away, sized to its content,
/// focus kept on the opener, closed by Escape or an outside press, not modal.
///
/// A popup stays inside the window: it flips to the side with room, slides along the
/// anchor, and when neither side is tall enough it shrinks to the larger one, so
/// content that can be long should scroll.
pub struct PopupOptions {
    side: Side,
    align: Align,
    gap: f64,
    shift: f64,
    match_width: bool,
    max_height: Option<f64>,
    focus: PopupFocus,
    dismiss: Dismiss,
    modal: bool,
    fill_window: bool,
    press_through: bool,
    beside_own: bool,
    sheet: Option<&'static Sheet>,
    tab_into: bool,
    /// A drag preview: what opens goes under it instead of replacing it.
    pub(super) stays: bool,
    on_close: Option<CloseHandler>,
    on_key: Option<KeyHandler>,
}

impl Default for PopupOptions {
    fn default() -> Self {
        Self {
            side: Side::Bottom,
            align: Align::Start,
            gap: 4.0,
            shift: 0.0,
            match_width: false,
            max_height: None,
            focus: PopupFocus::KeepOwner,
            dismiss: Dismiss::Light,
            modal: false,
            fill_window: false,
            press_through: false,
            beside_own: false,
            sheet: None,
            tab_into: false,
            stays: false,
            on_close: None,
            on_key: None,
        }
    }
}

macro_rules! option_setters {
    () => {
        /// The preferred side of the anchor. Default: `Side::Bottom`.
        pub fn side(mut self, side: Side) -> Self {
            self.options_mut().side = side;
            self
        }
        /// Alignment along the anchor. Default: `Align::Start`.
        pub fn align(mut self, align: Align) -> Self {
            self.options_mut().align = align;
            self
        }
        /// Distance from the anchor in DIPs. Default: 4.
        pub fn gap(mut self, gap: f64) -> Self {
            self.options_mut().gap = gap;
            self
        }
        /// Extra offset along the anchor, applied after alignment.
        pub fn shift(mut self, shift: f64) -> Self {
            self.options_mut().shift = shift;
            self
        }
        /// Make the popup exactly as wide as its anchor.
        pub fn match_width(mut self) -> Self {
            self.options_mut().match_width = true;
            self
        }
        /// The tallest the popup may be. The window always limits it too.
        pub fn max_height(mut self, height: f64) -> Self {
            self.options_mut().max_height = Some(height);
            self
        }
        /// Where focus and keys go. Default: `PopupFocus::KeepOwner`.
        pub fn focus(mut self, focus: PopupFocus) -> Self {
            self.options_mut().focus = focus;
            self
        }
        /// What closes it. Default: `Dismiss::Light`.
        pub fn dismiss(mut self, dismiss: Dismiss) -> Self {
            self.options_mut().dismiss = dismiss;
            self
        }
        /// For a popup that keeps the focus on its anchor: Tab from the anchor goes
        /// into the content, if something there takes the focus, Tab past its end
        /// goes on after the anchor, and Shift+Tab goes back.
        pub fn tab_into(mut self) -> Self {
            self.options_mut().tab_into = true;
            self
        }
        /// Block everything behind the popup from the pointer, the keyboard and
        /// accessibility until it closes.
        pub fn modal(mut self) -> Self {
            self.options_mut().modal = true;
            self
        }
        /// The outside press that closes the popup also reaches what is under it,
        /// so that one click does both. For lists of suggestions and other popups
        /// that help with what is around them. Default: the press is used up,
        /// which a menu or a select wants. A modal popup underneath still keeps it.
        pub fn press_through(mut self) -> Self {
            self.options_mut().press_through = true;
            self
        }
        /// Leaves the popup that the same widget has open already, and closes with it.
        /// Default: a new popup takes the place of the one before.
        pub fn beside_own(mut self) -> Self {
            self.options_mut().beside_own = true;
            self
        }
        /// On a phone ([`UiTree::is_phone`]), show it at the bottom of the window, as wide
        /// as that, over a dimmed background, instead of at its anchor.
        pub fn sheet_on_phone(mut self) -> Self {
            self.options_mut().sheet = Some(&SHEET);
            self
        }
        /// Cover the whole window and ignore the anchor's position, for content that
        /// draws its own backdrop, such as a dialog.
        pub fn fill_window(mut self) -> Self {
            self.options_mut().fill_window = true;
            self
        }
        /// Runs once when the popup closes, however it closes.
        pub fn on_close(mut self, handler: impl FnOnce(CloseReason) + 'static) -> Self {
            self.options_mut().on_close = Some(Box::new(handler));
            self
        }
        /// Says which keys the popup takes. Called for every key press while this is
        /// the topmost popup, before any widget; return `true` to take the key. Keys
        /// it does not take continue to the widgets as usual.
        pub fn on_key(
            mut self,
            handler: impl FnMut(&mut Cx<'_>, Key, Modifiers) -> bool + 'static,
        ) -> Self {
            self.options_mut().on_key = Some(Box::new(handler));
            self
        }
    };
}

impl PopupOptions {
    pub fn new() -> Self {
        Self::default()
    }
    option_setters!();

    fn options_mut(&mut self) -> &mut PopupOptions {
        self
    }
}

/// What the tree does with open popups, reached through pointers that are set
/// by the first popup asked for. An application that never opens one links none
/// of it.
pub(super) struct PopupLayer {
    mount: fn(&mut UiTree, PopupRequest),
    close: fn(&mut UiTree, &[PopupHandle], CloseReason),
    pub(super) flush: fn(&mut UiTree) -> bool,
    pub(super) close_orphaned: fn(&mut UiTree),
    pub(super) close_clipped: fn(&mut UiTree),
    pub(super) layout: fn(&mut UiTree, Size),
    pub(super) dismiss_outside: fn(&mut UiTree, Point) -> bool,
    pub(super) escape: fn(&mut UiTree) -> bool,
    pub(super) key: fn(&mut UiTree, Key, Modifiers) -> (bool, bool),
    tab: fn(&mut UiTree, bool) -> bool,
    dismiss: fn(&mut UiTree),
    close_all: fn(&mut UiTree),
}

/// How a popup is a sheet, reached through the option that asks for it.
pub(super) struct Sheet {
    place: fn(&mut UiTree, usize, Size) -> bool,
    pub(super) dim: fn(&UiTree, &mut crate::render::RenderList, crate::color::Color),
}

static SHEET: Sheet = Sheet {
    place: UiTree::place_sheet,
    dim: UiTree::dim_for_sheet,
};

static LAYER: PopupLayer = PopupLayer {
    mount: UiTree::mount_popup,
    close: UiTree::close_layer_overlays,
    flush: UiTree::flush_popups,
    close_orphaned: UiTree::close_orphaned_popups,
    close_clipped: UiTree::close_clipped_popups,
    layout: UiTree::layout_popups,
    dismiss_outside: UiTree::dismiss_popups_outside,
    escape: UiTree::escape_popup,
    key: UiTree::popup_key,
    tab: UiTree::tab_popups,
    dismiss: UiTree::dismiss_layer,
    close_all: UiTree::close_layer,
};

/// A popup waiting to be mounted.
pub struct PopupRequest {
    pub(super) layer: &'static PopupLayer,
    pub(super) handle: PopupHandle,
    pub(super) owner: Option<NodeId>,
    pub(super) anchor: Anchor,
    pub(super) options: PopupOptions,
    pub(super) builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
}

/// Configures a popup opened from an event handler. See [`Cx::popup`].
#[must_use = "nothing opens until `open` is called"]
pub struct PopupBuilder<'c, 'a> {
    cx: &'c mut Cx<'a>,
    anchor: Anchor,
    options: PopupOptions,
    builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
}

impl PopupBuilder<'_, '_> {
    /// What to place the popup against. Default: the widget handling the event.
    pub fn anchor(mut self, anchor: impl Into<Anchor>) -> Self {
        self.anchor = anchor.into();
        self
    }
    option_setters!();

    fn options_mut(&mut self) -> &mut PopupOptions {
        &mut self.options
    }

    /// Opens the popup once the current event has been handled.
    pub fn open(self) -> PopupHandle {
        let handle = PopupHandle::next();
        let owner = self.cx.node;
        super::act(
            &mut self.cx.pending_actions,
            PendingAction::OpenPopup(Box::new(PopupRequest {
                layer: &LAYER,
                handle,
                owner,
                anchor: self.anchor,
                options: self.options,
                builder: self.builder,
            })),
        );
        handle
    }
}

impl<'a> Cx<'a> {
    /// Starts a popup holding `view`, anchored to the widget handling the event.
    ///
    /// The popup the caller is in stays open, and so do its ancestors; other popups
    /// close. Finish with [`PopupBuilder::open`].
    ///
    /// Signals, memos and effects made in an event handler belong to no view, and
    /// stay after the popup closes. If `view` needs state of its own, make it while
    /// the popup is built: `cx.popup(scoped_view(|_| my_view()))`, with
    /// [`scoped_view`](crate::tree::scoped_view).
    pub fn popup<V: View + 'static>(&mut self, view: V) -> PopupBuilder<'_, 'a> {
        let anchor = self.node.map_or(Anchor::Point(Point::ORIGIN), Anchor::Node);
        PopupBuilder {
            cx: self,
            anchor,
            options: PopupOptions::default(),
            builder: Box::new(move |tree| view.build(tree)),
        }
    }

    /// Opens `view` with its top-left corner at `origin`, such as at the pointer.
    /// Short for [`Cx::popup`] with a point anchor and no gap.
    pub fn open_popup<V: View + 'static>(&mut self, origin: Point, view: V) -> PopupHandle {
        self.popup(view).anchor(origin).gap(0.0).open()
    }

    /// The render backend drawing the window, such as `"d2d"`, as
    /// [`App::on_backend`](crate::app::App::on_backend) reports it. `None`
    /// outside a real event.
    pub fn backend_name(&self) -> Option<&'static str> {
        self.interaction.as_ref().and_then(|cx| cx.backend_name)
    }

    /// The popup the calling widget is in, or `None` in the window itself.
    pub fn current_popup(&self) -> Option<PopupHandle> {
        self.popup
    }

    /// Closes the popup this widget is in, along with popups opened from it. Popups
    /// below it stay open. Does nothing for a widget that is not in a popup.
    pub fn close_popup(&mut self) {
        self.close(self.popup, CloseReason::Closed);
    }

    /// [`Cx::close_popup`] after the user picked something: the popup reports
    /// [`CloseReason::Chosen`].
    pub fn choose_popup(&mut self) {
        self.close(self.popup, CloseReason::Chosen);
    }

    /// Closes one popup and the popups opened from it.
    pub fn close_popup_of(&mut self, popup: PopupHandle) {
        self.close(Some(popup), CloseReason::Closed);
    }

    /// [`Cx::close_popup_of`] after the user picked something: the popup and every popup
    /// opened from it report [`CloseReason::Chosen`].
    pub fn choose_popup_of(&mut self, popup: PopupHandle) {
        self.close(Some(popup), CloseReason::Chosen);
    }

    /// Closes all currently open popups, including any that contain this widget.
    pub fn close_popups(&mut self) {
        super::act(&mut self.pending_actions, PendingAction::ClosePopups);
    }

    fn close(&mut self, target: Option<PopupHandle>, reason: CloseReason) {
        super::act(
            &mut self.pending_actions,
            PendingAction::ClosePopup { target, reason },
        );
    }
}

/// Request for the host, emitted when `UiTree::set_external_popups(true)` is enabled
/// and each popup is its own window.
#[non_exhaustive]
pub enum ExternalPopupRequest {
    /// Open a window for this popup beside the one whose tree sent the request.
    Open {
        origin: Point,
        builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
    },
    /// Close the windows opened from this one.
    CloseChildren,
    /// Close this window and those opened from it.
    CloseSelf,
    CloseAll,
}

pub(super) struct Overlay {
    pub(super) handle: PopupHandle,
    pub(super) node: NodeId,
    pub(super) parent: Option<PopupHandle>,
    pub(super) owner: Option<NodeId>,
    /// The widget whose scope gives the popup its theme: the owner, or what a
    /// tooltip or a drag preview is about.
    themed_by: Option<NodeId>,
    pub(super) anchor: Anchor,
    options: PopupOptions,
    previous_focus: Option<(NodeId, bool)>,
    /// Constraints and size of the last unshrunk measurement.
    natural: Option<(BoxConstraints, Size)>,
}

impl Overlay {
    pub(super) fn sheet(&self) -> Option<&'static Sheet> {
        self.options.sheet
    }

    /// The root of the popup and the widget whose theme it takes. A dialog, which
    /// fills the window, belongs to the window.
    pub(super) fn looks_like(&self) -> Option<(NodeId, NodeId)> {
        let from = self.themed_by.filter(|_| !self.options.fill_window)?;
        Some((self.node, from))
    }

    pub(super) fn is_passive(&self) -> bool {
        self.options.focus == PopupFocus::None
    }

    pub(super) fn is_modal(&self) -> bool {
        self.options.modal
    }

    pub(super) fn dismiss(&self) -> Dismiss {
        self.options.dismiss
    }

    /// The widget that accessibility reports as having opened this popup.
    #[cfg(feature = "a11y")]
    pub(super) fn opener(&self) -> Option<NodeId> {
        match self.anchor {
            Anchor::Node(id) => Some(id),
            _ => self.owner,
        }
    }
}

/// Index of the topmost modal overlay. Everything below it is out of reach.
pub(super) fn modal_floor(overlays: &[Overlay]) -> Option<usize> {
    overlays.iter().rposition(|o| o.options.modal)
}

/// Where the topmost modal popup is, for what is kept above it.
#[doc(hidden)]
#[derive(Debug, Clone, Default)]
pub struct ModalArea {
    /// What it shows: for one that fills the window, what is in it, not the scrim.
    pub surface: Rect,
    /// The controls in it that take the keyboard focus.
    pub controls: Vec<Rect>,
    /// The one that has the focus.
    pub focused: Option<Rect>,
}

impl UiTree {
    pub(super) fn modal_area(&self) -> Option<ModalArea> {
        let overlay = &self.overlays[modal_floor(&self.overlays)?];
        let node = self.nodes.get(overlay.node)?;
        let surface = if overlay.options.fill_window {
            node.children
                .iter()
                .filter_map(|&child| self.bounds(child))
                .reduce(|all, next| all.union(next))?
        } else {
            node.bounds
        };
        if surface.width() <= 0.0 || surface.height() <= 0.0 {
            return None;
        }
        let mut area = ModalArea {
            surface,
            ..Default::default()
        };
        let mut stack = vec![overlay.node];
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if node.flags.contains(NodeFlags::FOCUSABLE) && node.props.cached_visible {
                area.controls.push(node.bounds);
                if self.focused == Some(id) {
                    area.focused = Some(node.bounds);
                }
            }
            stack.extend(node.children.iter().copied());
        }
        Some(area)
    }
}

pub(super) struct Interaction<'a> {
    pub(super) pointer_rested: bool,
    pub(super) pressed: Option<NodeId>,
    pub(super) finger: bool,
    pub(super) fling: bool,
    pub(super) pan_start: bool,
    pub(super) nodes: &'a SlotMap<NodeId, super::Node>,
    pub(super) root: Option<NodeId>,
    pub(super) overlays: &'a [Overlay],
    pub(super) raised: &'a [NodeId],
    pub(super) backend_name: Option<&'static str>,
}

impl Interaction<'_> {
    pub(super) fn can_interact(&self, id: NodeId) -> bool {
        self.reachable(id, modal_floor(self.overlays))
    }

    /// Mounted, visible and enabled, and not below the overlay at `floor`.
    fn reachable(&self, id: NodeId, floor: Option<usize>) -> bool {
        let Some(target) = self.nodes.get(id) else {
            return false;
        };
        if target.flags.contains(NodeFlags::DISABLED) {
            return false;
        }

        let mut id = id;
        let mut raised = false;
        while let Some(node) = self.nodes.get(id) {
            raised |= self.raised.contains(&id);
            if !node.props.cached_visible {
                return false;
            }
            let Some(parent_id) = node.parent else {
                return ((floor.is_none() || raised) && self.root == Some(id))
                    || self.overlays[floor.unwrap_or(0)..]
                        .iter()
                        .any(|overlay| overlay.node == id);
            };
            let Some(parent) = self.nodes.get(parent_id) else {
                return false;
            };
            let Some(index) = parent.children.iter().position(|&child| child == id) else {
                return false;
            };
            if parent
                .widget
                .as_ref()
                .is_some_and(|widget| widget.blocks_children() || !widget.is_child_visible(index))
            {
                return false;
            }
            id = parent_id;
        }
        false
    }
}

impl UiTree {
    /// Draws `id` and what is in it over every popup, and keeps it in reach of
    /// the pointer, the keyboard and assistive technology while a modal popup
    /// is open. For messages that must get through, such as toasts. It stays
    /// where it is in the tree and in the layout.
    #[doc(hidden)]
    pub fn keep_above_popups(&mut self, id: NodeId) {
        let nodes = &self.nodes;
        self.raised.retain(|raised| nodes.contains_key(*raised));
        self.raised.push(id);
    }

    pub fn can_interact(&self, id: NodeId) -> bool {
        self.interaction().can_interact(id)
    }

    fn interaction(&self) -> Interaction<'_> {
        Interaction {
            nodes: &self.nodes,
            root: self.root,
            overlays: &self.overlays,
            raised: &self.raised,
            pointer_rested: self.pointer_rested,
            pressed: self.pressed,
            finger: self.finger.touching,
            fling: self.finger.fling,
            pan_start: self.finger.pan_start,
            backend_name: self.backend_name,
        }
    }

    pub fn has_open_popups(&self) -> bool {
        !self.overlays.is_empty()
    }

    /// Whether the popup is open, or about to open.
    pub fn is_popup_open(&self, popup: PopupHandle) -> bool {
        self.overlays.iter().any(|o| o.handle == popup)
            || self.queued_popups.iter().any(|r| r.handle == popup)
    }

    /// When enabled, popups opened from event handlers are queued as
    /// `ExternalPopupRequest`s so the host can spawn sibling OS popup windows (e.g.
    /// tray submenus). Tooltips and modal popups stay inside their window.
    pub fn set_external_popups(&mut self, enabled: bool) {
        self.external_popups = enabled;
    }

    /// Lets the popup, already mounted, take the theme of `from`.
    pub(super) fn theme_popup_by(&mut self, popup: PopupHandle, from: NodeId) {
        if let Some(overlay) = self.overlays.iter_mut().find(|o| o.handle == popup) {
            overlay.themed_by = Some(from);
        }
    }

    pub fn take_external_popup_requests(&mut self) -> Vec<ExternalPopupRequest> {
        std::mem::take(&mut self.external_popup_requests)
    }

    /// Opens a popup from outside an event handler. `owner` is the widget it belongs
    /// to: the popup closes when that is removed, hidden or disabled. A popup owned
    /// by a widget that is still being built opens once the widget is in the tree.
    pub fn show_popup<V: View + 'static>(
        &mut self,
        owner: Option<NodeId>,
        anchor: impl Into<Anchor>,
        options: PopupOptions,
        view: V,
    ) -> PopupHandle {
        let handle = PopupHandle::next();
        self.popups = Some(&LAYER);
        let request = PopupRequest {
            layer: &LAYER,
            handle,
            owner,
            anchor: anchor.into(),
            options,
            builder: Box::new(move |tree| view.build(tree)),
        };
        if owner.is_none_or(|id| self.is_attached(id)) {
            self.mount_popup(request);
        } else {
            self.queued_popups.push(request);
        }
        handle
    }

    /// Opens a popup with its top-left corner at `origin`.
    pub fn open_popup_at<V: View + 'static>(&mut self, origin: Point, view: V) -> PopupHandle {
        self.show_popup(None, origin, PopupOptions::new().gap(0.0), view)
    }

    /// Closes one popup and the popups opened from it.
    pub fn close_popup(&mut self, popup: PopupHandle) {
        self.close_overlays(&[popup], CloseReason::Closed);
    }

    /// Closes the popups opened by `owner`, and those opened from them.
    pub fn close_popup_for(&mut self, owner: NodeId) {
        let mine: SmallVec<[PopupHandle; 2]> = self
            .overlays
            .iter()
            .filter(|o| o.owner == Some(owner))
            .map(|o| o.handle)
            .chain(
                self.queued_popups
                    .iter()
                    .filter(|r| r.owner == Some(owner))
                    .map(|r| r.handle),
            )
            .collect();
        self.close_overlays(&mine, CloseReason::Closed);
    }

    /// Closes what a press outside would: every popup with [`Dismiss::Light`] that
    /// is not modal and holds no modal popup. Hosts call it when the window loses focus.
    pub fn dismiss_popups(&mut self) {
        if let Some(layer) = self.popups {
            (layer.dismiss)(self);
        }
    }

    fn dismiss_layer(&mut self) {
        let mut keep: SmallVec<[PopupHandle; 2]> = SmallVec::new();
        for o in self.overlays.iter().rev() {
            if o.options.modal || keep.contains(&o.handle) {
                keep.extend(o.parent);
            }
        }
        let light: SmallVec<[PopupHandle; 4]> = self
            .overlays
            .iter()
            .filter(|o| {
                !o.options.modal
                    && !keep.contains(&o.handle)
                    && (o.is_passive() || o.options.dismiss == Dismiss::Light)
            })
            .map(|o| o.handle)
            .collect();
        self.close_overlays(&light, CloseReason::OutsidePress);
    }

    /// Closes every popup, dialogs included.
    pub fn close_popups(&mut self) {
        if let Some(layer) = self.popups {
            (layer.close_all)(self);
        }
    }

    fn close_layer(&mut self) {
        let all: SmallVec<[PopupHandle; 4]> = self
            .overlays
            .iter()
            .map(|o| o.handle)
            .chain(self.queued_popups.iter().map(|r| r.handle))
            .collect();
        self.close_overlays(&all, CloseReason::Closed);
    }

    /// Whether `id` hangs from the window root or an open popup.
    fn is_attached(&self, id: NodeId) -> bool {
        let top = self.top_ancestor(id);
        self.root == Some(top) || self.overlays.iter().any(|o| o.node == top)
    }

    fn top_ancestor(&self, mut id: NodeId) -> NodeId {
        while let Some(parent) = self.nodes.get(id).and_then(|n| n.parent) {
            id = parent;
        }
        id
    }

    /// The popup that `owner` opened last.
    pub(super) fn popup_of(&self, owner: NodeId) -> Option<PopupHandle> {
        let mut popups = self.overlays.iter().rev();
        popups.find(|o| o.owner == Some(owner)).map(|o| o.handle)
    }

    /// Index of the overlay holding `id`.
    pub(super) fn overlay_of(&self, id: NodeId) -> Option<usize> {
        let top = self.top_ancestor(id);
        self.overlays.iter().position(|o| o.node == top)
    }

    /// Mounts the popups whose owners have joined the tree. Returns whether any did.
    fn flush_popups(&mut self) -> bool {
        let mut mounted = false;
        while let Some(index) = self.queued_popups.iter().position(|r| {
            r.owner
                .is_none_or(|id| !self.nodes.contains_key(id) || self.is_attached(id))
        }) {
            let request = self.queued_popups.remove(index);
            if request.owner.is_some_and(|id| !self.nodes.contains_key(id)) {
                if let Some(on_close) = request.options.on_close {
                    on_close(CloseReason::OwnerGone);
                }
            } else {
                self.mount_popup(request);
            }
            mounted = true;
        }
        mounted
    }

    fn mount_popup(&mut self, request: PopupRequest) {
        let PopupRequest {
            layer: _,
            handle,
            owner,
            anchor,
            mut options,
            builder,
        } = request;
        let node = self.mount(builder);
        // A surface that takes no input, such as a tooltip bubble, is passive.
        if self.nodes[node]
            .widget
            .as_ref()
            .is_some_and(|w| !w.blocks_outside_press() && !w.hit_test_visible())
        {
            options.focus = PopupFocus::None;
        }
        let passive = options.focus == PopupFocus::None;
        let tooltips: SmallVec<[PopupHandle; 1]> = self
            .overlays
            .iter()
            .filter(|o| o.is_passive() && !o.options.stays)
            .map(|o| o.handle)
            .collect();
        self.close_overlays(&tooltips, CloseReason::Closed);

        let holder = owner.and_then(|id| self.overlay_of(id));
        let own = owner.filter(|_| options.beside_own);
        let parent = own
            .and_then(|id| self.popup_of(id))
            .or_else(|| holder.map(|i| self.overlays[i].handle));
        if !passive {
            let siblings: SmallVec<[PopupHandle; 2]> = self
                .overlays
                .iter()
                .filter(|o| o.parent == parent && !o.options.modal && !o.options.stays)
                .map(|o| o.handle)
                .collect();
            self.close_overlays(&siblings, CloseReason::Closed);
        }
        // Something behind a modal popup opens behind it too.
        let top = self.overlays.iter().position(|o| o.options.stays);
        let top = top.unwrap_or(self.overlays.len());
        let mut index = top;
        if !options.modal
            && let Some(floor) = modal_floor(&self.overlays)
            && owner.is_some()
            && owner
                .and_then(|id| self.overlay_of(id))
                .is_none_or(|i| i < floor)
        {
            index = floor;
        }
        let previous_focus = self.focused.map(|id| {
            let visible = self.nodes[id].flags.contains(NodeFlags::FOCUS_VISIBLE);
            (id, visible)
        });
        let move_inside = options.focus == PopupFocus::MoveInside && index == top;
        self.overlays.insert(
            index,
            Overlay {
                handle,
                node,
                parent,
                owner,
                themed_by: owner,
                anchor,
                options,
                previous_focus,
                natural: None,
            },
        );
        self.needs_layout = true;
        self.needs_paint = true;
        self.needs_a11y = true;
        if move_inside {
            let first = self.focusable_in(Some(node)).first().copied();
            self.set_focus_inner(first, previous_focus.is_some_and(|(_, v)| v));
        }
    }

    /// Closes these popups and everything opened from them, restoring focus.
    pub(super) fn close_overlays(&mut self, targets: &[PopupHandle], reason: CloseReason) {
        // Without a layer no popup was ever asked for.
        if let Some(layer) = self.popups {
            (layer.close)(self, targets, reason);
        }
    }

    fn close_layer_overlays(&mut self, targets: &[PopupHandle], reason: CloseReason) {
        if targets.is_empty() {
            return;
        }
        let mut callbacks: SmallVec<[CloseHandler; 2]> = SmallVec::new();
        self.queued_popups.retain_mut(|r| {
            let keep = !targets.contains(&r.handle);
            if !keep {
                callbacks.extend(r.options.on_close.take());
            }
            keep
        });
        // Parents precede their children, so one pass finds every descendant.
        let mut dead: SmallVec<[PopupHandle; 4]> = SmallVec::new();
        for o in &self.overlays {
            if targets.contains(&o.handle) || o.parent.is_some_and(|p| dead.contains(&p)) {
                dead.push(o.handle);
            }
        }
        if dead.is_empty() {
            for callback in callbacks {
                callback(reason);
            }
            return;
        }
        let focus_inside = self.focused.is_some_and(|id| {
            self.overlay_of(id)
                .is_some_and(|i| dead.contains(&self.overlays[i].handle))
        });
        let restore = self
            .overlays
            .iter()
            .filter(|o| dead.contains(&o.handle))
            .find(|o| {
                focus_inside
                    || (self.focused.is_none()
                        && (o.options.modal || o.options.focus == PopupFocus::MoveInside))
            })
            .and_then(|o| o.previous_focus);
        let mut removed = SmallVec::<[Overlay; 4]>::new();
        let mut index = 0;
        while index < self.overlays.len() {
            if dead.contains(&self.overlays[index].handle) {
                removed.push(self.overlays.remove(index));
            } else {
                index += 1;
            }
        }
        // Topmost first.
        for overlay in removed.into_iter().rev() {
            self.remove_subtree(overlay.node);
            callbacks.extend(overlay.options.on_close);
        }
        if let Some((id, visible)) = restore
            && self.can_interact(id)
        {
            self.set_focus_inner(Some(id), visible);
        }
        self.needs_paint = true;
        self.needs_a11y = true;
        for callback in callbacks {
            callback(reason);
        }
    }

    /// Closes the popups whose owner has just been removed, before anything in
    /// them is brought up to date.
    pub(super) fn close_popups_left_behind(&mut self) {
        let gone: SmallVec<[PopupHandle; 2]> = self
            .overlays
            .iter()
            .filter(|o| o.owner.is_some_and(|id| !self.nodes.contains_key(id)))
            .map(|o| o.handle)
            .collect();
        self.close_overlays(&gone, CloseReason::OwnerGone);
    }

    /// Dismisses any popup whose owner or anchor became detached, hidden or disabled.
    fn close_orphaned_popups(&mut self) {
        if self.overlays.is_empty() {
            return;
        }
        let interaction = self.interaction();
        let gone: SmallVec<[PopupHandle; 2]> = self
            .overlays
            .iter()
            .filter(|o| {
                o.owner
                    .is_some_and(|owner| !interaction.reachable(owner, None))
                    || matches!(o.anchor, Anchor::Node(id) if !self.nodes.contains_key(id))
            })
            .map(|o| o.handle)
            .collect();
        self.close_overlays(&gone, CloseReason::OwnerGone);
    }

    /// Whether ancestors clip away everything of a widget that has a size.
    fn is_clipped_away(&self, id: NodeId) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return true;
        };
        let mut visible = node.bounds;
        if visible.area() <= 0.0 {
            return false;
        }
        let mut child = id;
        while let Some(parent_id) = self.nodes.get(child).and_then(|n| n.parent) {
            let parent = &self.nodes[parent_id];
            let clip = parent
                .children
                .iter()
                .position(|&c| c == child)
                .and_then(|i| parent.widget.as_ref()?.child_clip(parent.bounds, i))
                .map(|c| c.rect)
                .or(parent.props.cached_clip_to_bounds.then_some(parent.bounds));
            if let Some(clip) = clip {
                visible = visible.intersect(clip);
                if visible.width() <= 0.0 || visible.height() <= 0.0 {
                    return true;
                }
            }
            child = parent_id;
        }
        false
    }

    /// Measures and places every popup against its anchor's current bounds.
    fn layout_popups(&mut self, viewport: Size) {
        for index in 0..self.overlays.len() {
            self.place_popup(index, viewport);
        }
        // What is above the popups makes way for a modal one, now that it has
        // its place.
        for id in self.raised.clone() {
            if let Some(bounds) = self.bounds(id) {
                self.arrange_node(id, bounds);
            }
        }
    }

    /// Closes popups whose anchor view is scrolled or clipped out of sight.
    fn close_clipped_popups(&mut self) {
        let clipped: Vec<PopupHandle> = self
            .overlays
            .iter()
            .filter(
                |overlay| matches!(overlay.anchor, Anchor::Node(id) if self.is_clipped_away(id)),
            )
            .map(|overlay| overlay.handle)
            .collect();
        if !clipped.is_empty() {
            self.close_overlays(&clipped, CloseReason::OwnerGone);
        }
    }

    /// Places popup `index` at the bottom of a phone. `false` on anything else.
    fn place_sheet(&mut self, index: usize, viewport: Size) -> bool {
        if !self.is_phone() {
            return false;
        }
        let node = self.overlays[index].node;
        let width = (viewport.width - 2.0 * MARGIN).max(0.0);
        let max = Size::new(width, viewport.height * 0.7);
        let fill = self.overlays[index].options.match_width;
        let min = Size::new(if fill { width } else { 0.0 }, 0.0);
        self.overlays[index].natural = None;
        let size = self.measure_node(node, BoxConstraints::new(min, max));
        let origin = Point::new(
            (viewport.width - size.width) * 0.5,
            viewport.height - MARGIN - size.height,
        );
        self.arrange_node(node, Rect::from_origin_size(origin, size));
        true
    }

    /// Dims the window behind a sheet.
    fn dim_for_sheet(&self, list: &mut crate::render::RenderList, scrim: crate::color::Color) {
        if self.is_phone() {
            let window = Rect::from_origin_size(Point::ORIGIN, self.viewport);
            crate::render::PaintCx::new(list, self.dpi_scale).fill_rect(window, scrim);
        }
    }

    fn place_popup(&mut self, index: usize, viewport: Size) {
        let overlay = &self.overlays[index];
        let node = overlay.node;
        if overlay.options.fill_window {
            self.measure_node(node, BoxConstraints::tight(viewport));
            self.arrange_node(node, Rect::from_origin_size(Point::ORIGIN, viewport));
            return;
        }
        if let Some(sheet) = overlay.sheet()
            && (sheet.place)(self, index, viewport)
        {
            return;
        }
        let overlay = &self.overlays[index];
        let o = &overlay.options;
        let (side, align, shift) = (o.side, o.align, o.shift);
        let mut gap = o.gap;
        let (mut anchor, point) = match overlay.anchor {
            Anchor::Node(id) => (self.bounds(id).unwrap_or(Rect::ZERO), false),
            Anchor::Rect(rect) => (rect, false),
            Anchor::Point(p) => (Rect::new(p.x, p.y, p.x, p.y), true),
        };
        let mut pointlike = point;
        // A point below its owner is a dropdown from it: flip around the owner.
        if point
            && side == Side::Bottom
            && let Some(owner) = overlay.owner.and_then(|id| self.bounds(id))
            && owner.height() > 0.0
            && anchor.y0 >= owner.y1 - 0.5
        {
            gap += anchor.y0 - owner.y1;
            anchor = Rect::new(anchor.x0, owner.y0, anchor.x0, owner.y1);
            pointlike = false;
        }

        let max_w = (viewport.width - 2.0 * MARGIN).max(0.0);
        let max_h = (viewport.height - 2.0 * MARGIN).max(0.0);
        let capped = o.max_height.is_some();
        let max_h = o.max_height.map_or(max_h, |h| h.min(max_h));
        let (min_w, max_w) = if o.match_width {
            let w = anchor.width().min(max_w);
            (w, w)
        } else {
            (0.0, max_w)
        };
        let constraints = BoxConstraints::new(Size::new(min_w, 0.0), Size::new(max_w, max_h));
        let dirty = self.nodes[node].flags.contains(NodeFlags::NEEDS_LAYOUT);
        let mut size = match self.overlays[index].natural {
            Some((cached, size)) if !dirty && cached == constraints => size,
            _ => {
                let size = self.measure_node(node, constraints);
                self.overlays[index].natural = Some((constraints, size));
                size
            }
        };

        // Room on each side of the anchor along the placement axis.
        let below = viewport.height - MARGIN - (anchor.y1 + gap);
        let above = anchor.y0 - gap - MARGIN;
        let after = viewport.width - MARGIN - (anchor.x1 + gap);
        let before = anchor.x0 - gap - MARGIN;
        let mut side = side;
        let (opposite, room, other) = match side {
            Side::Bottom => (Side::Top, below, above),
            Side::Top => (Side::Bottom, above, below),
            Side::Right => (Side::Left, after, before),
            Side::Left => (Side::Right, before, after),
        };
        let vertical = matches!(side, Side::Bottom | Side::Top);
        let scrolls = capped
            || self.nodes[node]
                .widget
                .as_ref()
                .is_some_and(|w| w.scrolls_when_short());
        let length = if vertical { size.height } else { size.width };
        if length > room + 0.5 {
            if length <= other + 0.5 {
                side = opposite;
            } else if vertical && scrolls && !pointlike && room.max(other) >= MIN_SHRUNK {
                if other > room {
                    side = opposite;
                }
                let shrunk =
                    BoxConstraints::new(Size::new(min_w, 0.0), Size::new(max_w, room.max(other)));
                size = self.measure_node(node, shrunk);
            }
        }

        let aligned = |start: f64, end: f64, length: f64| match align {
            Align::Start => start,
            Align::Center => (start + end - length) * 0.5,
            Align::End => end - length,
        } + shift;
        let inside = |v: f64, length: f64, window: f64| v.min(window - MARGIN - length).max(0.0);
        let (w, h) = (size.width, size.height);
        let (x, y) = match side {
            Side::Bottom | Side::Top => {
                let y = if side == Side::Bottom {
                    anchor.y1 + gap
                } else {
                    anchor.y0 - gap - h
                };
                let fits = y >= 0.0 && y + h <= viewport.height - MARGIN + 0.5;
                (
                    inside(aligned(anchor.x0, anchor.x1, w), w, viewport.width),
                    if fits {
                        y
                    } else {
                        inside(y, h, viewport.height)
                    },
                )
            }
            Side::Left | Side::Right => {
                let x = if side == Side::Right {
                    anchor.x1 + gap
                } else {
                    anchor.x0 - gap - w
                };
                (
                    inside(x, w, viewport.width),
                    inside(aligned(anchor.y0, anchor.y1, h), h, viewport.height),
                )
            }
        };
        self.arrange_node(node, Rect::from_origin_size(Point::new(x, y), size));
    }

    /// Closes the popups a press at `pos` is outside of. Returns whether the press
    /// was used up doing so.
    fn dismiss_popups_outside(&mut self, pos: Point) -> bool {
        // A press on what is above the popups is not a press beside them.
        if self.hit_test_raised(pos).is_some() {
            return false;
        }
        let mut outside: SmallVec<[PopupHandle; 4]> = SmallVec::new();
        let mut lowest = None;
        let mut inside = None;
        let mut blocking = false;
        let mut behind_modal = false;
        for (i, o) in self.overlays.iter().enumerate().rev() {
            if o.is_passive() {
                outside.push(o.handle);
                continue;
            }
            if self.hit_test_overlay_at(i, pos).is_some() {
                inside = Some(i);
                break;
            }
            if o.options.dismiss == Dismiss::Light {
                outside.push(o.handle);
                lowest = Some(i);
                blocking |= !o.options.press_through
                    && self.nodes[o.node]
                        .widget
                        .as_ref()
                        .is_some_and(|w| w.blocks_outside_press());
            }
            if o.options.modal {
                behind_modal = true;
                break;
            }
        }
        // A popup opened by the clicked popup itself (a submenu) lets the press
        // through to its parent.
        if blocking && let (Some(lowest), Some(inside)) = (lowest, inside) {
            blocking = self.overlays[lowest].owner != Some(self.overlays[inside].node);
        }
        self.close_overlays(&outside, CloseReason::OutsidePress);
        blocking || behind_modal
    }

    /// Whether `target` is in a popup that leaves the focus outside of itself.
    pub(super) fn popup_keeps_focus_from(&self, target: NodeId) -> bool {
        let popup = self
            .overlays
            .iter()
            .rev()
            .find(|o| !o.is_passive() && self.is_descendant_of(target, o.node));
        popup.is_some_and(|popup| {
            popup.options.focus == PopupFocus::KeepOwner
                && !self
                    .focused
                    .is_some_and(|id| self.is_descendant_of(id, popup.node))
        })
    }

    /// Whether `target` is in a popup, tooltips included, that does not take focus.
    pub(super) fn in_popup_without_focus(&self, target: NodeId) -> bool {
        self.overlays
            .iter()
            .rev()
            .find(|o| self.is_descendant_of(target, o.node))
            .is_some_and(|o| o.options.focus != PopupFocus::MoveInside)
    }

    /// The opener of the topmost popup, if that popup leaves the focus outside and
    /// nothing inside it has it.
    pub(super) fn popup_owner_without_focus(&self) -> Option<NodeId> {
        let popup = &self.overlays[self.top_popup()?];
        let inside = self
            .focused
            .is_some_and(|id| self.is_descendant_of(id, popup.node));
        popup
            .owner
            .filter(|_| popup.options.focus == PopupFocus::KeepOwner && !inside)
    }

    /// The opener of the popup that `target` is in.
    pub(super) fn opener_of_popup_around(&self, target: NodeId) -> Option<NodeId> {
        self.overlays
            .iter()
            .find(|o| self.is_descendant_of(target, o.node))?
            .owner
    }

    fn top_popup(&self) -> Option<usize> {
        self.overlays.iter().rposition(|o| !o.is_passive())
    }

    /// Escape closes the topmost popup. Returns false when the key should be routed
    /// to the widgets instead.
    fn escape_popup(&mut self) -> bool {
        if self.overlays.is_empty() {
            return false;
        }
        let top = self.top_popup();
        let closes = top.filter(|&i| self.overlays[i].options.dismiss != Dismiss::Manual);
        let targets: SmallVec<[PopupHandle; 2]> = self
            .overlays
            .iter()
            .enumerate()
            .filter(|(i, o)| o.is_passive() || Some(*i) == closes)
            .map(|(_, o)| o.handle)
            .collect();
        self.close_overlays(&targets, CloseReason::Escape);
        top.is_none() || closes.is_some()
    }

    /// Offers a key to the topmost popup. Returns the widget the key started at when
    /// the popup was asked and whether it took the key.
    fn popup_key(&mut self, key: Key, modifiers: Modifiers) -> (bool, bool) {
        let Some(top) = self.top_popup() else {
            return (false, false);
        };
        let (node, handle) = (self.overlays[top].node, self.overlays[top].handle);
        let focus_inside = self.focused.filter(|&id| self.is_descendant_of(id, node));
        if let Some(mut handler) = self.overlays[top].options.on_key.take() {
            let (taken, layout, paint, actions) =
                self.call_with_cx(node, |cx| handler(cx, key, modifiers));
            if let Some(o) = self.overlays.iter_mut().find(|o| o.handle == handle) {
                o.options.on_key = Some(handler);
            }
            self.finish_dispatch(node, layout, paint, actions);
            if taken {
                return (true, focus_inside.is_some());
            }
        }
        let taken = self.bubble_event(
            focus_inside.unwrap_or(node),
            &crate::event::Event::KeyDown { key, modifiers },
        ) == crate::event::Propagation::Stop;
        (taken, focus_inside.is_some())
    }

    /// Whether keyboard shortcuts of the content may run: nothing but a modal popup
    /// is open.
    pub(super) fn shortcuts_apply(&self) -> bool {
        self.top_popup()
            .is_none_or(|i| self.overlays[i].options.modal)
    }

    /// Tab: popups that do not keep focus close, then focus moves.
    pub(super) fn tab_focus(&mut self, back: bool) {
        self.tab_back = back;
        let before = self.focused;
        if !self.popups.is_some_and(|layer| (layer.tab)(self, back)) {
            if back {
                self.focus_prev();
            } else {
                self.focus_next();
            }
        }
        if self.focused != before
            && let Some(id) = self.focused
            && let Some(widget) = self.nodes.get_mut(id).and_then(|n| n.widget.as_mut())
        {
            widget.focused_by_tab();
        }
    }

    /// Tab where popups are involved. False if focus still has to move.
    fn tab_popups(&mut self, back: bool) -> bool {
        if self.tab_through_popup(back) {
            return true;
        }
        while let Some(top) = self.top_popup() {
            let o = &self.overlays[top];
            // With nothing focused, a press in the popup still counts.
            let inside = match self.focused {
                Some(id) => self.is_descendant_of(id, o.node),
                None => self
                    .focus_start
                    .as_ref()
                    .is_some_and(|place| place.root == o.node),
            };
            if o.options.modal
                || o.options.dismiss == Dismiss::Manual
                || (inside && o.options.focus == PopupFocus::KeepOwner)
            {
                break;
            }
            let handle = o.handle;
            let moved = o.options.focus == PopupFocus::MoveInside;
            if moved && inside {
                // Tab walks the popup's own controls and leaves it past either end.
                let order = self.focusable_in(Some(o.node));
                let end = if back { order.first() } else { order.last() };
                if end != self.focused.as_ref() {
                    break;
                }
            }
            self.close_overlays(&[handle], CloseReason::Closed);
            // Focus is back at the opener, which may end an outer popup too.
            if moved && !inside {
                break;
            }
        }
        false
    }

    /// Tab between the anchor and the content of a popup made with
    /// [`PopupOptions::tab_into`], which stands right after its anchor.
    fn tab_through_popup(&mut self, back: bool) -> bool {
        let Some(top) = self.top_popup() else {
            return false;
        };
        let o = &self.overlays[top];
        let (Anchor::Node(anchor), Some(focused)) = (o.anchor, self.focused) else {
            return false;
        };
        if !o.options.tab_into || o.options.focus != PopupFocus::KeepOwner {
            return false;
        }
        let (node, handle) = (o.node, o.handle);
        let stays = o.options.modal || o.options.dismiss == Dismiss::Manual;
        let inside = self.focusable_in(Some(node));
        let at_anchor = self.focusable_in(Some(anchor));
        let (Some(&first), Some(&last), Some(&opener)) =
            (inside.first(), inside.last(), at_anchor.last())
        else {
            return false;
        };
        if !back && focused == opener {
            self.set_focus_inner(Some(first), true);
        } else if back && focused == first {
            self.set_focus_inner(Some(opener), true);
        } else if !back && focused == last && !o.options.modal {
            if !stays {
                self.close_overlays(&[handle], CloseReason::Closed);
            }
            self.set_focus_inner(Some(opener), true);
            self.focus_next();
        } else {
            return false;
        }
        true
    }

    /// Moves focus to the next focusable widget in tree order (wrapping around).
    pub fn focus_next(&mut self) {
        self.step_focus(false);
    }

    /// Moves focus to the previous focusable widget in tree order (wrapping around).
    pub fn focus_prev(&mut self) {
        self.step_focus(true);
    }

    fn step_focus(&mut self, back: bool) {
        // From where something was removed, in the popup it was in if that stays.
        let start = self.focus_start.take().filter(|_| self.focused.is_none());
        let order = match &start {
            Some(place) if self.overlays.iter().any(|o| o.node == place.root) => {
                self.focusable_in(Some(place.root))
            }
            _ => self.focusable_nodes(),
        };
        if order.is_empty() {
            return;
        }
        if let Some(place) = &start {
            let side = |id: &NodeId| {
                let other = self.place_of(*id)?;
                (other.root == place.root).then(|| other.path >= place.path)
            };
            let next = if back {
                order.iter().rev().find(|id| side(id) == Some(false))
            } else {
                order.iter().find(|id| side(id) == Some(true))
            };
            if let Some(&next) = next {
                self.set_focus_inner(Some(next), true);
                return;
            }
        }
        let len = order.len();
        let next = match self
            .focused
            .and_then(|f| order.iter().position(|&id| id == f))
        {
            Some(i) => order[(i + if back { len - 1 } else { 1 }) % len],
            None => order[if back { len - 1 } else { 0 }],
        };
        self.set_focus_inner(Some(next), true);
    }

    /// Pushes a focus scope rooted at `scope_root` (traps Tab/Shift+Tab inside `scope_root`
    /// and remembers the previous focus target for restoration on `pop_focus_scope`).
    /// A scope also goes when `scope_root` is removed, and needs no pop then.
    pub fn push_focus_scope(&mut self, scope_root: NodeId) {
        let prev = self.focused;
        self.focus_scopes.push((scope_root, prev));
    }

    /// Pops the current focus scope and restores the previously focused node if still alive.
    pub fn pop_focus_scope(&mut self) {
        if let Some((_, prev)) = self.focus_scopes.pop() {
            self.set_focus(prev);
        }
    }

    /// The popup holding focus, else the topmost modal popup, else the current focus
    /// scope or the window.
    fn focusable_nodes(&self) -> Vec<NodeId> {
        let holding = self
            .top_popup()
            .map(|i| self.overlays[i].node)
            .filter(|&n| self.focused.is_some_and(|id| self.is_descendant_of(id, n)));
        let scope = holding
            .or_else(|| modal_floor(&self.overlays).map(|i| self.overlays[i].node))
            .or_else(|| self.focus_scopes.last().map(|(root, _)| *root))
            .or(self.root);
        let mut order = self.focusable_in(scope);
        // Behind a modal, what is kept above it comes after it in the Tab order.
        if modal_floor(&self.overlays).is_some() {
            for &raised in &self.raised {
                for id in self.focusable_in(Some(raised)) {
                    if !order.contains(&id) {
                        order.push(id);
                    }
                }
            }
        }
        order
    }

    pub(super) fn focusable_in(&self, scope: Option<NodeId>) -> Vec<NodeId> {
        let mut out = Vec::new();
        if let Some(root) = scope {
            self.collect_focusable(root, &mut out);
        }
        out
    }

    fn collect_focusable(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if !self.can_interact(id) {
            return;
        }
        if node.flags.contains(NodeFlags::FOCUSABLE) {
            out.push(id);
        }
        let before = out.len();
        for (idx, &child) in node.children.iter().enumerate() {
            if node.widget.as_ref().is_none_or(|w| w.is_child_visible(idx)) {
                self.collect_focusable(child, out);
            }
        }
        if out.len() == before
            && !node.flags.contains(NodeFlags::FOCUSABLE)
            && node.widget.as_ref().is_some_and(|w| w.focus_to_scroll())
        {
            out.push(id);
        }
    }

    /// Whether the node is one that can have the focus.
    pub(super) fn takes_focus(&self, id: NodeId) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        if node.flags.contains(NodeFlags::FOCUSABLE) {
            return true;
        }
        if !node.widget.as_ref().is_some_and(|w| w.focus_to_scroll()) {
            return false;
        }
        let mut inside = Vec::new();
        for &child in &node.children {
            self.collect_focusable(child, &mut inside);
        }
        inside.is_empty()
    }

    /// Runs `f` with the context a widget at `id` gets. The caller passes the rest of
    /// the result to `finish_dispatch`.
    pub(super) fn call_with_cx<R>(
        &mut self,
        id: NodeId,
        f: impl FnOnce(&mut Cx<'_>) -> R,
    ) -> (R, bool, Option<Rect>, Vec<PendingAction>) {
        let popup = self.overlay_of(id).map(|i| self.overlays[i].handle);
        let mut pending_actions = Vec::new();
        let mut requested_paint = false;
        let mut requested_layout = false;
        let mut cx = Cx {
            interaction: Some(Interaction {
                nodes: &self.nodes,
                root: self.root,
                overlays: &self.overlays,
                raised: &self.raised,
                pointer_rested: self.pointer_rested,
                pressed: self.pressed,
                finger: self.finger.touching,
                fling: self.finger.fling,
                pan_start: self.finger.pan_start,
                backend_name: self.backend_name,
            }),
            needs_layout: &mut requested_layout,
            needs_paint: &mut requested_paint,
            paint_area: None,
            close_requested: &mut self.close_requested,
            pending_actions: &mut pending_actions,
            clipboard: self.clipboard.as_mut(),
            text_measurer: self.text_measurer.as_ref(),
            node: Some(id),
            popup,
        };
        let result = f(&mut cx);
        let area = cx.paint_area;
        let paint = if requested_paint {
            Some(super::EVERYWHERE)
        } else {
            area
        };
        (result, requested_layout, paint, pending_actions)
    }

    /// Applies what a handler at `source` asked of the popup layer. Popups close
    /// before others open, so a menu item can open a popup and close its menu.
    pub(super) fn apply_popup_actions(&mut self, source: NodeId, actions: Vec<PendingAction>) {
        if actions.is_empty() {
            return;
        }
        // Where to re-home a popup whose opener closes in the same batch.
        let mut fallbacks: SmallVec<[NodeId; 2]> = SmallVec::new();
        let mut cursor = source;
        while let Some(owner) = self
            .overlay_of(cursor)
            .and_then(|i| self.overlays[i].owner)
            .filter(|owner| !fallbacks.contains(owner))
        {
            fallbacks.push(owner);
            cursor = owner;
        }
        let mut opens: SmallVec<[Box<PopupRequest>; 1]> = SmallVec::new();
        for action in actions {
            match action {
                PendingAction::OpenPopup(request) => opens.push(request),
                PendingAction::ClosePopup { target, reason } => {
                    let here = target.is_some_and(|t| self.overlays.iter().any(|o| o.handle == t));
                    if here || !self.external_popups {
                        if let Some(target) = target {
                            self.close_overlays(&[target], reason);
                        }
                    } else {
                        self.external_popup_requests.push(match target {
                            Some(_) => ExternalPopupRequest::CloseChildren,
                            None => ExternalPopupRequest::CloseSelf,
                        });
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
                _ => {}
            }
        }
        for mut request in opens {
            let owner = std::iter::once(source)
                .chain(fallbacks.iter().copied())
                .find(|&id| self.nodes.contains_key(id));
            if let Anchor::Node(anchor) = request.anchor
                && !self.nodes.contains_key(anchor)
            {
                request.anchor = owner.map_or(Anchor::Point(Point::ORIGIN), Anchor::Node);
            }
            request.owner = owner;
            let o = &request.options;
            if self.external_popups && !o.modal && o.focus != PopupFocus::None {
                let origin = match request.anchor {
                    Anchor::Point(p) => p,
                    Anchor::Rect(r) => Point::new(r.x1 + o.gap, r.y0 + o.shift),
                    Anchor::Node(id) => self
                        .bounds(id)
                        .map_or(Point::ORIGIN, |r| Point::new(r.x0, r.y1 + o.gap)),
                };
                self.external_popup_requests
                    .push(ExternalPopupRequest::Open {
                        origin,
                        builder: request.builder,
                    });
            } else {
                let layer = request.layer;
                self.popups = Some(layer);
                (layer.mount)(self, *request);
            }
        }
    }
}
