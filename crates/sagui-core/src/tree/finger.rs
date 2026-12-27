//! What a finger needs beyond taps and scrolling: handles on selected text, long
//! presses, pinches, the edges of scrolled content, vibration and the Back gesture.

use super::{Cx, PendingAction, PopupHandle, UiTree};
use crate::color::Color;
use crate::command::{KeyChord, UiAction};
use crate::event::{Event, Key, Modifiers, MouseButton, Propagation};
use crate::geometry::{Point, Rect, RoundedRect, Vec2};
use crate::id::NodeId;
use crate::reactive::RwSignal;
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
        super::act(&mut self.pending_actions, PendingAction::Haptic(haptic));
    }

    /// In [`Event::PointerPan`]: every further movement of this finger comes to this
    /// widget first, and [`Event::PanEnd`] when it lifts, or [`Event::PointerCancel`] if
    /// the gesture is given up, or at once when the widget is removed, disabled, hidden
    /// or covered by a modal popup. Nothing flings afterwards.
    pub fn capture_pan(&mut self) {
        super::act(
            &mut self.pending_actions,
            PendingAction::CapturePan(&CAPTURED),
        );
    }

    /// The [`TouchInfo::places`] of the list this widget is in. What waits for a second
    /// step, such as an open row, gives up when it changes.
    pub fn places(&self) -> Option<RwSignal<u64>> {
        let nodes = self.interaction.as_ref()?.nodes;
        let mut next = self.node;
        while let Some(node) = next.and_then(|id| nodes.get(id)) {
            let widget = node.widget.as_ref();
            if let Some(places) = widget.and_then(|w| w.touch_info(node.bounds).places) {
                return Some(places);
            }
            next = node.parent;
        }
        None
    }

    /// Whether the event comes from a finger, and not from a mouse or a pen.
    pub fn from_finger(&self) -> bool {
        self.interaction.as_ref().is_some_and(|cx| cx.finger)
    }

    /// In [`Event::PointerPan`]: momentum scrolls on, no finger is down.
    pub fn is_fling(&self) -> bool {
        self.interaction.as_ref().is_some_and(|cx| cx.fling)
    }

    /// In [`Event::PointerPan`]: this is the first movement of the finger, which shows
    /// where it is heading.
    pub fn is_pan_start(&self) -> bool {
        self.interaction.as_ref().is_some_and(|cx| cx.pan_start)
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
    /// Set by a list that tells its items apart by their place: it counts the changes
    /// after which a view inside may stand for another item.
    pub places: Option<RwSignal<u64>>,
    /// Whether a finger that moves left, right, up or down from here would move
    /// something now. A list at its start has no use for one that moves down. A browser
    /// asks before it gives the finger to the page. Without it, what
    /// [`scrolls`](Self::scrolls) counts, both ways.
    pub pans: Option<[bool; 4]>,
}

/// Only a browser asks for [`TouchInfo::pans`]. Other release builds leave the answers
/// out; a debug build has them, for tests.
const SHARED: bool = cfg!(any(target_arch = "wasm32", debug_assertions));

impl TouchInfo {
    /// Sets [`pans`](Self::pans) for content that is at `offset` of `max`.
    #[must_use]
    #[inline(always)]
    pub fn at(self, offset: Point, max: Point) -> Self {
        self.pans([
            offset.x < max.x - 0.5,
            offset.x > 0.5,
            offset.y < max.y - 0.5,
            offset.y > 0.5,
        ])
    }

    /// Sets [`pans`](Self::pans): left, right, up and down.
    #[must_use]
    #[inline(always)]
    pub fn pans(mut self, pans: [bool; 4]) -> Self {
        if SHARED {
            self.pans = Some(pans);
        }
        self
    }

    pub fn selection(ends: Option<[Option<Rect>; 2]>) -> Self {
        Self {
            selection: ends,
            ..Self::default()
        }
    }

    /// Adds what it scrolls, for a text that does.
    pub fn and_scrolls(mut self, viewport: Rect, sideways: bool, downwards: bool) -> Self {
        self.scrolls = Some((viewport, sideways, downwards));
        self
    }

    pub fn scrolls(viewport: Rect, sideways: bool, downwards: bool) -> Self {
        Self {
            scrolls: Some((viewport, sideways, downwards)),
            ..Self::default()
        }
    }
}

/// The Back gesture as a key, for the bindings of actions. No keyboard has it.
const BACK: KeyChord = KeyChord {
    key: Key::F(0),
    modifiers: Modifiers::empty(),
};

/// The same the other way, for a host with a Forward button.
const FORWARD: KeyChord = KeyChord {
    key: Key::F(0),
    modifiers: Modifiers::SHIFT,
};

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
    /// So did the last press, or key.
    by_finger: bool,
    pub(super) fling: bool,
    pub(super) pan_start: bool,
    /// How long a finger rests for a long press, where the system says so.
    pub(super) hold: Option<Duration>,
    pub(super) pan_owner: Option<(NodeId, &'static CapturedPan)>,
    pub(super) haptic: Option<Haptic>,
    /// The widget that stopped the last bubbling event.
    pub(super) taken_by: Option<NodeId>,
    /// The long press of the finger that is down did something.
    held: bool,
    pinch: Option<&'static crate::touch::Pinch>,
    stretches: bool,
    touch: Option<&'static Touch>,
    // Nothing here needs to be dropped, which would be code in every application.
    over: Option<Over>,
    handles: Option<Handles>,
    /// The tap under way, and what was selected if it is on the bar for that.
    tap: Option<(Point, Option<Option<Ends>>)>,
}

/// What a captured pan does with the movements, and with the end of the gesture.
#[doc(hidden)]
pub struct CapturedPan {
    pub(super) moved: fn(&mut UiTree, NodeId, &Event) -> bool,
    ended: fn(&mut UiTree, NodeId, Option<(f64, f64)>),
}

static CAPTURED: CapturedPan = CapturedPan {
    moved: UiTree::move_captured_pan,
    ended: UiTree::end_captured_pan,
};

impl Finger {
    /// A window opened from this one has the same screen.
    pub(super) fn share(&self, other: &mut Finger) {
        other.touch = self.touch;
        other.stretches = self.stretches;
        other.hold = self.hold;
    }
}

#[derive(Clone, Copy)]
struct Over {
    pull: Overscroll,
    node: NodeId,
    released: bool,
    last: Duration,
}

#[derive(Clone, Copy)]
struct Handles {
    node: NodeId,
    /// The end being dragged (`true` for the later one), and where the finger holds it.
    held: Option<(bool, Vec2)>,
    /// The bar with Cut and Copy.
    tools: Option<PopupHandle>,
    ink: Option<Rect>,
}

/// Everything a touch screen adds, reached through a pointer that a host with one
/// sets, so that the others do not link it.
struct Touch {
    paint: fn(&mut UiTree, &mut RenderList, &Theme),
    /// Before an event is dispatched.
    before: fn(&mut UiTree, &Event),
    lifted: fn(&mut UiTree),
    hit_end: fn(&mut UiTree, NodeId, (f64, f64)),
    tick: fn(&mut UiTree, Duration) -> bool,
    gesture: &'static crate::touch::Extra,
}

/// The caret at the start and the end of a selection.
type Ends = [Option<Rect>; 2];

static TOUCH: Touch = Touch {
    paint: UiTree::paint_text_handles,
    before: UiTree::hide_handles_for,
    lifted: UiTree::let_pull_go,
    hit_end: UiTree::hit_end_now,
    tick: UiTree::tick_overscroll_now,
    gesture: &crate::touch::EXTRA,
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

/// A captured pan whose widget was told it is over.
static GIVEN_UP: CapturedPan = CapturedPan {
    moved: |_, _, _| true,
    ended: |_, _, _| {},
};

impl UiTree {
    /// Whether the window is narrow and its controls are of a size for touch: what
    /// opens then comes from the bottom edge, where the thumb is, unless
    /// `floating.sheets` of the theme is off.
    pub fn is_phone(&self) -> bool {
        self.theme.floating.sheets
            && self.theme.metrics.control_height >= 40.0
            && self.viewport.width < PHONE
    }

    /// Which ways a finger at `pos` would do something here: one bit for each of the
    /// eight directions, from the right on over down. For a host that has to know before
    /// the finger has moved far.
    #[doc(hidden)]
    pub fn finger_directions(&self, pos: Point) -> u8 {
        const WAYS: [(f64, f64); 8] = [
            (1.0, 0.0),
            (1.0, 1.0),
            (0.0, 1.0),
            (-1.0, 1.0),
            (-1.0, 0.0),
            (-1.0, -1.0),
            (0.0, -1.0),
            (1.0, -1.0),
        ];
        let Some(hit) = self.hit_test(pos) else {
            return 0;
        };
        let mut pans = [false; 4];
        for id in self.ancestor_path(hit) {
            let node = &self.nodes[id];
            let Some(widget) = &node.widget else {
                continue;
            };
            let info = widget.touch_info(node.bounds);
            let scrolls = info.scrolls.filter(|(area, ..)| area.contains(pos));
            let own = match (info.pans, scrolls) {
                (Some(own), _) if info.scrolls.is_none() || scrolls.is_some() => own,
                (None, Some((_, x, y))) => [x, x, y, y],
                _ => continue,
            };
            for (all, own) in pans.iter_mut().zip(own) {
                *all |= own;
            }
        }
        let [left, right, up, down] = pans;
        (0..).zip(WAYS).fold(0, |ways, (i, (x, y))| {
            let used = x < 0.0 && left
                || x > 0.0 && right
                || y < 0.0 && up
                || y > 0.0 && down
                || self.claims_touch_drag(pos, x * 10.0, y * 10.0);
            ways | u8::from(used) << i
        })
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

    /// How long the user wants a finger to rest for a long press. Half a second unless
    /// the host knows better.
    #[doc(hidden)]
    pub fn set_hold_time(&mut self, time: Duration) {
        self.finger.hold = Some(time);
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

    pub(crate) fn touch_extra(&self) -> Option<&'static crate::touch::Extra> {
        self.finger.touch.map(|touch| touch.gesture)
    }

    pub(super) fn before_event(&mut self, event: &Event) {
        if let Some(touch) = self.finger.touch {
            (touch.before)(self, event);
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

    /// Whether the focus is in `node` or in a popup opened from it, or nowhere.
    #[doc(hidden)]
    pub fn may_move_focus_in(&self, node: NodeId) -> bool {
        self.focused.is_none() || self.focus_chain.contains(&node)
    }

    /// Focuses the first thing in `node` that can have the focus, unless something in it
    /// has it. A finger does not bring up the keyboard by this: a text is left alone.
    /// Returns whether the focus is in it.
    #[doc(hidden)]
    pub fn focus_into(&mut self, node: NodeId, visible: bool) -> bool {
        if self.focused.is_some() && self.focus_chain.contains(&node) {
            return true;
        }
        let Some(&first) = self.focusable_in(Some(node)).first() else {
            return false;
        };
        let finger = self.finger.touching || self.finger.touch.is_some() && self.finger.by_finger;
        let node = &self.nodes[first];
        let caret = node
            .widget
            .as_ref()
            .and_then(|w| w.ime_cursor_area(node.bounds));
        if finger && caret.is_some() {
            return false;
        }
        self.set_focus_inner(Some(first), visible);
        true
    }

    /// The vibration asked for since the last call, for the host.
    #[doc(hidden)]
    pub fn take_haptic(&mut self) -> Option<Haptic> {
        self.finger.haptic.take()
    }

    /// While `node` is shown and `active` says so, the Back gesture runs `run`
    /// instead of leaving the application. The innermost node comes first, and of several
    /// beside each other the last. On one node it is the one registered first.
    /// Alt+Left and the back button of a mouse do the same when nothing under the
    /// focus or the pointer takes them.
    pub fn on_back(
        &mut self,
        node: NodeId,
        active: impl Fn() -> bool + 'static,
        run: impl Fn() + 'static,
    ) {
        let action = crate::command::action(String::new())
            .shortcut(BACK)
            .enabled(active)
            .run(run);
        self.action_bindings.push((node, action));
        self.history_keys = Some(Self::take_history_key);
    }

    /// While `node` is shown and `active` says so, Alt+Right and the forward button
    /// of a mouse run `run`, under the same rules as [`Self::on_back`].
    #[doc(hidden)]
    pub fn on_forward(
        &mut self,
        node: NodeId,
        active: impl Fn() -> bool + 'static,
        run: impl Fn() + 'static,
    ) {
        let action = crate::command::action(String::new())
            .shortcut(FORWARD)
            .enabled(active)
            .run(run);
        self.action_bindings.push((node, action));
        self.history_keys = Some(Self::take_history_key);
    }

    /// Alt+Left and the like, which nothing under the focus or the pointer took.
    fn take_history_key(&mut self, forward: bool) -> bool {
        // A popup is above the pages.
        if self.has_open_popups() {
            return false;
        }
        let chord = if forward { FORWARD } else { BACK };
        self.handler(chord).is_some_and(UiAction::invoke)
    }

    fn back_handler(&self) -> Option<UiAction> {
        self.handler(BACK)
    }

    /// The innermost of what listens for `chord`.
    fn handler(&self, chord: KeyChord) -> Option<UiAction> {
        let mut found = None;
        for &(node, action) in &self.action_bindings {
            if action.key() == Some(chord)
                && self.can_interact(node)
                && self.is_shown(node)
                && action.is_enabled()
            {
                let place = self.place_in_window(node);
                if found.as_ref().is_none_or(|(best, _)| place > *best) {
                    found = Some((place, action));
                }
            }
        }
        found.map(|(_, action)| action)
    }

    /// The way down to `node`. What is inside another, or after it, compares greater.
    fn place_in_window(&self, node: NodeId) -> Vec<usize> {
        let layer = self.overlay_of(node).map_or(0, |i| i + 1);
        let path = self.place_of(node).map(|place| place.path);
        std::iter::once(layer)
            .chain(path.unwrap_or_default())
            .collect()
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
        let ran = self.back_handler().is_some_and(UiAction::invoke);
        self.process_reactive_updates();
        ran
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
        self.finger.taken_by = None;
        self.dispatch_event(&Event::PointerDown {
            pos,
            button,
            click_count: 1,
            modifiers,
        });
        let taken = self.finger.taken_by.is_some();
        self.dispatch_event(&Event::PointerUp {
            pos,
            button,
            modifiers,
        });
        self.dispatch_event(&Event::PointerLeave);
        if taken || self.has_open_popups() {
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

    pub(crate) fn set_pan_start(&mut self, start: bool) {
        self.finger.pan_start = start;
    }

    pub(crate) fn finger_down(&mut self) {
        self.finger.held = false;
        self.finger.fling = false;
        self.finger.pan_owner = None;
    }

    pub(crate) fn set_touching(&mut self, touching: bool) {
        self.finger.touching = touching;
        self.finger.by_finger |= touching;
    }

    /// From here to the next finger, what pans is momentum.
    pub(crate) fn set_fling(&mut self) {
        self.finger.fling = true;
    }

    /// A tap at `pos` is about to happen, perhaps on the bar of selected text.
    pub(crate) fn before_tap(&mut self, pos: Point) {
        let tools = self.on_text_tools(pos).then(|| self.text_selection());
        self.finger.tap = Some((pos, tools));
    }

    pub(crate) fn after_touch(&mut self) {
        match self.finger.tap.take() {
            Some((_, Some(before))) => self.text_tool_used(before),
            Some((pos, None)) => self.finger_in_text(pos, false),
            None => {}
        }
    }

    // --- Panning and pinching ---

    /// The finger that panned lifted, moving at this many DIPs per second, or its
    /// gesture was given up. Returns whether a widget had captured the pan.
    pub(crate) fn end_pan(&mut self, velocity: Option<(f64, f64)>) -> bool {
        if let Some(touch) = self.finger.touch {
            (touch.lifted)(self);
        }
        let Some((owner, end)) = self.finger.pan_owner.take() else {
            return false;
        };
        (end.ended)(self, owner, velocity);
        true
    }

    /// Cancels a captured pan, as [`cancel_pointer_capture`](Self::cancel_pointer_capture)
    /// does a press. The finger is still spoken for, so it scrolls nothing else.
    pub(super) fn give_up_pan(&mut self) {
        if let Some((owner, pan)) = self.finger.pan_owner
            && !std::ptr::eq(pan, &GIVEN_UP)
        {
            self.finger.pan_owner = Some((owner, &GIVEN_UP));
            self.dispatch_direct(owner, &Event::PointerCancel);
        }
    }

    fn move_captured_pan(&mut self, owner: NodeId, event: &Event) -> bool {
        if !self.can_interact(owner) {
            self.give_up_pan();
            return true;
        }
        let taken = self.dispatch_direct(owner, event) == Propagation::Stop;
        self.process_reactive_updates();
        taken
    }

    fn end_captured_pan(&mut self, owner: NodeId, velocity: Option<(f64, f64)>) {
        let velocity = velocity.filter(|_| self.can_interact(owner));
        let event = velocity.map_or(Event::PointerCancel, |(velocity_x, velocity_y)| {
            Event::PanEnd {
                velocity_x,
                velocity_y,
            }
        });
        self.dispatch_direct(owner, &event);
        self.process_reactive_updates();
    }

    fn let_pull_go(&mut self) {
        let now = self.now;
        if let Some(over) = &mut self.finger.over {
            over.released = true;
            over.last = now;
            self.needs_paint = true;
        }
    }

    /// A pull past the end is taken back before anything scrolls, and what nothing
    /// scrolls by pulls.
    pub(crate) fn pan_or_pull(&mut self, target: NodeId, pos: Point, dx: f64, dy: f64) -> bool {
        let (dx, dy) = self.relax_overscroll(dx, dy);
        if dx == 0.0 && dy == 0.0 {
            return false;
        }
        let moved = self.dispatch_pan(target, pos, dx, dy);
        if !moved {
            self.pull_past_end(target, dx, dy);
        }
        moved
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
    fn relax_overscroll(&mut self, dx: f64, dy: f64) -> (f64, f64) {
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
    fn pull_past_end(&mut self, target: NodeId, dx: f64, dy: f64) {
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
    pub(crate) fn finger_in_text(&mut self, pos: Point, tools: bool) {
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
        let again = before.is_some_and(|h| h.node == id && h.tools.is_none());
        self.finger.handles = Some(Handles {
            node: id,
            held: None,
            tools: None,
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
        self.close_text_tools();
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
        // The text may have another popup, such as the list of a select.
        let before = self.popup_of(id);
        self.dispatch_direct(id, &Event::TextTools { area });
        let bar = self.popup_of(id).filter(|_| self.popup_of(id) != before);
        if let Some(handles) = &mut self.finger.handles {
            handles.tools = bar;
        }
    }

    fn close_text_tools(&mut self) {
        let bar = self.finger.handles.as_mut().and_then(|h| h.tools.take());
        if let Some(bar) = bar {
            self.close_popup(bar);
        }
    }

    /// Typing and a mouse take the handles away.
    fn hide_handles_for(&mut self, event: &Event) {
        if matches!(event, Event::PointerDown { .. } | Event::KeyDown { .. }) {
            self.finger.by_finger = self.finger.touching;
        }
        let hides = match event {
            Event::PointerDown { .. } => !self.finger.touching,
            Event::KeyDown { .. } | Event::TextInput(_) | Event::Ime(_) => true,
            Event::ReplaceText { range, text, .. } => !range.is_empty() || !text.is_empty(),
            _ => false,
        };
        if hides {
            self.hide_text_handles_now();
        }
    }

    fn hide_text_handles_now(&mut self) {
        if self.finger.handles.as_ref().is_none() {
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
    pub(crate) fn grab_text_handle(&mut self, pos: Point) -> bool {
        // One whose release got lost.
        if let Some(handles) = &mut self.finger.handles {
            handles.held = None;
        }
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
    pub(crate) fn on_text_tools(&self, pos: Point) -> bool {
        let Some(bar) = self.finger.handles.as_ref().and_then(|h| h.tools) else {
            return false;
        };
        let Some(hit) = self.hit_test(pos) else {
            return false;
        };
        let root = self.ancestor_path(hit).last().copied();
        self.overlays
            .iter()
            .any(|o| Some(o.node) == root && o.handle == bar)
    }

    /// An action of the bar ran: one that selected more text shows it again.
    pub(crate) fn text_tool_used(&mut self, before: Option<Ends>) {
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
    pub(crate) fn drag_text_handle(&mut self, pos: Point) {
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

    pub(crate) fn release_text_handle(&mut self) {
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
