//! What a finger needs beyond taps and scrolling: handles on selected text, long
//! presses, pinches, the edges of scrolled content, vibration and the Back gesture.

use super::{Cx, PendingAction, UiTree};
use crate::color::Color;
use crate::event::{Event, MouseButton, Propagation};
use crate::geometry::{Point, Rect, RoundedRect, Vec2};
use crate::id::NodeId;
use crate::render::{PaintCx, RenderList};
use crate::style::Theme;
use std::rc::Rc;
use std::time::Duration;

/// A short vibration that confirms what a finger did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Haptic {
    /// Something was picked up or opened by holding.
    LongPress,
    /// One step of many: a value or a selection moved on.
    Tick,
    /// An action was armed or done.
    Confirm,
    /// An action was refused.
    Reject,
}

impl Cx<'_> {
    /// Asks the device to vibrate, where it can and the user allows it.
    pub fn haptic(&mut self, haptic: Haptic) {
        self.pending_actions.push(PendingAction::Haptic(haptic));
    }

    /// In [`Event::PointerPan`]: every further movement of this finger comes to this
    /// widget first, and [`Event::PanEnd`] when it lifts. Nothing flings afterwards.
    pub fn capture_pan(&mut self) {
        self.pending_actions.push(PendingAction::CapturePan);
    }

    /// Whether the event comes from a finger, and not from a mouse or a pen.
    pub fn from_finger(&self) -> bool {
        self.interaction.as_ref().is_some_and(|cx| cx.finger)
    }

    /// In [`Event::PointerPan`]: momentum scrolls on, no finger is down.
    pub fn is_fling(&self) -> bool {
        self.interaction.as_ref().is_some_and(|cx| cx.fling)
    }
}

/// See [`Widget::touch_info`](super::Widget::touch_info).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct TouchInfo {
    /// The caret at the start and at the end of the selection, in window coordinates,
    /// both the same when nothing is selected, and `None` for one scrolled out of view.
    /// Setting it means handling [`Event::MoveSelection`] and [`Event::TextTools`]: a
    /// finger gets handles to change the selection with.
    pub selection: Option<[Option<Rect>; 2]>,
    /// The part of the window whose content this widget scrolls, and whether there is
    /// more than fits, sideways and downwards.
    pub scrolls: Option<(Rect, bool, bool)>,
}

impl TouchInfo {
    pub fn selection(ends: Option<[Option<Rect>; 2]>) -> Self {
        Self {
            selection: ends,
            scrolls: None,
        }
    }

    /// Adds what it scrolls, for a text that does.
    pub fn and_scrolls(mut self, viewport: Rect, sideways: bool, downwards: bool) -> Self {
        self.scrolls = Some((viewport, sideways, downwards));
        self
    }

    pub fn scrolls(viewport: Rect, sideways: bool, downwards: bool) -> Self {
        Self {
            selection: None,
            scrolls: Some((viewport, sideways, downwards)),
        }
    }
}

type BackHandler = Rc<dyn Fn() -> bool>;

/// What the user's Back gesture does while a view is shown.
pub(super) struct Back {
    node: NodeId,
    active: BackHandler,
    run: Rc<dyn Fn()>,
}

/// How far content was pulled past its end, for the host to show.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
#[doc(hidden)]
pub struct Overscroll {
    /// The part of the window that scrolls.
    pub viewport: Rect,
    /// DIPs past the end, positive to the right and down, that is at the start.
    pub x: f64,
    pub y: f64,
}

#[derive(Default)]
pub(super) struct Finger {
    /// The event being dispatched comes from a finger, or from its momentum.
    pub(super) touching: bool,
    pub(super) fling: bool,
    pub(super) pan_owner: Option<NodeId>,
    pub(super) haptic: Option<Haptic>,
    /// The widget that stopped the last bubbling event.
    pub(super) taken_by: Option<NodeId>,
    /// The long press of the finger that is down did something.
    held: bool,
    back: Vec<Back>,
    pinch: Option<&'static crate::touch::Pinch>,
    stretches: bool,
    over: Option<Over>,
    touch: Option<&'static Touch>,
    handles: Option<Handles>,
}

impl Finger {
    /// A window opened from this one has the same screen.
    pub(super) fn share(&self, other: &mut Finger) {
        other.touch = self.touch;
        other.stretches = self.stretches;
    }
}

struct Over {
    pull: Overscroll,
    node: NodeId,
    released: bool,
    last: Duration,
}

struct Handles {
    node: NodeId,
    /// The end being dragged (`true` for the later one), and where the finger holds it.
    held: Option<(bool, Vec2)>,
    /// The bar with Cut and Copy is open.
    tools: bool,
    ink: Option<Rect>,
}

/// Everything a touch screen adds, reached through a pointer that a host with one
/// sets, so that the others do not link it.
struct Touch {
    paint: fn(&mut UiTree, &mut RenderList, &Theme),
    grab: fn(&mut UiTree, Point) -> bool,
    drag: fn(&mut UiTree, Point),
    release: fn(&mut UiTree),
    hide: fn(&mut UiTree),
    tapped: fn(&mut UiTree, Point, bool),
    on_tools: fn(&UiTree, Point) -> bool,
    tool_used: fn(&mut UiTree, Option<Ends>),
    relax: fn(&mut UiTree, f64, f64) -> (f64, f64),
    pull: fn(&mut UiTree, NodeId, f64, f64),
    hit_end: fn(&mut UiTree, NodeId, (f64, f64)),
    tick: fn(&mut UiTree, Duration) -> bool,
}

/// The caret at the start and the end of a selection.
type Ends = [Option<Rect>; 2];

static TOUCH: Touch = Touch {
    paint: UiTree::paint_text_handles,
    grab: UiTree::grab_text_handle_now,
    drag: UiTree::drag_text_handle_now,
    release: UiTree::release_text_handle_now,
    hide: UiTree::hide_text_handles_now,
    tapped: UiTree::finger_in_text_now,
    on_tools: UiTree::on_text_tools_now,
    tool_used: UiTree::text_tool_used_now,
    relax: UiTree::relax_overscroll_now,
    pull: UiTree::pull_past_end_now,
    hit_end: UiTree::hit_end_now,
    tick: UiTree::tick_overscroll_now,
};

/// Seconds in which most of a pull has sprung back.
const SPRING: f64 = 0.09;
const HANDLE: f64 = 10.0;
/// How near to the middle of a handle a finger takes it.
const GRAB: f64 = 26.0;

/// The view made by [`ViewExt::on_back`](super::ViewExt::on_back).
pub struct OnBack<V> {
    pub(super) view: V,
    pub(super) active: crate::reactive::ReactiveProp<bool>,
    pub(super) run: Rc<dyn Fn()>,
}

impl<V: super::View> super::View for OnBack<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = self.view.build(tree);
        let (active, run) = (self.active, self.run);
        tree.on_back(
            id,
            move || crate::reactive::untracked(|| active.eval()),
            move || run(),
        );
        id
    }
}

/// Narrower than this, a window worked by touch is a phone.
const PHONE: f64 = 600.0;

impl super::TreeLayoutCx<'_> {
    /// See [`UiTree::is_phone`].
    pub fn is_phone(&self) -> bool {
        self.tree.is_phone()
    }
}

impl UiTree {
    /// Whether the window is narrow and its controls are of a size for touch: what
    /// opens then comes from the bottom edge, where the thumb is, unless
    /// `floating.sheets` of the theme is off.
    pub fn is_phone(&self) -> bool {
        self.theme.floating.sheets
            && self.theme.metrics.control_height >= 40.0
            && self.viewport.width < PHONE
    }

    // --- What a touch screen adds ---

    /// Turns on what a touch screen has: handles, a bar and a magnifier for text, and
    /// context menus by holding. For hosts. The bar also needs
    /// `sagui_widgets::use_text_tools`.
    #[doc(hidden)]
    pub fn use_touch_screen(&mut self) {
        self.finger.touch = Some(&TOUCH);
        self.use_drag_and_drop();
    }

    /// Lets content be pulled past its end, for a host that draws
    /// [`overscroll`](Self::overscroll). Needs
    /// [`use_touch_screen`](Self::use_touch_screen).
    #[doc(hidden)]
    pub fn use_overscroll(&mut self) {
        self.finger.stretches = true;
    }

    /// Lets widgets get [`Event::Pinch`]. One that handles it calls this when it is
    /// built, as `zoomable` does.
    pub fn use_pinch(&mut self) {
        self.finger.pinch = Some(&crate::touch::PINCH);
    }

    pub(crate) fn pinch_driver(&self) -> Option<&'static crate::touch::Pinch> {
        self.finger.pinch
    }

    pub(crate) fn grab_text_handle(&mut self, pos: Point) -> bool {
        self.finger
            .touch
            .is_some_and(|touch| (touch.grab)(self, pos))
    }

    pub(crate) fn drag_text_handle(&mut self, pos: Point) {
        if let Some(touch) = self.finger.touch {
            (touch.drag)(self, pos);
        }
    }

    pub(crate) fn release_text_handle(&mut self) {
        if let Some(touch) = self.finger.touch {
            (touch.release)(self);
        }
    }

    pub(super) fn hide_text_handles(&mut self) {
        if let Some(touch) = self.finger.touch {
            (touch.hide)(self);
        }
    }

    pub(crate) fn finger_in_text(&mut self, pos: Point, tools: bool) {
        if let Some(touch) = self.finger.touch {
            (touch.tapped)(self, pos, tools);
        }
    }

    pub(crate) fn on_text_tools(&self, pos: Point) -> bool {
        self.finger
            .touch
            .is_some_and(|touch| (touch.on_tools)(self, pos))
    }

    pub(crate) fn text_tool_used(&mut self, before: Option<Ends>) {
        if let Some(touch) = self.finger.touch {
            (touch.tool_used)(self, before);
        }
    }

    pub(crate) fn relax_overscroll(&mut self, dx: f64, dy: f64) -> (f64, f64) {
        match self.finger.touch {
            Some(touch) => (touch.relax)(self, dx, dy),
            None => (dx, dy),
        }
    }

    pub(crate) fn pull_past_end(&mut self, target: NodeId, dx: f64, dy: f64) {
        if let Some(touch) = self.finger.touch {
            (touch.pull)(self, target, dx, dy);
        }
    }

    pub(crate) fn hit_end(&mut self, target: NodeId, velocity: (f64, f64)) {
        if let Some(touch) = self.finger.touch {
            (touch.hit_end)(self, target, velocity);
        }
    }

    pub(super) fn tick_overscroll(&mut self, now: Duration) -> bool {
        self.finger
            .touch
            .is_some_and(|touch| (touch.tick)(self, now))
    }

    // --- Vibration and Back ---

    /// What has the focus, and whether it shows it, for [`give_focus_back`].
    ///
    /// [`give_focus_back`]: Self::give_focus_back
    #[doc(hidden)]
    pub fn focus_now(&self) -> Option<(NodeId, bool)> {
        let id = self.focused?;
        let flags = self.nodes.get(id)?.flags;
        Some((id, flags.contains(super::NodeFlags::FOCUS_VISIBLE)))
    }

    /// Focuses what had the focus before something covered it, if it is still there.
    #[doc(hidden)]
    pub fn give_focus_back(&mut self, (id, visible): (NodeId, bool)) {
        if self.nodes.contains_key(id) {
            self.set_focus_inner(Some(id), visible || self.in_key_event);
        }
    }

    /// The vibration asked for since the last call, for the host.
    #[doc(hidden)]
    pub fn take_haptic(&mut self) -> Option<Haptic> {
        self.finger.haptic.take()
    }

    /// While `node` is shown and `active` says so, the Back gesture runs `run`
    /// instead of leaving the application. The one registered last comes first.
    pub fn on_back(
        &mut self,
        node: NodeId,
        active: impl Fn() -> bool + 'static,
        run: impl Fn() + 'static,
    ) {
        self.finger.back.push(Back {
            node,
            active: Rc::new(active),
            run: Rc::new(run),
        });
    }

    fn back_handler(&self) -> Option<&Back> {
        self.finger.back.iter().rev().find(|back| {
            self.can_interact(back.node) && self.is_shown(back.node) && (back.active)()
        })
    }

    /// Whether [`go_back`](Self::go_back) has something to do.
    pub fn can_go_back(&self) -> bool {
        self.has_open_popups() || self.back_handler().is_some()
    }

    /// The Back gesture: closes what is open on top, or goes to the page before.
    /// Returns whether it did something.
    pub fn go_back(&mut self) -> bool {
        self.prepare_dispatch();
        if self.has_open_popups() {
            let key = crate::event::Key::Escape;
            let modifiers = crate::event::Modifiers::empty();
            self.dispatch_event(&Event::KeyDown { key, modifiers });
            return true;
        }
        let nodes = &self.nodes;
        self.finger.back.retain(|b| nodes.contains_key(b.node));
        let Some(run) = self.back_handler().map(|back| back.run.clone()) else {
            return false;
        };
        run();
        self.process_reactive_updates();
        true
    }

    // --- Long presses ---

    /// Whether holding a finger does what the right button does.
    pub(super) fn touch_menus(&self) -> bool {
        self.finger.touch.is_some()
    }

    /// A finger has rested on `pos`, and no drag began. What a widget takes keeps the
    /// finger; anything else is asked for its context menu, as by the right button.
    pub(super) fn long_pressed(&mut self, pos: Point) {
        let modifiers = crate::event::Modifiers::empty();
        let button = MouseButton::Right;
        self.dispatch_event(&Event::PointerDown {
            pos,
            button,
            click_count: 1,
            modifiers,
        });
        self.dispatch_event(&Event::PointerUp {
            pos,
            button,
            modifiers,
        });
        self.dispatch_event(&Event::PointerLeave);
        if self.has_open_popups() {
            self.finger.haptic = Some(Haptic::LongPress);
            self.finger.held = true;
        }
    }

    /// A text or another widget took the long press: the finger now drags in it.
    pub(super) fn long_press_taken(&mut self) {
        self.pressed = self.finger.taken_by;
        self.finger.held = true;
        self.finger.haptic = Some(Haptic::LongPress);
    }

    /// Whether the finger that is down has already done something by resting, so that
    /// lifting it is no tap. `Some(true)` if a widget follows its movement.
    pub(crate) fn finger_held(&self) -> Option<bool> {
        self.finger.held.then_some(self.pressed.is_some())
    }

    pub(crate) fn finger_down(&mut self) {
        self.finger.held = false;
        self.finger.pan_owner = None;
        if let Some(over) = &mut self.finger.over {
            over.released = false;
        }
    }

    pub(crate) fn set_touching(&mut self, touching: bool, fling: bool) -> bool {
        self.finger.fling = fling;
        std::mem::replace(&mut self.finger.touching, touching)
    }

    // --- Panning and pinching ---

    /// The finger that panned lifted, moving at this many DIPs per second. Returns
    /// whether a widget had captured the pan.
    pub(crate) fn end_pan(&mut self, velocity: (f64, f64)) -> bool {
        if let Some(over) = &mut self.finger.over {
            over.released = true;
            over.last = self.now;
            self.needs_paint = true;
        }
        let Some(owner) = self.finger.pan_owner.take() else {
            return false;
        };
        if self.nodes.contains_key(owner) {
            let event = Event::PanEnd {
                velocity_x: velocity.0,
                velocity_y: velocity.1,
            };
            self.dispatch_direct(owner, &event);
            self.process_reactive_updates();
        }
        true
    }

    /// Two fingers around `pos` moved. Returns the widget that takes them.
    pub(crate) fn pinch(
        &mut self,
        target: Option<NodeId>,
        pos: Point,
        scale: f64,
        delta: Vec2,
    ) -> Option<NodeId> {
        self.prepare_dispatch();
        let event = Event::Pinch {
            pos,
            scale,
            delta_x: delta.x,
            delta_y: delta.y,
        };
        let taken = match target {
            Some(id) => (self.can_interact(id)
                && self.dispatch_direct(id, &event) == Propagation::Stop)
                .then_some(id),
            None => {
                let hit = self.hit_test(pos)?;
                (self.bubble_event(hit, &event) == Propagation::Stop)
                    .then_some(self.finger.taken_by)
                    .flatten()
            }
        };
        self.process_reactive_updates();
        taken
    }

    // --- The ends of scrolled content ---

    /// Content that a finger pulled past its end, to be drawn stretched. Only with
    /// [`use_overscroll`](Self::use_overscroll).
    #[doc(hidden)]
    pub fn overscroll(&self) -> Option<Overscroll> {
        self.finger.over.as_ref().map(|over| over.pull)
    }

    /// Takes a movement back from the pull first. Returns what is left of it.
    fn relax_overscroll_now(&mut self, dx: f64, dy: f64) -> (f64, f64) {
        let Some(over) = &mut self.finger.over else {
            return (dx, dy);
        };
        let axis = |pull: &mut f64, delta: f64| {
            if *pull == 0.0 || *pull * delta >= 0.0 {
                return delta;
            }
            let used = if delta.abs() < pull.abs() {
                delta
            } else {
                -*pull
            };
            *pull += used;
            delta - used
        };
        let left = (axis(&mut over.pull.x, dx), axis(&mut over.pull.y, dy));
        if over.pull.x == 0.0 && over.pull.y == 0.0 {
            self.finger.over = None;
        }
        self.needs_paint = true;
        left
    }

    /// Nothing scrolled by this movement of a finger on `target`.
    fn pull_past_end_now(&mut self, target: NodeId, dx: f64, dy: f64) {
        if !self.finger.stretches || self.reduced_motion || self.finger.pan_owner.is_some() {
            return;
        }
        let Some(over) = self.over_for(target, dx, dy) else {
            return;
        };
        over.pull.x += dx;
        over.pull.y += dy;
        over.released = false;
        self.needs_paint = true;
    }

    /// Momentum of this many DIPs per second hit the end.
    fn hit_end_now(&mut self, target: NodeId, velocity: (f64, f64)) {
        if !self.finger.stretches || self.reduced_motion {
            return;
        }
        let now = self.now;
        if let Some(over) = self.over_for(target, velocity.0, velocity.1) {
            over.pull.x += velocity.0 * 0.05;
            over.pull.y += velocity.1 * 0.05;
            over.released = true;
            over.last = now;
            self.needs_paint = true;
        }
    }

    fn over_for(&mut self, target: NodeId, dx: f64, dy: f64) -> Option<&mut Over> {
        let sideways = dx.abs() > dy.abs();
        if dx == 0.0 && dy == 0.0 {
            return None;
        }
        let (node, viewport) = self.ancestor_path(target).into_iter().find_map(|id| {
            let node = self.nodes.get(id)?;
            let (viewport, x, y) = node.widget.as_ref()?.touch_info(node.bounds).scrolls?;
            (if sideways { x } else { y }).then_some((id, viewport))
        })?;
        if self.finger.over.as_ref().is_none_or(|o| o.node != node) {
            self.finger.over = Some(Over {
                pull: Overscroll {
                    viewport,
                    x: 0.0,
                    y: 0.0,
                },
                node,
                released: false,
                last: self.now,
            });
        }
        self.finger.over.as_mut()
    }

    /// Lets go of the pull. Returns whether it still moves.
    fn tick_overscroll_now(&mut self, now: Duration) -> bool {
        let Some(over) = &mut self.finger.over else {
            return false;
        };
        if !over.released {
            return false;
        }
        let dt = now.saturating_sub(over.last).as_secs_f64();
        over.last = now;
        let left = (-dt / SPRING).exp();
        over.pull.x *= left;
        over.pull.y *= left;
        self.needs_paint = true;
        if over.pull.x.abs() < 0.5 && over.pull.y.abs() < 0.5 {
            self.finger.over = None;
            return false;
        }
        true
    }

    // --- Handles on text ---

    /// The place under the finger that moves an end of a selection, which hides it.
    #[doc(hidden)]
    pub fn magnified(&self) -> Option<Point> {
        let handles = self.finger.handles.as_ref()?;
        let (end, _) = handles.held?;
        let caret = self.handle_carets(handles.node)?[usize::from(end)]?;
        Some(caret.center())
    }

    /// The ends of the selection of one text, see [`TouchInfo`].
    #[doc(hidden)]
    pub fn selection_ends(&self, id: NodeId) -> Option<Ends> {
        self.handle_carets(id)
    }

    /// The caret at both ends of the selection, `None` for one out of view.
    fn handle_carets(&self, id: NodeId) -> Option<Ends> {
        let node = self.nodes.get(id)?;
        let ends = node.widget.as_ref()?.touch_info(node.bounds).selection?;
        Some(ends.map(|caret| {
            caret.filter(|caret| {
                let mut child = id;
                while let Some(parent) = self.nodes[child].parent {
                    let above = &self.nodes[parent];
                    let index = above.children.iter().position(|&c| c == child);
                    let clip = above
                        .widget
                        .as_ref()
                        .zip(index)
                        .and_then(|(w, i)| w.child_clip(above.bounds, i));
                    if clip.is_some_and(|clip| !clip.contains(caret.center())) {
                        return false;
                    }
                    child = parent;
                }
                true
            })
        }))
    }

    /// After a finger tapped or held `pos`: the handles of the text it is in. `tools`
    /// opens the bar as well.
    fn finger_in_text_now(&mut self, pos: Point, tools: bool) {
        self.prepare_dispatch();
        let before = self.finger.handles.take();
        if let Some(ink) = before.as_ref().and_then(|h| h.ink) {
            self.add_dirty_rect(ink);
        }
        let Some(id) = self
            .focused
            .filter(|&id| self.bounds(id).is_some_and(|b| b.contains(pos)))
        else {
            return;
        };
        let Some(ends) = self
            .nodes
            .get(id)
            .and_then(|n| n.widget.as_ref()?.touch_info(n.bounds).selection)
        else {
            return;
        };
        let again = before.is_some_and(|h| h.node == id && !h.tools);
        self.finger.handles = Some(Handles {
            node: id,
            held: None,
            tools: false,
            ink: None,
        });
        self.needs_paint = true;
        // A second tap at the caret asks for Paste.
        let near = ends[1].is_some_and(|c| (c.center().x - pos.x).abs() < GRAB);
        if tools || ends[0] != ends[1] || (again && near) {
            self.open_text_tools();
        }
    }

    fn open_text_tools(&mut self) {
        let Some(id) = self.finger.handles.as_ref().map(|h| h.node) else {
            return;
        };
        let Some(ends) = self.handle_carets(id) else {
            return;
        };
        let area = match ends {
            [Some(a), Some(b)] => a.union(b),
            [Some(a), None] | [None, Some(a)] => a,
            [None, None] => return,
        };
        self.dispatch_direct(id, &Event::TextTools { area });
        if let Some(handles) = &mut self.finger.handles {
            handles.tools = true;
        }
    }

    fn close_text_tools(&mut self) {
        if let Some(handles) = &mut self.finger.handles
            && std::mem::take(&mut handles.tools)
        {
            let node = handles.node;
            self.close_popup_for(node);
        }
    }

    /// Typing, a mouse or a new focus takes the handles away.
    fn hide_text_handles_now(&mut self) {
        if self.finger.handles.is_none() {
            return;
        }
        self.close_text_tools();
        if let Some(ink) = self.finger.handles.take().and_then(|h| h.ink) {
            self.add_dirty_rect(ink);
        }
        self.needs_paint = true;
    }

    fn handle_center(caret: Rect, end: bool, range: bool) -> Point {
        let x = match (range, end) {
            (false, _) => caret.center().x,
            (true, true) => caret.x1 + HANDLE,
            (true, false) => caret.x0 - HANDLE,
        };
        Point::new(x, caret.y1 + HANDLE)
    }

    /// A finger came down at `pos`: whether it took hold of a handle.
    fn grab_text_handle_now(&mut self, pos: Point) -> bool {
        let Some(id) = self.finger.handles.as_ref().map(|h| h.node) else {
            return false;
        };
        let Some(ends) = self.handle_carets(id) else {
            return false;
        };
        let range = ends[0] != ends[1];
        let nearest = [false, true]
            .into_iter()
            .filter(|&end| range || end)
            .filter_map(|end| {
                let caret = ends[usize::from(end)]?;
                let away = Self::handle_center(caret, end, range).distance(pos);
                (away < GRAB).then_some((away, end, caret))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, end, caret)) = nearest else {
            return false;
        };
        // An open menu or the bar lies over the handles.
        if self.has_open_popups()
            && let Some(hit) = self.hit_test(pos)
            && self.ancestor_path(hit).last().copied() != self.ancestor_path(id).last().copied()
        {
            return false;
        }
        self.close_text_tools();
        if let Some(handles) = &mut self.finger.handles {
            handles.held = Some((end, caret.center() - pos));
        }
        self.needs_paint = true;
        true
    }

    /// Whether `pos` is on the bar of the selected text.
    fn on_text_tools_now(&self, pos: Point) -> bool {
        let Some(handles) = self.finger.handles.as_ref().filter(|h| h.tools) else {
            return false;
        };
        let Some(hit) = self.hit_test(pos) else {
            return false;
        };
        let root = self.ancestor_path(hit).last().copied();
        self.overlays
            .iter()
            .any(|o| Some(o.node) == root && o.owner == Some(handles.node))
    }

    /// An action of the bar ran: one that selected more text shows it again.
    fn text_tool_used_now(&mut self, before: Option<Ends>) {
        self.prepare_dispatch();
        let now = self.text_selection();
        if now != before && now.is_some_and(|[start, end]| start != end) {
            self.open_text_tools();
        }
    }

    pub(crate) fn text_selection(&self) -> Option<Ends> {
        let node = self.nodes.get(self.finger.handles.as_ref()?.node)?;
        node.widget.as_ref()?.touch_info(node.bounds).selection
    }

    /// The finger that holds a handle moved.
    fn drag_text_handle_now(&mut self, pos: Point) {
        self.prepare_dispatch();
        let Some((id, end, offset)) = self.finger.handles.as_ref().and_then(|h| {
            let (end, offset) = h.held?;
            Some((h.node, end, offset))
        }) else {
            return;
        };
        let before = self.text_selection();
        self.dispatch_direct(
            id,
            &Event::MoveSelection {
                end,
                pos: pos + offset,
            },
        );
        self.process_reactive_updates();
        if self.text_selection() != before {
            self.finger.haptic = Some(Haptic::Tick);
        }
        self.needs_paint = true;
    }

    fn release_text_handle_now(&mut self) {
        if let Some(handles) = &mut self.finger.handles {
            handles.held = None;
            self.needs_paint = true;
            self.open_text_tools();
        }
    }

    pub(super) fn paint_finger(&mut self, list: &mut RenderList, theme: &Theme) {
        if let Some(touch) = self.finger.touch {
            (touch.paint)(self, list, theme);
        }
    }

    fn paint_text_handles(&mut self, list: &mut RenderList, theme: &Theme) {
        let Some(id) = self.finger.handles.as_ref().map(|h| h.node) else {
            return;
        };
        if self.focused != Some(id) {
            self.hide_text_handles_now();
            return;
        }
        let Some(ends) = self.handle_carets(id) else {
            return;
        };
        let range = ends[0] != ends[1];
        let color = theme.colors.accent;
        let mut cx = PaintCx::new(list, self.dpi_scale);
        let mut ink: Option<Rect> = None;
        for end in [false, true] {
            let Some(caret) = ends[usize::from(end)].filter(|_| range || end) else {
                continue;
            };
            let area = paint_handle(&mut cx, caret, end, range, color);
            ink = Some(ink.map_or(area, |i| i.union(area)));
        }
        let old = self
            .finger
            .handles
            .as_mut()
            .and_then(|handles| std::mem::replace(&mut handles.ink, ink));
        if old != ink {
            for area in [old, ink].into_iter().flatten() {
                self.add_dirty_rect(area);
            }
        }
    }
}

/// A drop that hangs from the caret, with its point at the text.
fn paint_handle(cx: &mut PaintCx<'_>, caret: Rect, end: bool, range: bool, color: Color) -> Rect {
    let center = UiTree::handle_center(caret, end, range);
    let ball = Rect::from_center_size(center, (HANDLE * 2.0, HANDLE * 2.0));
    cx.fill_rounded_rect(RoundedRect::from_rect(ball, HANDLE), color);
    let corner = match (range, end) {
        (false, _) => Rect::new(center.x - 1.0, caret.y0, center.x + 1.0, center.y),
        (true, true) => Rect::new(ball.x0, ball.y0, center.x, center.y),
        (true, false) => Rect::new(center.x, ball.y0, ball.x1, center.y),
    };
    cx.fill_rect(corner, color);
    ball.union(corner).inflate(1.0, 1.0)
}
