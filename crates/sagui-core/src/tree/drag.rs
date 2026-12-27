//! Drag and drop inside a window, the target of hovering files, and long presses.
//!
//! An app that never drags links none of this: the tree only reaches it through a
//! [`Driver`], installed by the drag and drop modifiers, [`Cx::start_drag`] and
//! [`UiTree::use_drag_and_drop`].

use super::overlay::modal_floor;
use super::{
    Cx, Dismiss, NodeFlags, PendingAction, PopupFocus, PopupHandle, PopupOptions, TreeLayoutCx,
    UiTree, View, ViewExt, Widget,
};
use crate::event::{
    DragData, DragDropEffects, DragEvent, DropInfo, Event, Key, Modifiers, MouseButton, Propagation,
};
use crate::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size, Vec2};
use crate::id::NodeId;
use crate::render::{PaintCx, RenderList};
use crate::style::{FontFamily, FontSpec, Theme};
use crate::system::PickedFile;
use smallvec::{SmallVec, smallvec};
use std::any::TypeId;
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;
use web_time::Duration;

/// How far the pointer travels with the button down before a press becomes a drag.
const THRESHOLD: f64 = 4.0;
/// How long a finger rests before a long press.
const LONG_PRESS: Duration = Duration::from_millis(500);
/// Where the preview floats, from the pointer.
const PREVIEW_OFFSET: Vec2 = Vec2::new(12.0, 16.0);
/// The same for a finger, which hides what is under it.
const FINGER_OFFSET: Vec2 = Vec2::new(-24.0, -64.0);

pub(crate) type Builder = Rc<dyn Fn(&mut UiTree) -> NodeId>;
pub(crate) type EndHandler = Rc<RefCell<dyn FnMut(Option<DragDropEffects>)>>;
pub(crate) type DropHandler = Rc<RefCell<dyn FnMut(&DragData, DropInfo)>>;
pub(crate) type Predicate = Rc<dyn Fn(&DragData) -> bool>;
pub(crate) type HoverHandler = Rc<RefCell<dyn FnMut(bool)>>;
pub(super) type LateStart = Box<dyn FnOnce(&mut UiTree, NodeId)>;
pub(crate) type Outline = fn(&UiTree, NodeId, &mut PaintCx<'_>) -> Option<Rect>;
type Start = Box<dyn FnOnce(&mut UiTree) -> Option<DragSource>>;

/// The entry points of the tree into drag and drop.
pub(crate) struct Driver {
    pub(super) press: fn(&mut UiTree, Point),
    pub(super) long_press: fn(&mut UiTree, Duration) -> Option<Duration>,
    pub(super) paint: fn(&mut UiTree, &mut RenderList, &Theme),
}

pub(super) static DRIVER: Driver = Driver {
    press: UiTree::arm_at,
    long_press: UiTree::fire_long_press,
    paint: UiTree::paint_drop_marks,
};

/// The entry points of the tree into files dragged in from other applications. Only
/// [`UiTree::use_file_drop`] refers to it, so that an app without a place for them
/// links none of this.
pub(super) struct FileDriver {
    pub(super) route: fn(&mut UiTree, Point, &Event),
    pub(super) end: fn(&mut UiTree),
    #[cfg(not(target_arch = "wasm32"))]
    note: fn(&mut UiTree, Option<PathBuf>, bool),
    waiting: fn(&UiTree) -> bool,
    deliver: fn(&mut UiTree, Point) -> bool,
}

static FILE_DRIVER: FileDriver = FileDriver {
    route: UiTree::route_files,
    end: UiTree::end_files,
    #[cfg(not(target_arch = "wasm32"))]
    note: UiTree::note_file,
    #[cfg(not(target_arch = "wasm32"))]
    waiting: |tree| tree.files.is_some(),
    #[cfg(target_arch = "wasm32")]
    waiting: |_| crate::host::page::has_news(),
    deliver: UiTree::deliver_noted_files,
};

/// Files a host has reported and not yet seen delivered.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Files {
    hovering: Vec<PickedFile>,
    dropped: Vec<PickedFile>,
    /// Where the hover was last reported, `None` if it has not been.
    at: Option<Point>,
}

/// What a node's drag and drop modifiers asked for.
#[derive(Default)]
pub(crate) struct DragProps {
    /// Set by every modifier; the tree picks it up.
    pub(crate) driver: Option<&'static Driver>,
    pub(crate) payload: Option<Rc<dyn Fn() -> DragData>>,
    pub(crate) arm: Option<fn(&mut UiTree, NodeId, Point)>,
    pub(crate) effects: Option<DragDropEffects>,
    pub(crate) preview: Option<Builder>,
    pub(crate) on_end: Option<EndHandler>,
    pub(crate) drops: SmallVec<[(TypeId, DropHandler); 1]>,
    pub(crate) accepts: SmallVec<[(TypeId, Predicate); 1]>,
    pub(crate) drop_effects: Option<DragDropEffects>,
    pub(crate) on_drag_over: Option<HoverHandler>,
    pub(crate) highlight: Option<bool>,
    /// Set by `drop_highlight(true)`, so that only apps that ask link the painting
    /// of a file target.
    pub(crate) outline: Option<Outline>,
}

/// What a widget drags with [`Cx::start_drag`].
///
/// Views use [`ViewExt::draggable`] instead. Defaults: only [`DragDropEffects::MOVE`]
/// is allowed, and the preview is a chip with the widget's accessible name or text.
#[must_use = "pass it to `Cx::start_drag`"]
pub struct DragSource {
    data: DragData,
    effects: DragDropEffects,
    preview: Option<Builder>,
    label: Option<String>,
    on_end: Option<EndHandler>,
    into_own_view: bool,
}

impl DragSource {
    /// A drag of `payload`, which only a target asking for the type `T` can read.
    pub fn new<T: 'static>(payload: T) -> Self {
        Self {
            data: DragData::new(payload),
            effects: DragDropEffects::MOVE,
            preview: None,
            label: None,
            on_end: None,
            into_own_view: false,
        }
    }

    /// Lets `on_drop` views inside the dragging widget take the payload. By default
    /// nothing is dropped into the view being dragged. For a widget that drags one
    /// of the items it draws, such as a tab whose page is a place to drop it.
    pub fn into_own_view(mut self) -> Self {
        self.into_own_view = true;
        self
    }

    /// What targets may do with the payload.
    pub fn effects(mut self, effects: DragDropEffects) -> Self {
        self.effects = effects;
        self
    }

    /// A view that follows the pointer instead of the default chip. It takes no input.
    pub fn preview<V: View + 'static>(mut self, view: impl Fn() -> V + 'static) -> Self {
        self.preview = Some(Rc::new(move |tree| view().build(tree)));
        self
    }

    /// The text of the default chip, such as "3 files".
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Runs once when the drag is over, with `None` if nothing took it. The widget
    /// also gets [`Event::DragEnd`].
    pub fn on_end(mut self, f: impl FnMut(Option<DragDropEffects>) + 'static) -> Self {
        self.on_end = Some(Rc::new(RefCell::new(f)));
        self
    }
}

impl Cx<'_> {
    /// Drags `source` from the widget handling the event.
    ///
    /// Call it from [`Event::PointerDown`] (left button): the drag begins once the
    /// pointer has moved a few DIPs, so a plain click stays a click. It does nothing
    /// if a widget inside this one keeps the pointer there, such as a slider or a
    /// text box. From [`Event::LongPress`] the drag begins at once.
    ///
    /// While it lasts the widget gets no pointer or key events, then
    /// [`Event::DragStart`] and [`Event::DragEnd`] around it.
    pub fn start_drag(&mut self, source: DragSource) {
        super::act(
            &mut self.pending_actions,
            PendingAction::StartDrag(Box::new(move |tree, id| {
                tree.use_drag_and_drop();
                let origin = tree.pointer;
                tree.arm(id, origin, false, Box::new(move |_| Some(source)));
            })),
        );
    }

    /// In [`Event::DragOver`] or a file event: this widget is the target and will do
    /// `effect`, normally [`DragEvent::effect`]. An effect the source does not allow
    /// refuses the drop.
    pub fn allow_drop(&mut self, effect: DragDropEffects) {
        super::act(&mut self.pending_actions, PendingAction::AllowDrop(effect));
    }

    /// In [`Event::PointerDown`]: the widget uses the movement that follows itself, so
    /// no `draggable` view around it starts a drag. Widgets with a text cursor or
    /// that claim touch drags need not call it.
    pub fn keep_pointer(&mut self) {
        super::act(&mut self.pending_actions, PendingAction::KeepPointer);
    }

    /// Has screen readers say `text`, for a change that moves nothing into focus,
    /// such as "Invoices moved to position 2 of 5". Use the app's language.
    pub fn announce(&mut self, text: impl Into<String>) {
        super::act(
            &mut self.pending_actions,
            PendingAction::Announce(text.into()),
        );
    }
}

pub(super) enum Step {
    /// Route the event as usual.
    Pass,
    Used,
    /// The gesture is over; route the event as usual.
    End,
    /// The gesture is over and took the event.
    EndUsed,
}

/// What a drag under way shows.
pub(super) struct Showing {
    pub(super) allowed: bool,
    pub(super) preview: Option<NodeId>,
}

pub(super) trait Gesture {
    fn event(&mut self, tree: &mut UiTree, event: &Event) -> Step;
    /// Returns whether another frame is wanted.
    fn tick(&mut self, tree: &mut UiTree, now: Duration) -> bool;
    /// Starts without waiting for movement. Returns whether a drag is under way.
    fn begin(&mut self, tree: &mut UiTree) -> bool;
    fn cancel(&mut self, tree: &mut UiTree);
    fn showing(&self) -> Option<Showing>;
    /// Draws the marks of the drag. Returns what was drawn over.
    fn paint(&self, tree: &UiTree, cx: &mut PaintCx<'_>) -> Option<Rect>;
}

struct Session {
    source: NodeId,
    origin: Point,
    start: Option<Start>,
    active: Option<Box<Active>>,
}

struct Active {
    data: DragData,
    allowed: DragDropEffects,
    on_end: Option<EndHandler>,
    into_own_view: bool,
    preview: Option<(PopupHandle, NodeId)>,
    offset: Vec2,
    target: Option<Target>,
    pos: Point,
    modifiers: Modifiers,
    scrolling: bool,
    last_tick: Option<Duration>,
}

#[derive(Clone, Copy)]
struct Target {
    node: NodeId,
    effect: DragDropEffects,
    /// Set by a node's `on_drop`. A widget that allows a drop draws its own mark.
    modifier: bool,
}

/// The one effect the keys ask for, or what the source and target have in common.
fn negotiate(allowed: DragDropEffects, modifiers: Modifiers) -> DragDropEffects {
    let ctrl = modifiers.intersects(Modifiers::CTRL | Modifiers::META);
    let wanted = match (ctrl, modifiers.contains(Modifiers::SHIFT)) {
        (true, true) => DragDropEffects::LINK,
        (true, false) => DragDropEffects::COPY,
        (false, true) => DragDropEffects::MOVE,
        (false, false) => DragDropEffects::NONE,
    };
    [
        wanted,
        DragDropEffects::MOVE,
        DragDropEffects::COPY,
        DragDropEffects::LINK,
    ]
    .into_iter()
    .find(|&e| !e.is_empty() && allowed.contains(e))
    .unwrap_or_default()
}

pub(super) fn arm_draggable(tree: &mut UiTree, id: NodeId, origin: Point) {
    let start: Start = Box::new(move |tree| {
        let props = tree.nodes.get(id)?.props.drag.as_deref()?;
        let payload = props.payload.clone()?;
        let mut source = DragSource {
            // Filled below, outside the borrow of the tree.
            data: DragData::new(()),
            effects: props.effects.unwrap_or(DragDropEffects::MOVE),
            preview: props.preview.clone(),
            label: None,
            on_end: props.on_end.clone(),
            into_own_view: false,
        };
        source.data = payload();
        Some(source)
    });
    tree.arm(id, origin, true, start);
}

impl Session {
    fn update(&mut self, tree: &mut UiTree, pos: Point, modifiers: Modifiers) {
        let Some(active) = &mut self.active else {
            return;
        };
        active.pos = pos;
        active.modifiers = modifiers;
        if let Some((handle, _)) = active.preview {
            tree.move_popup(handle, pos + active.offset);
        }
        tree.needs_paint = true;
        self.retarget(tree);
        if let Some(active) = &mut self.active {
            let probe = Event::DragScroll { pos, seconds: 0.0 };
            active.scrolling = tree.drag_scroll(pos, &probe);
        }
    }

    fn retarget(&mut self, tree: &mut UiTree) {
        let Some(active) = &mut self.active else {
            return;
        };
        let found = find_target(tree, self.source, active);
        let old = std::mem::replace(&mut active.target, found);
        if old.map(|t| t.node) != found.map(|t| t.node) {
            if let Some(old) = old {
                tree.leave_target(old.node, old.modifier);
            }
            if let Some(new) = found.filter(|t| t.modifier) {
                tree.hover_changed(new.node, true);
            }
            tree.needs_paint = true;
        }
    }

    fn finish(&mut self, tree: &mut UiTree, drop: bool) {
        let Some(mut active) = self.active.take() else {
            return;
        };
        let mut effect = None;
        if let Some(target) = active.target.take() {
            if drop {
                effect = Some(target.effect);
                deliver(tree, target, &active);
            }
            tree.leave_target(target.node, target.modifier);
        }
        if let Some((handle, _)) = active.preview {
            tree.close_popup(handle);
        }
        if tree.nodes.contains_key(self.source) {
            tree.dispatch_direct(self.source, &Event::DragEnd { effect });
        }
        if let Some(on_end) = active.on_end {
            (on_end.borrow_mut())(effect);
        }
        tree.needs_paint = true;
    }
}

impl Gesture for Session {
    fn begin(&mut self, tree: &mut UiTree) -> bool {
        let Some(start) = self.start.take() else {
            return self.active.is_some();
        };
        if !tree.can_interact(self.source) {
            return false;
        }
        let Some(source) = start(tree) else {
            return false;
        };
        let label = source.label.unwrap_or_else(|| tree.drag_label(self.source));
        // The pressed widget lets go, so that releasing does not click it.
        tree.cancel_pointer_capture();
        tree.set_hovered(None);
        tree.dispatch_direct(self.source, &Event::DragStart);
        let view = match source.preview {
            Some(build) => Some(Built(build).boxed()),
            None => (!label.is_empty()).then(|| Chip { label }.boxed()),
        };
        let pos = tree.pointer;
        let offset = if tree.finger.touching {
            tree.finger.haptic = Some(super::Haptic::LongPress);
            FINGER_OFFSET
        } else {
            PREVIEW_OFFSET
        };
        let preview = view.map(|view| {
            let mut options = PopupOptions::new()
                .gap(0.0)
                .focus(PopupFocus::None)
                .dismiss(Dismiss::Manual);
            options.stays = true;
            let handle = tree.show_popup(None, pos + offset, options, view);
            tree.theme_popup_by(handle, self.source);
            let node = tree.overlays.iter().find(|o| o.handle == handle);
            (handle, node.map_or(self.source, |o| o.node))
        });
        self.active = Some(Box::new(Active {
            data: source.data,
            allowed: source.effects,
            on_end: source.on_end,
            into_own_view: source.into_own_view,
            preview,
            offset,
            target: None,
            pos,
            modifiers: Modifiers::empty(),
            scrolling: false,
            last_tick: None,
        }));
        true
    }

    fn event(&mut self, tree: &mut UiTree, event: &Event) -> Step {
        if self.active.is_none() {
            return match *event {
                Event::PointerMove { pos, modifiers } => {
                    if pos.distance(self.origin) < THRESHOLD {
                        Step::Pass
                    } else if self.begin(tree) {
                        self.update(tree, pos, modifiers);
                        Step::Used
                    } else {
                        Step::End
                    }
                }
                Event::PointerUp {
                    button: MouseButton::Left,
                    ..
                }
                | Event::PointerCancel
                | Event::PointerDown { .. }
                | Event::KeyDown {
                    key: Key::Escape, ..
                } => Step::End,
                _ => Step::Pass,
            };
        }
        match *event {
            Event::PointerMove { pos, modifiers } => {
                self.update(tree, pos, modifiers);
                Step::Used
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                modifiers,
            } => {
                self.update(tree, pos, modifiers);
                tree.prepare_dispatch();
                self.finish(tree, true);
                Step::EndUsed
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } => {
                self.finish(tree, false);
                Step::EndUsed
            }
            Event::PointerCancel => {
                self.finish(tree, false);
                Step::End
            }
            Event::PointerWheel { pos, .. } | Event::PointerPan { pos, .. } => {
                if let Some(hit) = tree.drag_hit(pos) {
                    tree.bubble_event(hit, event);
                }
                tree.prepare_dispatch();
                self.retarget(tree);
                Step::Used
            }
            Event::PointerDown { .. }
            | Event::PointerUp { .. }
            | Event::KeyDown { .. }
            | Event::KeyUp { .. }
            | Event::TextInput(_)
            | Event::Ime(_)
            | Event::ReplaceText { .. } => Step::Used,
            _ => Step::Pass,
        }
    }

    fn tick(&mut self, tree: &mut UiTree, now: Duration) -> bool {
        let Some(active) = &mut self.active else {
            return false;
        };
        if !active.scrolling {
            active.last_tick = None;
            return false;
        }
        // A stalled frame must not jump.
        let seconds = active
            .last_tick
            .replace(now)
            .map_or(0.0, |then| now.saturating_sub(then).as_secs_f64().min(0.1));
        let pos = active.pos;
        active.scrolling = tree.drag_scroll(pos, &Event::DragScroll { pos, seconds });
        let again = active.scrolling;
        if seconds > 0.0 {
            tree.prepare_dispatch();
            self.retarget(tree);
        }
        again
    }

    fn cancel(&mut self, tree: &mut UiTree) {
        self.finish(tree, false);
    }

    fn showing(&self) -> Option<Showing> {
        let active = self.active.as_deref()?;
        Some(Showing {
            allowed: active.target.is_some(),
            preview: active.preview.map(|(_, node)| node),
        })
    }

    fn paint(&self, tree: &UiTree, cx: &mut PaintCx<'_>) -> Option<Rect> {
        let active = self.active.as_deref()?;
        let target = active.target?;
        let outlined = target.modifier && {
            let props = tree.nodes.get(target.node)?.props.drag.as_deref();
            props.and_then(|p| p.highlight).unwrap_or(true)
        };
        let outline = outlined
            .then(|| paint_outline(tree, target.node, cx))
            .flatten();
        let badge = (target.effect == DragDropEffects::COPY
            || target.effect == DragDropEffects::LINK)
            .then(|| paint_badge(active.pos, target.effect, cx));
        outline.into_iter().chain(badge).reduce(|a, b| a.union(b))
    }
}

/// Asks the widgets under the pointer, innermost first, then each one's `on_drop`.
fn find_target(tree: &mut UiTree, source: NodeId, active: &Active) -> Option<Target> {
    let over = Event::DragOver(DragEvent {
        pos: active.pos,
        modifiers: active.modifiers,
        allowed: active.allowed,
        effect: negotiate(active.allowed, active.modifiers),
        data: active.data.clone(),
    });
    let hit = tree.drag_hit(active.pos)?;
    for node in tree.ancestor_path(hit) {
        if !tree.can_interact(node) {
            continue;
        }
        tree.drop_allowed = None;
        let propagation = tree.dispatch_direct(node, &over);
        if let Some(effect) = tree.drop_allowed.take() {
            let effect = effect & active.allowed;
            return (!effect.is_empty()).then_some(Target {
                node,
                effect,
                modifier: false,
            });
        }
        if propagation == Propagation::Stop {
            return None;
        }
        // Nothing is dropped into the view being dragged, unless its source says so.
        if !active.into_own_view
            && tree.nodes.contains_key(source)
            && tree.is_descendant_of(node, source)
        {
            continue;
        }
        let Some(props) = tree.nodes.get(node).and_then(|n| n.props.drag.as_deref()) else {
            continue;
        };
        let kind = active.data.type_id();
        if !props.drops.iter().any(|(k, _)| *k == kind) {
            continue;
        }
        let allowed = active.allowed & props.drop_effects.unwrap_or(DragDropEffects::all());
        let effect = negotiate(allowed, active.modifiers);
        let predicates: SmallVec<[_; 1]> = props
            .accepts
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, f)| f.clone())
            .collect();
        if !effect.is_empty() && predicates.iter().all(|accepts| accepts(&active.data)) {
            return Some(Target {
                node,
                effect,
                modifier: true,
            });
        }
    }
    None
}

fn deliver(tree: &mut UiTree, target: Target, active: &Active) {
    if !target.modifier {
        tree.dispatch_direct(
            target.node,
            &Event::Drop(DragEvent {
                pos: active.pos,
                modifiers: active.modifiers,
                allowed: active.allowed,
                effect: target.effect,
                data: active.data.clone(),
            }),
        );
        return;
    }
    let Some(node) = tree.nodes.get(target.node) else {
        return;
    };
    let info = DropInfo {
        position: active.pos - node.bounds.origin().to_vec2(),
        effect: target.effect,
    };
    let kind = active.data.type_id();
    let handler = node.props.drag.as_deref().and_then(|props| {
        let found = props.drops.iter().find(|(k, _)| *k == kind)?;
        Some(found.1.clone())
    });
    if let Some(handler) = handler {
        (handler.borrow_mut())(&active.data, info);
    }
}

impl UiTree {
    /// Whether something is being dragged inside the window.
    pub fn is_dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.showing().is_some())
    }

    /// Ends a drag without dropping. Hosts call it when the window loses focus.
    pub fn cancel_drag(&mut self) {
        self.long_press = None;
        if let Some(mut drag) = self.drag.take() {
            drag.cancel(self);
            self.process_reactive_updates();
        }
    }

    /// Offers the event to the gesture under way. Returns whether it was used up.
    pub(super) fn gesture_event(&mut self, event: &Event) -> bool {
        let Some(mut drag) = self.drag.take() else {
            return false;
        };
        let step = drag.event(self, event);
        match step {
            Step::Pass | Step::Used => self.drag = Some(drag),
            Step::End | Step::EndUsed => {}
        }
        matches!(step, Step::Used | Step::EndUsed)
    }

    pub(super) fn gesture_tick(&mut self, now: Duration) -> bool {
        let Some(mut drag) = self.drag.take() else {
            return false;
        };
        let again = drag.tick(self, now);
        self.drag = Some(drag);
        again
    }

    fn arm(&mut self, source: NodeId, origin: Point, draggable: bool, start: Start) {
        if self.drag.is_some() || self.keeps_pointer(source, origin, draggable) {
            return;
        }
        self.drag = Some(Box::new(Session {
            source,
            origin,
            start: Some(start),
            active: None,
        }));
    }

    /// Whether a widget between the one pressed and `source` needs the movement
    /// itself. A widget that starts its own drag has decided for itself.
    fn keeps_pointer(&self, source: NodeId, pos: Point, include_source: bool) -> bool {
        let Some(hit) = self.hit_test(pos) else {
            return false;
        };
        if !self.is_descendant_of(hit, source) {
            return false;
        }
        for id in self.ancestor_path(hit) {
            if id == source && !include_source {
                break;
            }
            let claims = self.nodes.get(id).is_some_and(|node| {
                node.widget.as_ref().is_some_and(|w| {
                    w.claims_touch_drag(pos, 1.0, 0.0, node.bounds)
                        || w.claims_touch_drag(pos, 0.0, 1.0, node.bounds)
                        || w.cursor() == Some(super::CursorType::Text)
                })
            });
            if claims {
                return true;
            }
            if id == source {
                break;
            }
        }
        false
    }

    /// Turns on what the tree does for drag and drop without a modifier asking: long
    /// presses reach widgets as [`Event::LongPress`]. A widget of your own that handles
    /// them calls it when it is built. Every `draggable` and `on_drop` does the same.
    pub fn use_drag_and_drop(&mut self) {
        self.dnd = Some(&DRIVER);
    }

    /// Sends files dragged in from other applications to the widget under them, as
    /// [`Event::FilesHovered`] and [`Event::FilesDropped`]. A widget of your own that
    /// handles these calls it when it is built, as `drop_zone` does.
    ///
    /// In a browser only `drop_zone` hears of files: build one in your application.
    pub fn use_file_drop(&mut self) {
        self.file_drop = Some(&FILE_DRIVER);
    }

    /// A host reports one of the files being dragged over its window. Call
    /// [`deliver_files`](Self::deliver_files) after the events of the same turn.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn file_hovered(&mut self, path: PathBuf) {
        if let Some(driver) = self.file_drop {
            (driver.note)(self, Some(path), false);
        }
    }

    /// A host reports one dropped file. Without any place for files it goes to the root
    /// as [`Event::FileDropped`] at once.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn file_dropped(&mut self, path: PathBuf) {
        match self.file_drop {
            Some(driver) => (driver.note)(self, Some(path), true),
            None => self.dispatch_event(&Event::FileDropped(path)),
        }
    }

    /// The files left the window without being dropped.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn files_cancelled(&mut self) {
        if let Some(driver) = self.file_drop {
            (driver.note)(self, None, false);
        }
    }

    /// Whether [`deliver_files`](Self::deliver_files) has anything to do, so that a
    /// host only asks where the pointer is when it matters.
    pub fn files_waiting(&self) -> bool {
        self.file_drop.is_some_and(|driver| (driver.waiting)(self))
    }

    /// Sends the files reported so far, together, with the pointer at `pos`. Returns
    /// whether files still hover, so that a host that can follow the pointer calls
    /// again soon.
    pub fn deliver_files(&mut self, pos: Point) -> bool {
        match self.file_drop {
            Some(driver) => (driver.deliver)(self, pos),
            None => false,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn note_file(&mut self, path: Option<PathBuf>, dropped: bool) {
        let Some(path) = path else {
            self.files = None;
            self.dispatch_event(&Event::DragLeave);
            return;
        };
        let file = PickedFile::from_path(path);
        let noted = self.files.get_or_insert_with(|| Box::new(Files::default()));
        let Some(files) = noted.downcast_mut::<Files>() else {
            return;
        };
        if dropped {
            files.dropped.push(file);
        } else {
            files.hovering.push(file);
            files.at = None;
        }
    }

    /// What the page told of, with places of its own.
    #[cfg(target_arch = "wasm32")]
    fn deliver_noted_files(&mut self, _: Point) -> bool {
        use crate::host::page::{self, FileNews};
        for news in page::take_news() {
            match news {
                FileNews::Over(pos, files) => {
                    self.dispatch_event(&Event::FilesHovered { pos, files })
                }
                FileNews::Left => self.dispatch_event(&Event::DragLeave),
                FileNews::Dropped(pos, files) => {
                    self.dispatch_event(&Event::FilesDropped { pos, files })
                }
            }
            page::set_wanted(self.file_target.is_some());
        }
        false
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn deliver_noted_files(&mut self, pos: Point) -> bool {
        let noted = self.files.take().map(|noted| noted.downcast::<Files>());
        let Some(Ok(mut files)) = noted else {
            return false;
        };
        if !files.dropped.is_empty() {
            let files = std::mem::take(&mut files.dropped).into();
            self.dispatch_event(&Event::FilesDropped { pos, files });
            return false;
        }
        if files.at.replace(pos) != Some(pos) {
            let hovering = files.hovering.clone().into();
            self.dispatch_event(&Event::FilesHovered {
                pos,
                files: hovering,
            });
        }
        self.files = Some(files);
        true
    }

    /// Arms the innermost `draggable` view under a press.
    fn arm_at(&mut self, pos: Point) {
        if self.drag.is_some() {
            return;
        }
        let found = self.hit_test(pos).and_then(|hit| {
            self.ancestor_path(hit).into_iter().find_map(|id| {
                let arm = self.nodes.get(id)?.props.drag.as_deref()?.arm?;
                self.can_interact(id).then_some((id, arm))
            })
        });
        if let Some((id, arm)) = found {
            arm(self, id, pos);
        }
    }

    /// A finger went down at `pos`: send [`Event::LongPress`] if it stays.
    pub(crate) fn arm_long_press(&mut self, pos: Point) {
        self.long_press = self.dnd.map(|_| (pos, None));
    }

    pub(crate) fn disarm_long_press(&mut self) {
        self.long_press = None;
    }

    /// Returns when to be called again.
    fn fire_long_press(&mut self, now: Duration) -> Option<Duration> {
        let (start, deadline) = self.long_press.take()?;
        let at = deadline.unwrap_or_else(|| now + self.finger.hold.unwrap_or(LONG_PRESS));
        if now < at {
            self.long_press = Some((start, Some(at)));
            return Some(at);
        }
        if let Some((Some(hit), pos)) = self.pressed_point(start) {
            self.pointer = pos;
            self.keep_pointer = false;
            self.set_touching(true);
            let text = |id| {
                let widget = self.nodes.get(id).and_then(|n| n.widget.as_ref());
                widget.is_some_and(|w| w.cursor() == Some(super::CursorType::Text))
            };
            if text(hit) && self.focused != Some(hit) {
                self.set_focus(Some(hit));
            }
            let taken = self.bubble_event(hit, &Event::LongPress { pos }) == Propagation::Stop;
            if !self.keep_pointer {
                self.arm_at(pos);
            }
            if let Some(mut drag) = self.drag.take()
                && drag.begin(self)
            {
                self.drag = Some(drag);
            } else if self.touch_menus() {
                if taken {
                    self.long_press_taken();
                } else {
                    self.long_pressed(pos);
                }
            }
            self.set_touching(false);
        }
        self.process_reactive_updates();
        None
    }

    /// What is under the pointer of a drag. Previews and tooltips are not.
    fn drag_hit(&self, pos: Point) -> Option<NodeId> {
        let floor = modal_floor(&self.overlays);
        (floor.unwrap_or(0)..self.overlays.len())
            .rev()
            .filter(|&i| !self.overlays[i].is_passive())
            .find_map(|i| self.hit_test_overlay_at(i, pos))
            .or_else(|| match floor {
                Some(_) => None,
                None => self.hit_test_node(self.root?, pos),
            })
    }

    fn drag_scroll(&mut self, pos: Point, event: &Event) -> bool {
        self.drag_hit(pos)
            .is_some_and(|hit| self.bubble_event(hit, event) == Propagation::Stop)
    }

    fn move_popup(&mut self, popup: PopupHandle, to: Point) {
        if let Some(overlay) = self.overlays.iter_mut().find(|o| o.handle == popup) {
            overlay.anchor = to.into();
            self.needs_layout = true;
        }
    }

    pub(super) fn hover_changed(&mut self, node: NodeId, over: bool) {
        let handler = self
            .nodes
            .get(node)
            .and_then(|n| n.props.drag.as_deref()?.on_drag_over.clone());
        if let Some(handler) = handler {
            (handler.borrow_mut())(over);
        }
    }

    pub(super) fn leave_target(&mut self, node: NodeId, modifier: bool) {
        if modifier {
            self.hover_changed(node, false);
        }
        if self.nodes.contains_key(node) {
            self.dispatch_direct(node, &Event::DragLeave);
        }
        self.needs_paint = true;
    }

    /// Finds the target of hovering or dropped files. Dropped ones that none takes go
    /// to the root.
    fn route_files(&mut self, pos: Point, event: &Event) {
        let target = self.hit_test(pos).and_then(|hit| {
            self.ancestor_path(hit).into_iter().find(|&id| {
                self.can_interact(id) && self.dispatch_direct(id, event) == Propagation::Stop
            })
        });
        let old = std::mem::replace(&mut self.file_target, target);
        if old != target {
            if let Some(old) = old {
                self.leave_target(old, true);
            }
            if let Some(new) = target {
                self.hover_changed(new, true);
            }
            self.needs_paint = true;
        }
        if let Event::FilesDropped { files, .. } = event {
            if target.is_none()
                && let Some(root) = self.root
            {
                for path in files.iter().filter_map(PickedFile::path) {
                    self.dispatch_direct(root, &Event::FileDropped(path.to_owned()));
                }
            }
            self.end_files();
        }
    }

    fn end_files(&mut self) {
        if let Some(old) = self.file_target.take() {
            self.leave_target(old, true);
        }
    }

    /// The name a dragged node goes by: its accessible label, or the first text in it.
    fn drag_label(&self, id: NodeId) -> String {
        let Some(node) = self.nodes.get(id) else {
            return String::new();
        };
        if let Some(label) = &node.props.accessible_label {
            return label.clone();
        }
        #[cfg(feature = "a11y")]
        if let Some(label) = node
            .widget
            .as_ref()
            .and_then(|w| w.accessibility(node.bounds, node.flags))
            .and_then(|n| n.label().map(str::to_owned))
        {
            return label;
        }
        let mut stack: SmallVec<[NodeId; 8]> = smallvec![id];
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let text = node.cached_paint.commands().iter().find_map(|c| match c {
                crate::render::RenderCommand::DrawText { text, .. } => Some(text.clone()),
                _ => None,
            });
            if let Some(text) = text {
                return text;
            }
            stack.extend(node.children.iter().rev().copied());
        }
        String::new()
    }

    /// The part of a node that its ancestors do not clip away.
    fn visible_rect(&self, id: NodeId) -> Option<Rect> {
        let mut visible = self.nodes.get(id)?.bounds;
        let mut child = id;
        while let Some(parent_id) = self.nodes.get(child).and_then(|n| n.parent) {
            let parent = &self.nodes[parent_id];
            let index = parent.children.iter().position(|&c| c == child)?;
            let clip = parent
                .widget
                .as_ref()
                .and_then(|w| w.child_clip(parent.bounds, index))
                .map(|c| c.rect)
                .or(parent.props.cached_clip_to_bounds.then_some(parent.bounds));
            if let Some(clip) = clip {
                visible = visible.intersect(clip);
            }
            child = parent_id;
        }
        (visible.width() > 0.0 && visible.height() > 0.0).then_some(visible)
    }

    /// What is drawn over the tree while something is dragged over it.
    fn paint_drop_marks(&mut self, list: &mut RenderList, theme: &Theme) {
        if let Some(old) = self.drop_ink.take() {
            self.add_dirty_rect(old);
        }
        let mut cx = PaintCx::with_theme(list, self.dpi_scale, theme);
        let drag = self.drag.as_ref().and_then(|d| d.paint(self, &mut cx));
        // Files outline only a node that asked for it, as `drop_zone` does.
        let files = self.file_target.and_then(|id| {
            let outline = self.nodes.get(id)?.props.drag.as_deref()?.outline?;
            outline(self, id, &mut cx)
        });
        if let Some(ink) = drag.into_iter().chain(files).reduce(|a, b| a.union(b)) {
            self.drop_ink = Some(ink);
            self.add_dirty_rect(ink);
        }
    }
}

/// Outlines a drop target. Returns what it drew over.
pub(super) fn paint_outline(tree: &UiTree, id: NodeId, cx: &mut PaintCx<'_>) -> Option<Rect> {
    let rect = tree.visible_rect(id)?;
    let theme = cx.theme();
    let width = f64::from(theme.button.focus_width);
    let inside = rect.inflate(-width * 0.5, -width * 0.5);
    cx.stroke_rounded_rect(
        RoundedRect::from_rect(inside, f64::from(theme.metrics.radius)),
        theme.colors.accent,
        width,
    );
    Some(rect.inflate(1.0, 1.0))
}

/// The plus or arrow beside the pointer that says a drop would copy or link.
fn paint_badge(at: Point, effect: DragDropEffects, cx: &mut PaintCx<'_>) -> Rect {
    let theme = cx.theme();
    let size = f64::from(theme.metrics.icon_size);
    let at = at + Vec2::new(PREVIEW_OFFSET.x, -size * 0.25);
    let rect = Rect::from_origin_size(at, Size::new(size, size));
    let c = rect.center();
    let arm = size * 0.25;
    let ink = theme.colors.on_accent;
    cx.fill_rounded_rect(
        RoundedRect::from_rect(rect, size * 0.5),
        theme.colors.accent,
    );
    let mut line = |x0: f64, y0: f64, x1: f64, y1: f64| {
        let from = Point::new(c.x + x0, c.y + y0);
        cx.draw_line(from, Point::new(c.x + x1, c.y + y1), ink, 1.5);
    };
    if effect == DragDropEffects::COPY {
        line(-arm, 0.0, arm, 0.0);
        line(0.0, -arm, 0.0, arm);
    } else {
        // An arrow up and to the right: a shortcut.
        line(-arm, arm, arm, -arm);
        line(arm, -arm, 0.0, -arm);
        line(arm, -arm, arm, 0.0);
    }
    rect
}

/// An app's own preview.
struct Built(Builder);

impl View for Built {
    fn build(self, tree: &mut UiTree) -> NodeId {
        (self.0)(tree)
    }
}

/// The default preview: a small floating card with one line of text.
struct Chip {
    label: String,
}

impl View for Chip {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        const LONGEST: usize = 40;
        if let Some((end, _)) = self.label.char_indices().nth(LONGEST) {
            self.label.truncate(end);
            self.label.push('…');
        }
        tree.insert_widget(self, SmallVec::new())
    }
}

impl Widget for Chip {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let (style, pad) = (theme.typography.label, theme.metrics.gap_field);
        let text = cx.measure_text_styled(
            &self.label,
            f64::from(style.size),
            &FontSpec::new(FontFamily::default(), style.weight),
        );
        let pad = f64::from(pad);
        constraints.constrain(Size::new(text.width + pad * 2.0, text.height + pad))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = cx.theme();
        let (c, style) = (theme.colors, theme.typography.label);
        let radius = f64::from(theme.metrics.radius);
        let pad = f64::from(theme.metrics.gap_field);
        let shadow = bounds + Vec2::new(0.0, 2.0);
        cx.fill_rounded_rect(
            RoundedRect::from_rect(shadow, radius),
            c.shadow.with_alpha(40),
        );
        let shape = RoundedRect::from_rect(bounds, radius);
        cx.fill_rounded_rect(shape, c.surface_raised);
        cx.stroke_rounded_rect(shape, c.hairline, 1.0);
        let origin = Point::new(bounds.x0 + pad, bounds.y0 + pad * 0.5);
        cx.draw_text_styled(
            self.label.clone(),
            origin,
            f64::from(style.size),
            FontSpec::new(FontFamily::default(), style.weight),
            c.text,
        );
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(2.0, 4.0)
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn blocks_outside_press(&self) -> bool {
        false
    }
}
