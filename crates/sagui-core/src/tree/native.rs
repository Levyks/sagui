//! Native view slots: a rectangle in the layout that a system view (a web page,
//! a video surface) covers. The tree knows nothing about what is in it; it only
//! says where it goes, which part of it shows, and who has the keyboard.
//!
//! The platform draws such a view above the window's own pixels, so what sagui
//! draws over the slot (popups, tooltips) is cut out of the view instead.
//!
//! An app without a slot links none of this: the tree only reaches it through a
//! [`Driver`], installed by [`native_view`].

use super::overlay::Dismiss;
use super::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use crate::color::Color;
use crate::event::Event;
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::NodeId;
use crate::reactive::{self, ReactiveScope, RwSignal};
use crate::render::PaintCx;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

/// Space between the slot's edge and the view, where the focus ring is drawn.
const RING: f64 = 2.0;

/// Part of a view that must not cover what is under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeHole {
    pub rect: Rect,
    pub corner_radius: f64,
}

/// Where a native view goes. Rectangles are in window coordinates, in DIPs.
#[derive(Debug, Clone, PartialEq)]
pub struct NativePlacement {
    /// The whole view, also the parts scrolled out of sight.
    pub bounds: Rect,
    /// The part of `bounds` to show.
    pub clip: Rect,
    /// Parts of `clip` covered by popups and tooltips.
    pub holes: Vec<NativeHole>,
    pub visible: bool,
    /// `false` while a press on the view belongs to the window instead, because it
    /// closes a popup.
    pub input: bool,
    pub scale: f64,
    /// The theme's surface colour, to show before the view has drawn.
    pub background: Color,
}

/// How focus came to a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    fn place(&mut self, placement: &NativePlacement);
    /// Moves the system's keyboard focus into the view.
    fn take_focus(&mut self, how: NativeFocus);
    /// Gives the system's keyboard focus back to the window, if the view has it.
    fn release_focus(&mut self);
}

/// What a slot holds.
pub trait NativeContent: 'static {
    /// Makes the view, the first time the slot shows. `host` is what the platform
    /// host draws into: the winit host passes its
    /// `Arc<winit::window::Window>`; headless hosts pass `()`.
    fn attach(
        &self,
        host: &dyn Any,
        events: NativeEvents,
        placement: &NativePlacement,
    ) -> Result<Box<dyn NativeView>, String>;
}

enum NativeEvent {
    Focused,
    Leave { back: bool },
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

pub(super) struct Driver {
    sync: fn(&mut UiTree, &dyn Any),
    poll: fn(&mut UiTree),
    press: fn(&mut UiTree, Option<NodeId>),
}

static DRIVER: Driver = Driver {
    sync: UiTree::sync_slots,
    poll: UiTree::run_native_events,
    press: UiTree::press_beside_slot,
};

struct Slot {
    id: NodeId,
    content: Rc<dyn NativeContent>,
    view: Option<Box<dyn NativeView>>,
    failed: Rc<RefCell<Option<String>>>,
    placed: Option<NativePlacement>,
    /// The view was told to take the keyboard, or took it itself.
    focused: bool,
}

pub(super) struct NativeState {
    driver: &'static Driver,
    slots: Vec<Slot>,
    queue: Queue,
    wake: (ReactiveScope, RwSignal<u32>),
    /// The last Tab went backwards.
    pub(super) back: bool,
}

impl UiTree {
    /// Places the native views. A host calls it after painting and before it
    /// presents the frame; `host` is what [`NativeContent::attach`] receives. It
    /// does nothing in a tree that never had a slot.
    #[inline]
    pub fn sync_native_views(&mut self, host: &dyn Any) {
        if let Some(driver) = self.native.as_ref().map(|n| n.driver) {
            (driver.sync)(self, host);
        }
    }

    pub(super) fn poll_native_views(&mut self) {
        if let Some(driver) = self.native.as_ref().map(|n| n.driver) {
            (driver.poll)(self);
        }
    }

    pub(super) fn native_press(&mut self, hit: Option<NodeId>) {
        if let Some(driver) = self.native.as_ref().map(|n| n.driver) {
            (driver.press)(self, hit);
        }
    }

    fn add_slot(
        &mut self,
        id: NodeId,
        content: Rc<dyn NativeContent>,
        failed: Rc<RefCell<Option<String>>>,
    ) {
        let state = self.native.get_or_insert_with(|| {
            let mut scope = ReactiveScope::new();
            let signal = scope.run(|| reactive::signal(0));
            Box::new(NativeState {
                driver: &DRIVER,
                slots: Vec::new(),
                queue: Queue::default(),
                wake: (scope, signal),
                back: false,
            })
        });
        state.slots.push(Slot {
            id,
            content,
            view: None,
            failed,
            placed: None,
            focused: false,
        });
    }

    /// A press anywhere else takes the focus off a slot, as a press outside an
    /// iframe does: the system would otherwise leave the keyboard in the view.
    fn press_beside_slot(&mut self, hit: Option<NodeId>) {
        let Some(state) = self.native.as_ref() else {
            return;
        };
        let focused = self.focused;
        if hit != focused && state.slots.iter().any(|s| Some(s.id) == focused) {
            self.set_focus(None);
        }
    }

    fn run_native_events(&mut self) {
        let Some(state) = self.native.as_mut() else {
            return;
        };
        state.slots.retain(|s| self.nodes.contains_key(s.id));
        let events = std::mem::take(&mut *state.queue.borrow_mut());
        for (id, event) in events {
            let Some(slot) = self
                .native
                .as_mut()
                .and_then(|n| n.slots.iter_mut().find(|s| s.id == id))
            else {
                continue;
            };
            match event {
                NativeEvent::Focused => {
                    slot.focused = true;
                    // Also reported when the tree sent the focus in itself; a ring
                    // shown for that stays.
                    if self.focused != Some(id) {
                        self.dismiss_popups();
                        self.set_focus(Some(id));
                    }
                }
                NativeEvent::Leave { back } => {
                    // Hand the keyboard back first; with nothing else to focus the
                    // next sync sends it in again from the other end.
                    slot.focused = false;
                    if let Some(view) = &mut slot.view {
                        view.release_focus();
                    }
                    self.set_focus(Some(id));
                    self.in_key_event = true;
                    self.tab_focus(back);
                    self.in_key_event = false;
                }
            }
        }
    }

    fn sync_slots(&mut self, host: &dyn Any) {
        self.run_native_events();
        let Some(mut state) = self.native.take() else {
            return;
        };
        state.slots.retain(|s| self.nodes.contains_key(s.id));
        // Release before taking, so that focus can move from one view to another.
        for slot in &mut state.slots {
            if slot.focused && self.focused != Some(slot.id) {
                slot.focused = false;
                if let Some(view) = &mut slot.view {
                    view.release_focus();
                }
            }
        }
        for slot in &mut state.slots {
            let placement = self.placement(slot.id);
            if slot.view.is_none() {
                // Nothing that costs a browser engine starts before it shows.
                if !placement.visible || slot.failed.borrow().is_some() {
                    continue;
                }
                let events = NativeEvents {
                    id: slot.id,
                    queue: state.queue.clone(),
                    wake: state.wake.1,
                };
                match slot.content.attach(host, events, &placement) {
                    Ok(view) => slot.view = Some(view),
                    Err(error) => {
                        *slot.failed.borrow_mut() = Some(error);
                        self.mark_node_paint_dirty(slot.id);
                        state.wake.1.update(|n| *n += 1);
                        continue;
                    }
                }
            }
            let Some(view) = &mut slot.view else { continue };
            if slot.placed.as_ref() != Some(&placement) {
                view.place(&placement);
                slot.placed = Some(placement);
            }
            if !slot.focused && self.focused == Some(slot.id) {
                slot.focused = true;
                let by_key = self.nodes[slot.id].flags.contains(NodeFlags::FOCUS_VISIBLE);
                view.take_focus(match (by_key, state.back) {
                    (false, _) => NativeFocus::Restore,
                    (true, false) => NativeFocus::First,
                    (true, true) => NativeFocus::Last,
                });
            }
        }
        self.native = Some(state);
    }

    fn placement(&self, id: NodeId) -> NativePlacement {
        let node = &self.nodes[id];
        let bounds = node.bounds.inset(-RING);
        let mut clip = bounds.intersect(Rect::from_origin_size(Point::ORIGIN, self.viewport));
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
            top = parent_id;
        }
        // Overlays are painted in order, after the root.
        let above = self
            .overlays
            .iter()
            .position(|o| o.node == top)
            .map_or(0, |i| i + 1);
        let mut visible = self.is_shown(id) && clip.width() >= 1.0 && clip.height() >= 1.0;
        let mut input = !node.flags.contains(NodeFlags::DISABLED);
        let mut holes = Vec::new();
        let radius = f64::from(self.theme.floating.radius);
        for overlay in &self.overlays[above..] {
            // A dimmed backdrop cannot be drawn over a system view, so a dialog
            // hides it.
            visible &= !overlay.is_modal();
            input &= overlay.is_passive() || overlay.dismiss() != Dismiss::Light;
            let covered = self.nodes[overlay.node].bounds;
            if covered.intersect(clip).area() > 0.0 {
                holes.push(NativeHole {
                    rect: covered,
                    corner_radius: radius,
                });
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

/// A slot for a native view. It fills the width it is given and is 150 DIP tall
/// unless sized, and takes part in Tab order like one control.
pub fn native_view(content: impl NativeContent) -> NativeSlot {
    NativeSlot {
        content: Rc::new(content),
    }
}

/// See [`native_view`].
pub struct NativeSlot {
    content: Rc<dyn NativeContent>,
}

impl View for NativeSlot {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let failed = Rc::new(RefCell::new(None));
        let id = tree.insert_widget(
            SlotWidget {
                failed: failed.clone(),
            },
            Default::default(),
        );
        tree.add_slot(id, self.content, failed);
        id
    }
}

struct SlotWidget {
    failed: Rc<RefCell<Option<String>>>,
}

impl Widget for SlotWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn measure(
        &mut self,
        _: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            300.0
        };
        constraints.constrain(Size::new(width, 150.0))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        cx.fill_rect(bounds.inset(-RING), theme.colors.surface);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            cx.stroke_rect(bounds.inset(-RING / 2.0), theme.colors.focus_ring, RING);
        }
        if let Some(error) = self.failed.borrow().as_deref() {
            cx.draw_text(
                error.to_string(),
                Point::new(bounds.x0 + 8.0, bounds.y0 + 8.0),
                f64::from(theme.typography.body.size),
                theme.colors.danger,
            );
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Key, Modifiers, MouseButton};
    use crate::tree::{ChildClip, PopupFocus, PopupOptions};
    use smallvec::smallvec;

    #[derive(Default)]
    struct Log {
        attached: u32,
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
            log.events = Some(events);
            Ok(Box::new(FakeView(self.clone())))
        }
    }

    struct Missing;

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
            let mut tree = UiTree::new();
            let fake = Fake::default();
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
    fn content_that_cannot_attach_is_tried_once_and_does_not_panic() {
        let mut tree = UiTree::new();
        let slot = native_view(Missing).build(&mut tree);
        tree.set_root(slot);
        for _ in 0..3 {
            tree.layout(Size::new(200.0, 300.0));
            tree.paint(&mut Default::default());
            tree.sync_native_views(&());
        }
        let failed = &tree.native.as_ref().unwrap().slots[0].failed;
        assert_eq!(failed.borrow().as_deref(), Some("no engine"));
    }
}
