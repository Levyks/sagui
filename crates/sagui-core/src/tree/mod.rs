//! Arena-based UI tree, two-pass layout, retained paint, focus/Tab navigation, and event dispatch.

#[cfg(feature = "a11y")]
mod a11y;
mod autoscroll;
mod drag;
mod finger;
mod input;
#[cfg(feature = "inspect")]
pub mod inspect;
mod layout;
mod native;
mod overlay;
mod paint;
mod press;
mod tooltip;
pub(crate) use drag::DragProps;
pub use drag::DragSource;
#[doc(hidden)]
pub use finger::CapturedPan;
pub use finger::{Haptic, OnBack, Overscroll, TouchInfo};
pub use native::{
    NativeContent, NativeCover, NativeEvents, NativeFocus, NativeHole, NativePlacement, NativeSlot,
    NativeStatus, NativeView, native_view,
};
pub use overlay::{
    Align, Anchor, CloseReason, Dismiss, ExternalPopupRequest, ModalArea, PopupBuilder, PopupFocus,
    PopupHandle, PopupOptions, PopupRequest, Side,
};
use overlay::{Interaction, Overlay, PopupLayer};
pub use paint::TextRun;
pub use tooltip::{Tooltip, TooltipPlacement};
pub mod props;

#[cfg(feature = "a11y")]
pub use a11y::{SemanticChild, SemanticNode, WINDOW_ROOT_ID, a11y_to_node_id, node_id_to_a11y};
pub use props::{
    AnyView, CursorType, Modifiers, NodeProps, NodeRef, ReactiveInvalidation, StyledView, ViewExt,
};

use crate::event::{Event, Propagation};
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::{NodeId, SignalId};
use crate::localization::Localization;
use crate::platform::{Clipboard, MemoryClipboard, UiDispatcher};
use crate::reactive::{self, IntoReactive, ReactiveProp, ReactiveScope, ReadSignal, RwSignal};
use crate::render::{ApproximateTextMeasurer, Damage, PaintCx, RenderList, TextMeasurer};
use crate::style::{Theme, ThemeMode, ThemeSource};
use crate::timer::Timers;
use bitflags::bitflags;
use rustc_hash::FxHashSet;
use slotmap::SlotMap;
use smallvec::SmallVec;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct NodeFlags: u16 {
        const NEEDS_LAYOUT = 1 << 0;
        const NEEDS_PAINT  = 1 << 1;
        /// The pointer is over the widget. A focusable widget stays hovered while the
        /// pointer is over a view inside it, as a card does over its chart; any
        /// other only while nothing inside it is under the pointer.
        const HOVERED      = 1 << 2;
        const PRESSED      = 1 << 3;
        const FOCUSABLE     = 1 << 4;
        const FOCUSED       = 1 << 5;
        const DISABLED      = 1 << 6;
        /// Set alongside `FOCUSED` only when focus arrived via keyboard (like CSS `:focus-visible`).
        const FOCUS_VISIBLE = 1 << 7;
        /// The widget wraps one that fills the width of a column, and does so too.
        /// Set by [`TreeLayoutCx::wraps`].
        const WRAPS_FILLING = 1 << 8;
        /// A label stands above the control that [`Widget::control_box`] tells of.
        /// A row lines its other views up with such a control.
        const CAPTIONED     = 1 << 9;
    }
}

/// The area of a request to redraw all that a node paints.
const EVERYWHERE: Rect = Rect::new(
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
    f64::INFINITY,
    f64::INFINITY,
);

/// Window-level chrome command requested by widgets (for custom title bars and window controls).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowCommand {
    Minimize,
    ToggleMaximize,
    DragMove,
    Close,
}

fn is_window_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

/// Request to spawn a secondary top-level window via `Cx::open_window`.
pub struct NewWindowRequest {
    pub title: String,
    pub size: Size,
    pub builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
    /// The name its place is kept under, for [`Cx::open_window_remembered`].
    pub remember: Option<String>,
}

/// Deferred structural actions queued through `Cx` during event dispatch.
#[non_exhaustive]
pub enum PendingAction {
    Focus(Option<NodeId>),
    /// Scroll the focused node into view, however it got the focus.
    Reveal(NodeId),
    /// Opens a popup.
    OpenPopup(Box<PopupRequest>),
    /// Closes one popup and the popups opened from it.
    ClosePopup {
        /// The popup to close; `None` is the popup whose own window this tree is.
        target: Option<PopupHandle>,
        /// What the popup is told closed it.
        reason: CloseReason,
    },
    ClosePopups,
    Window(WindowCommand),
    OpenWindow(NewWindowRequest),
    /// [`Cx::start_drag`].
    StartDrag(drag::LateStart),
    /// [`Cx::allow_drop`].
    AllowDrop(crate::event::DragDropEffects),
    /// [`Cx::keep_pointer`].
    KeepPointer,
    /// [`Cx::announce`].
    Announce(String),
    /// [`Cx::haptic`].
    Haptic(Haptic),
    /// [`Cx::capture_pan`].
    CapturePan(&'static CapturedPan),
    /// [`Cx::autoscroll_while_held`].
    Autoscroll(fn(&mut UiTree, Option<web_time::Duration>) -> bool),
}

/// A call, as each widget that asks for something would get a copy of the push.
#[inline(never)]
fn act(actions: &mut Vec<PendingAction>, action: PendingAction) {
    actions.push(action);
}

/// Context passed into widget `event` and user event callbacks.
pub struct Cx<'a> {
    interaction: Option<Interaction<'a>>,
    needs_layout: &'a mut bool,
    needs_paint: &'a mut bool,
    /// What [`request_paint_in`](Self::request_paint_in) asked for.
    paint_area: Option<Rect>,
    close_requested: &'a mut bool,
    pending_actions: &'a mut Vec<PendingAction>,
    clipboard: &'a mut dyn Clipboard,
    text_measurer: &'a dyn TextMeasurer,
    /// The widget handling the event, and the popup it is in.
    node: Option<NodeId>,
    popup: Option<PopupHandle>,
}

impl<'a> Cx<'a> {
    /// Creates a temporary `Cx` for timer-driven callbacks (such as `RepeatButton` ticks).
    pub fn synthetic(
        needs_layout: &'a mut bool,
        needs_paint: &'a mut bool,
        close_requested: &'a mut bool,
        pending_actions: &'a mut Vec<PendingAction>,
        clipboard: &'a mut dyn Clipboard,
        text_measurer: &'a dyn TextMeasurer,
    ) -> Self {
        Self {
            interaction: None,
            needs_layout,
            needs_paint,
            paint_area: None,
            close_requested,
            pending_actions,
            clipboard,
            text_measurer,
            node: None,
            popup: None,
        }
    }

    /// Returns false for a detached, disabled or hidden target, or outside a real event.
    pub fn can_interact(&self, id: NodeId) -> bool {
        self.interaction
            .as_ref()
            .is_some_and(|cx| cx.can_interact(id))
    }

    /// In [`Event::PointerDown`] of the left button: whether the press is on a
    /// focusable view inside this widget, such as a button or a check box. A row
    /// that reacts to clicks leaves such a press to that view.
    #[doc(hidden)]
    pub fn pressed_control_inside(&self) -> bool {
        let (Some(cx), Some(own)) = (&self.interaction, self.node) else {
            return false;
        };
        let (mut at, mut control) = (cx.pressed, false);
        while let Some(id) = at {
            if id == own {
                return control;
            }
            let Some(node) = cx.nodes.get(id) else {
                break;
            };
            control |= node.flags.contains(NodeFlags::FOCUSABLE);
            at = node.parent;
        }
        false
    }

    /// In [`Event::PointerMove`]: the pointer is where it was, so the user did
    /// not move it. A list that opened or changed under a resting pointer must
    /// not take that for a choice.
    pub fn pointer_rested(&self) -> bool {
        self.interaction
            .as_ref()
            .is_some_and(|cx| cx.pointer_rested)
    }

    pub fn request_layout(&mut self) {
        *self.needs_layout = true;
        *self.needs_paint = true;
    }

    pub fn request_paint(&mut self) {
        *self.needs_paint = true;
    }

    /// [`request_paint`](Self::request_paint) when only `area` looks different,
    /// given in the coordinates of the bounds the widget is given. The widget
    /// paints as usual, but the window may redraw no more than the part of
    /// `area` inside its paint bounds, so everything that changes must be in it.
    pub fn request_paint_in(&mut self, area: Rect) {
        self.paint_area = Some(self.paint_area.map_or(area, |a| a.union(area)));
        // Outside an event nobody reads the area.
        if self.node.is_none() {
            *self.needs_paint = true;
        }
    }

    pub fn close_window(&mut self) {
        *self.close_requested = true;
        act(
            &mut self.pending_actions,
            PendingAction::Window(WindowCommand::Close),
        );
    }

    pub fn minimize_window(&mut self) {
        act(
            &mut self.pending_actions,
            PendingAction::Window(WindowCommand::Minimize),
        );
    }

    pub fn toggle_maximize_window(&mut self) {
        act(
            &mut self.pending_actions,
            PendingAction::Window(WindowCommand::ToggleMaximize),
        );
    }

    /// Initiates a native OS window drag (supports Windows Snap Assist & native move).
    pub fn drag_window(&mut self) {
        act(
            &mut self.pending_actions,
            PendingAction::Window(WindowCommand::DragMove),
        );
    }

    /// Requests the platform host to spawn a new secondary top-level window.
    ///
    /// A `title` given as a signal or closure, such as one that reads the
    /// language, renames the window when it changes.
    ///
    /// ```
    /// use sagui_core::geometry::Size;
    /// use sagui_core::reactive::signal;
    /// use sagui_core::tree::{Cx, UiTree, View};
    ///
    /// fn open(cx: &mut Cx<'_>, view: impl View + 'static) {
    ///     let lines = signal(0);
    ///     let title = move || format!("Log ({})", lines.get());
    ///     cx.open_window(title, Size::new(600.0, 400.0), view);
    /// }
    /// ```
    pub fn open_window<V: View + 'static>(
        &mut self,
        title: impl IntoReactive<String>,
        size: Size,
        view: V,
    ) {
        // Only one that can change goes with the view into the window's tree.
        let (title, changing) = match title.into_reactive() {
            ReactiveProp::Static(title) => (title, None),
            changing => (reactive::untracked(|| changing.eval()), Some(changing)),
        };
        // Apart from the title, as in `App`, so that a fixed one links nothing.
        let set: Option<fn(&mut UiTree, ReactiveProp<String>)> =
            changing.is_some().then_some(UiTree::set_window_title);
        act(
            &mut self.pending_actions,
            PendingAction::OpenWindow(NewWindowRequest {
                title,
                size,
                builder: Box::new(move |tree| {
                    if let Some((title, set)) = changing.zip(set) {
                        set(tree, title);
                    }
                    view.build(tree)
                }),
                remember: None,
            }),
        );
    }

    /// [`open_window`](Self::open_window) for a window which opens where and as
    /// large as the one of this `name` was last closed, if the application has
    /// `App::remember_window`. `size` is what the first one has.
    ///
    /// # Panics
    ///
    /// If `name` is not 1 to 64 of `a`-`z`, `0`-`9`, `-` and `_`: it is part of a
    /// file name.
    pub fn open_window_remembered<V: View + 'static>(
        &mut self,
        name: impl Into<String>,
        title: impl IntoReactive<String>,
        size: Size,
        view: V,
    ) {
        let name = name.into();
        assert!(
            is_window_name(&name),
            "Cx::open_window_remembered: {name:?} is not a name of a-z, 0-9, - and _"
        );
        self.open_window(title, size, view);
        if let Some(PendingAction::OpenWindow(request)) = self.pending_actions.last_mut() {
            request.remember = Some(name);
        }
    }

    pub fn focus(&mut self, id: NodeId) {
        act(&mut self.pending_actions, PendingAction::Focus(Some(id)));
    }

    /// [`focus`](Self::focus), and every scroll area around `id` scrolls to show it
    /// even if the focus did not move by keyboard. For a jump the user did not aim,
    /// such as to the first field a form refuses.
    pub fn focus_and_reveal(&mut self, id: NodeId) {
        self.focus(id);
        act(&mut self.pending_actions, PendingAction::Reveal(id));
    }

    pub fn clear_focus(&mut self) {
        act(&mut self.pending_actions, PendingAction::Focus(None));
    }

    pub fn clipboard_get(&mut self) -> Option<String> {
        self.clipboard.get_text()
    }

    pub fn clipboard_set(&mut self, text: &str) {
        self.clipboard.set_text(text);
    }

    /// See [`Clipboard::paste_text`].
    #[doc(hidden)]
    pub fn clipboard_paste(&mut self) -> Option<String> {
        self.clipboard.paste_text()
    }

    /// See [`Clipboard::as_any`].
    #[doc(hidden)]
    pub fn clipboard_any(&mut self) -> Option<&mut dyn std::any::Any> {
        self.clipboard.as_any()
    }

    pub fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.text_measurer.measure_text(text, font_size)
    }

    /// Measures `text` with an explicit font (see [`TextMeasurer::measure_text_styled`]).
    pub fn measure_text_styled(
        &self,
        text: &str,
        font_size: f64,
        font: &crate::style::FontSpec,
    ) -> Size {
        self.text_measurer
            .measure_text_styled(text, font_size, font)
    }
}

/// Narrows the children of a row that is wider than it may be, with the sizes
/// they measured. It gets the width of the row and the width it has, and returns
/// the new width of the row and the height of its tallest child. Children whose
/// size is zero are left alone.
#[doc(hidden)]
pub type Squeeze =
    fn(&mut TreeLayoutCx<'_>, &[NodeId], &mut [Size], (f64, f64), BoxConstraints) -> (f64, f64);

/// Context passed into `Widget::measure` and `Widget::arrange`.
pub struct TreeLayoutCx<'a> {
    current: NodeId,
    tree: &'a mut UiTree,
}

impl TreeLayoutCx<'_> {
    /// The modal popup that is open, if any, for a widget kept above popups. Such
    /// a widget is arranged again once the popups have their places.
    #[doc(hidden)]
    pub fn modal_area(&self) -> Option<ModalArea> {
        self.tree.modal_area()
    }
}

impl crate::animation::FrameClock for TreeLayoutCx<'_> {
    fn now(&self) -> web_time::Duration {
        TreeLayoutCx::now(self)
    }

    fn progress(&mut self, since: web_time::Duration, duration: web_time::Duration) -> f64 {
        TreeLayoutCx::progress(self, since, duration)
    }
}

impl<'a> TreeLayoutCx<'a> {
    /// Moves focus that is in `child`, a popup of its views included, to this
    /// widget. For a child that is about to stop taking input, which would
    /// otherwise leave nothing focused. Returns whether focus was in it.
    pub fn take_focus_from(&mut self, child: NodeId) -> bool {
        let Some(focused) = self.tree.focused else {
            return false;
        };
        if !self.tree.focus_chain.contains(&child) {
            return false;
        }
        let keyboard = self.tree.nodes[focused]
            .flags
            .contains(NodeFlags::FOCUS_VISIBLE);
        self.tree.set_focus_inner(Some(self.current), keyboard);
        true
    }

    /// Invalidate cached ink when a layout-derived value changes at fixed bounds.
    pub fn request_paint(&mut self) {
        self.tree.mark_node_paint_dirty(self.current);
    }

    /// The theme of this node: the nearest `theme_scope`, or the tree's.
    pub fn theme(&self) -> &Theme {
        let mut current = Some(self.current);
        while let Some(id) = current {
            let node = &self.tree.nodes[id];
            if let Some(theme) = &node.props.scoped_theme {
                return theme;
            }
            current = node.parent;
        }
        &self.tree.theme
    }
    /// The time on the tree's clock. Zero with reduced motion.
    pub fn now(&self) -> web_time::Duration {
        if self.tree.reduced_motion {
            Default::default()
        } else {
            self.tree.now
        }
    }

    /// Like [`PaintCx::progress`], for a value that sizes or places things: below
    /// 1 the widget is laid out again on the next frame. What it lays out should
    /// keep its constraints, so that its content is not measured every frame.
    pub fn progress(&mut self, since: web_time::Duration, duration: web_time::Duration) -> f64 {
        let elapsed = self.tree.now.saturating_sub(since);
        if self.tree.reduced_motion || elapsed >= duration {
            return 1.0;
        }
        if !self.tree.moving_layout.iter().any(|m| m.0 == self.current) {
            self.tree
                .moving_layout
                .push((self.current, UiTree::mark_layout_dirty));
        }
        elapsed.as_secs_f64() / duration.as_secs_f64()
    }

    pub fn measure_child(&mut self, child: NodeId, constraints: BoxConstraints) -> Size {
        self.tree.measure_node(child, constraints)
    }

    /// [`Widget::control_box`] of a child that measured `size`, margins included.
    // One copy: every container of controls asks this, once for each child it measured.
    #[inline(never)]
    pub fn control_box(&self, child: NodeId, size: Size) -> (f64, f64) {
        let Some(node) = self.tree.nodes.get(child) else {
            return (0.0, size.height);
        };
        let margin = node.props.margin;
        let inner = Size::new(
            (size.width - margin.x_value()).max(0.0),
            (size.height - margin.y_value()).max(0.0),
        );
        let (top, height) = node
            .widget
            .as_ref()
            .map_or((0.0, inner.height), |w| w.control_box(inner));
        (margin.y0 + top, height)
    }

    /// [`measure_child`](Self::measure_child) for a child that shares its line
    /// with others although it is offered the width of the whole line, as in a
    /// wrapping panel. A view with an explicit width ends this for what is in it.
    pub fn measure_in_line(&mut self, child: NodeId, constraints: BoxConstraints) -> Size {
        let before = std::mem::replace(&mut self.tree.in_line, true);
        let size = self.tree.measure_node(child, constraints);
        self.tree.in_line = before;
        size
    }

    /// [`measure_child`](Self::measure_child) for a child with a definite width
    /// that its rows must keep to, as a view in a table cell. A row under it
    /// that is too wide hands its children to `squeeze`, to measure them again
    /// narrower. Only who calls this links the code that does it.
    #[doc(hidden)]
    pub fn measure_squeezed(
        &mut self,
        child: NodeId,
        constraints: BoxConstraints,
        squeeze: Squeeze,
    ) -> Size {
        let before = self.tree.squeeze.replace(squeeze);
        let size = self.tree.measure_node(child, constraints);
        self.tree.squeeze = before;
        size
    }

    /// How much of something `width` wide is cut off within `constraints`, for
    /// [`Widget::unfit_width`]. Zero in a cell of a table, which cuts what is in it.
    pub fn cut_off(&self, width: f64, constraints: BoxConstraints) -> f64 {
        if self.tree.squeeze.is_some() {
            return 0.0;
        }
        (width - constraints.max.width).max(0.0)
    }

    /// Set while measuring under [`measure_squeezed`](Self::measure_squeezed).
    #[doc(hidden)]
    pub fn squeeze(&self) -> Option<Squeeze> {
        self.tree.squeeze
    }

    /// Whether this widget was measured by
    /// [`measure_in_line`](Self::measure_in_line): the width on offer is then not
    /// all its own.
    pub fn in_line(&self) -> bool {
        self.tree.in_line
    }

    /// Mount one realized item, owned by this layout's tree.
    pub fn mount_child<V: View>(&mut self, build: impl FnOnce() -> V) -> NodeId {
        self.tree.mount(|tree| build().build(tree))
    }
    /// Replace a virtual panel's realized range during arrangement.
    pub fn realize(&mut self, ids: impl IntoIterator<Item = NodeId>) {
        self.tree
            .replace_children(self.current, ids.into_iter().collect());
    }

    /// A flex weight only participates along a bounded main axis.
    pub fn flex(&self, child: NodeId) -> f64 {
        let w = self.tree.nodes[child].props.flex;
        if w.is_finite() { w.max(0.) } else { 0. }
    }
    pub fn preferred_fill_width(&self, child: NodeId) -> bool {
        self.tree.nodes[child].fills_width()
    }
    /// For a widget that only wraps `children` and gives them all of its own width,
    /// to call in `measure` after it measured them: it then fills the width of a
    /// column when one of them does.
    pub fn wraps(&mut self, children: &[NodeId]) {
        let mut found = NodeFlags::empty();
        for &child in children {
            if let Some(node) = self.tree.nodes.get(child).filter(|n| n.participates()) {
                found |= node.flags & NodeFlags::CAPTIONED;
                if node.fills_width() {
                    found |= NodeFlags::WRAPS_FILLING;
                }
            }
        }
        let flags = &mut self.tree.nodes[self.current].flags;
        flags.remove(NodeFlags::WRAPS_FILLING | NodeFlags::CAPTIONED);
        flags.insert(found);
    }
    /// The size of a widget that only wraps its first child, with nothing around
    /// it. See [`wraps`](Self::wraps).
    pub fn measure_wrapped(&mut self, children: &[NodeId], constraints: BoxConstraints) -> Size {
        let Some(&child) = children.first() else {
            return Size::ZERO;
        };
        let size = self.measure_child(child, constraints);
        self.wraps(&children[..1]);
        size
    }
    /// Whether the child has a label above its control, see [`NodeFlags::CAPTIONED`].
    #[doc(hidden)]
    pub fn has_caption(&self, child: NodeId) -> bool {
        self.tree
            .nodes
            .get(child)
            .is_some_and(|node| node.flags.contains(NodeFlags::CAPTIONED))
    }
    /// Whether the child leaves its place in a row to the row.
    #[doc(hidden)]
    pub fn follows_row(&self, child: NodeId) -> bool {
        self.tree.nodes.get(child).is_some_and(|node| {
            node.participates() && node.props.v_align == crate::style::Alignment::Stretch
        })
    }
    /// Says so of the widget being measured, once it knows its children.
    #[doc(hidden)]
    pub fn set_caption(&mut self, on: bool) {
        self.tree.nodes[self.current]
            .flags
            .set(NodeFlags::CAPTIONED, on);
    }
    /// The child's `h_align` and `v_align`, for a panel that places children by
    /// their own alignment.
    pub fn alignment(&self, child: NodeId) -> (crate::style::Alignment, crate::style::Alignment) {
        let props = &self.tree.nodes[child].props;
        (props.h_align, props.v_align)
    }
    pub fn flex_limits(&self, child: NodeId, vertical: bool) -> (f64, f64) {
        let p = &self.tree.nodes[child].props;
        let (min, max, fixed, margin) = if vertical {
            (p.min_height, p.max_height, p.height, p.margin.y_value())
        } else {
            (p.min_width, p.max_width, p.width, p.margin.x_value())
        };
        let (lower, upper) = layout::resolve_axis(0., f64::INFINITY, fixed, min, max);
        (lower + margin, upper + margin)
    }

    /// Whether the child contributes to layout, including gaps between siblings.
    /// A visible child may legitimately measure to zero.
    pub fn participates(&self, child: NodeId) -> bool {
        self.tree.nodes.get(child).is_some_and(Node::participates)
    }

    /// Asks [`UiTree::layout`] to apply pending reactive changes and lay out once more
    /// before this frame is painted. For a widget that learns during layout something
    /// its content depends on. The extra pass is skipped if nothing ends up needing
    /// layout, and there is at most one per frame: asking again during it lays out
    /// again on the next frame.
    pub fn request_second_pass(&mut self) {
        self.tree.second_pass = true;
    }

    /// Whether a widget has asked for a second pass so far in this one.
    pub fn second_pass_requested(&self) -> bool {
        self.tree.second_pass
    }

    /// Arranged bounds, in window coordinates, of the view bound to `target`, if it is
    /// mounted, shown and inside this widget. Meaningful after arranging the children.
    pub fn descendant_bounds(&self, target: &NodeRef) -> Option<Rect> {
        let found = target.resolve(self.tree)?;
        let mut id = found;
        while id != self.current {
            let node = self.tree.nodes.get(id)?;
            if !node.props.cached_visible || node.widget.as_ref().is_some_and(|w| w.is_collapsed())
            {
                return None;
            }
            let parent = node.parent?;
            let above = self.tree.nodes.get(parent)?;
            let index = above.children.iter().position(|&child| child == id)?;
            // The calling widget is detached while it runs, so it is not asked.
            if above
                .widget
                .as_ref()
                .is_some_and(|w| !w.is_child_visible(index))
            {
                return None;
            }
            id = parent;
        }
        self.tree.bounds(found)
    }

    pub fn arrange_child(&mut self, child: NodeId, bounds: Rect) {
        self.tree.arrange_node(child, bounds);
    }

    pub fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.tree.text_measurer.measure_text(text, font_size)
    }

    /// Measures `text` with an explicit font (see [`TextMeasurer::measure_text_styled`]).
    pub fn measure_text_styled(
        &self,
        text: &str,
        font_size: f64,
        font: &crate::style::FontSpec,
    ) -> Size {
        self.tree
            .text_measurer
            .measure_text_styled(text, font_size, font)
    }

    /// Where text of this font has its baseline, see [`TextMeasurer::baseline`].
    pub fn text_baseline(&self, font_size: f64, font: &crate::style::FontSpec) -> Option<f64> {
        self.tree.text_measurer.baseline(font_size, font)
    }

    pub fn dpi_scale(&self) -> f64 {
        self.tree.dpi_scale
    }
}

/// Clip applied to a widget's children during painting and hit-testing.
///
/// Mirrors MewUI's `ChildClip`: clipping is opt-in and semantic, never universal.
/// Backends that cannot do rounded clipping fall back to the rectangular bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChildClip {
    /// Clip rectangle in window coordinates.
    pub rect: Rect,
    /// Uniform corner radius in DIPs; `0.0` is a plain rectangular clip.
    pub corner_radius: f64,
}

impl ChildClip {
    /// Plain rectangular clip.
    pub fn rect(rect: Rect) -> Self {
        Self {
            rect,
            corner_radius: 0.0,
        }
    }

    /// Rounded-corner clip (backends may fall back to the rectangle).
    pub fn rounded(rect: Rect, corner_radius: f64) -> Self {
        Self {
            rect,
            corner_radius,
        }
    }

    /// Whether the clip admits a point (hit-testing ignores corner rounding).
    pub fn contains(&self, point: Point) -> bool {
        self.rect.contains(point)
    }
}

/// A node's position: the root it hangs from and the child indices down to it.
struct FocusPlace {
    root: NodeId,
    path: Vec<usize>,
}

/// See [`Widget::text_input_state`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextInputState<'a> {
    /// The whole text being edited.
    pub text: &'a str,
    /// Anchor and caret, in bytes of `text`.
    pub selection: (usize, usize),
}

/// The kind of text a field takes. See [`Widget::text_input_kind`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextInputKind {
    /// Anything, on one line.
    #[default]
    Text,
    /// Not to be shown, suggested or remembered by the keyboard, also while the
    /// field itself shows it.
    Password,
    /// A number that can have a decimal separator and never a minus sign.
    Decimal,
    /// Several lines.
    Multiline,
    /// Several lines of code: no autocorrection and no capital at the start.
    Code,
}

/// Core retained widget trait implemented by panels and controls.
pub trait Widget: 'static {
    /// Refreshes widget-owned text and locale-sensitive state. Called on insertion and on
    /// locale changes, before the next layout, paint, or accessibility update.
    fn localization_changed(&mut self, _localization: &Localization) {}

    /// Initial flags for this widget (e.g. `NodeFlags::FOCUSABLE`).
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::empty()
    }

    /// Optional clip applied to the child at `child_index` during painting and
    /// hit-testing. Per-child because containers like splitters clip each pane to a
    /// different rectangle (MewUI: per-child `GetChildClip`).
    fn child_clip(&self, _bounds: Rect, _child_index: usize) -> Option<ChildClip> {
        None
    }

    /// Whether an outside pointer press is consumed while dismissing this popup.
    fn blocks_outside_press(&self) -> bool {
        true
    }

    /// Whether this widget scrolls its content when given less height than it wants.
    /// A popup rooted at such a widget shrinks when neither side of its anchor has
    /// room; other popups slide over the anchor instead of being cut off.
    fn scrolls_when_short(&self) -> bool {
        false
    }

    /// Test foreground chrome painted over children before descending into them.
    fn hit_test_overlay(&self, _bounds: Rect, _position: Point) -> bool {
        false
    }

    /// Whether this node can itself be the target of hit-testing (children are still
    /// traversed). Diagnostic overlays return `false` so they never intercept input
    /// meant for content beneath them (equivalent to MewUI's `IsHitTestVisible`).
    fn hit_test_visible(&self) -> bool {
        true
    }

    fn debug_name(&self) -> &'static str {
        std::any::type_name::<Self>()
            .rsplit("::")
            .next()
            .unwrap_or("Widget")
    }

    /// Redact sensitive content in recorded commands and pixel captures.
    fn set_sensitive_redaction(&mut self, _enabled: bool) {}

    /// Called when the widget becomes disabled or enabled, by its own view or one that
    /// holds it. Events say so through their flags; this is for a widget that also acts
    /// without one. A wrapper forwards it.
    #[doc(hidden)]
    fn set_disabled(&mut self, _disabled: bool) {}

    /// Sees each key pressed while this widget has the focus, before popups, shortcuts and
    /// the event itself. True if the key ends here. A wrapper forwards it.
    #[doc(hidden)]
    fn preview_key(
        &mut self,
        _key: crate::event::Key,
        _modifiers: crate::event::Modifiers,
    ) -> bool {
        false
    }

    /// Called after Tab or Shift+Tab moved the focus to this widget. A wrapper forwards it.
    #[doc(hidden)]
    fn focused_by_tab(&mut self) {}

    /// Where the control is inside this widget when it is `size` large: its top and
    /// height. Labels, hints and messages around the control are outside it. A row
    /// with `align_controls` lines these up. Default: all of the widget.
    ///
    /// A wrapper answers for what it wraps, from what it learned while measuring.
    fn control_box(&self, size: Size) -> (f64, f64) {
        (0.0, size.height)
    }

    /// Default width policy in a column without explicit alignment.
    fn prefers_fill_width(&self) -> bool {
        false
    }

    /// How much wider the content is than the bounds, after the widget has
    /// shrunk and cut it as far as it can. Above zero it is reported as a layout
    /// overflow, like a child that leaves its parent.
    fn unfit_width(&self) -> f64 {
        0.0
    }

    /// A collapsed control takes no space, including sibling spacing.
    fn is_collapsed(&self) -> bool {
        false
    }

    /// Returns whether child at `index` is visible for painting, hit-testing, and Tab focus.
    fn is_child_visible(&self, _index: usize) -> bool {
        true
    }

    /// Whether the children are covered for now, as under a busy scrim: they are
    /// still painted, and take no keys, focus or accessibility actions.
    fn blocks_children(&self) -> bool {
        false
    }

    /// Whether the widget scrolls with the keys and has something to scroll. It
    /// is then a tab stop as long as nothing inside it can take the focus.
    fn focus_to_scroll(&self) -> bool {
        false
    }

    /// Whether [`Widget::decorate_content`] has something to say.
    #[cfg(feature = "a11y")]
    fn decorates_content(&self) -> bool {
        false
    }

    /// Adds to the node of each focusable descendant, such as a name from a
    /// field around it. `first` is set on the first one.
    #[cfg(feature = "a11y")]
    fn decorate_content(&self, _node: &mut accesskit::Node, _first: bool) {}

    /// Paint a child that [`Widget::is_child_visible`] reports as hidden, such
    /// as content that is closing. It stays out of input, focus and
    /// accessibility.
    fn paints_hidden_child(&self, _index: usize) -> bool {
        false
    }
    /// Draws a child and what is in it this far below where it was laid out,
    /// without moving it for input or accessibility. Only asked for when
    /// [`Widget::paint`] last called [`PaintCx::move_children`], and applied
    /// inside [`Widget::child_clip`].
    /// How opaque the child at `index` is drawn, from 0 to 1, for a widget that
    /// asked for [`PaintCx::move_and_fade_children`].
    #[doc(hidden)]
    fn child_paint_alpha(&self, _index: usize) -> f64 {
        1.0
    }

    /// How far below its place, in DIPs, the child at `index` is drawn. Asked
    /// only after [`PaintCx::move_children`](crate::render::PaintCx::move_children).
    fn child_paint_offset(&self, _index: usize) -> f64 {
        0.0
    }
    /// Re-evaluates any reactive signal dependencies; returns `(changed, deps)`.
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        (false, FxHashSet::default())
    }

    /// Request a direct [Event::PendingChange] with a live event context after
    /// this update pass. Consume the queued change in the event handler.
    fn has_pending_change(&self) -> bool {
        false
    }

    /// Hint indicating whether reactive changes on this widget require relayout or only repaint.
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }

    /// Optional hook for structural dynamic widgets (`dyn_view`, `for_each`, etc.) to mount or
    /// unmount child subtrees in `tree` after `update_reactive()` reports a change.
    fn update_dynamic_children(&mut self, _tree: &mut UiTree, _self_id: NodeId) -> bool {
        false
    }

    /// Whether a press at `pos`, on this widget or inside it, leaves the focus on
    /// what has it: true for the scroll bars, splitters, menu bars and tool bars of
    /// the widgets here, which act on the focused view or only move things about.
    ///
    /// Text fields inside still take the focus, and so does anything while nothing
    /// has it. A widget that returns [`Propagation::Stop`] for the press keeps the
    /// focus too without this, unless something focusable was under the pointer.
    /// Default: false.
    fn keeps_focus_on_press(&self, _pos: Point, _bounds: Rect) -> bool {
        false
    }

    /// Whether a press on this widget focuses it even next to a widget that
    /// [keeps the focus](Self::keeps_focus_on_press): true for one that is no use
    /// without the keyboard, such as a select in a tool bar. Text fields, which
    /// report an [`ime_cursor_area`](Self::ime_cursor_area), need not. Default: false.
    fn wants_focus_on_press(&self) -> bool {
        false
    }

    /// Optional OS cursor requested when this widget is hovered.
    fn cursor(&self) -> Option<CursorType> {
        None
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

    /// Conservative ink extent in logical coordinates, including focus outlines.
    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(4., 4.)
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

    /// Whether a finger drag that starts at `pos` and first moves by (`dx`, `dy`) belongs to
    /// this widget (slider, splitter, scrollbar thumb) instead of scrolling the content
    /// around it. A claimed drag arrives as ordinary pointer down / move / up events.
    fn claims_touch_drag(&self, _pos: Point, _dx: f64, _dy: f64, _bounds: Rect) -> bool {
        false
    }

    /// Optional accessibility node describing this widget to OS UI Automation (UIA / VoiceOver / AT-SPI).
    #[cfg(feature = "a11y")]
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<accesskit::Node> {
        None
    }

    /// The role of a widget without semantics of its own once the app names it with
    /// `accessible_label`, for example an image for an icon. `None` makes it a group.
    #[cfg(feature = "a11y")]
    fn named_role(&self) -> Option<accesskit::Role> {
        None
    }

    /// Adjust scrolling to bring a descendant in logical window coordinates into view.
    fn scroll_to_rect(&mut self, _viewport: Rect, _target: Rect) -> bool {
        false
    }

    /// Resolve offscreen virtual items only on explicit request.
    #[cfg(feature = "a11y")]
    fn find_virtual_items(&self, _role: accesskit::Role, _name: &str) -> Vec<usize> {
        Vec::new()
    }
    #[cfg(feature = "a11y")]
    fn reveal_virtual_item(&mut self, _index: usize) {}

    /// Decorative descendants are folded into this control's accessible name.
    fn semantic_leaf(&self) -> bool {
        false
    }

    /// Logical items painted by this widget without allocating a retained child per row.
    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _bounds: Rect) -> Vec<SemanticChild> {
        Vec::new()
    }

    /// The key of the [semantic child](Self::semantic_children) that a real
    /// child belongs to, such as the grid cell around a mounted view. The
    /// child's semantics are nested under it.
    #[cfg(feature = "a11y")]
    fn semantic_parent(&self, _child: NodeId) -> Option<String> {
        None
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(&mut self, _cx: &mut Cx<'_>, _key: &str, _action: accesskit::Action) {}

    /// One of the custom actions that a [semantic child](Self::semantic_children)
    /// offers, by its id.
    #[cfg(feature = "a11y")]
    fn on_child_custom_action(&mut self, _cx: &mut Cx<'_>, _key: &str, _id: i32) {}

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

    /// Where the caret of a focused text widget is, so an IME can place its candidate window.
    fn ime_cursor_area(&self, _bounds: Rect) -> Option<Rect> {
        None
    }

    /// What the focused field takes, so that an on-screen keyboard can suit it. Only
    /// asked while [`ime_cursor_area`](Self::ime_cursor_area) answers.
    fn text_input_kind(&self) -> TextInputKind {
        TextInputKind::Text
    }

    /// The text of the focused field and its selection, so that an on-screen keyboard
    /// can correct, suggest and delete in it. Answering it means handling
    /// [`Event::ReplaceText`]. `None`, the default, leaves the keyboard only typing
    /// and deleting, which is right for passwords and read-only text.
    fn text_input_state(&self) -> Option<TextInputState<'_>> {
        None
    }

    /// What a finger can do in this widget besides pressing and panning.
    fn touch_info(&self, _bounds: Rect) -> TouchInfo {
        TouchInfo::default()
    }

    /// Advances any widget-local animations to `now`.
    /// Returns `(visual_changed, still_active)`.
    fn tick(&mut self, _now: web_time::Duration) -> (bool, bool) {
        (false, false)
    }

    /// Focus moved to something that is neither this widget, one of its
    /// descendants, nor in a popup opened by any of them. Unlike
    /// [`Event::FocusLost`], it does not come while the widget's own popup or
    /// inner button has the focus, and it does come when focus later leaves
    /// from there.
    fn focus_left(&mut self, _cx: &mut Cx<'_>) {}
}

/// Builder trait for constructing UI trees with fluent Rust code.
///
/// A view owns what it needs: it cannot borrow from the function that makes it.
pub trait View: 'static {
    fn build(self, tree: &mut UiTree) -> NodeId;

    /// The form in which containers hold their children.
    #[doc(hidden)]
    fn into_child(self) -> AnyView
    where
        Self: Sized,
    {
        AnyView::new(self)
    }
}

/// Builds a view with reactive state released when its mounted subtree is removed.
pub fn scoped_view<V: View>(build: impl FnOnce(&mut ReactiveScope) -> V + 'static) -> impl View {
    struct ScopedView<F>(F);
    impl<V: View, F: FnOnce(&mut ReactiveScope) -> V + 'static> View for ScopedView<F> {
        fn build(self, tree: &mut UiTree) -> NodeId {
            let mut scope = ReactiveScope::new();
            let id = tree.mount(|tree| (self.0)(&mut scope).build(tree));
            tree.attach_reactive_scope(id, scope);
            id
        }
    }
    ScopedView(build)
}

/// The children of a container: a tuple of views, or a `Vec` of one kind.
///
/// A container holds them as [`AnyView`]s, so that its type, and the code made for
/// it, is the same whatever its children are.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a list of views",
    label = "expected several views in a tuple, or a `Vec` of one kind",
    note = "put a single view in a tuple of one, `(view,)`, with the comma",
    note = "`form!`, `row!` and `col!` take views one after another; give them to the macro, not to each other"
)]
pub trait ViewTuple: 'static {
    fn into_children(self) -> Vec<AnyView>;
}

/// Builds the children of a container, in order.
pub fn build_children(children: Vec<AnyView>, tree: &mut UiTree) -> SmallVec<[NodeId; 8]> {
    let mut ids = SmallVec::new();
    for child in children {
        ids.push(child.build(tree));
    }
    ids
}

/// Pre-allocated list of type-erased child views, returned by container macros.
#[doc(hidden)]
pub struct ViewList(pub Vec<AnyView>);

impl ViewTuple for ViewList {
    fn into_children(self) -> Vec<AnyView> {
        self.0
    }
}

/// Allocates a child list of `capacity`, kept out of line so container macros
/// do not inline `Vec::with_capacity` and per-element array unwind states.
#[doc(hidden)]
#[inline(never)]
pub fn new_children(capacity: usize) -> Vec<AnyView> {
    Vec::with_capacity(capacity)
}

/// Appends one type-erased child view out of line.
#[doc(hidden)]
#[inline(never)]
pub fn push_child(children: &mut Vec<AnyView>, child: AnyView) {
    children.push(child);
}

impl<V: View> ViewTuple for Vec<V> {
    fn into_children(self) -> Vec<AnyView> {
        self.into_iter().map(View::into_child).collect()
    }
}

macro_rules! impl_view_tuple {
    ($($idx:tt : $T:ident),+) => {
        impl<$($T: View),+> ViewTuple for ($($T,)+) {
            fn into_children(self) -> Vec<AnyView> {
                const LEN: usize = [$($idx),+].len();
                let mut children = new_children(LEN);
                $(push_child(&mut children, self.$idx.into_child());)+
                children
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReactivePhase {
    Props,
    Widget,
    Paint,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SignalSubscriber {
    node: NodeId,
    phase: ReactivePhase,
}

struct Node {
    identity: Option<std::rc::Rc<()>>,
    widget: Option<Box<dyn Widget>>,
    parent: Option<NodeId>,
    children: SmallVec<[NodeId; 8]>,
    bounds: Rect,
    prev_bounds: Rect,
    last_constraints: Option<BoxConstraints>,
    last_measured: Size,
    flags: NodeFlags,
    local_disabled: bool,
    props: NodeProps,
    dependencies: [FxHashSet<SignalId>; 3],
    /// Per-node retained draw commands (regenerated only when `NEEDS_PAINT` is set).
    cached_paint: RenderList,
    cached_overlay: RenderList,
    /// Set by the last paint of a widget that draws its children elsewhere.
    move_children: Option<crate::render::MoveChild>,
    // Ink emitted by the last paint, including unclipped descendants.
    subtree_ink: Option<Rect>,
    scopes: Vec<ReactiveScope>,
    #[cfg(all(feature = "inspect", debug_assertions))]
    source: Option<&'static std::panic::Location<'static>>,
}

/// The size of text the user wants, and how to get it: only a host that asks for it
/// links that.
type ScaleText = (fn(Theme, f32) -> Theme, f32);

/// [`UiTree::mark_layout_dirty`], as handed over by what needs it.
type Relayout = fn(&mut UiTree, NodeId);

/// What brings scopes and popups up to date, and the nodes of `theme_scope_with`.
type Scopes = (fn(&mut UiTree) -> bool, Vec<NodeId>);

/// Reads the title given with [`UiTree::set_window_title`], which alone links
/// the code for it.
type WindowTitle = Box<dyn Fn(&UiTree) -> String>;

/// Arena-backed widget tree that owns all nodes, bounds, focus, overlays, signal subscriptions, and input state.
pub struct UiTree {
    backend_name: Option<&'static str>,
    redact_secrets: bool,
    overflow: Vec<(NodeId, NodeId)>,
    active_animations: Vec<NodeId>,
    /// The tree's time, as of the last tick.
    now: web_time::Duration,
    reduced_motion: bool,
    /// Painted in the middle of a transition, so to be painted again.
    /// Painted nodes that asked for another frame, and how soon.
    moving: Vec<(NodeId, web_time::Duration)>,
    /// Laid out in the middle of one, so to be laid out again.
    // Each with the way to do it, so that a program in which nothing sizes
    // itself over time does not carry it.
    moving_layout: Vec<(NodeId, Relayout)>,
    nodes: SlotMap<NodeId, Node>,
    root: Option<NodeId>,
    overlays: Vec<Overlay>,
    /// See [`keep_above_popups`](Self::keep_above_popups).
    raised: SmallVec<[NodeId; 1]>,
    external_popups: bool,
    /// Set by the first popup asked for.
    popups: Option<&'static PopupLayer>,
    external_popup_requests: Vec<ExternalPopupRequest>,
    /// Popups waiting for their owner to join the tree.
    queued_popups: Vec<PopupRequest>,
    /// A key press is being routed, so focus moved now is keyboard focus.
    in_key_event: bool,
    viewport: Size,
    /// The app's own theme mode, while the inspector shows another.
    #[cfg(feature = "inspect")]
    own_mode: Option<(Option<ReactiveProp<ThemeMode>>, Option<bool>)>,
    /// See [`UiTree::event_used`].
    event_used: bool,
    signal_subs: crate::map::Map<SignalId, SmallVec<[SignalSubscriber; 4]>>,
    hovered: Option<NodeId>,
    tooltips: tooltip::TooltipDriver,
    /// Set once something asks for a native view.
    native: Option<Box<dyn native::Natives>>,
    /// The last Tab went backwards.
    tab_back: bool,
    pressed: Option<NodeId>,
    /// The last button pressed, until it is released.
    press: Option<press::Press>,
    /// The press before, and the click it counted as.
    last_click: Option<(NodeId, Option<NodeId>, u8)>,
    /// Where the pointer was last seen.
    pointer: Point,
    /// The last [`Event::PointerMove`] was where the pointer already was.
    pointer_rested: bool,
    /// A press that may become a drag, or a drag under way.
    drag: Option<Box<dyn drag::Gesture>>,
    /// What the widget just asked about a drag answered.
    drop_allowed: Option<crate::event::DragDropEffects>,
    keep_pointer: bool,
    autoscroll: Option<autoscroll::Autoscroll>,
    /// Whether what is being measured shares its line, see
    /// [`TreeLayoutCx::measure_in_line`].
    in_line: bool,
    /// See [`TreeLayoutCx::measure_squeezed`].
    squeeze: Option<Squeeze>,
    /// Where a finger rests and since when its long press is due.
    long_press: Option<(Point, Option<web_time::Duration>)>,
    /// The node files hovering over the window would go to.
    file_target: Option<NodeId>,
    /// Set once something asks for drag and drop.
    dnd: Option<&'static drag::Driver>,
    file_drop: Option<&'static drag::FileDriver>,
    #[cfg(not(target_arch = "wasm32"))]
    /// A `drag::Files`, whose type only the driver knows: the tree of every program
    /// would carry the code to drop one.
    files: Option<Box<dyn std::any::Any>>,
    drop_ink: Option<Rect>,
    finger: finger::Finger,
    /// What screen readers were last told to say, and how many times they were told.
    #[cfg(feature = "a11y")]
    announcement: Option<(u32, String)>,
    focused: Option<NodeId>,
    /// Focused, and to be scrolled into view by the next layout.
    reveal_focus: Option<NodeId>,
    /// The focused node and everything that owns it, as of the last focus move.
    focus_chain: SmallVec<[NodeId; 16]>,
    /// Stack of `(scope_root, previous_focus)` for modal/toolbar focus scopes.
    focus_scopes: Vec<(NodeId, Option<NodeId>)>,
    /// Where the focused node is, so that the place is known once it is gone.
    focus_place: Option<FocusPlace>,
    /// Set while nothing has the focus because what had it is gone, or a press
    /// landed on nothing that takes it: Tab goes on from here.
    focus_start: Option<FocusPlace>,
    /// Set by every request to move the focus, to see whether a press made one.
    focus_asked: bool,
    /// How often focus has been moved, or asked by a widget to move. A move that
    /// finds it changed after its `FocusLost` leaves the focus where it is.
    focus_moves: u32,
    /// What had the focus before it was covered, to give it back.
    covered_focus: Option<(NodeId, bool)>,
    /// Optional keyboard shortcut map + command router wired into `dispatch_event`.
    action_bindings: Vec<(NodeId, crate::command::UiAction)>,
    /// Set by [`on_forward`](UiTree::on_forward), so that only a router links it.
    history_keys: Option<fn(&mut UiTree, bool) -> bool>,
    input_map: crate::command::InputMap,
    command_router: crate::command::CommandRouter,
    dpi_scale: f64,
    theme: Theme,
    theme_source: Option<ReactiveProp<Theme>>,
    /// What `theme_source` is made from: see `compose_theme`.
    theme_base: ThemeSource,
    theme_mode: Option<ReactiveProp<ThemeMode>>,
    /// How large the user wants text, see `set_text_scale`.
    text_scale: Option<ScaleText>,
    /// What `theme_source` last gave.
    source_theme: Theme,
    /// `None` until a `theme_scope` of either kind is mounted, so that other
    /// applications link nothing.
    scopes: Option<Scopes>,
    /// The system's appearance, `None` where the host was not told, and the
    /// scope that owns it. Secondary trees share the signal.
    system_dark: RwSignal<Option<bool>>,
    system_scope: Option<std::rc::Rc<ReactiveScope>>,
    /// Whether this tree's window is out of sight. Each window has its own.
    window_hidden: std::rc::Rc<crate::host::OnDemand<bool>>,
    localization: Option<Localization>,
    /// The same for [`host::localization`](crate::host::localization). Shared with
    /// secondary trees.
    locale: std::rc::Rc<crate::host::OnDemand<Option<Localization>>>,
    localization_signal: Option<ReadSignal<Localization>>,
    last_reactive_epoch: u64,
    frozen_reactive_epoch: Option<u64>,
    second_pass: bool,
    needs_layout: bool,
    needs_paint: bool,
    needs_a11y: bool,
    full_repaint: bool,
    dirty: Damage,
    close_requested: bool,
    window_commands: Vec<WindowCommand>,
    new_window_requests: Vec<NewWindowRequest>,
    text_measurer: Box<dyn TextMeasurer>,
    clipboard: Box<dyn Clipboard>,
    dispatcher: Option<UiDispatcher>,
    today: Option<crate::host::TodaySource>,
    window_title: Option<WindowTitle>,
    timers: Timers,
    diagnostics: crate::diagnostics::FrameDiagnostics,
}

impl Default for UiTree {
    fn default() -> Self {
        Self::new()
    }
}

impl Node {
    /// Whether it takes part in the layout of its parent.
    fn participates(&self) -> bool {
        self.props.cached_visible && self.widget.as_ref().is_none_or(|w| !w.is_collapsed())
    }

    /// Whether it is as wide and as tall as it measured, at a side or the middle of
    /// the slot its parent gives it. One with a size or a maximum goes up to that, and
    /// one that fills the width of a column fills the slot.
    #[inline(never)]
    fn keeps_own_size(&self) -> (bool, bool) {
        let p = &self.props;
        let stretch = crate::style::Alignment::Stretch;
        (
            p.h_align != stretch
                && p.width.is_none()
                && p.max_width.is_none()
                && !self.fills_width(),
            p.v_align != stretch && p.height.is_none() && p.max_height.is_none(),
        )
    }

    /// Whether a column gives it all of its width.
    #[inline(never)]
    fn fills_width(&self) -> bool {
        self.props.width.is_none()
            && self.props.fill_width.unwrap_or_else(|| {
                self.flags.contains(NodeFlags::WRAPS_FILLING)
                    || self.widget.as_ref().is_some_and(|w| w.prefers_fill_width())
            })
    }
}

impl UiTree {
    pub fn new() -> Self {
        Self::new_with_locale(Localization::bundled())
    }

    /// Creates a tree with an explicit locale before any view is built.
    pub fn with_localization(localization: Localization) -> Self {
        Self::new_with_locale(Some(localization))
    }

    /// Creates an empty secondary tree with the same locale or live locale binding
    /// and the same UI dispatcher.
    pub fn new_child_tree(&self) -> Self {
        let mut tree = if let Some(signal) = self.localization_signal {
            Self::with_localization_signal(signal)
        } else {
            Self::new_with_locale(self.localization.clone())
        };
        tree.dispatcher = self.dispatcher.clone();
        tree.reduced_motion = self.reduced_motion;
        tree.today = self.today.clone();
        tree.system_dark = self.system_dark;
        tree.locale = self.locale.clone();
        tree.system_scope = self.system_scope.clone();
        self.finger.share(&mut tree.finger);
        tree
    }

    /// What the window showing this tree is called. A host reads it with
    /// [`window_title`](Self::window_title) after signals change.
    ///
    /// ```
    /// use sagui_core::tree::UiTree;
    /// let mut tree = UiTree::new();
    /// tree.set_window_title("Log");
    /// assert_eq!(tree.window_title().as_deref(), Some("Log"));
    /// ```
    pub fn set_window_title(&mut self, title: impl IntoReactive<String>) {
        let title = title.into_reactive();
        self.window_title = Some(Box::new(move |tree: &UiTree| {
            // A host reads the title before it updates the tree.
            if let Some(signal) = tree.localization_signal {
                tree.share_locale(&signal.get_untracked());
            }
            reactive::untracked(|| title.eval())
        }));
    }

    /// The title given with [`set_window_title`](Self::set_window_title), as it
    /// reads now. `None` if the window was not given one through its tree.
    ///
    /// ```
    /// assert_eq!(sagui_core::tree::UiTree::new().window_title(), None);
    /// ```
    pub fn window_title(&self) -> Option<String> {
        self.window_title.as_ref().map(|read| read(self))
    }

    /// Set by the host before the first view is built, so that
    /// [`ui_dispatcher`](crate::host::ui_dispatcher) works while mounting.
    pub fn set_dispatcher(&mut self, dispatcher: UiDispatcher) {
        self.dispatcher = Some(dispatcher);
    }

    /// Sets where widgets such as calendars read today's date, see
    /// [`today_source`](crate::host::today_source). Set it before the first view
    /// is built.
    pub fn set_today_source(&mut self, today: impl Fn() -> (i32, u8, u8) + 'static) {
        self.today = Some(std::rc::Rc::new(today));
    }

    /// Creates a tree with a live locale before any view is built.
    pub fn with_localization_signal(signal: ReadSignal<Localization>) -> Self {
        let mut tree = Self::with_localization(signal.get_untracked());
        tree.localization_signal = Some(signal);
        tree
    }

    /// Changes this tree's locale in place and replaces any previous binding.
    pub fn set_localization(&mut self, localization: Localization) {
        self.localization_signal = None;
        self.apply_localization(localization);
    }

    /// Binds this tree to a live locale and immediately applies its current value.
    pub fn bind_localization(&mut self, signal: ReadSignal<Localization>) {
        self.localization_signal = Some(signal);
        self.apply_localization(signal.get_untracked());
    }

    /// Tells [`host::localization`](crate::host::localization).
    fn share_locale(&self, localization: &Localization) {
        let same = |known: &Option<Localization>| {
            known
                .as_ref()
                .is_some_and(|known| known.same_catalog(localization))
        };
        if !self.locale.with(same) {
            self.locale.set(Some(localization.clone()));
        }
    }

    fn apply_localization(&mut self, localization: Localization) {
        if self
            .localization
            .as_ref()
            .is_some_and(|current| current.same_catalog(&localization))
        {
            return;
        }
        self.text_measurer
            .set_language_tag(Some(&localization.formats().language_tag));
        for node in self.nodes.values_mut() {
            if let Some(widget) = &mut node.widget {
                widget.localization_changed(&localization);
            }
            node.flags.insert(NodeFlags::NEEDS_LAYOUT);
            node.last_constraints = None;
        }
        self.share_locale(&localization);
        self.localization = Some(localization);
        self.needs_layout = true;
        self.needs_a11y = true;
        self.invalidate_all_paint();
    }

    /// Returns the configured locale.
    ///
    /// # Panics
    ///
    /// If no built-in pack is enabled and no custom locale was supplied.
    pub fn localization(&self) -> &Localization {
        self.localization
            .as_ref()
            .expect("Sagui localization requires a locale feature or an explicit Localization")
    }

    /// BCP 47 language tag for text engines, when a locale is configured.
    pub fn language_tag(&self) -> Option<&str> {
        self.localization
            .as_ref()
            .map(|locale| locale.formats().language_tag.as_str())
    }

    fn new_with_locale(localization: Option<Localization>) -> Self {
        let mut system_scope = ReactiveScope::new();
        let system_dark = system_scope.signal(None);
        let locale = crate::host::OnDemand::new(localization.clone());
        crate::host::offer_locale(&locale);
        Self {
            nodes: SlotMap::with_key(),
            backend_name: None,
            redact_secrets: false,
            overflow: Vec::new(),
            active_animations: Vec::new(),
            now: Default::default(),
            reduced_motion: false,
            moving: Vec::new(),
            moving_layout: Vec::new(),
            root: None,
            overlays: Vec::new(),
            raised: SmallVec::new(),
            external_popups: false,
            popups: None,
            external_popup_requests: Vec::new(),
            queued_popups: Vec::new(),
            in_key_event: false,
            viewport: Size::ZERO,
            #[cfg(feature = "inspect")]
            own_mode: None,
            event_used: false,
            signal_subs: crate::map::Map::default(),
            hovered: None,
            tooltips: Default::default(),
            native: None,
            tab_back: false,
            pressed: None,
            press: None,
            last_click: None,
            pointer: Point::ORIGIN,
            pointer_rested: false,
            drag: None,
            drop_allowed: None,
            keep_pointer: false,
            autoscroll: None,
            in_line: false,
            squeeze: None,
            long_press: None,
            file_target: None,
            dnd: None,
            file_drop: None,
            #[cfg(not(target_arch = "wasm32"))]
            files: None,
            drop_ink: None,
            finger: Default::default(),
            #[cfg(feature = "a11y")]
            announcement: None,
            focused: None,
            reveal_focus: None,
            focus_chain: SmallVec::new(),
            focus_scopes: Vec::new(),
            focus_place: None,
            focus_start: None,
            focus_asked: false,
            focus_moves: 0,
            covered_focus: None,
            action_bindings: Vec::new(),
            history_keys: None,
            input_map: crate::command::InputMap::new(),
            command_router: crate::command::CommandRouter::new(),
            dpi_scale: 1.0,
            theme: Theme::sagui(),
            theme_source: None,
            theme_base: ThemeSource::Fixed(Theme::sagui()),
            theme_mode: None,
            text_scale: None,
            source_theme: Theme::sagui(),
            scopes: None,
            window_hidden: crate::host::OnDemand::new(false),
            system_dark,
            system_scope: Some(std::rc::Rc::new(system_scope)),
            localization,
            locale,
            localization_signal: None,
            last_reactive_epoch: reactive::current_epoch(),
            frozen_reactive_epoch: None,
            second_pass: false,
            needs_layout: true,
            needs_paint: true,
            needs_a11y: true,
            full_repaint: true,
            dirty: Damage::default(),
            close_requested: false,
            window_commands: Vec::new(),
            new_window_requests: Vec::new(),
            text_measurer: Box::new(ApproximateTextMeasurer),
            clipboard: Box::new(MemoryClipboard::new()),
            dispatcher: None,
            today: None,
            window_title: None,
            timers: Timers::default(),
            diagnostics: crate::diagnostics::FrameDiagnostics::new(),
        }
    }

    pub fn theme(&self) -> Theme {
        self.theme
    }

    /// Shows `theme`. A signal bound with `bind_theme` puts its own back on the
    /// next update, and a fixed theme or pair on its next change, such as the
    /// system switching between light and dark.
    #[inline(never)]
    pub fn set_theme(&mut self, theme: Theme) {
        if self.theme != theme {
            self.theme = theme;
            self.invalidate_all_layout();
            self.invalidate_all_paint();
        }
    }

    /// Binds the tree's active `Theme` to a signal, memo or closure.
    pub fn bind_theme(&mut self, source: impl IntoReactive<Theme>) {
        let source = source.into_reactive();
        self.theme_base = ThemeSource::Live(source.clone());
        if self.theme_mode.is_some() {
            self.compose_theme();
        } else {
            self.apply_theme_source(source);
        }
    }

    /// Takes what [`App::theme`](crate::app::App::theme) takes. A theme that did
    /// not choose light or dark, and a pair, follow
    /// [`set_system_dark`](Self::set_system_dark) from then on.
    pub fn set_theme_source(&mut self, source: ThemeSource) {
        self.theme_base = source;
        self.compose_theme();
    }

    /// Forces light or dark, or follows the system, as a value or a signal. See
    /// [`App::theme_mode`](crate::app::App::theme_mode).
    pub fn set_theme_mode(&mut self, mode: impl IntoReactive<ThemeMode>) {
        self.theme_mode = Some(mode.into_reactive());
        self.compose_theme();
    }

    /// Tells the tree what the system looks like. Hosts call it at start and on
    /// every change; `None` means the system does not say. Views read it through
    /// [`system_dark`](crate::host::system_dark).
    pub fn set_system_dark(&mut self, dark: Option<bool>) {
        self.system_dark.set_if_changed(dark);
        // At once, for a host that draws right after.
        self.follow_theme_source();
    }

    /// Tells the tree that nothing of its window can be seen, or that it can
    /// again. Hosts call it; views read it through
    /// [`window_hidden`](crate::host::window_hidden).
    pub fn set_window_hidden(&mut self, hidden: bool) {
        if self.window_hidden.with(|was| *was != hidden) {
            // What moved while nobody looked is drawn again with all the rest.
            if !hidden {
                self.invalidate_all_paint();
            }
            self.window_hidden.set(hidden);
        }
    }

    /// Whether a change of the system's appearance changes the theme, which is
    /// when a window leaves its title bar to the system.
    pub fn follows_system_theme(&self) -> bool {
        let mode = self.theme_mode.as_ref().map(ReactiveProp::eval);
        mode.unwrap_or_default() == ThemeMode::System
            && match &self.theme_base {
                ThemeSource::Fixed(theme) => !theme.pinned(),
                ThemeSource::Pair(..) => true,
                ThemeSource::Live(source) => mode.is_some() && !source.eval().pinned(),
            }
    }

    fn follow_theme_source(&mut self) {
        if let Some(source) = &self.theme_source {
            let next = source.eval();
            // A live theme owns the tree. A fixed one is applied when it
            // changes, so that `set_theme` holds until then.
            let owns = matches!(self.theme_base, ThemeSource::Live(_));
            let changed = next != std::mem::replace(&mut self.source_theme, next);
            if (owns || changed) && next != self.theme {
                self.theme = next;
                self.invalidate_all_layout();
                self.invalidate_all_paint();
            }
        }
    }

    /// The size of text the user chose in the system, 1 being the usual one. The theme
    /// follows it; a size given to a single view does not.
    pub fn set_text_scale(&mut self, scale: f32) {
        if self.text_scale.map_or(1.0, |(_, scale)| scale) != scale {
            self.text_scale = Some((Theme::scale_text, scale));
            self.compose_theme();
        }
    }

    fn compose_theme(&mut self) {
        let (base, mode, system) = (
            self.theme_base.clone(),
            self.theme_mode.clone(),
            self.system_dark,
        );
        let scale = self.text_scale;
        let compose = move || {
            let chosen = mode.as_ref().map(ReactiveProp::eval);
            let theme = match &base {
                // A live theme owns itself unless a mode was given as well.
                ThemeSource::Live(source) => match chosen {
                    None => source.eval(),
                    Some(chosen) => ThemeSource::Fixed(source.eval()).resolve(chosen, system.get()),
                },
                other => other.resolve(chosen.unwrap_or_default(), system.get()),
            };
            match scale {
                Some((scale_text, factor)) => scale_text(theme, factor),
                None => theme,
            }
        };
        self.apply_theme_source(ReactiveProp::Dynamic(crate::held::Shared::new(
            std::rc::Rc::new(compose),
        )));
    }

    fn apply_theme_source(&mut self, source: ReactiveProp<Theme>) {
        self.invalidate_all_layout();
        self.theme = source.eval();
        self.source_theme = self.theme;
        self.theme_source = Some(source);
        self.invalidate_all_paint();
    }

    /// Marks every node's cached `RenderList` dirty and forces a full-viewport repaint.
    pub fn invalidate_all_paint(&mut self) {
        for (_, node) in self.nodes.iter_mut() {
            node.flags.insert(NodeFlags::NEEDS_PAINT);
        }
        self.full_repaint = true;
        self.dirty = Damage::default();
        self.needs_paint = true;
    }

    fn mark_node_paint_dirty(&mut self, id: NodeId) {
        self.mark_node_area_dirty(id, EVERYWHERE);
    }

    /// Records the node's commands again, and redraws what of `area` it paints.
    fn mark_node_area_dirty(&mut self, id: NodeId, area: Rect) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.flags.insert(NodeFlags::NEEDS_PAINT);
            let rect = node.widget.as_ref().map_or_else(
                || node.bounds.inflate(4., 4.),
                |w| w.paint_bounds(node.bounds),
            );
            let rect = rect.intersect(area);
            if rect.width() > 0.0 && rect.height() > 0.0 {
                self.add_dirty_rect(rect);
            } else if area != EVERYWHERE {
                // A frame without damage is a whole one.
                return;
            }
        }
        self.needs_paint = true;
    }

    fn add_dirty_rect(&mut self, rect: Rect) {
        if self.full_repaint {
            return;
        }
        self.dirty.add(rect);
    }

    /// Inspect damage without consuming it. A presenter acknowledges only successful submissions.
    /// `None` means a whole frame.
    pub fn pending_damage(&self) -> Option<Damage> {
        (!self.full_repaint && !self.dirty.is_empty()).then_some(self.dirty)
    }

    /// Returns the damage of the upcoming frame (`None` means full-frame repaint),
    /// and resets the dirty accumulator.
    pub fn take_dirty_region(&mut self) -> Option<Damage> {
        let damage = self.pending_damage();
        self.full_repaint = false;
        self.dirty = Damage::default();
        damage
    }

    /// Marks `id` and all of its ancestors layout-dirty so incremental layout re-measures the dirty path
    /// while clean sibling subtrees reuse their cached measurement.
    pub fn mark_layout_dirty(&mut self, id: NodeId) {
        let mut cur = Some(id);
        while let Some(nid) = cur {
            if let Some(node) = self.nodes.get_mut(nid) {
                node.flags.insert(NodeFlags::NEEDS_LAYOUT);
                node.last_constraints = None;
                cur = node.parent;
            } else {
                break;
            }
        }
        self.needs_layout = true;
    }

    /// Returns `true` if the accessibility tree needs to be re-published to the OS adapter.
    pub fn needs_a11y(&self) -> bool {
        self.needs_a11y
    }

    pub fn clear_a11y_dirty(&mut self) {
        self.needs_a11y = false;
    }

    fn remove_subtree(&mut self, id: NodeId) {
        self.action_bindings.retain(|(owner, _)| *owner != id);
        self.focus_scopes.retain(|(root, _)| *root != id);
        if self.focused == Some(id) {
            self.drop_focus();
        }
        if self.pressed == Some(id) {
            self.cancel_pointer_capture();
        }
        if self.finger.pan_owner.is_some_and(|(owner, _)| owner == id) {
            self.give_up_pan();
        }
        if self.hovered == Some(id) {
            // The widgets around it are still under the pointer.
            self.hovered = self.nodes.get(id).and_then(|node| node.parent);
            self.dispatch_direct(id, &Event::PointerLeave);
        }
        let Some(node) = self.nodes.remove(id) else {
            return;
        };
        for deps in &node.dependencies {
            for &signal in deps {
                self.remove_signal_subscription(signal, |subscriber| subscriber.node == id);
            }
        }
        if node.bounds.width() > 0.0 && node.bounds.height() > 0.0 {
            self.add_dirty_rect(node.widget.as_ref().map_or_else(
                || node.bounds.inflate(4., 4.),
                |w| w.paint_bounds(node.bounds),
            ));
        }
        if node.prev_bounds.width() > 0.0 && node.prev_bounds.height() > 0.0 {
            self.add_dirty_rect(node.prev_bounds.inflate(4.0, 4.0));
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

    pub fn set_text_measurer(&mut self, mut measurer: impl TextMeasurer + 'static) {
        measurer.set_language_tag(self.language_tag());
        measurer.set_dpi_scale(self.dpi_scale);
        self.text_measurer = Box::new(measurer);
        self.invalidate_all_layout();
        self.invalidate_all_paint();
    }

    pub fn set_dpi_scale(&mut self, dpi_scale: f64) {
        if (self.dpi_scale - dpi_scale).abs() > f64::EPSILON {
            self.dpi_scale = dpi_scale;
            self.text_measurer.set_dpi_scale(dpi_scale);
            self.invalidate_all_layout();
            self.invalidate_all_paint();
        }
    }

    /// Invalidates cached layout measurements across the entire tree (e.g., on DPI or font metric change).
    pub fn invalidate_all_layout(&mut self) {
        for (_, node) in self.nodes.iter_mut() {
            node.flags.insert(NodeFlags::NEEDS_LAYOUT);
            node.last_constraints = None;
        }
        self.needs_layout = true;
    }

    pub fn dpi_scale(&self) -> f64 {
        self.dpi_scale
    }

    /// Build a retained subtree with automatic disposal of local signals and effects.
    pub fn mount(&mut self, build: impl FnOnce(&mut Self) -> NodeId) -> NodeId {
        // A shell: every view would get a copy of the rest.
        let mut build = Some(build);
        self.mount_shared(&mut |tree| build.take().expect("a view is built once")(tree))
    }

    #[inline(never)]
    fn mount_shared(&mut self, build: &mut dyn FnMut(&mut Self) -> NodeId) -> NodeId {
        let _host = crate::host::enter(crate::host::Host {
            dispatcher: self.dispatcher.clone(),
            timers: self.timers.clone(),
            today: self.today.clone(),
            system_dark: Some(self.system_dark),
            locale: self.locale.clone(),
            window_hidden: Some(self.window_hidden.clone()),
        });
        let mut scope = ReactiveScope::new();
        let node = scope.run(|| build(self));
        self.attach_reactive_scope(node, scope);
        node
    }

    /// # Panics
    ///
    /// When `root` is not a mounted node without a parent.
    pub fn set_root(&mut self, root: NodeId) {
        assert!(
            self.nodes
                .get(root)
                .is_some_and(|node| node.parent.is_none()),
            "Sagui root must be a live unattached node"
        );
        if let Some(previous) = self.root.replace(root).filter(|&previous| previous != root) {
            self.remove_subtree(previous);
        }
        self.needs_layout = true;
        self.invalidate_all_paint();
    }

    pub fn root(&self) -> Option<NodeId> {
        self.root
    }

    pub fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    /// Caret rectangle of the focused text widget (see [`Widget::ime_cursor_area`]).
    pub fn ime_cursor_area(&self) -> Option<Rect> {
        let node = self.nodes.get(self.focused?)?;
        node.widget.as_ref()?.ime_cursor_area(node.bounds)
    }

    /// The text and selection of the focused field (see [`Widget::text_input_state`]).
    pub fn text_input_state(&self) -> Option<TextInputState<'_>> {
        self.nodes
            .get(self.focused?)?
            .widget
            .as_ref()?
            .text_input_state()
    }

    /// What the focused text widget takes (see [`Widget::text_input_kind`]),
    /// [`TextInputKind::Text`] when there is none.
    pub fn text_input_kind(&self) -> TextInputKind {
        self.focused
            .and_then(|id| self.nodes.get(id)?.widget.as_ref())
            .map_or(TextInputKind::Text, |widget| widget.text_input_kind())
    }

    pub fn set_redact_secrets(&mut self, enabled: bool) {
        self.redact_secrets = enabled;
        for node in self.nodes.values_mut() {
            if let Some(w) = &mut node.widget {
                w.set_sensitive_redaction(enabled);
            }
        }
        self.invalidate_all_layout();
        self.invalidate_all_paint();
    }

    pub fn insert_widget(
        &mut self,
        widget: impl Widget,
        children: SmallVec<[NodeId; 8]>,
    ) -> NodeId {
        self.insert_boxed(Box::new(widget), children)
    }

    /// [`insert_widget`](Self::insert_widget), once for all types of widget.
    #[inline(never)]
    fn insert_boxed(
        &mut self,
        mut widget: Box<dyn Widget>,
        children: SmallVec<[NodeId; 8]>,
    ) -> NodeId {
        if let Some(localization) = &self.localization {
            widget.localization_changed(localization);
        }
        widget.set_sensitive_redaction(self.redact_secrets);
        let initial_flags = widget.initial_flags();
        let (_changed, deps) = widget.update_reactive();
        let id = self.nodes.insert(Node {
            identity: None,
            widget: Some(widget),
            parent: None,
            children: children.clone(),
            bounds: Rect::ZERO,
            prev_bounds: Rect::ZERO,
            last_constraints: None,
            last_measured: Size::ZERO,
            flags: NodeFlags::NEEDS_LAYOUT | NodeFlags::NEEDS_PAINT | initial_flags,
            local_disabled: initial_flags.contains(NodeFlags::DISABLED),
            props: NodeProps::default(),
            dependencies: Default::default(),
            cached_paint: RenderList::new(),
            cached_overlay: RenderList::new(),
            move_children: None,
            subtree_ink: None,
            scopes: Vec::new(),
            #[cfg(all(feature = "inspect", debug_assertions))]
            source: None,
        });

        for child in children {
            if let Some(node) = self.nodes.get_mut(child) {
                node.parent = Some(id);
            }
        }

        self.refresh_enabled_subtree(id);
        self.replace_signal_dependencies(id, ReactivePhase::Widget, deps);

        // Allow dynamic structural widgets to populate initial children immediately after insertion.
        if let Some(mut w) = self.nodes.get_mut(id).and_then(|n| n.widget.take()) {
            let _ = w.update_dynamic_children(self, id);
            if let Some(node) = self.nodes.get_mut(id) {
                node.widget = Some(w);
            }
        }

        self.needs_layout = true;
        self.needs_paint = true;
        id
    }

    /// Applies universal [`NodeProps`] modifiers to an existing node and subscribes any reactive props.
    pub fn modify_node_props(&mut self, id: NodeId, f: impl FnOnce(&mut NodeProps)) {
        let deps = {
            let Some(node) = self.nodes.get_mut(id) else {
                return;
            };
            f(&mut node.props);
            if let Some(driver) = node.props.drag.as_ref().and_then(|d| d.driver) {
                self.dnd = Some(driver);
            }
            let (_, _, _, deps) = node.props.eval_reactive();
            if let Some(sync) = node.props.bindings.theme_sync() {
                self.scopes.get_or_insert_with(|| (sync, Vec::new()));
            }
            if node.props.enabled_prop.is_some() {
                node.local_disabled = !node.props.cached_enabled;
            }
            node.flags
                .insert(NodeFlags::NEEDS_LAYOUT | NodeFlags::NEEDS_PAINT);
            deps
        };
        self.replace_signal_dependencies(id, ReactivePhase::Props, deps);
        self.refresh_enabled_subtree(id);
        self.reconcile_input_state();
        self.needs_layout = true;
        self.needs_paint = true;
    }

    fn remove_signal_subscription(
        &mut self,
        signal: SignalId,
        remove: impl Fn(&SignalSubscriber) -> bool,
    ) {
        if let Some(subscribers) = self.signal_subs.get_mut(&signal) {
            subscribers.retain(|subscriber| !remove(subscriber));
            if subscribers.is_empty() {
                self.signal_subs.remove(&signal);
            }
        }
    }

    fn replace_signal_dependencies(
        &mut self,
        id: NodeId,
        phase: ReactivePhase,
        next: FxHashSet<SignalId>,
    ) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let previous = std::mem::replace(&mut node.dependencies[phase as usize], next);
        let next = &node.dependencies[phase as usize];
        let subscriber = SignalSubscriber { node: id, phase };
        for &signal in next.difference(&previous) {
            self.signal_subs.or_default(signal).push(subscriber);
        }
        let removed: SmallVec<[_; 4]> = previous.difference(next).copied().collect();
        for signal in removed {
            self.remove_signal_subscription(signal, |entry| *entry == subscriber);
        }
    }

    /// Gives a mounted node ownership of a reactive scope.
    ///
    /// # Panics
    ///
    /// When `id` is not a mounted node.
    pub fn attach_reactive_scope(&mut self, id: NodeId, scope: ReactiveScope) {
        self.nodes
            .get_mut(id)
            .expect("Sagui scope owner must be live")
            .scopes
            .push(scope);
    }

    /// Sets child order, retaining existing children that also appear in the new list.
    ///
    /// New children must be live, unattached nodes. Each child ID may appear once.
    ///
    /// # Panics
    ///
    /// When a child is listed twice, is not a live node, has another parent, is a
    /// root or an overlay, or is `parent` or one of its ancestors.
    pub fn replace_children(&mut self, parent: NodeId, new_children: SmallVec<[NodeId; 8]>) {
        let Some(node) = self.nodes.get(parent) else {
            return;
        };
        if node.children == new_children {
            return;
        }
        let mut retained = FxHashSet::default();
        for &child in &new_children {
            assert!(retained.insert(child), "Sagui child IDs must be unique");
            let child_node = self.nodes.get(child).expect("Sagui child must be live");
            assert!(
                child_node.parent.is_none_or(|owner| owner == parent),
                "Sagui child already belongs to another parent"
            );
            assert!(
                Some(child) != self.root
                    && self.overlays.iter().all(|overlay| overlay.node != child),
                "Sagui roots and overlays cannot become children"
            );
            let mut ancestor = Some(parent);
            while let Some(id) = ancestor {
                assert_ne!(id, child, "Sagui child cannot be its own ancestor");
                ancestor = self.nodes.get(id).and_then(|node| node.parent);
            }
        }
        let old_children = {
            let Some(node) = self.nodes.get_mut(parent) else {
                return;
            };
            std::mem::replace(&mut node.children, new_children.clone())
        };
        for old in old_children {
            if !retained.contains(&old) {
                self.remove_subtree(old);
            }
        }
        for &child in &new_children {
            if let Some(node) = self.nodes.get_mut(child) {
                node.parent = Some(parent);
            }
        }
        self.refresh_enabled_subtree(parent);
        self.mark_node_paint_dirty(parent);
        self.mark_layout_dirty(parent);
        self.needs_paint = true;
        self.needs_a11y = true;
    }

    /// Returns the number of live nodes currently in the arena.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Last fully completed frame's performance snapshot, for tests and host tooling.
    /// DevTools-style widgets read the same snapshot through `PaintCx::diagnostics`.
    pub fn performance_stats(&self) -> &crate::diagnostics::FramePerformanceStats {
        self.diagnostics.published()
    }

    /// Commits host-side phase timings for the frame just presented, publishing one
    /// coherent snapshot. Hosts call this once per presented frame after rendering;
    /// frames without a commit simply never appear in the published statistics.
    pub fn finish_frame(&mut self, host: crate::diagnostics::HostFrameTimings) {
        self.diagnostics.finish_frame(host);
    }

    /// Returns the OS cursor requested by the currently hovered node (or its nearest ancestor).
    pub fn active_cursor(&self) -> CursorType {
        if let Some(drag) = self.drag.as_ref().and_then(|d| d.showing()) {
            return if drag.allowed {
                CursorType::Grabbing
            } else {
                CursorType::NotAllowed
            };
        }
        let mut cur = self.hovered;
        while let Some(id) = cur {
            let Some(node) = self.nodes.get(id) else {
                break;
            };
            if let Some(c) = node.props.cursor {
                return c;
            }
            if let Some(c) = node.widget.as_ref().and_then(|w| w.cursor()) {
                return c;
            }
            cur = node.parent;
        }
        CursorType::Default
    }

    /// Returns the tooltip text attached via `ViewExt::with_tooltip` on the currently hovered node.
    pub fn hovered_tooltip(&self) -> Option<&str> {
        let mut cur = self.hovered;
        while let Some(id) = cur {
            let node = self.nodes.get(id)?;
            if let Some(ref text) = node.props.tooltip_text {
                return Some(text.as_str());
            }
            cur = node.parent;
        }
        None
    }

    /// Returns the bounds and children of a node for diagnostics / DevTools inspection.
    pub fn inspect_node(&self, id: NodeId) -> Option<(Rect, NodeFlags, bool, usize)> {
        self.nodes
            .get(id)
            .map(|n| (n.bounds, n.flags, n.props.cached_visible, n.children.len()))
    }

    /// Returns the child `NodeId`s of `id`.
    pub fn children_of(&self, id: NodeId) -> SmallVec<[NodeId; 8]> {
        self.nodes
            .get(id)
            .map(|n| n.children.clone())
            .unwrap_or_default()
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

    pub fn cancel_close_request(&mut self) {
        self.close_requested = false;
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

    /// Takes focus from a node that can no longer have it. That is not a move
    /// by the user, so its owners are not told it was left until focus next
    /// lands somewhere, which may be back where it came from.
    fn drop_focus(&mut self) {
        let chain = std::mem::take(&mut self.focus_chain);
        let place = self
            .focused
            .and_then(|id| self.place_of(id))
            .or_else(|| self.focus_place.take());
        self.set_focus(None);
        self.focus_chain = chain;
        self.focus_start = place;
    }

    /// The root `id` hangs from and the way down to it. `None` once any link on
    /// the way is cut.
    fn place_of(&self, mut id: NodeId) -> Option<FocusPlace> {
        let mut path = Vec::new();
        while let Some(parent) = self.nodes.get(id)?.parent {
            let children = &self.nodes.get(parent)?.children;
            path.push(children.iter().position(|&child| child == id)?);
            id = parent;
        }
        path.reverse();
        Some(FocusPlace { root: id, path })
    }

    /// Whether an ancestor covers `id`, see [`Widget::blocks_children`].
    fn is_covered(&self, mut id: NodeId) -> bool {
        while let Some(parent) = self.nodes.get(id).and_then(|n| n.parent) {
            let widget = self.nodes.get(parent).and_then(|n| n.widget.as_ref());
            if widget.is_some_and(|w| w.blocks_children()) {
                return true;
            }
            id = parent;
        }
        false
    }

    fn set_focus_inner(&mut self, target: Option<NodeId>, keyboard_visible: bool) {
        self.set_focus_within(target, keyboard_visible, None);
    }

    /// [`set_focus_inner`](Self::set_focus_inner). With no `target`, `within` and its
    /// owners still count as holding the focus, and are not told they were left.
    fn set_focus_within(
        &mut self,
        target: Option<NodeId>,
        keyboard_visible: bool,
        within: Option<NodeId>,
    ) {
        self.focus_asked = true;
        let target = target.filter(|&id| self.takes_focus(id) && self.can_interact(id));
        // Wherever the focus goes, or is sent, the old place no longer counts.
        self.focus_start = None;
        if let Some(id) = target {
            self.focus_place = self.place_of(id);
            self.covered_focus = None;
        }

        if self.focused == target {
            if let Some(id) = target {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.flags.set(NodeFlags::FOCUS_VISIBLE, keyboard_visible);
                }
                self.needs_paint = true;
            }
            return;
        }

        // Taken before any handler runs, which may move focus again.
        let chain = target
            .or(within)
            .map_or_else(SmallVec::new, |id| self.owners(id));
        let mut left = std::mem::replace(&mut self.focus_chain, chain);
        left.retain(|id| !self.focus_chain.contains(id));

        self.focus_moves = self.focus_moves.wrapping_add(1);
        let this_move = self.focus_moves;
        let prev = self.focused.take();
        if let Some(old) = prev {
            if let Some(node) = self.nodes.get_mut(old) {
                node.flags
                    .remove(NodeFlags::FOCUSED | NodeFlags::FOCUS_VISIBLE);
            }
            self.mark_node_paint_dirty(old);
            self.dispatch_direct(old, &Event::FocusLost);
        }
        if self.focus_moves != this_move {
            // The handler sent focus elsewhere, and that is where it is.
            for id in left {
                if !self.focus_chain.contains(&id) {
                    self.dispatch_focus_left(id);
                }
            }
            return;
        }

        self.focused = target;
        // A control reached without the pointer may be scrolled out of sight.
        self.reveal_focus = target.filter(|_| keyboard_visible);
        if let Some(new) = target {
            if let Some(node) = self.nodes.get_mut(new) {
                node.flags.insert(NodeFlags::FOCUSED);
                node.flags.set(NodeFlags::FOCUS_VISIBLE, keyboard_visible);
            }
            self.mark_node_paint_dirty(new);
            self.dispatch_direct(new, &Event::FocusGained);
        }
        for id in left {
            self.dispatch_focus_left(id);
        }
        self.tooltip_focus(target.filter(|&id| self.focused == Some(id) && keyboard_visible));
        self.needs_paint = true;
    }

    /// How many [`owners`](Self::owners) `id` has, counted without listing them.
    fn depth(&self, id: NodeId) -> usize {
        let mut depth = 0;
        let mut next = Some(id);
        // A widget inside its own popup would go round for ever.
        while let Some(node) = next.and_then(|id| self.nodes.get(id))
            && depth <= self.nodes.len()
        {
            depth += 1;
            let here = next;
            next = node.parent.or_else(|| {
                let popup = self.overlays.iter().find(|o| Some(o.node) == here)?;
                popup.owner
            });
        }
        depth
    }

    /// `id`, its ancestors and, past the root of a popup, the widget that
    /// opened the popup and its ancestors in turn.
    fn owners(&self, id: NodeId) -> SmallVec<[NodeId; 16]> {
        let mut chain = SmallVec::new();
        let mut next = Some(id);
        while let Some(id) = next {
            // An owner inside its own popup would go round for ever.
            if chain.contains(&id) {
                break;
            }
            let Some(node) = self.nodes.get(id) else {
                break;
            };
            chain.push(id);
            next = node.parent.or_else(|| {
                let popup = self.overlays.iter().find(|o| o.node == id)?;
                popup.owner
            });
        }
        chain
    }

    /// Shortcuts remain registered only as long as the owner is mounted.
    pub fn bind_action(&mut self, owner: NodeId, action: crate::command::UiAction) {
        self.action_bindings.push((owner, action));
    }
    /// The application's own low-level map of keys to commands, read before the
    /// focused widget. It also works while a dialog is open: disable a command that
    /// should not run then.
    pub fn input_map_mut(&mut self) -> &mut crate::command::InputMap {
        &mut self.input_map
    }

    pub fn command_router_mut(&mut self) -> &mut crate::command::CommandRouter {
        &mut self.command_router
    }

    fn refresh_enabled_subtree(&mut self, id: NodeId) {
        let ancestor_disabled = self
            .nodes
            .get(id)
            .and_then(|node| node.parent)
            .and_then(|parent| self.nodes.get(parent))
            .is_some_and(|parent| parent.flags.contains(NodeFlags::DISABLED));
        self.update_effective_enabled(id, ancestor_disabled);
    }

    fn update_effective_enabled(&mut self, id: NodeId, ancestor_disabled: bool) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let disabled = ancestor_disabled || node.local_disabled;
        let changed = node.flags.contains(NodeFlags::DISABLED) != disabled;
        // An enabled node that stays so has nothing to tell the nodes below it: each
        // was brought up to date when it was made or changed. A page would otherwise
        // walk all it has so far for each container it adds.
        if !changed && !disabled {
            return;
        }
        node.flags.set(NodeFlags::DISABLED, disabled);
        let children = node.children.clone();
        if changed && let Some(widget) = &mut node.widget {
            widget.set_disabled(disabled);
        }
        if changed {
            self.mark_node_paint_dirty(id);
        }
        for child in children {
            self.update_effective_enabled(child, disabled);
        }
    }

    /// Has screen readers say `text`. See [`Cx::announce`].
    pub fn announce(&mut self, text: impl Into<String>) {
        #[cfg(feature = "a11y")]
        {
            let count = self.announcement.as_ref().map_or(0, |(n, _)| *n);
            self.announcement = Some((count.wrapping_add(1), text.into()));
            self.needs_a11y = true;
            self.needs_paint = true;
        }
        #[cfg(not(feature = "a11y"))]
        let _ = text;
    }

    fn cancel_pointer_capture(&mut self) {
        self.press = None;
        if let Some(id) = self.pressed.take() {
            if let Some(node) = self.nodes.get_mut(id) {
                node.flags.remove(NodeFlags::PRESSED);
            }
            self.mark_node_paint_dirty(id);
            // Like the press itself, the cancel bubbles: an ancestor may own the drag.
            // The captured node hears about it even if it can no longer interact.
            if self.dispatch_direct(id, &Event::PointerCancel) == Propagation::Continue
                && let Some(parent) = self.nodes.get(id).and_then(|n| n.parent)
            {
                self.bubble_event(parent, &Event::PointerCancel);
            }
        }
    }

    fn reconcile_input_state(&mut self) {
        if self.pressed.is_some_and(|id| !self.can_interact(id)) {
            self.cancel_pointer_capture();
        }
        if self
            .finger
            .pan_owner
            .is_some_and(|(id, _)| !self.can_interact(id))
        {
            self.give_up_pan();
        }
        let mut hovered = self.hovered;
        while let Some(id) = hovered.filter(|&id| !self.can_interact(id)) {
            hovered = self.nodes.get(id).and_then(|node| node.parent);
        }
        if hovered != self.hovered {
            self.set_hovered(hovered);
        }
        if let Some(id) = self.focused.filter(|&id| !self.can_interact(id)) {
            let covered = self
                .is_covered(id)
                .then(|| (id, self.nodes[id].flags.contains(NodeFlags::FOCUS_VISIBLE)));
            self.drop_focus();
            self.covered_focus = covered;
        } else if let Some((id, visible)) = self.covered_focus
            && !self.is_covered(id)
        {
            self.covered_focus = None;
            if self.focused.is_none() && self.can_interact(id) {
                self.set_focus_inner(Some(id), visible);
                // Given back, not moved: the view stays where the user left it.
                self.reveal_focus = None;
            }
        }
        if let Some(layer) = self.popups {
            (layer.close_orphaned)(self);
        }
        self.check_tooltip();
    }

    /// Keeps the `theme_scope_with` of `id` told of the theme around it.
    pub(crate) fn follow_outer_theme(&mut self, id: NodeId) {
        if let Some((_, derived)) = &mut self.scopes {
            derived.push(id);
        }
    }

    /// The theme of the nearest scope that `id` is in.
    fn scope_of(&self, id: NodeId) -> Option<&Theme> {
        let mut at = Some(id);
        while let Some(node) = at.and_then(|id| self.nodes.get(id)) {
            if let Some(theme) = &node.props.scoped_theme {
                return Some(theme);
            }
            at = node.parent;
        }
        None
    }

    /// Gives each popup that belongs to a widget the theme of its scope, and each
    /// `theme_scope_with` the theme around it. Whether something was written, and
    /// another round is due before anything is laid out.
    pub(crate) fn sync_scopes(&mut self) -> bool {
        let Some((sync, mut derived)) = self.scopes.take() else {
            return false;
        };
        let mut told = false;
        // Owners come before what they open, so one pass reaches every submenu.
        for index in 0..self.overlays.len() {
            let Some((root, from)) = self.overlays[index].looks_like() else {
                continue;
            };
            // A scope of its own wins, and a popup whose owner went keeps what it had.
            if self.nodes[root].props.bindings.has_theme() || !self.nodes.contains_key(from) {
                continue;
            }
            let theme = self.scope_of(from);
            if theme != self.nodes[root].props.scoped_theme.as_deref() {
                let theme = theme.map(|theme| Box::new(*theme));
                self.nodes[root].props.scoped_theme = theme;
                self.invalidate_all_layout();
                self.invalidate_all_paint();
                told = true;
            }
        }
        derived.retain(|&id| {
            let Some(node) = self.nodes.get(id) else {
                return false;
            };
            let Some(signal) = node.props.bindings.outer_theme() else {
                return false;
            };
            let from = node.parent.or_else(|| {
                let mut popups = self.overlays.iter().filter_map(|o| o.looks_like());
                popups.find(|&(root, _)| root == id).map(|popup| popup.1)
            });
            // With the owner gone, the popup keeps the last theme.
            if from.is_some_and(|from| !self.nodes.contains_key(from)) {
                return true;
            }
            let around = from.and_then(|from| self.scope_of(from));
            told |= signal.set_if_changed(*around.unwrap_or(&self.theme));
            true
        });
        self.scopes = Some((sync, derived));
        told
    }

    /// Re-evaluates any widget whose subscribed signals changed since this tree's last seen epoch.
    ///
    /// # Panics
    ///
    /// When the updates still change things after 100 rounds, as when two of them
    /// write what the other reads.
    pub fn process_reactive_updates(&mut self) {
        for _ in 0..100 {
            self.process_reactive_pass();
            // Popups are only mounted once the signals have settled.
            if self.last_reactive_epoch == reactive::current_epoch()
                && !self.popups.is_some_and(|layer| (layer.flush)(self))
                // Last, when what is around each scope is known.
                && !self.scopes.as_ref().map(|s| s.0).is_some_and(|sync| sync(self))
            {
                return;
            }
        }
        panic!("Sagui tree updates did not stabilize after 100 rounds");
    }

    fn process_reactive_pass(&mut self) {
        // Taken before anything is rebuilt.
        if let Some(place) = self.focused.and_then(|id| self.place_of(id)) {
            self.focus_place = Some(place);
        }
        reactive::flush_effects();

        if let Some(signal) = self.localization_signal {
            self.apply_localization(signal.get_untracked());
        }
        self.follow_theme_source();
        let (epoch, dirty) = reactive::dirty_signals_since(self.last_reactive_epoch);
        self.last_reactive_epoch = epoch;
        if dirty.is_empty() {
            self.reconcile_input_state();
            return;
        }

        // One entry for each subscription, joined by node below. A hash map would
        // hand the nodes out in an order that means nothing.
        let mut affected = Vec::new();
        for signal in dirty {
            if let Some(subscribers) = self.signal_subs.get(&signal) {
                for subscriber in subscribers {
                    let phase = 1u8 << subscriber.phase as usize;
                    affected.push(Reverse((0, subscriber.node, phase)));
                }
            }
        }
        // Ancestors first, the openers of popups counted: what is about to be
        // removed is not asked to read what its going is about. A node does not
        // move to another parent, so the order holds for the whole pass. A popup
        // whose opener is removed during it is closed there and then.
        if affected.len() > 1 {
            for Reverse((depth, id, _)) in &mut affected {
                *depth = self.depth(*id);
            }
        }
        // A heap and not a sort, which would be five times the code.
        let mut affected = BinaryHeap::from(affected);

        let mut notifications = SmallVec::<[NodeId; 4]>::new();
        while let Some(Reverse((_, node_id, mut phases))) = affected.pop() {
            while let Some(&Reverse((_, next, more))) = affected.peek()
                && next == node_id
            {
                phases |= more;
                affected.pop();
            }
            let [props, widget, paint] = [0, 1, 2].map(|phase| phases & (1 << phase) != 0);
            if paint {
                self.mark_node_paint_dirty(node_id);
            }
            if props {
                // 1. Update universal reactive NodeProps (visible, enabled, layout, style).
                let (prop_deps, prop_layout_dirty, theme_changed) = {
                    let Some(node) = self.nodes.get_mut(node_id) else {
                        continue;
                    };
                    let (layout_changed, paint_changed, theme_changed, pdeps) =
                        node.props.eval_reactive();
                    if node.props.enabled_prop.is_some() {
                        node.local_disabled = !node.props.cached_enabled;
                    }
                    if layout_changed {
                        node.flags
                            .insert(NodeFlags::NEEDS_LAYOUT | NodeFlags::NEEDS_PAINT);
                        let rect = node.widget.as_ref().map_or_else(
                            || node.bounds.inflate(4., 4.),
                            |w| w.paint_bounds(node.bounds),
                        );
                        self.needs_layout = true;
                        self.needs_paint = true;
                        self.needs_a11y = true;
                        if rect.width() > 0.0 && rect.height() > 0.0 {
                            self.add_dirty_rect(rect);
                        }
                    } else if paint_changed {
                        node.flags.insert(NodeFlags::NEEDS_PAINT);
                        let rect = node.widget.as_ref().map_or_else(
                            || node.bounds.inflate(4., 4.),
                            |w| w.paint_bounds(node.bounds),
                        );
                        self.needs_paint = true;
                        self.needs_a11y = true;
                        if rect.width() > 0.0 && rect.height() > 0.0 {
                            self.add_dirty_rect(rect);
                        }
                    }
                    (pdeps, layout_changed, theme_changed)
                };
                if theme_changed {
                    self.invalidate_all_layout();
                    self.invalidate_all_paint();
                }
                if prop_layout_dirty {
                    self.mark_layout_dirty(node_id);
                }
                self.replace_signal_dependencies(node_id, ReactivePhase::Props, prop_deps);
                if let Some(node) = self.nodes.get(node_id)
                    && (node.local_disabled || node.flags.contains(NodeFlags::DISABLED))
                {
                    self.refresh_enabled_subtree(node_id);
                }
            }

            if !widget {
                continue;
            }
            // 2. Update widget-local reactive state & dynamic children.
            let Some(mut widget) = self.nodes.get_mut(node_id).and_then(|n| n.widget.take()) else {
                continue;
            };
            let result = catch_unwind(AssertUnwindSafe(|| {
                let (changed, new_deps) = widget.update_reactive();
                let invalidation = widget.reactive_invalidation();
                let dynamic_changed = changed && widget.update_dynamic_children(self, node_id);
                if widget.has_pending_change() {
                    notifications.push(node_id);
                }
                (changed, new_deps, invalidation, dynamic_changed)
            }));
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.widget = Some(widget);
            }
            let (changed, new_deps, invalidation, dynamic_changed) =
                result.unwrap_or_else(|panic| resume_unwind(panic));
            if dynamic_changed {
                self.close_popups_left_behind();
            }
            let mut widget_layout_dirty = false;
            if let Some(node) = self.nodes.get_mut(node_id)
                && (changed || dynamic_changed)
            {
                let needs_layout =
                    dynamic_changed || matches!(invalidation, ReactiveInvalidation::Layout);
                if needs_layout {
                    node.flags
                        .insert(NodeFlags::NEEDS_LAYOUT | NodeFlags::NEEDS_PAINT);
                    self.needs_layout = true;
                    widget_layout_dirty = true;
                } else {
                    node.flags.insert(NodeFlags::NEEDS_PAINT);
                }
                self.needs_paint = true;
                self.needs_a11y = true;
                let rect = node.widget.as_ref().map_or_else(
                    || node.bounds.inflate(4., 4.),
                    |w| w.paint_bounds(node.bounds),
                );
                if rect.width() > 0.0 && rect.height() > 0.0 {
                    self.add_dirty_rect(rect);
                }
            }
            if widget_layout_dirty {
                self.mark_layout_dirty(node_id);
            }
            self.replace_signal_dependencies(node_id, ReactivePhase::Widget, new_deps);
        }
        self.reconcile_input_state();
        // A popup can live in a different window. Execute its queued edit
        // callback here, with this editor's focus, clipboard and commands.
        for id in notifications {
            if self.can_interact(id) {
                self.dispatch_direct(id, &Event::PendingChange);
            }
        }
    }

    pub fn set_backend_name(&mut self, name: &'static str) {
        self.backend_name = Some(name);
    }
    pub fn backend_name(&self) -> Option<&'static str> {
        self.backend_name
    }
    pub fn animation_owners(&self) -> &[NodeId] {
        &self.active_animations
    }

    /// True for the owner itself and any child hit inside composite content.
    pub fn is_descendant_of(&self, mut id: NodeId, ancestor: NodeId) -> bool {
        while id != ancestor {
            if let Some(parent) = self.nodes.get(id).and_then(|n| n.parent) {
                id = parent;
            } else {
                return false;
            }
        }
        true
    }
    pub fn node_path(&self, mut id: NodeId) -> String {
        let mut parts = Vec::new();
        while let Some(node) = self.nodes.get(id) {
            let kind = node
                .widget
                .as_ref()
                .map(|w| w.debug_name())
                .unwrap_or("node");
            let label = node.props.test_id.as_deref().unwrap_or(kind);
            parts.push(format!("{label}({id:?})"));
            let Some(parent) = node.parent else { break };
            id = parent;
        }
        parts.reverse();
        parts.join(" > ")
    }
    pub fn overflow_report(&self) -> String {
        self.overflow.iter().filter_map(|&(parent,child)|{
            let p=self.bounds(parent)?;
            let c=self.bounds(child)?;
            if parent == child {
                let short = self.nodes[child].widget.as_ref().map_or(0., |w| w.unfit_width());
                return Some(format!("{} cannot show its content: it needs {short:.2} DIP more width than {c:?}.",self.node_path(child)));
            }
            let x=(p.x0-c.x0).max(c.x1-p.x1).max(0.);
            let y=(p.y0-c.y0).max(c.y1-p.y1).max(0.);
            Some(format!("{} escapes by {x:.2} horizontal and {y:.2} vertical DIP. Parent {p:?}, child {c:?}. Try a bounded scroll viewport or flex(1).",self.node_path(child)))
        }).collect::<Vec<_>>().join("\n")
    }

    /// Turns transitions off, so that every value jumps to where it is going.
    /// Off by default; the desktop and web hosts follow the system setting.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        if self.reduced_motion != reduced {
            self.reduced_motion = reduced;
            self.invalidate_all_paint();
        }
    }

    /// Whether movement is turned off, as set by [`set_reduced_motion`](Self::set_reduced_motion).
    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    /// Whether the last layout or paint left a transition unfinished. A host
    /// asks after painting, and if so draws another frame.
    pub fn is_animating(&self) -> bool {
        self.painted_wait().is_some()
    }

    /// How soon the next frame is wanted, by what was painted or by a widget
    /// that animates in [`Widget::tick`], or `None` when nothing in view
    /// moves. Zero is as soon as the host draws frames; a slow movement asks
    /// for longer, by
    /// [`PaintCx::repaint_after`](crate::render::PaintCx::repaint_after).
    pub fn next_frame_in(&self) -> Option<web_time::Duration> {
        let ticking = self.active_animations.iter();
        if ticking.copied().any(|id| self.is_in_view(id)) {
            return Some(web_time::Duration::ZERO);
        }
        self.painted_wait()
    }

    fn painted_wait(&self) -> Option<web_time::Duration> {
        let painted = self.moving.iter().copied();
        let layout = self.moving_layout.iter();
        painted
            .chain(layout.map(|&(id, _)| (id, web_time::Duration::ZERO)))
            .filter(|&(id, _)| self.is_in_view(id))
            .map(|(_, wait)| wait)
            .min()
    }

    /// Whether any of what the node paints is inside the window and the clips
    /// around it: something scrolled away needs no frames.
    fn is_in_view(&self, id: NodeId) -> bool {
        let shown = !self.window_hidden.with(|hidden| *hidden);
        let Some(node) = self
            .nodes
            .get(id)
            .filter(|node| shown && node.props.cached_visible)
        else {
            return false;
        };
        let mut area = node
            .widget
            .as_ref()
            .map_or(node.bounds, |widget| widget.paint_bounds(node.bounds));
        let inside = |area: Rect, clip: Rect| {
            area.x0 < clip.x1 && area.x1 > clip.x0 && area.y0 < clip.y1 && area.y1 > clip.y0
        };
        let (mut child, mut above) = (id, node.parent);
        while let Some(id) = above {
            let Some(parent) = self.nodes.get(id) else {
                break;
            };
            let index = parent.children.iter().position(|&c| c == child);
            if let (Some(i), Some(widget)) = (index, &parent.widget)
                && !(widget.is_child_visible(i) || widget.paints_hidden_child(i))
            {
                return false;
            }
            let clip = index
                .and_then(|i| parent.widget.as_ref()?.child_clip(parent.bounds, i))
                .map(|clip| clip.rect)
                .or(parent.props.cached_clip_to_bounds.then_some(parent.bounds));
            if let Some(clip) = clip {
                if !inside(area, clip) {
                    return false;
                }
                area = area.intersect(clip);
            }
            (child, above) = (id, parent.parent);
        }
        inside(area, Rect::from_origin_size(Point::ORIGIN, self.viewport))
    }

    /// Runs [`debounce`](crate::timer::debounce) callbacks that are due at `now`
    /// and returns the next deadline, on the same clock. A host that sleeps must
    /// call this before it does, and again at the returned time.
    pub fn tick_timers(&mut self, now: web_time::Duration) -> Option<web_time::Duration> {
        self.now = now;
        // A view that pending writes are about to remove must not fire.
        if !self.timers.is_idle() && reactive::current_epoch() > self.last_reactive_epoch {
            self.process_reactive_updates();
        }
        let next = self.timers.tick(now);
        self.open_due_tooltip();
        if let Some(native) = self.native.take() {
            native.poll(self);
        }
        let held = self.dnd.filter(|_| self.long_press.is_some());
        match held.and_then(|driver| (driver.long_press)(self, now)) {
            Some(at) => Some(next.map_or(at, |n| n.min(at))),
            None => next,
        }
    }

    /// Advances all widget animations to `now`. Returns `true` if any animation is still active.
    pub fn tick_animations(&mut self, now: web_time::Duration) -> bool {
        self.tick_timers(now);
        // Worker writes may start or hide an animation while the host is asleep.
        if reactive::current_epoch() > self.last_reactive_epoch {
            self.process_reactive_updates();
        }
        let mut ids: SmallVec<[NodeId; 32]> = self
            .root
            .into_iter()
            .chain(self.overlays.iter().map(|o| o.node))
            .collect();
        self.active_animations.clear();
        for (id, wait) in std::mem::take(&mut self.moving) {
            if self.is_in_view(id) {
                self.mark_node_paint_dirty(id);
            } else if self.nodes.contains_key(id) {
                // It stays asleep until a frame shows it again.
                self.moving.push((id, wait));
            }
        }
        for (id, relayout) in std::mem::take(&mut self.moving_layout) {
            relayout(self, id);
        }
        let mut any_active = self.gesture_tick(now);
        any_active |= self.tick_overscroll(now);
        if let Some(held) = self.autoscroll {
            any_active |= (held.run)(self, Some(now));
        }
        while let Some(id) = ids.pop() {
            let (changed, active) = {
                let Some(node) = self.nodes.get_mut(id) else {
                    continue;
                };
                let Some(widget) = node.widget.as_mut() else {
                    continue;
                };
                if !node.props.cached_visible || widget.is_collapsed() {
                    continue;
                }
                ids.extend(
                    node.children
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &c)| widget.is_child_visible(i).then_some(c)),
                );
                widget.tick(now)
            };
            let in_view = (changed || active) && self.is_in_view(id);
            if changed {
                if in_view {
                    self.mark_node_paint_dirty(id);
                } else if let Some(node) = self.nodes.get_mut(id) {
                    node.flags.insert(NodeFlags::NEEDS_PAINT);
                }
            }
            if active {
                // Where it is, this frame's layout has yet to say: see `next_frame_in`.
                self.active_animations.push(id);
                any_active |= in_view;
            }
        }
        any_active
    }
}

impl View for () {
    fn build(self, tree: &mut UiTree) -> NodeId {
        struct Empty;
        impl Widget for Empty {
            fn is_collapsed(&self) -> bool {
                true
            }
            fn hit_test_visible(&self) -> bool {
                false
            }
            fn measure(
                &mut self,
                _: &mut TreeLayoutCx<'_>,
                _: &[NodeId],
                _: BoxConstraints,
            ) -> Size {
                Size::ZERO
            }
            fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
        }
        tree.insert_widget(Empty, SmallVec::new())
    }
}
impl<V: View> View for Option<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        match self {
            Some(child) => child.build(tree),
            None => ().build(tree),
        }
    }
}

/// Accumulate heterogeneous children without a fixed tuple arity.
pub struct Children;
pub struct Append<C, V>(pub C, pub V);
impl ViewTuple for Children {
    fn into_children(self) -> Vec<AnyView> {
        Vec::new()
    }
}
impl<C: ViewTuple, V: View> ViewTuple for Append<C, V> {
    fn into_children(self) -> Vec<AnyView> {
        let mut children = self.0.into_children();
        children.push(self.1.into_child());
        children
    }
}

#[test]
fn a_window_name_is_safe_in_a_file_name() {
    for good in ["log", "tool-window_2"] {
        assert!(is_window_name(good), "{good}");
    }
    for bad in ["", "Log", "a.b", "a/b", "..", "a b", "é"] {
        assert!(!is_window_name(bad), "{bad}");
    }
    assert!(!is_window_name(&"a".repeat(65)));
}
