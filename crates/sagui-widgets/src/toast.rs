//! Short notifications stacked in a corner or along an edge: [`toasts`] and [`toast_host`].

use crate::chrome;
use crate::rich_text::{TextWrapping, text_block};
use sagui_core::animation::Transition;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, FxHashSet, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::timer::{Debounced, debounce};
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// How long a toast stays unless it says otherwise.
const DURATION: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Info,
    Success,
    Warning,
    Danger,
}

type Action = Rc<RefCell<dyn FnMut()>>;

#[derive(Clone)]
struct Entry {
    id: u64,
    /// Bumped by the builder methods, so the card is built again.
    revision: u32,
    message: String,
    level: Level,
    action: Option<(String, Action)>,
    duration: Option<Duration>,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    next: u64,
}

/// The queue of notifications of one [`toast_host`]. Create it with [`toasts`].
///
/// It is `Copy` and belongs to the component that created it, like a signal.
#[derive(Clone, Copy)]
pub struct Toasts {
    state: RwSignal<State>,
}

impl std::fmt::Debug for Toasts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Toasts").finish_non_exhaustive()
    }
}

/// Names one toast, for [`Toasts::dismiss`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToastId(u64);

/// A toast that was just shown, to adjust it.
#[derive(Clone, Copy)]
pub struct ToastRef {
    toasts: Toasts,
    id: ToastId,
}

impl From<ToastRef> for ToastId {
    fn from(toast: ToastRef) -> Self {
        toast.id
    }
}

/// Creates an empty queue of notifications. Give it to a [`toast_host`] to show them.
///
/// ```ignore
/// let notes = toasts();
/// notes.success("Saved");
/// notes.show("Deleted").action("Undo", move || restore());
/// ```
pub fn toasts() -> Toasts {
    Toasts {
        state: signal(State::default()),
    }
}

impl Toasts {
    /// Shows a neutral message. It leaves after 5 seconds; the countdown starts again
    /// after the pointer or the keyboard focus was on it.
    pub fn show(self, message: impl Into<String>) -> ToastRef {
        self.push(Level::Info, message.into())
    }

    /// Shows a message about something that worked.
    pub fn success(self, message: impl Into<String>) -> ToastRef {
        self.push(Level::Success, message.into())
    }

    /// Shows a warning. Screen readers announce it at once.
    pub fn warning(self, message: impl Into<String>) -> ToastRef {
        self.push(Level::Warning, message.into())
    }

    /// Shows an error. Screen readers announce it at once.
    pub fn danger(self, message: impl Into<String>) -> ToastRef {
        self.push(Level::Danger, message.into())
    }

    /// Removes a toast, shown or waiting. Does nothing if it is already gone.
    pub fn dismiss(self, toast: impl Into<ToastId>) {
        let id = toast.into().0;
        let shown = || self.state.with(|s| s.entries.iter().any(|e| e.id == id));
        if self.state.is_alive() && reactive::untracked(shown) {
            self.state.update(|s| s.entries.retain(|e| e.id != id));
        }
    }

    /// Removes every toast, shown and waiting, such as when the user signs out.
    pub fn clear(self) {
        let any = || self.state.with(|s| !s.entries.is_empty());
        if self.state.is_alive() && reactive::untracked(any) {
            self.state.update(|s| s.entries.clear());
        }
    }

    fn push(self, level: Level, message: String) -> ToastRef {
        let mut id = 0;
        self.state.update(|s| {
            id = s.next;
            s.next += 1;
            s.entries.push(Entry {
                id,
                revision: 0,
                message,
                level,
                action: None,
                duration: Some(DURATION),
            });
        });
        ToastRef {
            toasts: self,
            id: ToastId(id),
        }
    }
}

impl ToastRef {
    /// The id by which [`Toasts::dismiss`] removes this notification.
    pub fn id(self) -> ToastId {
        self.id
    }

    /// Adds a button, such as "Undo". Pressing it runs `action` and closes the toast.
    #[inline(never)]
    pub fn action(self, label: impl Into<String>, action: impl FnMut() + 'static) -> Self {
        let label = label.into();
        let action: Action = Rc::new(RefCell::new(action));
        self.edit(|e| e.action = Some((label, action)))
    }

    /// How long it stays. Default 5 seconds.
    #[inline(never)]
    pub fn duration(self, duration: Duration) -> Self {
        self.edit(|e| e.duration = Some(duration))
    }

    /// Stays until the user closes it or [`Toasts::dismiss`] is called.
    #[inline(never)]
    pub fn persistent(self) -> Self {
        self.edit(|e| e.duration = None)
    }

    fn edit(self, edit: impl FnOnce(&mut Entry)) -> Self {
        self.toasts.state.update(|s| {
            if let Some(entry) = s.entries.iter_mut().find(|e| e.id == self.id.0) {
                edit(entry);
                entry.revision += 1;
            }
        });
        self
    }
}

/// Where a [`toast_host`] stacks its cards. A new one appears at the edge named
/// and pushes the older ones away from it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ToastPlacement {
    /// The top left corner.
    TopLeft,
    /// Along the top, in the middle.
    TopCenter,
    /// The top right corner.
    TopRight,
    /// The bottom left corner.
    BottomLeft,
    /// Along the bottom, in the middle.
    BottomCenter,
    /// The bottom right corner, unless another is asked for.
    #[default]
    BottomRight,
}

impl ToastPlacement {
    fn at_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopCenter | Self::TopRight)
    }
}

/// Wraps a root view and stacks the notifications of `toasts` over it, in its
/// bottom right corner unless [`placed`](ToastHost::placement) elsewhere. See
/// [`toasts`].
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn toast_host<V: View>(toasts: Toasts, child: V) -> ToastHost {
    ToastHost {
        modifiers: Default::default(),
        toasts,
        max_visible: 3,
        placement: ToastPlacement::default(),
        inset: Insets::uniform(0.0),
        child: child.into_child(),
    }
}

/// A view with notifications stacked over it. Made by [`toast_host`].
///
/// ```
/// use sagui_widgets::{ToastPlacement, button, toast_host, toasts};
///
/// let notices = toasts();
/// let save = button("Save").on_click(move || {
///     notices.success("Saved");
/// });
/// let root = toast_host(notices, save).placement(ToastPlacement::TopRight);
/// ```
pub struct ToastHost {
    modifiers: sagui_core::tree::Modifiers,
    toasts: Toasts,
    max_visible: usize,
    placement: ToastPlacement,
    inset: Insets,
    child: sagui_core::tree::AnyView,
}

impl ToastHost {
    /// How many are on screen at once; the rest wait their turn. Default 3.
    #[inline(never)]
    pub fn max_visible(mut self, count: usize) -> Self {
        self.max_visible = count.max(1);
        self
    }

    /// The corner or edge the cards stack at. Default bottom right.
    #[inline(never)]
    pub fn placement(mut self, placement: ToastPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// Keeps the cards this much further from each edge, for example above the
    /// buttons of a footer.
    #[inline(never)]
    pub fn inset(mut self, inset: Insets) -> Self {
        self.inset = inset;
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for ToastHost {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child = self.child.build(tree);
        let layer = tree.insert_widget(
            Layer {
                toasts: self.toasts,
                max_visible: self.max_visible,
                placement: self.placement,
                inset: self.inset,
                wanted: Vec::new(),
                mounted: Vec::new(),
                waiting: SmallVec::new(),
                motion: Vec::new(),
            },
            SmallVec::new(),
        );
        // A message must get through a dialog.
        tree.keep_above_popups(layer);
        let id = tree.insert_widget(Host, smallvec![child, layer]);
        self.modifiers.apply(tree, id)
    }
}

/// The child, with the layer of cards over it.
struct Host;

impl Widget for Host {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let size = cx.measure_wrapped(children, constraints);
        cx.measure_child(children[1], BoxConstraints::loose(size));
        size
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        for &child in children {
            cx.arrange_child(child, bounds);
        }
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

struct Layer {
    toasts: Toasts,
    max_visible: usize,
    placement: ToastPlacement,
    inset: Insets,
    /// `(id, revision)` of the toasts that should be on screen, oldest first.
    wanted: Vec<(u64, u32)>,
    mounted: Vec<((u64, u32), NodeId)>,
    /// The children that a modal popup leaves no room for.
    waiting: SmallVec<[usize; 4]>,
    /// One per card on screen, by the id of its toast.
    motion: Vec<(u64, CardMotion)>,
}

/// How one card is coming in, or moving over to make or take room.
#[derive(Default)]
struct CardMotion {
    /// Its place among the children.
    child: usize,
    /// How far it stands from the edge of the stack.
    place: f64,
    /// Whether that is the top edge.
    top: bool,
    /// Counts the changes of `place`, each of which is moved through.
    moves: u32,
    enter: Transition,
    travel: Transition,
    /// What to draw it moved by and how strongly.
    dy: Cell<f64>,
    alpha: Cell<f64>,
}

impl Widget for Layer {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn is_child_visible(&self, index: usize) -> bool {
        !self.waiting.contains(&index)
    }

    fn child_paint_offset(&self, index: usize) -> f64 {
        let card = self.motion.iter().find(|(_, m)| m.child == index);
        card.map_or(0.0, |(_, m)| m.dy.get())
    }

    fn child_paint_alpha(&self, index: usize) -> f64 {
        let card = self.motion.iter().find(|(_, m)| m.child == index);
        card.map_or(1.0, |(_, m)| m.alpha.get())
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| {
            self.toasts.state.with(|s| {
                s.entries
                    .iter()
                    .take(self.max_visible)
                    .map(|e| (e.id, e.revision))
                    .collect::<Vec<_>>()
            })
        });
        let changed = next != self.wanted;
        self.wanted = next;
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let toasts = self.toasts;
        let mut next = Vec::with_capacity(self.wanted.len());
        for &key in &self.wanted {
            if let Some(&kept) = self.mounted.iter().find(|(k, _)| *k == key) {
                next.push(kept);
                continue;
            }
            let entry = reactive::untracked(|| {
                toasts
                    .state
                    .with(|s| s.entries.iter().find(|e| e.id == key.0).cloned())
            });
            if let Some(entry) = entry {
                next.push((key, tree.mount(|tree| card(tree, toasts, entry))));
            }
        }
        if next == self.mounted {
            return false;
        }
        self.mounted = next;
        // Keyboard and screen readers go from the top of the stack down.
        let mut shown: Vec<NodeId> = self.mounted.iter().map(|(_, id)| *id).collect();
        if self.placement.at_top() {
            shown.reverse();
        }
        self.waiting.clear();
        tree.replace_children(self_id, shown.into_iter().collect());
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let widest = f64::from(theme.toast.width);
        let margin = f64::from(theme.container.padding);
        let room = constraints.max.width - margin * 2.0 - self.inset.x_value();
        let width = widest.min(room.max(0.0));
        for &child in children {
            cx.measure_child(
                child,
                BoxConstraints::new(
                    Size::new(width, 0.0),
                    Size::new(width, constraints.max.height),
                ),
            );
        }
        constraints.max
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let theme = cx.theme();
        let widest = f64::from(theme.toast.width);
        let margin = f64::from(theme.container.padding);
        let gap = f64::from(theme.floating.padding) * 2.0;
        let inset = self.inset;
        let room = bounds.width() - margin * 2.0 - inset.x_value();
        let width = widest.min(room.max(0.0));
        let left = bounds.x0 + margin + inset.x0;
        let right = bounds.x1 - margin - inset.x1;
        let x = match self.placement {
            ToastPlacement::TopLeft | ToastPlacement::BottomLeft => left,
            ToastPlacement::TopCenter | ToastPlacement::BottomCenter => {
                (left + right - width) * 0.5
            }
            ToastPlacement::TopRight | ToastPlacement::BottomRight => right - width,
        };
        let count = children.len();
        let heights: SmallVec<[f64; 4]> = children
            .iter()
            .map(|&child| {
                let limits =
                    BoxConstraints::new(Size::new(width, 0.0), Size::new(width, bounds.height()));
                cx.measure_child(child, limits).height
            })
            .collect();
        let low = bounds.y0 + margin + inset.y0;
        let high = bounds.y1 - margin - inset.y1;
        // The children are in visual order, the newest next to the stack's edge:
        // `age` 0 is the oldest.
        let mut top = self.placement.at_top();
        let child_at = |top: bool, age: usize| if top { count - 1 - age } else { age };
        let mut shown = 0..count;
        if let Some(modal) = cx.modal_area() {
            // As many as fit beside it, the oldest first; the others wait.
            let mut length = -gap;
            let fit = (0..count)
                .take_while(|&age| {
                    length += heights[child_at(top, age)] + gap;
                    let (y0, y1) = if top {
                        (low, low + length)
                    } else {
                        (high - length, high)
                    };
                    let met = modal.surface.intersect(Rect::new(x, y0, x + width, y1));
                    y0 >= bounds.y0 && y1 <= bounds.y1 && !(met.width() > 0.0 && met.height() > 0.0)
                })
                .count();
            shown = 0..fit;
            if fit == 0 && count > 0 {
                // The newest one, at the end where it hides less: never the whole
                // of the focused control, then as few whole controls as can be.
                shown = count - 1..count;
                let newest = heights[child_at(top, count - 1)];
                let cost = |at_top: bool| {
                    let y = if at_top { low } else { high - newest };
                    let card = Rect::new(x, y, x + width, y + newest);
                    let hidden = |r: &Rect| r.intersect(card).area() >= r.area() - 0.5;
                    (
                        modal.focused.as_ref().is_some_and(hidden),
                        modal.controls.iter().filter(|r| hidden(r)).count(),
                        modal.surface.intersect(card).area(),
                    )
                };
                let other = cost(!top);
                if other.partial_cmp(&cost(top)) == Some(std::cmp::Ordering::Less) {
                    top = !top;
                }
            }
        }
        let gone = |id: &u64| !self.mounted.iter().any(|(key, _)| key.0 == *id);
        self.motion.retain(|(id, _)| !gone(id));
        // `child_at` follows the order of the children, not the edge used now.
        let newest_first = self.placement.at_top();
        let mut edge = if top { low } else { high };
        self.waiting.clear();
        for age in (0..count).rev() {
            let index = child_at(newest_first, age);
            // The toast this child shows: they are in the order of the stack.
            let toast = self.mounted[age].0.0;
            if !shown.contains(&age) {
                // It comes in again when there is room.
                self.motion.retain(|(id, _)| *id != toast);
                self.waiting.push(index);
                cx.arrange_child(children[index], Rect::ZERO);
                continue;
            }
            let height = heights[index];
            let y = if top { edge } else { edge - height };
            cx.arrange_child(children[index], Rect::new(x, y, x + width, y + height));
            let place = if top { y - low } else { high - y - height };
            let at = match self.motion.iter().position(|(id, _)| *id == toast) {
                Some(at) => at,
                None => {
                    let card = CardMotion {
                        place,
                        top,
                        ..Default::default()
                    };
                    // Out of sight until it is painted.
                    card.enter.jump(0, 0.0);
                    self.motion.push((toast, card));
                    cx.request_paint();
                    self.motion.len() - 1
                }
            };
            let card = &mut self.motion[at].1;
            if card.child != index || card.top != top || (card.place - place).abs() > 0.5 {
                card.moves = card.moves.wrapping_add(u32::from(card.top == top));
                (card.child, card.place, card.top) = (index, place, top);
                cx.request_paint();
            }
            edge += if top { height + gap } else { -(height + gap) };
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {
        let theme = *cx.theme();
        let slide = theme.motion.slide;
        // How far off its place a card starts.
        let from = f64::from(theme.metrics.control_height) * 0.5;
        let mut moving = false;
        for (_, card) in &self.motion {
            let shown = card.enter.toward(cx, 1, 1.0, slide);
            let place = card.travel.toward(cx, card.moves, card.place, slide);
            // Away from the edge is down from the top, and up from the bottom.
            let away = if card.top { 1.0 } else { -1.0 };
            let dy = away * (place - card.place - (1.0 - shown) * from);
            card.dy.set(dy);
            card.alpha.set(shown);
            moving |= card.enter.is_moving() || card.travel.is_moving();
        }
        if moving {
            cx.move_and_fade_children();
        }
    }
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
fn card(tree: &mut UiTree, toasts: Toasts, entry: Entry) -> NodeId {
    let id = ToastId(entry.id);
    // The keyboard focus is on one of the buttons.
    let focused = signal(false);
    let message = entry.message.clone();
    let text = text_block(message).wrapping(TextWrapping::Wrap).build(tree);
    let announced = tree.insert_widget(
        Announcement {
            text: entry.message,
            level: entry.level,
        },
        smallvec![text],
    );
    let mut children: SmallVec<[NodeId; 8]> = smallvec![announced];
    if let Some((label, action)) = entry.action {
        children.push(tree.insert_widget(
            CardButton {
                label: Some(label),
                name: String::new(),
                focused,
                press: BoxFn::new(Box::new(move || {
                    (action.borrow_mut())();
                    toasts.dismiss(id);
                })),
            },
            SmallVec::new(),
        ));
    }
    children.push(tree.insert_widget(
        CardButton {
            label: None,
            name: String::new(),
            focused,
            press: BoxFn::new(Box::new(move || toasts.dismiss(id))),
        },
        SmallVec::new(),
    ));
    let timer = entry
        .duration
        .map(|after| debounce(after, move || toasts.dismiss(id)));
    tree.insert_widget(
        Card {
            level: entry.level,
            timer,
            focused,
            cached_focused: false,
            hovered: false,
            waiting: false,
            started: false,
            sizes: SmallVec::new(),
        },
        children,
    )
}

/// The surface of one toast: level mark, message, buttons.
struct Card {
    level: Level,
    timer: Option<Debounced>,
    focused: RwSignal<bool>,
    cached_focused: bool,
    hovered: bool,
    /// Off screen until there is room for it, its time stopped.
    waiting: bool,
    started: bool,
    sizes: SmallVec<[Size; 3]>,
}

impl Card {
    /// The countdown runs only while nobody is on the toast.
    fn countdown(&self) {
        if let Some(timer) = &self.timer {
            if self.waiting || self.hovered || self.cached_focused {
                timer.cancel();
            } else {
                timer.call();
            }
        }
    }

    /// Padding at the sides and above and below, the mark's size and the gap after it.
    fn pad(theme: &sagui_core::style::Theme) -> (f64, f64, f64, f64) {
        (
            f64::from(theme.container.padding),
            f64::from(theme.floating.padding) * 2.0,
            f64::from(theme.metrics.icon_size),
            f64::from(theme.check.gap),
        )
    }
}

impl Widget for Card {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.focused.get());
        if next != self.cached_focused || !self.started {
            self.started = true;
            self.cached_focused = next;
            self.countdown();
        }
        (false, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let (pad, pad_y, mark, gap) = Self::pad(cx.theme());
        let row = f64::from(cx.theme().metrics.control_height);
        let width = constraints.max.width;
        self.sizes.clear();
        let mut buttons = 0.0;
        for &child in &children[1..] {
            let size = cx.measure_child(child, BoxConstraints::loose(Size::new(width, row)));
            buttons += size.width;
            self.sizes.push(size);
        }
        let room = (width - pad * 2.0 - mark - gap * 2.0 - buttons).max(0.0);
        let text = cx.measure_child(
            children[0],
            BoxConstraints::loose(Size::new(room, constraints.max.height)),
        );
        self.sizes.insert(0, text);
        constraints.constrain(Size::new(width, text.height.max(row) + pad_y * 2.0))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let waiting = bounds.height() <= 0.0;
        if waiting != self.waiting {
            self.waiting = waiting;
            self.hovered = false;
            self.countdown();
        }
        let (pad, _, mark, gap) = Self::pad(cx.theme());
        let row = f64::from(cx.theme().metrics.control_height);
        let mid = bounds.center().y;
        let text = self.sizes[0];
        let x = bounds.x0 + pad + mark + gap;
        cx.arrange_child(
            children[0],
            Rect::from_origin_size(Point::new(x, mid - text.height * 0.5), text),
        );
        let mut right = bounds.x1 - pad;
        for (&child, &size) in children[1..].iter().zip(&self.sizes[1..]).rev() {
            cx.arrange_child(
                child,
                Rect::new(right - size.width, mid - row * 0.5, right, mid + row * 0.5),
            );
            right -= size.width;
        }
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(chrome::SHADOW, chrome::SHADOW)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        chrome::floating(cx, bounds);
        let (pad, _, mark, _) = Self::pad(cx.theme());
        let c = cx.theme().colors;
        let center = Point::new(bounds.x0 + pad + mark * 0.5, bounds.center().y);
        let color = match self.level {
            Level::Info => c.accent_ink,
            Level::Success => c.success,
            Level::Warning => c.warning,
            Level::Danger => c.danger,
        };
        level_mark(cx, center, mark / 16.0, self.level, color);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerMove { .. } if !self.hovered => {
                self.hovered = true;
                self.countdown();
                cx.request_paint();
                Propagation::Continue
            }
            Event::PointerLeave => {
                self.hovered = false;
                self.countdown();
                Propagation::Continue
            }
            // A press on the card must not reach what is behind it.
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => Propagation::Stop,
            _ => Propagation::Continue,
        }
    }
}

/// An outline shape per level, so that colour is not the only difference.
pub(crate) fn level_mark(cx: &mut PaintCx<'_>, c: Point, unit: f64, level: Level, color: Color) {
    let at = |x: f64, y: f64| Point::new(c.x + x * unit, c.y + y * unit);
    let width = 1.5 * unit;
    let line = |cx: &mut PaintCx<'_>, a: (f64, f64), b: (f64, f64)| {
        cx.draw_line(at(a.0, a.1), at(b.0, b.1), color, width);
    };
    if level == Level::Warning {
        line(cx, (0.0, -6.5), (7.0, 5.5));
        line(cx, (7.0, 5.5), (-7.0, 5.5));
        line(cx, (-7.0, 5.5), (0.0, -6.5));
        line(cx, (0.0, -2.0), (0.0, 1.5));
        line(cx, (0.0, 3.2), (0.0, 3.4));
        return;
    }
    cx.stroke_circle(c, 7.0 * unit, color, width);
    match level {
        Level::Success => {
            line(cx, (-3.2, 0.2), (-1.0, 2.4));
            line(cx, (-1.0, 2.4), (3.2, -2.2));
        }
        Level::Danger => {
            line(cx, (-2.5, -2.5), (2.5, 2.5));
            line(cx, (2.5, -2.5), (-2.5, 2.5));
        }
        _ => {
            line(cx, (0.0, -0.5), (0.0, 3.5));
            line(cx, (0.0, -3.3), (0.0, -3.1));
        }
    }
}

/// Carries the message to screen readers as one live region.
#[cfg_attr(not(feature = "a11y"), allow(dead_code))]
struct Announcement {
    text: String,
    level: Level,
}

impl Widget for Announcement {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        cx.measure_child(children[0], constraints)
    }

    fn semantic_leaf(&self) -> bool {
        true
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Live, Node, Role};
        let urgent = matches!(self.level, Level::Warning | Level::Danger);
        let mut node = Node::new(if urgent { Role::Alert } else { Role::Status });
        node.set_live(if urgent {
            Live::Assertive
        } else {
            Live::Polite
        });
        node.set_label(self.text.clone());
        Some(node)
    }
}

/// The action button of a toast, or its close button when it has no label.
struct CardButton {
    label: Option<String>,
    /// Accessible name of the close button, from the locale.
    name: String,
    focused: RwSignal<bool>,
    press: BoxFn<dyn FnMut()>,
}

impl Widget for CardButton {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.name = localization.message(Message::Close).to_string();
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        let height = f64::from(theme.metrics.control_height);
        let width = match &self.label {
            Some(label) => {
                let pad = f64::from(theme.row.padding_x) * 2.0;
                chrome::measure(cx, label, theme.typography.label).width + pad
            }
            None => height,
        };
        constraints.constrain(Size::new(width, height))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = cx.theme();
        let radius = theme.button.radius;
        if state.intersects(NodeFlags::HOVERED | NodeFlags::PRESSED) {
            let fill = if state.contains(NodeFlags::PRESSED) {
                theme.colors.pressed
            } else {
                theme.colors.hover
            };
            cx.fill_rounded_rect(chrome::rounded(bounds, radius), fill);
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            chrome::focus_ring(cx, bounds, radius);
        }
        match &self.label {
            Some(label) => chrome::text(
                cx,
                label.clone(),
                bounds.x0 + f64::from(theme.row.padding_x),
                bounds.center().y,
                theme.typography.label,
                theme.colors.accent_ink,
            ),
            None => crate::icons::draw_close_x(
                cx,
                bounds.center(),
                f64::from(theme.metrics.icon_size) * 0.25,
                theme.colors.muted,
            ),
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::FocusGained => {
                self.focused.set(true);
                Propagation::Continue
            }
            Event::FocusLost => {
                if self.focused.is_alive() {
                    self.focused.set(false);
                }
                Propagation::Continue
            }
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                (self.press)();
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                (self.press)();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::Button);
        node.set_label(self.label.clone().unwrap_or_else(|| self.name.clone()));
        node.add_action(Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        _cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _bounds: Rect,
        _state: NodeFlags,
    ) {
        if req.action == sagui_core::accesskit::Action::Click {
            (self.press)();
        }
    }
}
