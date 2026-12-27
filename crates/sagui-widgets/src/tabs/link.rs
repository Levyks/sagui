//! Tabs that move from one strip to another. Nothing here is linked into an
//! application that does not call `TabControl::linked`.

use super::{Reordering, Report, TabControl, TabControlWidget, TabItem, TabReorder, ToKey, chrome};
use crate::drag::DropEdge;
use sagui_core::event::{
    DragDropEffects, DragEvent, Event, Key, Modifiers, MouseButton, Propagation,
};
use sagui_core::geometry::{Point, Rect};
use sagui_core::held::BoxFn;
use sagui_core::id::NodeId;
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, DragSource, NodeFlags, UiTree};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// A move from one strip of a [`TabLink`] to another that the user asked for.
///
/// Nothing has changed yet: apply it to your data, or ignore it to refuse it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TabMove<K, S = usize> {
    /// The tab to move.
    pub key: K,
    /// The strip it is in.
    pub from: S,
    /// The strip it goes to. Never `from`.
    pub to: S,
    /// The tab of `to` it goes next to, and the side. `None` when that strip is empty.
    /// The neighbour may have the same key as the moved tab, if `to` already shows it.
    pub at: Option<(K, DropEdge)>,
}

impl<K, S> TabMove<K, S> {
    /// The move of `key` to another strip, after its last tab; `at` says where
    /// else.
    pub fn new(key: K, from: S, to: S) -> Self {
        Self {
            key,
            from,
            to,
            at: None,
        }
    }
}

impl<K: Eq, S> TabMove<K, S> {
    /// Takes the moved item out of the list it is in. `None` if it is not there.
    pub fn take_from<T>(&self, list: &mut Vec<T>, key: impl Fn(&T) -> K) -> Option<T> {
        let at = list.iter().position(|item| key(item) == self.key)?;
        Some(list.remove(at))
    }

    /// Puts `item` next to the neighbour, or at the end if that is gone. A list that
    /// already has its key is left as it is and the item is given back, so that it
    /// is neither lost nor there twice.
    #[must_use = "the item comes back if the list already has its key"]
    pub fn insert_into<T>(&self, list: &mut Vec<T>, item: T, key: impl Fn(&T) -> K) -> Option<T> {
        let moved = key(&item);
        if list.iter().any(|other| key(other) == moved) {
            return Some(item);
        }
        let at = self
            .at
            .as_ref()
            .and_then(|(neighbour, edge)| {
                let at = list.iter().position(|other| key(other) == *neighbour)?;
                Some(at + usize::from(*edge == DropEdge::After))
            })
            .unwrap_or(list.len());
        list.insert(at, item);
        None
    }
}

impl<K: Eq> TabMove<K, usize> {
    /// Applies the move to one list of items for each strip, where `from` and `to`
    /// are positions in `groups`. Returns whether it did: not if either is out of
    /// range, the item is gone, or `to` already has its key. Nothing changes then.
    ///
    /// Positions shift when a group is removed. If yours can be, name the strips by
    /// an id and use [`take_from`](Self::take_from) and
    /// [`insert_into`](Self::insert_into).
    pub fn apply<T>(&self, groups: &mut [Vec<T>], key: impl Fn(&T) -> K) -> bool {
        let there = |group: &Vec<T>| group.iter().any(|item| key(item) == self.key);
        if self.from == self.to
            || self.from >= groups.len()
            || !groups.get(self.to).is_some_and(|to| !there(to))
        {
            return false;
        }
        let Some(item) = self.take_from(&mut groups[self.from], &key) else {
            return false;
        };
        // It takes the item: the key was looked for above.
        let _ = self.insert_into(&mut groups[self.to], item, &key);
        true
    }
}

/// What a dragged tab of a linked strip carries, for drop targets of your own, such
/// as `.on_drop(|tab: TabDrag<u32>, info| ..)` on the edge of a page to split it.
pub struct TabDrag<K, S = usize> {
    /// The dragged tab.
    pub key: K,
    /// The strip it is in.
    pub from: S,
    /// Its key in the strip.
    id: String,
    /// Its title, to say where it went.
    name: String,
    source: Weak<Strip<K>>,
    link: Weak<LinkState<K, S>>,
}

/// Strips that take each other's tabs. Made by [`tab_link`] and given to
/// [`TabControl::linked`]. Clones are the same link.
pub struct TabLink<K, S = usize> {
    state: Rc<LinkState<K, S>>,
}

impl<K, S> Clone for TabLink<K, S> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}

/// Connects tab strips, so that a tab can be moved from one to another: by dragging
/// its header (with a finger, after a long press), or with Ctrl+Alt+PageDown and
/// PageUp (Cmd+Option on macOS) on the selected tab, which go to the next and the
/// previous strip in reading order.
///
/// `on_move` is told what to move, once, and nothing changes until your data does.
/// Moves within one strip are not reported here: see [`TabControl::on_reorder`].
pub fn tab_link<K: 'static, S: 'static>(
    on_move: impl FnMut(TabMove<K, S>) + 'static,
) -> TabLink<K, S> {
    TabLink {
        state: Rc::new(LinkState {
            report: RefCell::new(BoxFn::new(Box::new(on_move))),
            strips: Default::default(),
            pending: Default::default(),
        }),
    }
}

type OnMove<K, S> = BoxFn<dyn FnMut(TabMove<K, S>)>;

struct LinkState<K, S> {
    report: RefCell<OnMove<K, S>>,
    strips: RefCell<Vec<(S, Weak<Strip<K>>)>>,
    pending: RefCell<Option<Pending<S>>>,
}

/// What a strip shows of itself to the others of its link.
struct Strip<K> {
    to_key: Rc<ToKey<K>>,
    node: Cell<Option<NodeId>>,
    origin: Cell<Point>,
    keys: RefCell<Vec<String>>,
}

/// A move handed to the application, until the target strip has shown it.
struct Pending<S> {
    to: S,
    id: String,
    name: String,
    keyboard: bool,
    /// Whether it has been said.
    said: bool,
    /// The times a strip has seen it in its tabs.
    seen: u8,
}

impl<K: Clone + 'static> TabControl<K> {
    /// Takes tabs from the other strips of `link` and gives them its own. `strip` is
    /// what the reports call this one: use an id that stays with it if strips can be
    /// added or removed.
    ///
    /// The page of a moved tab is built again in the other strip, so the tabs must
    /// come from [`keyed_tabs`](super::keyed_tabs) or
    /// [`tab_factory_item`](super::tab_factory_item). Signals of your own are kept;
    /// what lives in the page's widgets, such as a scroll position, starts over.
    #[inline(never)]
    pub fn linked<S: Clone + PartialEq + 'static>(
        mut self,
        link: &TabLink<K, S>,
        strip: S,
    ) -> Self {
        let state = link.state.clone();
        let to_key = self.to_key.clone();
        self.mode = Some(Box::new(move |report: Option<Report>| {
            let shared = Rc::new(Strip {
                to_key,
                node: Cell::new(None),
                origin: Cell::new(Point::ZERO),
                keys: Default::default(),
            });
            let mut strips = state.strips.borrow_mut();
            strips.retain(|(_, strip)| strip.strong_count() > 0);
            strips.push((strip.clone(), Rc::downgrade(&shared)));
            drop(strips);
            Box::new(Linked {
                inner: TabReorder::new(report),
                link: state,
                strip: shared,
                id: strip,
                again: signal(0),
                own_drag: false,
                empty_mark: false,
                ring: false,
                names: Default::default(),
                #[cfg(debug_assertions)]
                warned: false,
            }) as Box<dyn Reordering>
        }));
        self
    }
}

/// What `linked` adds to the strip, around what `on_reorder` does.
struct Linked<K, S> {
    inner: TabReorder,
    link: Rc<LinkState<K, S>>,
    strip: Rc<Strip<K>>,
    id: S,
    /// Has the tabs read once more, before focus goes to a tab that arrived.
    again: RwSignal<u32>,
    /// One of these headers is being dragged.
    own_drag: bool,
    /// A tab is held over this strip, which has none.
    empty_mark: bool,
    /// Focus came here by a key, which the tree cannot tell for this one.
    ring: bool,
    /// The actions that move a tab on and back.
    names: [String; 2],
    #[cfg(debug_assertions)]
    warned: bool,
}

impl<K: Clone + 'static, S: Clone + PartialEq + 'static> Linked<K, S> {
    /// The other strips and this one, in reading order.
    fn strips(&self) -> Vec<(S, Rc<Strip<K>>)> {
        let mut all: Vec<_> = self
            .link
            .strips
            .borrow()
            .iter()
            .filter_map(|(id, strip)| Some((id.clone(), strip.upgrade()?)))
            .collect();
        sagui_core::sort_slice_by(&mut all, &mut |(_, a), (_, b)| {
            let (a, b) = (a.origin.get(), b.origin.get());
            a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
        });
        all
    }

    /// The strips after this one, or before it, nearest first.
    fn beyond(&self, forward: bool) -> Vec<(S, Rc<Strip<K>>)> {
        let mut all = self.strips();
        let Some(me) = all.iter().position(|(_, s)| Rc::ptr_eq(s, &self.strip)) else {
            return Vec::new();
        };
        if forward {
            all.split_off(me + 1)
        } else {
            all.truncate(me);
            all.reverse();
            all
        }
    }

    /// The dragged tab of this link under `drag`.
    fn payload<'a>(&self, drag: &'a DragEvent) -> Option<std::cell::Ref<'a, TabDrag<K, S>>> {
        let tab = drag.data.get::<TabDrag<K, S>>()?;
        (tab.link.as_ptr() == Rc::as_ptr(&self.link)).then_some(tab)
    }

    /// Hands a move to the application, and remembers to follow the tab there.
    #[allow(clippy::too_many_arguments)]
    fn send(
        &mut self,
        cx: &mut Cx<'_>,
        moved: TabMove<K, S>,
        target: &Strip<K>,
        id: String,
        name: String,
        keyboard: bool,
    ) {
        // A tab the target already shows would not be seen to arrive.
        let new = !target.keys.borrow().contains(&id);
        *self.link.pending.borrow_mut() = new.then(|| Pending {
            to: moved.to.clone(),
            id,
            name,
            keyboard,
            said: false,
            seen: 0,
        });
        (self.link.report.borrow_mut())(moved);
        cx.request_layout();
    }

    /// Moves the tab at `from` to the end of the next or the previous strip.
    fn send_on(&mut self, tabs: &TabControlWidget, cx: &mut Cx<'_>, from: usize, forward: bool) {
        if !tabs.enabled.get(from).copied().unwrap_or(false) {
            return;
        }
        let found = self
            .beyond(forward)
            .into_iter()
            .find(|(_, s)| s.node.get().is_some_and(|node| cx.can_interact(node)));
        let Some((to, target)) = found else {
            return;
        };
        let id = tabs.items[from].key.clone();
        let Some(key) = (self.strip.to_key)(&id) else {
            return;
        };
        let last = target.keys.borrow().last().cloned();
        let at = last
            .and_then(|last| (target.to_key)(&last))
            .map(|last| (last, DropEdge::After));
        let moved = TabMove {
            key,
            from: self.id.clone(),
            to,
            at,
        };
        let name = tabs.headers[from].clone();
        self.send(cx, moved, &target, id, name, true);
    }

    fn pick_up(&self, tabs: &TabControlWidget, cx: &mut Cx<'_>, pos: Point) -> bool {
        let Some(i) = TabReorder::draggable_at(tabs, pos) else {
            return false;
        };
        let id = tabs.items[i].key.clone();
        let Some(key) = (self.strip.to_key)(&id) else {
            return false;
        };
        let tab = TabDrag {
            key,
            from: self.id.clone(),
            id,
            name: tabs.headers[i].clone(),
            source: Rc::downgrade(&self.strip),
            link: Rc::downgrade(&self.link),
        };
        cx.start_drag(
            DragSource::new(tab)
                .label(tabs.headers[i].clone())
                .effects(DragDropEffects::MOVE)
                .into_own_view(),
        );
        true
    }

    /// A tab of this link over the strip, or dropped on it.
    fn over(
        &mut self,
        tabs: &TabControlWidget,
        cx: &mut Cx<'_>,
        drag: &DragEvent,
        dropped: bool,
    ) -> Option<Propagation> {
        let tab = self.payload(drag)?;
        let inside = tabs.strip.contains(drag.pos);
        let source = tab
            .source
            .upgrade()
            .filter(|s| s.keys.borrow().contains(&tab.id));
        let mut mark = None;
        let mut empty = false;
        let mut taken = false;
        if let Some(source) = source.filter(|_| inside) {
            let aim = TabReorder::aim_at(tabs, drag.pos);
            if Rc::ptr_eq(&source, &self.strip) {
                // Within the strip it is a reorder, if the application takes those.
                let from = tabs.items.iter().position(|item| item.key == tab.id);
                if let (Some(from), Some((target, edge))) = (from, aim)
                    && self.inner.report.is_some()
                {
                    taken = true;
                    let count = tabs.items.len();
                    mark =
                        crate::reorder::order(count, &[from], target, edge).map(|_| (target, edge));
                    if dropped {
                        self.inner.move_tab(tabs, cx, (from, target, edge));
                    }
                }
            } else {
                taken = true;
                mark = aim;
                empty = aim.is_none();
                // Lets this strip scroll under the drag, as the source does.
                self.inner.dragging = true;
                if dropped {
                    let at = aim.and_then(|(target, edge)| {
                        let key = (self.strip.to_key)(&tabs.items[target].key)?;
                        Some((key, edge))
                    });
                    let moved = TabMove {
                        key: tab.key.clone(),
                        from: tab.from.clone(),
                        to: self.id.clone(),
                        at,
                    };
                    let id = tab.id.clone();
                    let name = tab.name.clone();
                    let strip = self.strip.clone();
                    self.send(cx, moved, &strip, id, name, false);
                }
            }
        }
        if dropped {
            (mark, empty) = (None, false);
        }
        if (mark, empty) != (self.inner.mark, self.empty_mark) {
            (self.inner.mark, self.empty_mark) = (mark, empty);
            cx.request_paint();
        }
        if taken && !dropped {
            cx.allow_drop(drag.effect);
        }
        // Over its own strip nothing around it takes the tab either.
        inside.then_some(Propagation::Stop)
    }
}

impl<K: Clone + 'static, S: Clone + PartialEq + 'static> Reordering for Linked<K, S> {
    fn install(&self, tree: &mut UiTree) {
        tree.use_drag_and_drop();
    }

    fn localize(&mut self, localization: &Localization) {
        self.inner.localize(localization);
        self.names = [Message::MoveToNextTabs, Message::MoveToPreviousTabs]
            .map(|message| localization.message(message).to_owned());
    }

    fn event(
        &mut self,
        tabs: &TabControlWidget,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                // The user went on: a move the application left alone is forgotten.
                self.link.pending.borrow_mut().take();
                self.ring = false;
                self.pick_up(tabs, cx, *pos);
                None
            }
            Event::LongPress { pos } => self.pick_up(tabs, cx, *pos).then_some(Propagation::Stop),
            Event::FocusLost => {
                self.ring = false;
                None
            }
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                self.link.pending.borrow_mut().take();
                let chord = matches!(key, Key::PageUp | Key::PageDown)
                    && modifiers.contains(Modifiers::ALT)
                    && modifiers.intersects(Modifiers::CTRL | Modifiers::META)
                    && !modifiers.contains(Modifiers::SHIFT);
                if chord {
                    self.send_on(tabs, cx, tabs.cached_selected, *key == Key::PageDown);
                    Some(Propagation::Stop)
                } else {
                    self.inner.event(tabs, cx, event, state)
                }
            }
            Event::DragStart => {
                self.own_drag = true;
                self.inner.event(tabs, cx, event, state)
            }
            Event::DragEnd { .. } => {
                self.own_drag = false;
                self.empty_mark = false;
                self.inner.event(tabs, cx, event, state)
            }
            Event::DragOver(drag) => self.over(tabs, cx, drag, false),
            Event::Drop(drag) => self.over(tabs, cx, drag, true),
            Event::DragLeave => {
                self.empty_mark = false;
                if !self.own_drag {
                    self.inner.dragging = false;
                    self.inner.shift = None;
                    cx.request_layout();
                }
                self.inner.event(tabs, cx, event, state)
            }
            _ => self.inner.event(tabs, cx, event, state),
        }
    }

    fn paint(&self, tabs: &TabControlWidget, cx: &mut PaintCx<'_>, state: NodeFlags) {
        self.inner.paint(tabs, cx, state);
        let theme = cx.theme();
        let (color, width, radius) = (
            theme.colors.accent,
            f64::from(theme.button.focus_width),
            theme.tabs.radius,
        );
        if self.empty_mark {
            let (strip, space) = (tabs.strip, tabs.look.space);
            let line = if tabs.vertical() {
                let y = strip.y0 + space;
                Rect::new(
                    strip.x0 + space,
                    y - width * 0.5,
                    strip.x1 - space,
                    y + width * 0.5,
                )
            } else {
                let x = strip.x0 + space;
                Rect::new(
                    x - width * 0.5,
                    strip.y0 + space,
                    x + width * 0.5,
                    strip.y1 - space,
                )
            };
            cx.fill_rect(line, color);
        }
        if self.ring
            && state.contains(NodeFlags::FOCUSED)
            && !state.contains(NodeFlags::FOCUS_VISIBLE)
            && let Some(&rect) = tabs.full_rects.get(tabs.cached_selected)
        {
            chrome::focus_ring(cx, rect.inset(-1.0), radius);
        }
    }

    fn refreshed(&mut self, items: &[TabItem]) -> Option<usize> {
        self.again.get();
        self.inner.refreshed(items);
        {
            let mut keys = self.strip.keys.borrow_mut();
            keys.clear();
            keys.extend(items.iter().map(|item| item.key.clone()));
        }
        #[cfg(debug_assertions)]
        if !self.warned && items.iter().any(|item| item.key.starts_with("static-tab-")) {
            self.warned = true;
            eprintln!(
                "sagui: a linked tab strip holds a `tab_item`, whose page cannot be built \
                 again in another strip. Use `tab_factory_item` or `keyed_tabs`."
            );
        }
        let mut pending = self.link.pending.borrow_mut();
        let wait = pending.as_ref().filter(|wait| wait.to == self.id)?;
        let at = items.iter().position(|item| item.key == wait.id);
        if at.is_none() {
            // The application left it alone.
            *pending = None;
        }
        at
    }

    fn settle(&mut self, tree: &mut UiTree, id: NodeId, tabs: usize) {
        self.strip.node.set(Some(id));
        self.inner.settle(tree, id, tabs);
        let mut pending = self.link.pending.borrow_mut();
        let Some(wait) = pending.as_mut().filter(|wait| wait.to == self.id) else {
            return;
        };
        let Some(at) = self.strip.keys.borrow().iter().position(|k| *k == wait.id) else {
            return;
        };
        if !wait.said {
            tree.announce(self.inner.words.moved(&wait.name, 1, at + 1, tabs));
            wait.said = true;
        }
        wait.seen += 1;
        // Not at once: an application may build its strips again with the move, and
        // focus given to one that is about to go would be lost.
        if wait.seen > 1 && tree.can_interact(id) {
            self.ring = wait.keyboard;
            *pending = None;
            drop(pending);
            tree.set_focus(Some(id));
        } else if wait.seen < 5 {
            self.again.update(|n| *n = n.wrapping_add(1));
        } else {
            *pending = None;
        }
    }

    fn arranged(&mut self, bounds: Rect) -> Option<f64> {
        self.strip.origin.set(bounds.origin());
        self.inner.arranged(bounds)
    }

    fn keeps_room(&self) -> bool {
        true
    }

    #[cfg(feature = "a11y")]
    fn offer(&self, node: &mut sagui_core::accesskit::Node, vertical: bool) {
        use crate::reorder::actions::{NEXT_STRIP, PREVIOUS_STRIP, offer};
        self.inner.offer(node, vertical);
        for (forward, id, name) in [
            (true, NEXT_STRIP, &self.names[0]),
            (false, PREVIOUS_STRIP, &self.names[1]),
        ] {
            if !self.beyond(forward).is_empty() {
                offer(node, id, name);
            }
        }
    }

    #[cfg(feature = "a11y")]
    fn act(&mut self, tabs: &TabControlWidget, cx: &mut Cx<'_>, from: usize, action: i32) {
        use crate::reorder::actions::{NEXT_STRIP, PREVIOUS_STRIP};
        self.link.pending.borrow_mut().take();
        if action == NEXT_STRIP || action == PREVIOUS_STRIP {
            self.send_on(tabs, cx, from, action == NEXT_STRIP);
        } else {
            self.inner.act(tabs, cx, from, action);
        }
    }
}
