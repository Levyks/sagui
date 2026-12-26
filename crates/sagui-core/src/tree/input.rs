//! Hit-testing, event routing, bubbling, and pending action execution for `UiTree`.

use super::overlay::modal_floor;
use super::{FocusPlace, NodeFlags, PendingAction, UiTree, WindowCommand, press};
use crate::event::{Event, Key, Modifiers, MouseButton, Propagation};
use crate::geometry::{Point, Rect};
use crate::id::NodeId;
use crate::system::PickedFile;
use smallvec::SmallVec;

impl UiTree {
    /// Hit-tests the deepest node containing `point` (checking overlays first, respecting clip rects).
    #[inline(never)]
    pub fn hit_test(&self, point: Point) -> Option<NodeId> {
        self.visual_hit(point).filter(|&id| self.can_interact(id))
    }

    // Disabled widgets occlude anything behind them. Only passive events such
    // as scrolling or tooltip movement can continue to an enabled ancestor.
    pub(super) fn visual_hit(&self, point: Point) -> Option<NodeId> {
        let top = self.hit_test_raised(point);
        top.or_else(|| self.hit_test_overlays(point)).or_else(|| {
            // Nothing behind a modal popup is under the pointer.
            match modal_floor(&self.overlays) {
                Some(_) => None,
                None => self.hit_test_node(self.root?, point),
            }
        })
    }

    fn passive_hit(&self, point: Point) -> Option<NodeId> {
        let mut hit = self.visual_hit(point)?;
        while self.nodes[hit].flags.contains(NodeFlags::DISABLED) {
            hit = self.nodes[hit].parent?;
        }
        Some(hit)
    }

    pub(super) fn hit_test_raised(&self, point: Point) -> Option<NodeId> {
        self.raised
            .iter()
            .rev()
            .filter(|&&id| self.is_shown(id))
            .find_map(|&id| self.hit_test_node(id, point))
    }

    fn hit_test_overlays(&self, point: Point) -> Option<NodeId> {
        (modal_floor(&self.overlays).unwrap_or(0)..self.overlays.len())
            .rev()
            .find_map(|index| self.hit_test_overlay_at(index, point))
    }

    /// A popup is a surface even when its content paints nothing, so a press on its
    /// empty space must not count as outside it. Passive bubbles opt out.
    pub(super) fn hit_test_overlay_at(&self, index: usize, point: Point) -> Option<NodeId> {
        let id = self.overlays[index].node;
        self.hit_test_node(id, point).or_else(|| {
            let node = self.nodes.get(id)?;
            let surface = node.props.cached_visible
                && node.bounds.contains(point)
                && node
                    .widget
                    .as_ref()
                    .is_some_and(|w| w.blocks_outside_press());
            surface.then_some(id)
        })
    }

    pub(super) fn hit_test_node(&self, id: NodeId, point: Point) -> Option<NodeId> {
        let node = self.nodes.get(id)?;
        if !node.props.cached_visible {
            return None;
        }
        if node
            .widget
            .as_ref()
            .is_some_and(|w| w.hit_test_overlay(node.bounds, point))
        {
            return Some(id);
        }
        // Children are traversed regardless of whether the point is inside this node's
        // own bounds: painting does not implicitly clip children, so hit-testing must
        // not either — otherwise visible overflow content becomes impossible to click,
        // and paint/hit-test disagree (MewUI has the same contract: elements overflow
        // their parents unless explicitly clipped, and hit-testing follows the visual).
        // The ONLY hit-test clipping is the explicit per-child clip below.
        // Per-child clips must agree with painting: a point outside the child's clip
        // cannot hit that child (MewUI enforces the same per control, e.g. ScrollViewer
        // rejects points outside the viewport even when children extend beyond it).
        for (idx, &child) in node.children.iter().enumerate().rev() {
            if !node.widget.as_ref().is_none_or(|w| w.is_child_visible(idx)) {
                continue;
            }
            let child_allowed = node
                .widget
                .as_ref()
                .and_then(|w| w.child_clip(node.bounds, idx))
                .map(|c| c.rect)
                .or(if node.props.cached_clip_to_bounds {
                    Some(node.bounds)
                } else {
                    None
                })
                .is_none_or(|clip| clip.contains(point));
            if child_allowed && let Some(hit) = self.hit_test_node(child, point) {
                return Some(hit);
            }
        }
        // The node itself can only be the hit target when the point is inside its own
        // bounds (children above may still be hit outside them). A widget that paints
        // nothing opts out, unless the node carries a cursor or tooltip of its own.
        let passes_through = node.widget.as_ref().is_some_and(|w| !w.hit_test_visible())
            && node.props.drag.is_none()
            && node.props.cursor.is_none()
            && node.props.tooltip.is_none();
        if passes_through || !node.bounds.contains(point) {
            return None;
        }
        Some(id)
    }

    /// Applies pending reactive and layout changes, so input hits what is current.
    #[inline(never)]
    pub(super) fn prepare_dispatch(&mut self) {
        self.process_reactive_updates();
        if self.needs_layout && self.viewport != crate::geometry::Size::ZERO {
            self.layout(self.viewport);
        }
    }

    /// Routes an input event through hit-testing, focus/hover/press tracking, and bubbling.
    pub fn dispatch_event(&mut self, event: &Event) {
        self.prepare_dispatch();
        self.event_used = false;
        self.before_event(event);
        self.pointer_rested =
            matches!(*event, Event::PointerMove { pos, .. } if pos == self.pointer);
        if let Event::PointerMove { pos, .. }
        | Event::PointerDown { pos, .. }
        | Event::PointerUp { pos, .. } = *event
        {
            self.pointer = pos;
        }
        // Before a drag, which may swallow the event, has its say. `rest` is the
        // press this event belongs to, while the pointer has stayed where it was.
        let mut rest = None;
        match *event {
            Event::PointerMove { pos, .. } | Event::PointerUp { pos, .. } => {
                let released = match *event {
                    Event::PointerUp { button, .. } => Some(button),
                    _ => None,
                };
                if let Some(press) = &mut self.press
                    && released.is_none_or(|button| button == press.button)
                {
                    press.rested &= pos.distance(press.pos) < press::SLOP;
                    if press.rested && (released.is_some() || self.pressed == Some(press.target)) {
                        rest = Some((*press, pos));
                    }
                    if released.is_some() {
                        self.press = None;
                    }
                }
            }
            Event::PointerWheel { .. } | Event::PointerPan { .. } => self.scrolled_under_press(),
            _ => {}
        }
        if self.gesture_event(event) {
            self.process_reactive_updates();
            return;
        }
        // A pointer at rest is where the pressed node has gone to.
        let rest = rest.map(|(press, pos)| (press.target, self.moved_with(&press, pos)));
        let moved;
        let event = match (rest, event) {
            (Some((_, pos)), &Event::PointerMove { modifiers, .. }) => {
                moved = Event::PointerMove { pos, modifiers };
                &moved
            }
            (
                Some((_, pos)),
                &Event::PointerUp {
                    button, modifiers, ..
                },
            ) => {
                moved = Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                };
                &moved
            }
            _ => event,
        };

        match *event {
            Event::PointerMove { pos, .. } => {
                let hit = self.passive_hit(pos);
                // A pointer at rest stays on what it pressed, wherever that went.
                if rest.is_none() {
                    self.set_hovered(hit);
                }
                self.tooltip_pointer(Some(self.pointer));
                // If a node is currently pressed (pointer capture), route drags to it even outside its bounds.
                if let Some(target) = self.pressed.or(hit) {
                    self.bubble_event(target, event);
                }
                if let Some(held) = self.autoscroll {
                    (held.run)(self, None);
                }
            }
            Event::PointerDown {
                pos,
                button,
                mut click_count,
                modifiers,
            } => {
                // A press means the user knows what this is.
                self.hide_tooltip();
                // Clicking outside open popups dismisses them first, from the top
                // down to the one under the pointer.
                if self
                    .popups
                    .is_some_and(|layer| (layer.dismiss_outside)(self, pos))
                {
                    self.cancel_pointer_capture();
                    // In a browser the press did something here: stay.
                    self.event_used |= matches!(button, MouseButton::Back | MouseButton::Forward);
                    return;
                }
                let hit = self.hit_test(pos);
                // Decided before the widgets hear of the press, which may move things.
                let leaves = button == MouseButton::Left && self.press_leaves_focus(pos, hit);
                self.focus_asked = false;
                // Recorded before the focus moves, which may change the layout.
                let press = hit.map(|id| self.press_on(id, pos, button));
                if button == MouseButton::Left {
                    if let Some(old) = self.pressed.take() {
                        if let Some(node) = self.nodes.get_mut(old) {
                            node.flags.remove(NodeFlags::PRESSED);
                        }
                        self.mark_node_paint_dirty(old);
                    }
                    if let Some(target) = hit {
                        if let Some(node) = self.nodes.get_mut(target) {
                            node.flags.insert(NodeFlags::PRESSED);
                        }
                        self.mark_node_paint_dirty(target);
                        self.pressed = Some(target);
                        if let Some(focusable) = self.press_focus(target) {
                            self.set_focus(Some(focusable));
                        }
                    }
                    self.needs_paint = true;
                } else if button == MouseButton::Right
                    && let Some(focusable) = hit.and_then(|id| self.press_focus(id))
                {
                    // Keyboard shortcuts must act on what the context menu acts on.
                    self.set_focus(Some(focusable));
                }
                // After a press already under way, if any, was given up.
                self.press = press;
                if let Some(press) = press {
                    if click_count > 1 {
                        click_count = self.click_count(&press, click_count);
                    }
                    self.last_click = Some((press.target, press.parent, click_count));
                }
                let event = &Event::PointerDown {
                    pos,
                    button,
                    click_count,
                    modifiers,
                };
                if let Some(native) = self.native.take() {
                    native.press(self, hit);
                }
                self.keep_pointer = false;
                let popups = self.has_open_popups();
                self.autoscroll = None;
                let taken = hit.is_some_and(|id| self.bubble_event(id, event) == Propagation::Stop);
                // A widget that took the press or moved the focus has had its say.
                if leaves && !taken && !self.focus_asked {
                    self.blur_to(pos, hit);
                }
                // A browser leaves the page by these unless something here
                // took them.
                if matches!(button, MouseButton::Back | MouseButton::Forward) {
                    let forward = button == MouseButton::Forward;
                    let moved = !taken && self.history_keys.is_some_and(|keys| keys(self, forward));
                    self.event_used = popups || taken || moved;
                }
                if button == MouseButton::Left
                    && !self.keep_pointer
                    && let Some(driver) = self.dnd
                {
                    (driver.press)(self, pos);
                }
            }
            Event::PointerUp { pos, button, .. } => {
                let hit = self.hit_test(pos);
                let target = if button == MouseButton::Left {
                    let prev_pressed = self.pressed.take();
                    if let Some(old) = prev_pressed {
                        if let Some(node) = self.nodes.get_mut(old) {
                            node.flags.remove(NodeFlags::PRESSED);
                        }
                        self.mark_node_paint_dirty(old);
                        self.needs_paint = true;
                    }
                    // A release never starts a new gesture. If another target
                    // now covers the pressed point, cancel instead of activating.
                    if let Some(old) = prev_pressed
                        && rest.is_none()
                        && hit != Some(old)
                        && self.nodes[old].bounds.contains(pos)
                    {
                        self.pressed = Some(old);
                        self.cancel_pointer_capture();
                        None
                    } else {
                        prev_pressed
                    }
                } else {
                    rest.map_or(hit, |(target, _)| Some(target))
                };
                if let Some(target) = target
                    && self.is_shown(target)
                {
                    self.bubble_event(target, event);
                }
            }
            Event::PointerWheel { pos, .. }
            | Event::PointerPan { pos, .. }
            | Event::Pinch { pos, .. } => {
                if let Some(target) = self.passive_hit(pos) {
                    self.event_used = self.bubble_event(target, event) == Propagation::Stop;
                }
            }
            Event::KeyDown { key, modifiers } => {
                self.in_key_event = true;
                self.route_key(event, key, modifiers);
                self.in_key_event = false;
            }
            Event::KeyUp { .. }
            | Event::TextInput(_)
            | Event::Ime(_)
            | Event::ReplaceText { .. } => {
                let start = self.menu_owner().or(self.focused).or(self.root);
                if let Some(start) = start {
                    self.bubble_event(start, event);
                }
            }
            Event::PointerCancel => self.cancel_pointer_capture(),
            // The pointer left the window, or a finger was lifted.
            Event::PointerLeave => {
                self.set_hovered(None);
                self.tooltip_pointer(None);
            }
            // Sent by the tree itself, to the widgets concerned.
            Event::PendingChange
            | Event::FocusGained
            | Event::FocusLost
            | Event::DragStart
            | Event::DragOver(_)
            | Event::Drop(_)
            | Event::DragEnd { .. }
            | Event::DragScroll { .. }
            | Event::LongPress { .. }
            | Event::PanEnd { .. }
            | Event::MoveSelection { .. }
            | Event::TextTools { .. } => {}
            Event::DragLeave => {
                if let Some(driver) = self.file_drop {
                    (driver.end)(self);
                }
            }
            Event::FilesHovered { pos, .. } => {
                if let Some(driver) = self.file_drop {
                    (driver.route)(self, pos, event);
                }
            }
            Event::FilesDropped { pos, ref files } => {
                let taken = self
                    .file_drop
                    .is_some_and(|driver| (driver.route)(self, pos, event));
                if !taken && let Some(root) = self.root {
                    for path in files.iter().filter_map(PickedFile::path) {
                        self.dispatch_direct(root, &Event::FileDropped(path.to_owned()));
                    }
                }
                if let Some(driver) = self.file_drop {
                    (driver.end)(self);
                }
            }
            Event::FileDropped(_) => {
                if let Some(root) = self.root {
                    self.dispatch_direct(root, event);
                }
            }
        }

        self.process_reactive_updates();
    }

    /// The focused widget moved something by `key`: from now on it shows where the
    /// keyboard is, though it was a press that gave it the focus. Text shows a caret.
    fn show_focus_after(&mut self, key: Key, modifiers: Modifiers) {
        let moves = matches!(
            key,
            Key::Left
                | Key::Right
                | Key::Up
                | Key::Down
                | Key::Home
                | Key::End
                | Key::PageUp
                | Key::PageDown
        );
        let command = modifiers.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::META);
        let Some(id) = self
            .focused
            .filter(|&id| moves && !command && self.finger.taken_by == Some(id))
        else {
            return;
        };
        if let Some(node) = self.nodes.get_mut(id)
            && !node.flags.contains(NodeFlags::FOCUS_VISIBLE)
            && node.widget.as_ref().and_then(|w| w.cursor()) != Some(super::CursorType::Text)
        {
            node.flags.insert(NodeFlags::FOCUS_VISIBLE);
            self.mark_node_paint_dirty(id);
        }
    }

    fn route_key(&mut self, event: &Event, key: Key, modifiers: Modifiers) {
        // A menu that has the keyboard comes before the widget still holding the focus.
        if self.popup_owner_without_focus().is_none()
            && let Some(id) = self.focused.filter(|&id| self.can_interact(id))
            && let Some(widget) = self.nodes.get_mut(id).and_then(|n| n.widget.as_mut())
            && widget.preview_key(key, modifiers)
        {
            self.hide_tooltip();
            self.event_used = true;
            return;
        }
        if key == Key::Escape {
            let closed = self.popups.is_some_and(|layer| (layer.escape)(self));
            self.hide_tooltip();
            if closed {
                self.event_used = true;
                return;
            }
        }
        let chord = crate::command::KeyChord::new(key, modifiers);
        if let crate::command::InputMapMatch::Matched(cmd_id) = self.input_map.feed(chord)
            && self.command_router.execute(&cmd_id)
        {
            self.event_used = true;
            return;
        }
        let menu = self.menu_owner();
        let (mut handled, inside_popup) = self
            .popups
            .map_or((false, false), |layer| (layer.key)(self, key, modifiers));
        if !handled {
            // Explicit command bindings win. Otherwise choose the first
            // eligible owner in this focus scope, preferring the focused one.
            if self.shortcuts_apply()
                && let Some((_, action)) = self
                    .action_bindings
                    .iter()
                    .filter(|(id, action)| {
                        self.can_interact(*id)
                            && self
                                .focus_scopes
                                .last()
                                .is_none_or(|(root, _)| self.is_descendant_of(*id, *root))
                            && action.is_enabled()
                            && action.key() == Some(chord)
                    })
                    .min_by_key(|(id, _)| Some(*id) != self.focused)
                && action.invoke()
            {
                self.event_used = true;
                return;
            }
            // A widget focused inside the popup has already seen the key.
            let start = menu.or(self.focused).or(self.root);
            if !inside_popup && let Some(start) = start {
                handled = self.bubble_event(start, event) == Propagation::Stop;
                if handled && Some(start) == self.focused && menu.is_none() {
                    self.show_focus_after(key, modifiers);
                }
            }
            if !handled
                && modifiers == Modifiers::ALT
                && matches!(key, Key::Left | Key::Right)
                && let Some(keys) = self.history_keys
            {
                handled = keys(self, key == Key::Right);
            }
        }
        self.event_used = handled || key == Key::Tab;
        if !handled && key == Key::Tab {
            self.tab_focus(modifiers.contains(Modifiers::SHIFT));
        }
    }

    /// The menu or tool bar whose open popup has the keyboard: the press that
    /// opened it left the focus elsewhere, where the keys must not end up.
    fn menu_owner(&self) -> Option<NodeId> {
        let focused = self.focused?;
        let mut owner = self.popup_owner_without_focus()?;
        // Past the menus of submenus, to what opened the first of them.
        while self.focus_keeper(owner).is_none() {
            owner = self.opener_of_popup_around(owner)?;
        }
        (!self.is_descendant_of(focused, owner)).then_some(owner)
    }

    /// Moves the hover to `hit`, telling every node that lost it.
    #[inline(never)]
    pub(super) fn set_hovered(&mut self, hit: Option<NodeId>) {
        // One that took the place of a removed view inside it is not marked yet.
        let marked = |id| {
            self.nodes
                .get(id)
                .is_some_and(|n| n.flags.contains(NodeFlags::HOVERED))
        };
        if hit == self.hovered && hit.is_none_or(marked) {
            return;
        }
        let old_path = self
            .hovered
            .map(|id| self.ancestor_path(id))
            .unwrap_or_default();
        let new_path = hit.map(|id| self.ancestor_path(id)).unwrap_or_default();
        // Not every node of the path is marked: it would redraw the page for each
        // widget the pointer crosses.
        for &id in old_path.iter().chain(&new_path) {
            if let Some(node) = self.nodes.get_mut(id) {
                let over = hit == Some(id)
                    || node.flags.contains(NodeFlags::FOCUSABLE) && new_path.contains(&id);
                if node.flags.contains(NodeFlags::HOVERED) != over {
                    node.flags.set(NodeFlags::HOVERED, over);
                    self.mark_node_paint_dirty(id);
                }
            }
        }
        self.hovered = hit;
        for id in old_path {
            if !new_path.contains(&id) {
                self.dispatch_direct(id, &Event::PointerLeave);
                // A tooltip ends when the pointer leaves the widget showing it.
                if let Some(o) = self.overlays.last()
                    && o.is_passive()
                    && o.owner == Some(id)
                {
                    let handle = o.handle;
                    self.close_popup(handle);
                }
            }
        }
        self.needs_paint = true;
    }

    /// Whether the last wheel step or key press that was dispatched did something:
    /// scrolled, or reached a widget or shortcut that took it. A host that shares
    /// the input, as a page in a browser does, keeps the rest for itself.
    pub fn event_used(&self) -> bool {
        self.event_used
    }

    /// Pans the content under `target` (the node hit when the pan began) by a finger movement
    /// in DIPs. Returns whether anything scrolled.
    pub fn dispatch_pan(&mut self, target: NodeId, pos: Point, delta_x: f64, delta_y: f64) -> bool {
        self.prepare_dispatch();
        self.scrolled_under_press();
        let event = Event::PointerPan {
            pos,
            delta_x,
            delta_y,
        };
        if let Some((owner, pan)) = self.finger.pan_owner {
            return (pan.moved)(self, owner, &event);
        }
        // Virtualized or dynamic content may have been replaced since the pan began.
        let target = Some(target)
            .filter(|&id| self.can_interact(id))
            .or_else(|| self.hit_test(pos));
        let scrolled = target.is_some_and(|id| self.bubble_event(id, &event) == Propagation::Stop);
        self.process_reactive_updates();
        scrolled
    }

    /// Whether a widget at `pos` wants a finger drag starting there for itself (see
    /// [`Widget::claims_touch_drag`](super::Widget::claims_touch_drag)).
    pub fn claims_touch_drag(&self, pos: Point, dx: f64, dy: f64) -> bool {
        self.hit_test(pos).is_some_and(|hit| {
            self.ancestor_path(hit).into_iter().any(|id| {
                self.nodes.get(id).is_some_and(|node| {
                    node.widget
                        .as_ref()
                        .is_some_and(|w| w.claims_touch_drag(pos, dx, dy, node.bounds))
                })
            })
        })
    }

    pub(super) fn ancestor_path(&self, start: NodeId) -> SmallVec<[NodeId; 16]> {
        let mut path = SmallVec::new();
        let mut cur = Some(start);
        while let Some(id) = cur {
            path.push(id);
            cur = self.nodes.get(id).and_then(|n| n.parent);
        }
        path
    }

    /// Whether a press that no widget takes should take the focus away: it hits
    /// nothing focusable, and nothing that keeps the focus where it is.
    fn press_leaves_focus(&self, pos: Point, hit: Option<NodeId>) -> bool {
        let Some(target) = hit else {
            // A disabled control under the pointer keeps it.
            return self.visual_hit(pos).is_none_or(|id| self.can_interact(id));
        };
        self.nearest_focusable(target).is_none()
            && self.focus_keeper(target).is_none()
            // A tooltip, or a popup that leaves the focus on its opener.
            && !self.in_popup_without_focus(target)
    }

    /// The nearest of `target` and its ancestors that keeps a press from taking
    /// the focus from what has it.
    fn focus_keeper(&self, target: NodeId) -> Option<NodeId> {
        self.ancestor_path(target).into_iter().find(|&id| {
            self.raised.contains(&id)
                || self.nodes.get(id).is_some_and(|node| {
                    node.widget
                        .as_ref()
                        .is_some_and(|w| w.keeps_focus_on_press(self.pointer, node.bounds))
                })
        })
    }

    /// Takes the focus away for a press at `pos`: Tab goes on from there.
    fn blur_to(&mut self, pos: Point, hit: Option<NodeId>) {
        let root = hit
            .and_then(|id| self.ancestor_path(id).last().copied())
            .or(self.root);
        let popup = self.overlays.iter().find(|o| Some(o.node) == root);
        // The opener of a popup pressed in is still in use.
        let within = popup.and_then(|o| o.owner);
        self.set_focus_within(None, false, within);
        self.covered_focus = None;
        self.focus_start = hit.or(root).and_then(|id| self.place_at(id, pos));
    }

    /// The place in the tree of the point `pos`, looking from `id` down.
    fn place_at(&self, mut id: NodeId, pos: Point) -> Option<FocusPlace> {
        let mut place = self.place_of(id)?;
        while let Some(node) = self.nodes.get(id) {
            let shown = |&child: &NodeId| {
                self.nodes
                    .get(child)
                    .filter(|n| n.props.cached_visible)
                    .map(|n| n.bounds)
            };
            let children = &node.children;
            if let Some(at) = children
                .iter()
                .rposition(|c| shown(c).is_some_and(|b| b.contains(pos)))
            {
                place.path.push(at);
                id = children[at];
                continue;
            }
            // Between children: before the first that comes after the point.
            if !children.is_empty() {
                let next = children.iter().position(|c| {
                    shown(c).is_some_and(|b| b.y0 > pos.y || (b.y1 > pos.y && b.x0 > pos.x))
                });
                place.path.push(next.unwrap_or(children.len()));
            }
            break;
        }
        Some(place)
    }

    /// Where a press on `target` moves the focus to, if anywhere.
    ///
    /// Next to a widget that [keeps the focus](super::Widget::keeps_focus_on_press),
    /// such as a tool bar button or a scroll bar, it stays on what has it.
    /// Inside a [`PopupFocus::KeepOwner`](super::PopupFocus) popup it stays on the
    /// opener, so that pressing a button in a dropdown does not take the focus from
    /// its field. A widget that takes text (it reports an IME caret) still gets it,
    /// and so does anything once the focus is inside the popup.
    pub(super) fn press_focus(&self, target: NodeId) -> Option<NodeId> {
        let focusable = self.nearest_focusable(target)?;
        let node = self.nodes.get(focusable)?;
        let widget = node.widget.as_ref()?;
        // The scroll bar or gutter of a text field is not its text.
        if self.focused.is_some_and(|id| id != focusable)
            && widget.keeps_focus_on_press(self.pointer, node.bounds)
        {
            return None;
        }
        if widget.ime_cursor_area(node.bounds).is_some() {
            return Some(focusable);
        }
        if self.popup_keeps_focus_from(target) {
            return None;
        }
        if !widget.wants_focus_on_press()
            && let Some(focused) = self.focused.filter(|&id| id != focusable)
            && let Some(keeper) = self.focus_keeper(target)
            // Within one tool bar the focus moves as anywhere.
            && !(focusable != keeper
                && self.is_descendant_of(focusable, keeper)
                && self.is_descendant_of(focused, keeper))
        {
            return None;
        }
        Some(focusable)
    }

    fn nearest_focusable(&self, start: NodeId) -> Option<NodeId> {
        let mut cur = Some(start);
        while let Some(id) = cur {
            let node = self.nodes.get(id)?;
            if node.flags.contains(NodeFlags::FOCUSABLE)
                && !node.flags.contains(NodeFlags::DISABLED)
            {
                return Some(id);
            }
            cur = node.parent;
        }
        None
    }

    pub(super) fn dispatch_direct(&mut self, id: NodeId, event: &Event) -> Propagation {
        let (mut widget, bounds, flags) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return Propagation::Continue;
            };
            let Some(widget) = node.widget.take() else {
                return Propagation::Continue;
            };
            (widget, node.bounds, node.flags)
        };

        let (prop, requested_layout, requested_paint, pending_actions) =
            self.call_with_cx(id, |cx| widget.event(cx, event, bounds, flags));

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
        self.finish_dispatch(id, requested_layout, requested_paint, pending_actions);
        prop
    }

    pub(super) fn dispatch_focus_left(&mut self, id: NodeId) {
        let Some(mut widget) = self.nodes.get_mut(id).and_then(|n| n.widget.take()) else {
            return;
        };
        let ((), layout, paint, actions) = self.call_with_cx(id, |cx| widget.focus_left(cx));
        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = Some(widget);
        }
        self.finish_dispatch(id, layout, paint, actions);
    }

    pub(super) fn finish_dispatch(
        &mut self,
        id: NodeId,
        requested_layout: bool,
        requested_paint: Option<Rect>,
        pending_actions: Vec<PendingAction>,
    ) {
        if requested_layout {
            // Dirty the node and its ancestors so `measure_node` doesn't return the
            // cached size: widgets that rebuild text metrics in `measure` must re-run.
            self.mark_layout_dirty(id);
            self.mark_node_paint_dirty(id);
        } else if let Some(area) = requested_paint {
            self.mark_node_area_dirty(id, area);
        }
        let mut popups = Vec::new();
        for action in pending_actions {
            match action {
                PendingAction::Focus(target) => {
                    let keyboard = self.in_key_event;
                    // Also when it changes nothing, such as blurring while a
                    // move is between its two halves.
                    self.focus_moves = self.focus_moves.wrapping_add(1);
                    self.set_focus_inner(target, keyboard);
                }
                PendingAction::Reveal(id) => {
                    self.reveal_focus = Some(id);
                    self.needs_paint = true;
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
                PendingAction::StartDrag(start) => start(self, id),
                PendingAction::AllowDrop(effect) => self.drop_allowed = Some(effect),
                PendingAction::KeepPointer => self.keep_pointer = true,
                PendingAction::Autoscroll(run) => self.start_autoscroll(id, run),
                PendingAction::Announce(text) => self.announce(text),
                PendingAction::Haptic(haptic) => self.finger.haptic = Some(haptic),
                PendingAction::CapturePan(end) => self.finger.pan_owner = Some((id, end)),
                popup => popups.push(popup),
            }
        }
        self.apply_popup_actions(id, popups);
    }

    /// Scrolling under a pointer at rest does not carry its press along.
    fn scrolled_under_press(&mut self) {
        if let Some(press) = &mut self.press {
            press.rested = false;
        }
    }

    pub(super) fn bubble_event(&mut self, start: NodeId, event: &Event) -> Propagation {
        let mut path: SmallVec<[NodeId; 16]> = SmallVec::new();
        let mut cur = Some(start);
        while let Some(id) = cur {
            path.push(id);
            cur = self.nodes.get(id).and_then(|n| n.parent);
        }

        for id in path {
            if self.can_interact(id) && self.dispatch_direct(id, event) == Propagation::Stop {
                self.finger.taken_by = Some(id);
                return Propagation::Stop;
            }
        }
        Propagation::Continue
    }
}
