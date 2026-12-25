//! Native view slots: a rectangle in the layout that a system view (a web page,
//! a video surface) covers. The tree knows nothing about what is in it; it only
//! says where it goes, which part of it shows, and who has the keyboard.
//!
//! The platform draws such a view above the window's own pixels, so what sagui
//! draws over the slot (popups, tooltips, toasts) is cut out of the view instead.
//!
//! An app without a slot links none of this: the tree only reaches it through
//! [`Natives`], a trait object made by [`native_view`].

use super::overlay::Dismiss;
use super::{AnyView, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use crate::color::Color;
use crate::event::Event;
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::{NodeId, SignalId};
use crate::localization::Localization;
use crate::reactive::{self, FxHashSet, ReactiveScope, RwSignal};
use crate::render::PaintCx;
use smallvec::{SmallVec, smallvec};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

/// Space between the slot's edge and the view, where the focus ring is drawn.
const RING: f64 = 2.0;

/// Part of a view that must not cover what is under it.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct NativeHole {
    pub rect: Rect,
    pub corner_radius: f64,
}

/// Where a native view goes. Rectangles are in window coordinates, in DIPs.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct NativePlacement {
    /// The whole view, also the parts scrolled out of sight.
    pub bounds: Rect,
    /// The part of `bounds` to show.
    pub clip: Rect,
    /// Parts of `clip` covered by popups, tooltips and toasts.
    pub holes: Vec<NativeHole>,
    /// Always `false` until the view has said it is [ready](NativeEvents::ready).
    pub visible: bool,
    /// `false` while a press on the view belongs to the window instead, because it
    /// closes a popup.
    pub input: bool,
    pub scale: f64,
    /// The theme's surface colour, to show before the view has drawn.
    pub background: Color,
}

impl NativeHole {
    /// A hole with corners of `corner_radius`.
    ///
    /// ```compile_fail
    /// use sagui_core::geometry::Rect;
    /// use sagui_core::tree::NativeHole;
    /// let hole = NativeHole { rect: Rect::ZERO, corner_radius: 0. };
    /// ```
    pub fn new(rect: Rect, corner_radius: f64) -> Self {
        Self {
            rect,
            corner_radius,
        }
    }
}

impl NativePlacement {
    /// A view shown whole at `bounds`: no holes, visible, taking input, at a scale
    /// of 1, on white. Change the fields that differ, to test
    /// [`NativeView::place`] without a window.
    ///
    /// ```compile_fail
    /// use sagui_core::geometry::Rect;
    /// use sagui_core::color::Color;
    /// use sagui_core::tree::NativePlacement;
    /// let placement = NativePlacement {
    ///     bounds: Rect::ZERO,
    ///     clip: Rect::ZERO,
    ///     holes: Vec::new(),
    ///     visible: true,
    ///     input: true,
    ///     scale: 1.,
    ///     background: Color::WHITE,
    /// };
    /// ```
    pub fn new(bounds: Rect) -> Self {
        Self {
            bounds,
            clip: bounds,
            holes: Vec::new(),
            visible: true,
            input: true,
            scale: 1.0,
            background: Color::WHITE,
        }
    }
}

/// How focus came to a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NativeFocus {
    /// Tab: start at the first thing inside.
    First,
    /// Shift+Tab: start at the last thing inside.
    Last,
    /// Anything else.
    Restore,
}

/// A view made by a [`NativeContent`]. Dropping it destroys it.
pub trait NativeView {
    /// Called when the placement changes, and after [`NativeEvents::changed`].
    fn place(&mut self, placement: &NativePlacement);
    /// Moves the system's keyboard focus into the view.
    fn take_focus(&mut self, how: NativeFocus);
    /// Gives the system's keyboard focus back to the window, if the view has it.
    fn release_focus(&mut self);
}

/// What a slot holds.
pub trait NativeContent: 'static {
    /// Makes the view, the first time the slot shows and again on a retry. It may
    /// finish later: the slot is loading until [`NativeEvents::ready`]. `host` is
    /// what the platform host draws into: the winit host passes its
    /// `Arc<winit::window::Window>`; headless hosts pass `()`.
    fn attach(
        &self,
        host: &dyn Any,
        events: NativeEvents,
        placement: &NativePlacement,
    ) -> Result<Box<dyn NativeView>, String>;
}

/// What a slot shows in place of its view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NativeStatus {
    /// The system view is still being made or is loading its content.
    Loading,
    /// The system view shows its content.
    Ready,
    Failed,
}

/// What a [cover](NativeSlot::cover) is built from.
pub struct NativeCover<'a> {
    /// `Loading` or `Failed`.
    pub status: NativeStatus,
    /// The locale of the tree.
    pub localization: &'a Localization,
    /// Drops the view and attaches the content again.
    pub retry: Rc<dyn Fn()>,
}

type Cover = Rc<dyn Fn(&NativeCover<'_>) -> AnyView>;

enum NativeEvent {
    Ready,
    Failed,
    Changed,
    Focused,
    Leave { back: bool },
    Retry,
}

type Queue = Rc<RefCell<Vec<(NodeId, NativeEvent)>>>;

/// How a view tells the tree what happened in it. Callable at any time on the UI
/// thread, also from inside a system callback.
#[derive(Clone)]
pub struct NativeEvents {
    id: NodeId,
    queue: Queue,
    wake: RwSignal<u32>,
}

impl NativeEvents {
    /// The view can be shown.
    pub fn ready(&self) {
        self.send(NativeEvent::Ready);
    }

    /// The view cannot be shown. It is dropped and the slot offers a retry.
    pub fn failed(&self) {
        self.send(NativeEvent::Failed);
    }

    /// The view wants [`NativeView::place`] called again, such as when something it
    /// was waiting for has arrived.
    pub fn changed(&self) {
        self.send(NativeEvent::Changed);
    }

    /// Drops the view and attaches the content again, as the cover's retry does.
    pub fn retry(&self) {
        self.send(NativeEvent::Retry);
    }

    /// The view took the keyboard by itself, such as by a click in it.
    pub fn focused(&self) {
        self.send(NativeEvent::Focused);
    }

    /// Tab (or Shift+Tab, `back`) went past the end of the view.
    pub fn leave(&self, back: bool) {
        self.send(NativeEvent::Leave { back });
    }

    fn send(&self, event: NativeEvent) {
        self.queue.borrow_mut().push((self.id, event));
        self.wake.update(|n| *n += 1);
    }
}

/// The tree's way into the slots. Only [`NativeState`] implements it, so none of
/// that is linked until a slot is made.
pub(super) trait Natives {
    fn poll(self: Box<Self>, tree: &mut UiTree);
    fn sync(self: Box<Self>, tree: &mut UiTree, host: &dyn Any);
    fn press(self: Box<Self>, tree: &mut UiTree, hit: Option<NodeId>);
    /// The window has the keyboard again.
    fn refocus(&mut self, focused: Option<NodeId>);
    fn slots(&mut self) -> &mut Vec<Slot>;
    fn events(&self, id: NodeId) -> Option<NativeEvents>;
}

pub(super) struct Slot {
    id: NodeId,
    content: Rc<dyn NativeContent>,
    view: Option<Box<dyn NativeView>>,
    status: RwSignal<NativeStatus>,
    placed: Option<NativePlacement>,
    /// The view was told to take the keyboard, or took it itself.
    focused: bool,
    /// To be given the keyboard again, though the tree never lost it.
    retake: bool,
}

struct NativeState {
    slots: Vec<Slot>,
    queue: Queue,
    wake: (ReactiveScope, RwSignal<u32>),
}

impl UiTree {
    /// Places the native views. A host calls it after painting and before it
    /// presents the frame; `host` is what [`NativeContent::attach`] receives. It
    /// does nothing in a tree that never had a slot.
    #[inline]
    pub fn sync_native_views(&mut self, host: &dyn Any) {
        if let Some(native) = self.native.take() {
            native.sync(self, host);
        }
    }

    /// A host calls it when its window gets the keyboard back, so that a view that
    /// had it gets it again.
    #[inline]
    pub fn refocus_native_view(&mut self) {
        if let Some(native) = &mut self.native {
            native.refocus(self.focused);
            self.needs_paint = true;
        }
    }

    fn put_natives(&mut self, mut native: Box<NativeState>) {
        native.slots.retain(|s| self.nodes.contains_key(s.id));
        // A slot mounted while the slots were out, such as in a popup.
        if let Some(mut other) = self.native.take() {
            native.slots.append(other.slots());
        }
        self.native = Some(native);
    }

    fn add_slot(&mut self, slot: Slot) {
        let native = self.native.get_or_insert_with(|| {
            let mut scope = ReactiveScope::new();
            let signal = scope.run(|| reactive::signal(0));
            Box::new(NativeState {
                slots: Vec::new(),
                queue: Queue::default(),
                wake: (scope, signal),
            })
        });
        native.slots().push(slot);
    }

    fn set_slot_focusable(&mut self, id: NodeId, focusable: bool) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.flags.set(NodeFlags::FOCUSABLE, focusable);
        }
        if !focusable && self.focused == Some(id) {
            self.set_focus(None);
        }
        self.mark_node_paint_dirty(id);
        self.needs_a11y = true;
    }

    /// The part of the slot's window that everything holding it lets show.
    fn placement(&self, id: NodeId) -> NativePlacement {
        let node = &self.nodes[id];
        let bounds = node.bounds.inset(-RING);
        let mut clip = bounds.intersect(Rect::from_origin_size(Point::ORIGIN, self.viewport));
        let mut covered = false;
        let mut top = id;
        while let Some(parent_id) = self.nodes[top].parent {
            let parent = &self.nodes[parent_id];
            let own = parent
                .children
                .iter()
                .position(|&c| c == top)
                .and_then(|i| parent.widget.as_ref()?.child_clip(parent.bounds, i))
                .map(|c| c.rect)
                .or(parent.props.cached_clip_to_bounds.then_some(parent.bounds));
            if let Some(own) = own {
                clip = clip.intersect(own);
            }
            covered |= parent.widget.as_ref().is_some_and(|w| w.blocks_children());
            top = parent_id;
        }
        // Overlays are painted in order, after the root.
        let above = self
            .overlays
            .iter()
            .position(|o| o.node == top)
            .map_or(0, |i| i + 1);
        let mut visible =
            !covered && self.is_shown(id) && clip.width() >= 1.0 && clip.height() >= 1.0;
        let mut input = !node.flags.contains(NodeFlags::DISABLED);
        let mut holes = Vec::new();
        let radius = f64::from(self.theme.floating.radius);
        let mut cut = |rect: Rect| {
            if rect.intersect(clip).area() > 0.0 {
                holes.push(NativeHole {
                    rect,
                    corner_radius: radius,
                });
            }
        };
        for overlay in &self.overlays[above..] {
            // A dimmed backdrop cannot be drawn over a system view, so a dialog
            // hides it.
            visible &= !overlay.is_modal();
            input &= overlay.is_passive() || overlay.dismiss() != Dismiss::Light;
            cut(self.nodes[overlay.node].bounds);
        }
        // What is kept above popups, such as toasts, covers what it holds.
        for &raised in &self.raised {
            if self.is_descendant_of(id, raised) || !self.is_shown(raised) {
                continue;
            }
            for &child in &self.nodes[raised].children {
                cut(self.nodes[child].bounds);
            }
        }
        NativePlacement {
            bounds,
            clip,
            holes,
            visible,
            input,
            scale: self.dpi_scale,
            background: self.theme.colors.surface,
        }
    }
}

impl NativeState {
    fn slot(&mut self, id: NodeId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id)
    }

    fn run_events(&mut self, tree: &mut UiTree) {
        let events = std::mem::take(&mut *self.queue.borrow_mut());
        if events.is_empty() {
            return;
        }
        for (id, event) in events {
            let Some(slot) = self.slot(id).filter(|_| tree.nodes.contains_key(id)) else {
                continue;
            };
            match event {
                NativeEvent::Ready => {
                    slot.status.set(NativeStatus::Ready);
                    slot.placed = None;
                    tree.set_slot_focusable(id, true);
                }
                NativeEvent::Failed => {
                    slot.view = None;
                    slot.focused = false;
                    slot.status.set(NativeStatus::Failed);
                    tree.set_slot_focusable(id, false);
                }
                NativeEvent::Retry => {
                    slot.view = None;
                    slot.focused = false;
                    slot.placed = None;
                    slot.status.set(NativeStatus::Loading);
                    tree.set_slot_focusable(id, false);
                }
                NativeEvent::Changed => {
                    slot.placed = None;
                    tree.mark_node_paint_dirty(id);
                }
                NativeEvent::Focused => {
                    slot.focused = true;
                    // Also reported when the tree sent the focus in itself; a ring
                    // shown for that stays.
                    if tree.focused != Some(id) {
                        tree.dismiss_popups();
                        tree.set_focus(Some(id));
                    }
                }
                NativeEvent::Leave { back } => {
                    // Hand the keyboard back first; with nothing else to focus the
                    // next sync sends it in again from the other end.
                    slot.focused = false;
                    if let Some(view) = &mut slot.view {
                        view.release_focus();
                    }
                    tree.set_focus(Some(id));
                    tree.in_key_event = true;
                    tree.tab_focus(back);
                    tree.in_key_event = false;
                }
            }
        }
        // Wakes a sleeping host once more, now that there is something to draw.
        self.wake.1.update(|n| *n += 1);
    }

    fn place_all(&mut self, tree: &mut UiTree, host: &dyn Any) {
        // Release before taking, so that focus can move from one view to another.
        for slot in &mut self.slots {
            if slot.focused && tree.focused != Some(slot.id) {
                slot.focused = false;
                if let Some(view) = &mut slot.view {
                    view.release_focus();
                }
            }
        }
        for slot in &mut self.slots {
            if !tree.nodes.contains_key(slot.id) {
                continue;
            }
            let mut placement = tree.placement(slot.id);
            let status = slot.status.get_untracked();
            if slot.view.is_none() {
                // Nothing that costs a browser engine starts before it shows.
                if !placement.visible || status == NativeStatus::Failed {
                    continue;
                }
                let events = NativeEvents {
                    id: slot.id,
                    queue: self.queue.clone(),
                    wake: self.wake.1,
                };
                match slot.content.attach(host, events.clone(), &placement) {
                    Ok(view) => slot.view = Some(view),
                    Err(_) => {
                        events.failed();
                        continue;
                    }
                }
            }
            placement.visible &= status == NativeStatus::Ready;
            let visible = placement.visible;
            // A hidden view gives the keyboard up, and gets it again when shown.
            slot.focused &= visible;
            let retake = std::mem::take(&mut slot.retake);
            let Some(view) = &mut slot.view else { continue };
            if slot.placed.as_ref() != Some(&placement) {
                view.place(&placement);
                slot.placed = Some(placement);
            }
            if (!slot.focused || retake) && visible && tree.focused == Some(slot.id) {
                slot.focused = true;
                let by_key = tree.nodes[slot.id].flags.contains(NodeFlags::FOCUS_VISIBLE);
                view.take_focus(match (by_key, tree.tab_back) {
                    (false, _) => NativeFocus::Restore,
                    (true, false) => NativeFocus::First,
                    (true, true) => NativeFocus::Last,
                });
            }
        }
    }
}

impl Natives for NativeState {
    fn poll(mut self: Box<Self>, tree: &mut UiTree) {
        self.slots.retain(|s| tree.nodes.contains_key(s.id));
        self.run_events(tree);
        tree.put_natives(self);
    }

    fn sync(mut self: Box<Self>, tree: &mut UiTree, host: &dyn Any) {
        self.slots.retain(|s| tree.nodes.contains_key(s.id));
        self.run_events(tree);
        self.place_all(tree, host);
        tree.put_natives(self);
    }

    /// A press anywhere else takes the focus off a slot, as a press outside an
    /// iframe does: the system would otherwise leave the keyboard in the view.
    fn press(self: Box<Self>, tree: &mut UiTree, hit: Option<NodeId>) {
        let hit = hit.and_then(|id| tree.press_focus(id));
        let focused = tree.focused;
        if hit != focused && self.slots.iter().any(|s| Some(s.id) == focused) {
            tree.set_focus(None);
        }
        tree.put_natives(self);
    }

    fn refocus(&mut self, focused: Option<NodeId>) {
        // Still counted as having it, so that it is released if the focus moves
        // on before the next frame.
        if let Some(slot) = focused.and_then(|id| self.slot(id)) {
            slot.retake = true;
        }
    }

    fn slots(&mut self) -> &mut Vec<Slot> {
        &mut self.slots
    }

    fn events(&self, id: NodeId) -> Option<NativeEvents> {
        Some(NativeEvents {
            id,
            queue: self.queue.clone(),
            wake: self.wake.1,
        })
    }
}

/// A slot for a native view. It fills the width it is given and is 150 DIP tall
/// unless sized. Once its view is ready it takes part in Tab order like one
/// control.
pub fn native_view(content: impl NativeContent) -> NativeSlot {
    NativeSlot {
        content: Rc::new(content),
        cover: None,
    }
}

/// See [`native_view`].
pub struct NativeSlot {
    content: Rc<dyn NativeContent>,
    cover: Option<Cover>,
}

impl NativeSlot {
    /// What to show while the view is loading or after it failed, centred in the
    /// slot. Without it the slot is left blank.
    pub fn cover<V: View + 'static>(
        mut self,
        cover: impl Fn(&NativeCover<'_>) -> V + 'static,
    ) -> Self {
        self.cover = Some(Rc::new(move |cx| {
            let view = cover(cx);
            super::ViewExt::boxed(view)
        }));
        self
    }
}

impl View for NativeSlot {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let status = reactive::signal(NativeStatus::Loading);
        let id = tree.insert_widget(
            SlotWidget {
                status,
                cover: self.cover,
                shown: None,
                localization: None,
                size: Size::ZERO,
            },
            SmallVec::new(),
        );
        tree.add_slot(Slot {
            id,
            content: self.content,
            view: None,
            status,
            placed: None,
            focused: false,
            retake: false,
        });
        id
    }
}

struct SlotWidget {
    status: RwSignal<NativeStatus>,
    cover: Option<Cover>,
    /// The status the cover was last built for.
    shown: Option<NativeStatus>,
    localization: Option<Localization>,
    size: Size,
}

impl Widget for SlotWidget {
    fn localization_changed(&mut self, localization: &Localization) {
        self.localization = Some(localization.clone());
        if self.shown.take().is_some() {
            self.status.update(|_| {});
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (now, deps) = reactive::track_reads(|| self.status.get());
        (self.cover.is_some() && self.shown != Some(now), deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let status = self.status.get_untracked();
        let (Some(cover), Some(localization)) = (&self.cover, &self.localization) else {
            return false;
        };
        if self.shown == Some(status) {
            return false;
        }
        self.shown = Some(status);
        let children = if status == NativeStatus::Ready {
            SmallVec::new()
        } else {
            let wake = tree.native_events(self_id);
            let retry: Rc<dyn Fn()> = Rc::new(move || {
                if let Some(events) = &wake {
                    events.send(NativeEvent::Retry);
                }
            });
            let cx = NativeCover {
                status,
                localization,
                retry,
            };
            let view = cover(&cx);
            smallvec![tree.mount(|tree| view.build(tree))]
        };
        tree.replace_children(self_id, children);
        true
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            300.0
        };
        let size = constraints.constrain(Size::new(width, 150.0));
        if let Some(&cover) = children.first() {
            self.size = cx.measure_child(cover, BoxConstraints::loose(size));
        }
        size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&cover) = children.first() {
            let origin = bounds.center() - self.size.to_vec2() * 0.5;
            cx.arrange_child(cover, Rect::from_origin_size(origin, self.size));
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        cx.fill_rect(bounds, theme.colors.surface);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rect(bounds.inset(-RING / 2.0), theme.colors.focus_ring, RING);
        }
    }

    /// A plain group, so that the view's own tree is found beside it.
    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<crate::accesskit::Node> {
        Some(crate::accesskit::Node::new(crate::accesskit::Role::Group))
    }

    fn event(
        &mut self,
        cx: &mut super::Cx<'_>,
        event: &Event,
        _: Rect,
        _: NodeFlags,
    ) -> crate::event::Propagation {
        if matches!(event, Event::FocusGained | Event::FocusLost) {
            cx.request_paint();
        }
        crate::event::Propagation::Continue
    }
}

impl UiTree {
    fn native_events(&mut self, id: NodeId) -> Option<NativeEvents> {
        let native = self.native.as_mut()?;
        native.events(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Key, Modifiers, MouseButton};
    use crate::tree::{ChildClip, PopupFocus, PopupOptions};
    use smallvec::smallvec;

    #[derive(Default)]
    struct Log {
        attached: u32,
        /// Does not say it is ready by itself.
        slow: bool,
        dropped: u32,
        placed: Option<NativePlacement>,
        focus: Vec<String>,
        events: Option<NativeEvents>,
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<Log>>);

    struct FakeView(Fake);

    impl Drop for FakeView {
        fn drop(&mut self) {
            self.0.0.borrow_mut().dropped += 1;
        }
    }

    impl NativeView for FakeView {
        fn place(&mut self, placement: &NativePlacement) {
            self.0.0.borrow_mut().placed = Some(placement.clone());
        }
        fn take_focus(&mut self, how: NativeFocus) {
            self.0.0.borrow_mut().focus.push(format!("{how:?}"));
        }
        fn release_focus(&mut self) {
            self.0.0.borrow_mut().focus.push("release".into());
        }
    }

    impl NativeContent for Fake {
        fn attach(
            &self,
            _: &dyn Any,
            events: NativeEvents,
            _: &NativePlacement,
        ) -> Result<Box<dyn NativeView>, String> {
            let mut log = self.0.borrow_mut();
            log.attached += 1;
            if !log.slow {
                events.ready();
            }
            log.events = Some(events);
            Ok(Box::new(FakeView(self.clone())))
        }
    }

    #[cfg(feature = "locale-en")]
    struct Missing;

    #[cfg(feature = "locale-en")]
    impl NativeContent for Missing {
        fn attach(
            &self,
            _: &dyn Any,
            _: NativeEvents,
            _: &NativePlacement,
        ) -> Result<Box<dyn NativeView>, String> {
            Err("no engine".into())
        }
    }

    /// A focusable 100 by 40 box.
    struct Plain;

    impl Widget for Plain {
        fn initial_flags(&self) -> NodeFlags {
            NodeFlags::FOCUSABLE
        }
        fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
            c.constrain(Size::new(100.0, 40.0))
        }
        fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    }

    /// Stacks its children from `-scroll` and clips them to the first 100 DIP.
    struct Scroll(f64);

    impl Widget for Scroll {
        fn measure(
            &mut self,
            cx: &mut TreeLayoutCx<'_>,
            children: &[NodeId],
            c: BoxConstraints,
        ) -> Size {
            for &child in children {
                cx.measure_child(child, BoxConstraints::loose(Size::new(200.0, 1000.0)));
            }
            c.constrain(Size::new(200.0, 300.0))
        }
        fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], b: Rect) {
            let heights = [40.0, 150.0, 40.0];
            let mut y = b.y0 - self.0;
            for (&child, height) in children.iter().zip(heights) {
                cx.arrange_child(child, Rect::new(b.x0, y, b.x0 + 200.0, y + height));
                y += height;
            }
        }
        fn child_clip(&self, b: Rect, _: usize) -> Option<ChildClip> {
            Some(ChildClip {
                rect: Rect::new(b.x0, b.y0, b.x1, b.y0 + 100.0),
                corner_radius: 0.0,
            })
        }
        fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    }

    struct Ui {
        tree: UiTree,
        fake: Fake,
        before: NodeId,
        slot: NodeId,
        after: NodeId,
    }

    impl Ui {
        fn new(scroll: f64) -> Self {
            Self::with(scroll, Fake::default())
        }

        fn with(scroll: f64, fake: Fake) -> Self {
            let mut tree = UiTree::new();
            let before = tree.insert_widget(Plain, smallvec![]);
            let slot = native_view(fake.clone()).build(&mut tree);
            let after = tree.insert_widget(Plain, smallvec![]);
            let root = tree.insert_widget(Scroll(scroll), smallvec![before, slot, after]);
            tree.set_root(root);
            let mut ui = Self {
                tree,
                fake,
                before,
                slot,
                after,
            };
            ui.frame();
            ui.frame();
            ui
        }

        fn frame(&mut self) {
            self.tree.tick_timers(Default::default());
            self.tree.layout(Size::new(200.0, 300.0));
            self.tree.paint(&mut Default::default());
            self.tree.sync_native_views(&());
        }

        fn placed(&self) -> NativePlacement {
            self.fake.0.borrow().placed.clone().expect("placed")
        }

        fn focus_log(&self) -> Vec<String> {
            std::mem::take(&mut self.fake.0.borrow_mut().focus)
        }

        fn tab(&mut self, back: bool) {
            let modifiers = if back {
                Modifiers::SHIFT
            } else {
                Modifiers::empty()
            };
            self.tree.dispatch_event(&Event::KeyDown {
                key: Key::Tab,
                modifiers,
            });
            self.frame();
        }

        fn events(&self) -> NativeEvents {
            self.fake.0.borrow().events.clone().expect("attached")
        }

        fn popup(&mut self, at: Point, options: PopupOptions) {
            let owner = Some(self.before);
            self.tree.show_popup(owner, at, options, Popup);
            self.frame();
        }
    }

    struct Popup;

    impl View for Popup {
        fn build(self, tree: &mut UiTree) -> NodeId {
            tree.insert_widget(Plain, smallvec![])
        }
    }

    #[test]
    fn the_view_is_cut_to_what_the_scroll_area_shows() {
        let ui = Ui::new(0.0);
        let placed = ui.placed();
        assert_eq!(placed.bounds, Rect::new(2.0, 42.0, 198.0, 188.0));
        assert_eq!(placed.clip, Rect::new(2.0, 42.0, 198.0, 100.0));
        assert!(placed.visible && placed.input && placed.holes.is_empty());
    }

    #[test]
    fn a_view_that_does_not_show_is_not_made() {
        let ui = Ui::new(250.0);
        assert_eq!(ui.fake.0.borrow().attached, 0);
    }

    #[test]
    fn a_popup_cuts_a_hole_and_takes_the_presses() {
        let mut ui = Ui::new(0.0);
        ui.popup(Point::new(20.0, 50.0), PopupOptions::new());
        let placed = ui.placed();
        assert_eq!(placed.holes.len(), 1);
        assert_eq!(placed.holes[0].rect.origin(), Point::new(20.0, 54.0));
        assert!(placed.visible && !placed.input);
        ui.tree.close_popups();
        ui.frame();
        assert!(ui.placed().holes.is_empty() && ui.placed().input);
    }

    #[test]
    fn a_tooltip_like_popup_leaves_the_presses_to_the_view() {
        let mut ui = Ui::new(0.0);
        ui.popup(
            Point::new(20.0, 50.0),
            PopupOptions::new().focus(PopupFocus::None),
        );
        assert_eq!(ui.placed().holes.len(), 1);
        assert!(ui.placed().input);
    }

    #[test]
    fn a_modal_popup_hides_the_view() {
        let mut ui = Ui::new(0.0);
        ui.popup(Point::new(20.0, 200.0), PopupOptions::new().modal());
        assert!(!ui.placed().visible);
    }

    #[test]
    fn tab_goes_into_the_view_from_either_end_and_out_again() {
        let mut ui = Ui::new(0.0);
        ui.tree.set_focus(Some(ui.before));
        ui.tab(false);
        assert_eq!(ui.tree.focused(), Some(ui.slot));
        assert_eq!(ui.focus_log(), ["First"]);
        ui.events().leave(false);
        ui.frame();
        assert_eq!(ui.tree.focused(), Some(ui.after));
        assert_eq!(ui.focus_log(), ["release"]);
        ui.tab(true);
        assert_eq!(ui.focus_log(), ["Last"]);
        ui.events().leave(true);
        ui.frame();
        assert_eq!(ui.tree.focused(), Some(ui.before));
        assert_eq!(ui.focus_log(), ["release"]);
    }

    #[test]
    fn focus_the_view_takes_itself_moves_the_trees_focus() {
        let mut ui = Ui::new(0.0);
        ui.tree.set_focus(Some(ui.before));
        ui.events().focused();
        ui.frame();
        assert_eq!(ui.tree.focused(), Some(ui.slot));
        assert_eq!(ui.focus_log(), [] as [&str; 0]);
    }

    #[test]
    fn a_press_beside_the_view_gives_the_keyboard_back() {
        let mut ui = Ui::new(0.0);
        ui.events().focused();
        ui.frame();
        ui.tree.dispatch_event(&Event::PointerDown {
            pos: Point::new(190.0, 290.0),
            button: MouseButton::Left,
            click_count: 1,
            modifiers: Modifiers::empty(),
        });
        ui.frame();
        assert_eq!(ui.tree.focused(), None);
        assert_eq!(ui.focus_log(), ["release"]);
    }

    #[test]
    fn a_removed_slot_drops_its_view() {
        let mut ui = Ui::new(0.0);
        let other = ui.tree.insert_widget(Plain, smallvec![]);
        let old = ui.tree.root.expect("root");
        ui.tree.set_root(other);
        ui.tree.remove_subtree(old);
        ui.frame();
        assert_eq!(ui.fake.0.borrow().dropped, 1);
    }

    #[test]
    fn a_loading_view_is_hidden_and_takes_no_focus() {
        let fake = Fake::default();
        fake.0.borrow_mut().slow = true;
        let mut ui = Ui::with(0.0, fake);
        assert!(!ui.placed().visible);
        ui.tree.set_focus(Some(ui.before));
        ui.tab(false);
        assert_eq!(ui.tree.focused(), Some(ui.after));
        ui.events().ready();
        ui.frame();
        assert!(ui.placed().visible);
        ui.tab(true);
        assert_eq!(ui.tree.focused(), Some(ui.slot));
    }

    // A cover is given the locale, so it needs one.
    #[cfg(feature = "locale-en")]
    #[test]
    fn a_failed_view_is_dropped_and_shows_the_cover_with_a_retry() {
        type Retry = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
        let fake = Fake::default();
        let retry = Retry::default();
        let seen = retry.clone();
        let mut tree = UiTree::new();
        let slot = native_view(fake.clone())
            .cover(move |cx| {
                *seen.borrow_mut() = Some(cx.retry.clone());
                Popup
            })
            .build(&mut tree);
        tree.set_root(slot);
        let frame = |tree: &mut UiTree| {
            tree.tick_timers(Default::default());
            tree.layout(Size::new(200.0, 300.0));
            tree.paint(&mut Default::default());
            tree.sync_native_views(&());
        };
        frame(&mut tree);
        frame(&mut tree);
        assert!(tree.children_of(slot).is_empty());
        let events = fake.0.borrow().events.clone().unwrap();
        events.failed();
        frame(&mut tree);
        assert_eq!(fake.0.borrow().dropped, 1);
        assert_eq!(tree.children_of(slot).len(), 1);
        let again = retry.borrow().clone().unwrap();
        again();
        frame(&mut tree);
        frame(&mut tree);
        assert_eq!(fake.0.borrow().attached, 2);
        assert!(tree.children_of(slot).is_empty());
    }

    #[test]
    fn what_is_kept_above_popups_cuts_a_hole() {
        let mut ui = Ui::new(0.0);
        // As a toast layer: a node over everything, holding the cards.
        let card = ui.tree.insert_widget(Plain, smallvec![]);
        let layer = ui.tree.insert_widget(Scroll(-50.0), smallvec![card]);
        ui.tree.keep_above_popups(layer);
        let old = ui.tree.root.expect("root");
        ui.tree.root = None;
        let root = ui.tree.insert_widget(Stack, smallvec![old, layer]);
        ui.tree.set_root(root);
        ui.frame();
        let placed = ui.placed();
        assert_eq!(placed.holes.len(), 1);
        assert_eq!(placed.holes[0].rect.y0, 50.0);
        assert!(placed.input && placed.visible);
    }

    struct Stack;

    impl Widget for Stack {
        fn measure(
            &mut self,
            cx: &mut TreeLayoutCx<'_>,
            children: &[NodeId],
            c: BoxConstraints,
        ) -> Size {
            for &child in children {
                cx.measure_child(child, c);
            }
            c.constrain(Size::new(200.0, 300.0))
        }
        fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    }

    #[test]
    fn the_window_coming_back_gives_the_view_the_keyboard_again() {
        let mut ui = Ui::new(0.0);
        ui.events().focused();
        ui.frame();
        ui.focus_log();
        ui.tree.refocus_native_view();
        ui.frame();
        assert_eq!(ui.focus_log(), ["Restore"]);
    }

    #[test]
    fn a_press_elsewhere_as_the_window_comes_back_still_releases_the_view() {
        let mut ui = Ui::new(0.0);
        ui.events().focused();
        ui.frame();
        ui.focus_log();
        // Both before the next frame, as when a click activates the window.
        ui.tree.refocus_native_view();
        ui.tree.set_focus(Some(ui.before));
        ui.frame();
        assert_eq!(ui.focus_log(), ["release"]);
    }

    // A cover is given the locale, so it needs one.
    #[cfg(feature = "locale-en")]
    #[test]
    fn content_that_cannot_attach_fails_once_and_does_not_panic() {
        let mut tree = UiTree::new();
        let slot = native_view(Missing).cover(|_| Popup).build(&mut tree);
        tree.set_root(slot);
        for _ in 0..4 {
            tree.tick_timers(Default::default());
            tree.layout(Size::new(200.0, 300.0));
            tree.paint(&mut Default::default());
            tree.sync_native_views(&());
        }
        assert_eq!(tree.children_of(slot).len(), 1);
    }
}
