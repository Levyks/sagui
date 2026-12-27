//! `virtual_list` and `virtual_grid`: any view for thousands of items, with
//! only the ones in sight built.

use crate::{
    engine::{
        AnyKey, AnyRow, Engine, IntoSource, Read, ReadRow, Remote, Row, Rules, Status, mount_row,
        numbered, reader,
        source::{Kind, Local},
    },
    list::key_id,
    repeated::{Made, Told},
    scroll::{RowKey, ScrollHandle},
    status::{Retry, StatusArea, StatusViews},
    virtual_rows::{Built, RowViews, VirtualRows},
};
use rustc_hash::FxHashSet;
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::{
    event::{Event, Key, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size},
    id::{NodeId, SignalId},
    localization::Localization,
    reactive::{self, Memo, ReadSignal, RwSignal},
    render::PaintCx,
    tree::{AnyView, ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget},
};
use std::{cell::Cell, hash::Hash, marker::PhantomData, rc::Rc};

type KeyHash = Read<u64>;
/// The id of a key handed to `scroll_to_key`, if it has the right type.
type Find = BoxFn<dyn Fn(RowKey<'_>) -> Option<u64>>;
type ViewOf<A> = RcFn<dyn Fn(A) -> AnyView>;
type ViewRow = RcFn<dyn Fn(AnyRow) -> AnyView>;

/// What `virtual_list` and `virtual_grid` build views from.
///
/// - A count (`usize`, or a `usize` signal or memo): the view gets the index.
///   It is built when the index comes into sight, so read changing data inside
///   reactive closures.
/// - A `Vec` signal or memo, or a [`remote`](crate::remote) loader: the view
///   gets a [`Row`] to read its item through.
pub trait VirtualItems: 'static {
    /// What a key function reads.
    type Item: 'static;
    /// What the view function gets.
    type Arg: 'static;
    #[doc(hidden)]
    fn model(self, key: Option<KeyOf<Self::Item>>, view: ViewFn<Self::Arg>) -> Model;
}

/// Not nameable outside the crate, which seals [`VirtualItems`].
pub struct KeyOf<T>(KeyHash, PhantomData<fn(T) -> T>, Made);
/// Not nameable outside the crate.
pub struct ViewFn<A>(ViewOf<A>);
/// Not nameable outside the crate.
pub struct Model(Box<dyn VirtualModel>);

pub(crate) trait VirtualModel: RowViews {
    /// Tracked. The number of items, and the keys gone when the data changed.
    fn sync(&mut self) -> (usize, Option<sagui_core::map::Set<u64>>);
    /// The rows in and near sight: ask for what is missing.
    fn near(&mut self, _rows: std::ops::Range<usize>) {}
    /// Where the item with this id is.
    fn position(&self, id: u64) -> Option<usize>;
    fn status(&self) -> Status {
        Status::Ready
    }
    fn retry(&self) -> Retry {
        RcFn::new(Rc::new(|| {}))
    }
    fn is_remote(&self) -> bool {
        false
    }
    /// Whether items are told apart by their place alone.
    fn by_place(&self) -> bool {
        false
    }
}

struct Counted {
    count: RcFn<dyn Fn() -> usize>,
    key: Option<KeyHash>,
    made: Made,
    told: Told,
    view: ViewOf<usize>,
    last: usize,
    held: Held,
}

/// The items the view is held by, and those new rows are counted from, with the
/// place each had.
type Held = [Vec<(u64, usize)>; 2];

impl RowViews for Counted {
    fn id(&self, item: usize) -> u64 {
        self.key.as_ref().map_or(item as u64, |key| key(&item))
    }

    fn mount(&mut self, item: usize, cx: &mut TreeLayoutCx<'_>) -> Option<Built> {
        let view = self.view.clone();
        Some(Built {
            node: cx.mount_child(|| view(item)),
            touch: None,
        })
    }

    fn repeated(&self, first: usize, second: usize) {
        self.told.check(self.made, Some((first, second)));
    }

    fn hold(&mut self, newest: bool, items: &[usize]) {
        let held = items.iter().map(|&item| (self.id(item), item)).collect();
        self.held[usize::from(newest)] = held;
    }

    /// Looked for around where they were, so that the cost follows how far the
    /// items moved and not how many there are.
    fn held(&self, newest: bool) -> Option<(usize, usize)> {
        let held = &self.held[usize::from(newest)];
        let len = self.last;
        let found = |nth: usize, item: usize| (nth, item + usize::from(newest));
        if self.key.is_none() {
            // Places are all there is: the items stay where they are.
            let &(_, item) = held.first()?;
            return (len > 0).then(|| found(0, item.min(len - 1)));
        }
        let &(first, at) = held.first()?;
        let ids: sagui_core::map::Map<u64, usize> = held
            .iter()
            .enumerate()
            .map(|(nth, &(id, _))| (id, nth))
            .collect();
        if at < len && self.id(at) == first {
            return Some(found(0, at));
        }
        (0..len.max(at + 1)).find_map(|far| {
            let below = at.checked_sub(far).filter(|&item| item < len);
            let above = Some(at + far).filter(|&item| item < len);
            below
                .into_iter()
                .chain(above)
                .find_map(|item| ids.get(&self.id(item)).map(|&nth| found(nth, item)))
        })
    }
}

impl VirtualModel for Counted {
    fn sync(&mut self) -> (usize, Option<sagui_core::map::Set<u64>>) {
        let count = (self.count)();
        let changed = std::mem::replace(&mut self.last, count) != count;
        (count, changed.then(sagui_core::map::Set::default))
    }

    fn position(&self, id: u64) -> Option<usize> {
        let key = self.key.as_ref()?;
        (0..self.last).find(|item| key(item) == id)
    }

    fn by_place(&self) -> bool {
        self.key.is_none()
    }
}

macro_rules! counted {
    ($($count:ty => $read:expr),+) => {$(
        impl VirtualItems for $count {
            type Item = usize;
            type Arg = usize;
            fn model(self, key: Option<KeyOf<usize>>, view: ViewFn<usize>) -> Model {
                let read: fn($count) -> usize = $read;
                Model(Box::new(Counted {
                    count: RcFn::new(Rc::new(move || read(self))),
                    made: key.as_ref().map_or_else(Made::default, |key| key.2),
                    told: Told::default(),
                    key: key.map(|key| key.0),
                    view: view.0,
                    last: 0,
                    held: Default::default(),
                }))
            }
        }
    )+};
}
counted!(
    usize => |n| n,
    RwSignal<usize> => |n| n.get(),
    ReadSignal<usize> => |n| n.get(),
    Memo<usize> => |n| n.get()
);

/// The view without the type of its item.
fn untyped<T: 'static>(view: ViewFn<Row<T>>) -> ViewRow {
    RcFn::new(Rc::new(move |row| (view.0)(row.of())))
}

fn built(cx: &mut TreeLayoutCx<'_>, view: &ViewRow, read: ReadRow) -> Built {
    let (node, touch) = mount_row(cx, read, &**view);
    Built {
        node,
        touch: Some(touch),
    }
}

/// Items identified by a key, through the data engine.
struct Keyed {
    engine: Engine,
    view: ViewRow,
    revision: u64,
    held: [Vec<Option<AnyKey>>; 2],
}

impl RowViews for Keyed {
    fn id(&self, item: usize) -> u64 {
        let key = self.engine.key(item);
        key.map_or_else(|| key_id(&(item, "not loaded")), |key| key.0)
    }

    fn mount(&mut self, item: usize, cx: &mut TreeLayoutCx<'_>) -> Option<Built> {
        let key = self.engine.key(item)?;
        Some(built(cx, &self.view, self.engine.reads(key)))
    }

    fn hold(&mut self, newest: bool, items: &[usize]) {
        let keys = items.iter().map(|&item| self.engine.key(item));
        self.held[usize::from(newest)] = keys.collect();
    }

    fn held(&self, newest: bool) -> Option<(usize, usize)> {
        self.engine.held(&self.held[usize::from(newest)], newest)
    }
}

impl VirtualModel for Keyed {
    fn sync(&mut self) -> (usize, Option<sagui_core::map::Set<u64>>) {
        let revision = self.engine.revision();
        let changed = (std::mem::replace(&mut self.revision, revision) != revision).then(|| {
            self.engine
                .take_changes()
                .removed
                .iter()
                .map(|key| key.0)
                .collect()
        });
        (self.engine.len(), changed)
    }

    fn near(&mut self, rows: std::ops::Range<usize>) {
        self.engine.ensure_range(rows);
    }

    fn position(&self, id: u64) -> Option<usize> {
        self.engine.position(AnyKey(id))
    }

    fn status(&self) -> Status {
        self.engine.status()
    }

    fn retry(&self) -> Retry {
        let engine = self.engine.clone();
        RcFn::new(Rc::new(move || engine.retry()))
    }

    fn is_remote(&self) -> bool {
        self.engine.is_remote()
    }
}

fn keyed(source: Kind, key: KeyHash, made: Made, view: ViewRow) -> Model {
    let engine = Engine::over(
        source,
        numbered(key),
        Rules {
            made,
            ..Rules::default()
        },
    );
    engine.start();
    Model(Box::new(Keyed {
        engine,
        view,
        revision: 0,
        held: Default::default(),
    }))
}

/// A local list without keys: items are told apart by position.
struct Positional {
    /// Tracked: the items while they are read.
    items: Rc<Local>,
    revision: BoxFn<dyn Fn() -> u64>,
    view: ViewRow,
    seen: u64,
    len: usize,
}

fn positional(items: Local, watch: BoxFn<dyn Fn()>, view: ViewRow) -> Model {
    let count = Cell::new(0u64);
    let changes = Memo::new(move || {
        watch();
        count.set(count.get() + 1);
        count.get()
    });
    Model(Box::new(Positional {
        items: Rc::new(items),
        revision: BoxFn::new(Box::new(move || changes.get())),
        view,
        seen: 0,
        len: 0,
    }))
}

impl RowViews for Positional {
    fn id(&self, item: usize) -> u64 {
        item as u64
    }

    fn mount(&mut self, item: usize, cx: &mut TreeLayoutCx<'_>) -> Option<Built> {
        let items = self.items.clone();
        let read: ReadRow = RcFn::new(Rc::new(move |read| {
            (items.read)(&mut |items| {
                if let Some(found) = items.at(item) {
                    read(found);
                }
            })
        }));
        Some(built(cx, &self.view, read))
    }
}

impl VirtualModel for Positional {
    fn sync(&mut self) -> (usize, Option<sagui_core::map::Set<u64>>) {
        let revision = (self.revision)();
        let mut len = 0;
        (self.items.read)(&mut |items| len = items.count());
        let changed = std::mem::replace(&mut self.seen, revision) != revision;
        // Positions past the end are gone.
        let removed = changed.then(|| (len..self.len).map(|i| i as u64).collect());
        self.len = len;
        (len, removed)
    }

    fn position(&self, _: u64) -> Option<usize> {
        None
    }

    fn by_place(&self) -> bool {
        true
    }
}

macro_rules! local {
    ($($signal:ident),+) => {$(
        impl<T: 'static> VirtualItems for $signal<Vec<T>> {
            type Item = T;
            type Arg = Row<T>;
            fn model(self, key: Option<KeyOf<T>>, view: ViewFn<Row<T>>) -> Model {
                let source = self.into_source().0;
                let view = untyped(view);
                match (key, source) {
                    (None, Kind::Local(items)) => {
                        // A memo has no revision of its own, so count its changes.
                        positional(items, BoxFn::new(Box::new(move || self.with(|_| ()))), view)
                    }
                    (Some(key), source) => keyed(source, key.0, key.2, view),
                    (None, Kind::Remote(_)) => unreachable!("a signal is local"),
                }
            }
        }
    )+};
}
local!(RwSignal, ReadSignal, Memo);

impl<T: 'static> VirtualItems for Remote<T> {
    type Item = T;
    type Arg = Row<T>;
    fn model(self, key: Option<KeyOf<T>>, view: ViewFn<Row<T>>) -> Model {
        let key = key.map_or_else(
            || {
                // Every delivered item is new: a reload builds the views again.
                let next = Cell::new(0u64);
                let key: KeyHash = RcFn::new(Rc::new(move |_| {
                    next.set(next.get() + 1);
                    next.get()
                }));
                key
            },
            |key| key.0,
        );
        keyed(self.into_source().0, key, Made::default(), untyped(view))
    }
}

/// The non-generic widget behind both builders.
struct Items {
    model: Box<dyn VirtualModel>,
    find: Option<Find>,
}

impl RowViews for Items {
    fn id(&self, item: usize) -> u64 {
        self.model.id(item)
    }

    fn mount(&mut self, item: usize, cx: &mut TreeLayoutCx<'_>) -> Option<Built> {
        self.model.mount(item, cx)
    }

    fn repeated(&self, first: usize, second: usize) {
        self.model.repeated(first, second);
    }

    fn find(&self, key: RowKey<'_>) -> Option<usize> {
        self.model.position(self.find.as_ref()?(key)?)
    }

    fn hold(&mut self, newest: bool, items: &[usize]) {
        self.model.hold(newest, items);
    }

    fn held(&self, newest: bool) -> Option<(usize, usize)> {
        self.model.held(newest)
    }
}

struct VirtualPane {
    items: Items,
    rows: VirtualRows,
    /// Fixed length of a line along the scroll, or measured views.
    length: Option<f64>,
    /// Narrowest grid column.
    min_width: Option<f64>,
    gap: Option<f64>,
    version: u64,
    /// See `TouchInfo::places`.
    places: Option<RwSignal<u64>>,
    overlay: bool,
    sized: Option<u64>,
    count: usize,
    row_height: f64,
    status: StatusArea,
}

impl Widget for VirtualPane {
    fn keeps_focus_on_press(&self, pos: Point, _bounds: Rect) -> bool {
        self.rows.on_scrollbar(pos)
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn scrolls_when_short(&self) -> bool {
        true
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.status.localize(localization);
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (_, mut dependencies) = self.rows.poll();
        // A key of a counted list can move with the count unchanged.
        self.rows.changed = true;
        let (_, more) = reactive::track_reads(|| {
            let (count, removed) = self.items.model.sync();
            self.count = count;
            if let Some(removed) = removed {
                self.version += 1;
                self.rows.touch(&removed);
                if let Some(places) = self.places {
                    places.set(self.version);
                }
            }
        });
        dependencies.extend(more);
        (true, dependencies)
    }

    fn measure(
        &mut self,
        _: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        constraints.constrain(Size::new(300., 200.))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        self.row_height = f64::from(theme.row.height);
        let count = self.count;
        self.rows.bar_room = if self.overlay {
            0.
        } else {
            crate::chrome::scrollbar_gutter(&theme)
        };
        if let Some(min_width) = self.min_width {
            let gap = self
                .gap
                .unwrap_or_else(|| f64::from(theme.metrics.gap_label));
            self.rows.gap = gap;
            let height = self.length.unwrap_or(self.row_height) + gap;
            let columns = |width: f64| (((width + gap) / (min_width + gap)) as usize).max(1);
            // The columns beside the bar, unless everything fits without one.
            let mut lanes = columns((bounds.width() - self.rows.bar_room).max(0.));
            if count.div_ceil(lanes) as f64 * height - gap <= bounds.height() + 0.5 {
                lanes = columns(bounds.width());
            }
            self.rows.set_lanes(lanes, count, height);
        } else {
            self.rows.gap = self.gap.unwrap_or(0.);
            match self.length {
                Some(length) => self.rows.set_uniform(count, length + self.rows.gap),
                None => {
                    self.rows.measured = true;
                    if self.sized != Some(self.version) {
                        self.rows
                            .set_sizes(count, self.row_height + self.rows.gap, |_| None);
                        self.sized = Some(self.version);
                    }
                }
            }
        }
        let model = &self.items.model;
        self.status
            .prepare(cx, &mut self.rows, bounds, model.status(), count, || {
                model.retry()
            });
        let mut ids = self.rows.layout(cx, bounds, &mut self.items);
        self.status.place(cx, &self.rows, &mut ids);
        cx.realize(ids);
        cx.request_paint();
        self.items.model.near(self.rows.realized.clone());
    }

    fn child_clip(&self, _: Rect, _: usize) -> Option<ChildClip> {
        Some(ChildClip::rect(self.rows.viewport))
    }

    fn hit_test_overlay(&self, _: Rect, position: Point) -> bool {
        self.rows.on_scrollbar(position)
    }

    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        let mut info = self.rows.touch_info();
        info.places = self.places;
        info
    }

    fn claims_touch_drag(&self, position: Point, _: f64, _: f64, _: Rect) -> bool {
        self.rows.on_thumb(position)
    }

    fn scroll_to_rect(&mut self, viewport: Rect, target: Rect) -> bool {
        self.rows.scroll_to_rect(viewport, target)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {
        self.status.paint(cx, &self.rows);
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            let theme = cx.theme();
            let (color, width) = (theme.colors.focus_ring, f64::from(theme.button.focus_width));
            cx.stroke_rounded_rect(
                crate::chrome::rounded(bounds.inset(-width * 0.5), theme.row.radius),
                color,
                width,
            );
        }
        self.rows.paint_scrollbar(cx);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        if let Some(taken) = self.rows.event(cx, event) {
            return taken;
        }
        // Keys a focused child did not take scroll the content.
        let Event::KeyDown { key, .. } = *event else {
            return Propagation::Continue;
        };
        let horizontal = self.rows.horizontal;
        let view = if horizontal {
            self.rows.viewport.width()
        } else {
            self.rows.viewport.height()
        };
        let line = self.row_height;
        let next = match key {
            Key::Up if !horizontal => self.rows.offset() - line,
            Key::Down if !horizontal => self.rows.offset() + line,
            Key::Left if horizontal => self.rows.offset() - line,
            Key::Right if horizontal => self.rows.offset() + line,
            Key::PageUp => self.rows.offset() - view,
            Key::PageDown => self.rows.offset() + view,
            Key::Home => 0.,
            Key::End => f64::MAX,
            _ => return Propagation::Continue,
        };
        if !self.rows.scroll_to(next) {
            return Propagation::Continue;
        }
        cx.request_layout();
        Propagation::Stop
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Node, Role};
        let mut node = Node::new(Role::List);
        if matches!(
            self.items.model.status(),
            Status::Loading | Status::LoadingMore
        ) {
            node.set_busy();
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        self.status.semantics(&self.rows).into_iter().collect()
    }
}

struct Options {
    horizontal: bool,
    length: Option<f64>,
    min_width: Option<f64>,
    gap: Option<f64>,
    overlay: bool,
    handle: Option<ScrollHandle>,
    status: StatusViews,
    find: Option<Find>,
    follow_end: bool,
    made: Made,
}

fn build_pane(tree: &mut UiTree, model: Model, options: Options) -> NodeId {
    let mut rows = VirtualRows::new(options.horizontal, options.handle);
    rows.lanes = 1;
    // Without keys an item is its place, and there is nothing to hold on to.
    rows.holds = !model.0.by_place();
    if options.follow_end {
        rows.follow_end();
    }
    let mut status = StatusArea::new(options.status, tree);
    status.show_empty = model.0.is_remote();
    let places = model.0.by_place().then(|| reactive::signal(1));
    tree.insert_widget(
        VirtualPane {
            places,
            items: Items {
                model: model.0,
                find: options.find,
            },
            status,
            rows,
            length: options.length,
            min_width: options.min_width,
            gap: options.gap,
            version: 1,
            overlay: options.overlay,
            sized: None,
            count: 0,
            row_height: 1.,
        },
        Default::default(),
    )
}

/// Views for many items in one column or row. Create with [`virtual_list`].
pub struct VirtualList<S: VirtualItems> {
    modifiers: sagui_core::tree::Modifiers,
    items: S,
    view: ViewOf<S::Arg>,
    key: Option<KeyHash>,
    options: Options,
}

/// A scrolling column of views that builds only the ones in sight, for any
/// content and any number of items. `items` is a count (the view gets the index)
/// or a source (the view gets a [`Row`]), see [`VirtualItems`].
///
/// A view is dropped when it scrolls out of sight, with any state inside it
/// (focus, a half typed draft, an open section). Keep what must last in your
/// model. Views are told apart by position unless [`key`](VirtualList::key)
/// is set. A row that a [`swipe_actions`](crate::swipe_actions) has open then closes
/// when the items change, since another one may have taken its place; with a count, only
/// when the count changes.
///
/// Items take the length of their view; set [`item_size`](VirtualList::item_size)
/// when they are all the same. Arrows, Page Up, Page Down, Home and End scroll
/// when the list, or a child that ignores them, has the focus.
///
/// ```
/// use sagui_widgets::{label, virtual_list};
/// let view = virtual_list(100_000usize, |i| label(format!("Line {i}")));
/// ```
#[cfg_attr(debug_assertions, track_caller)]
pub fn virtual_list<S: VirtualItems, V: View + 'static>(
    items: S,
    view: impl Fn(S::Arg) -> V + 'static,
) -> VirtualList<S> {
    VirtualList {
        modifiers: Default::default(),
        items,
        view: RcFn::new(Rc::new(move |arg| view(arg).boxed())),
        key: None,
        options: Options {
            horizontal: false,
            length: None,
            min_width: None,
            gap: None,
            overlay: false,
            handle: None,
            status: StatusViews::default(),
            find: None,
            follow_end: false,
            made: Made::here("virtual list"),
        },
    }
}

impl<S: VirtualItems> VirtualList<S> {
    common_modifiers!();
    common_size!();
    common_width!();
    common_height!();

    /// Lays the items side by side and scrolls sideways. Give it a height.
    #[inline(never)]
    pub fn horizontal(mut self) -> Self {
        self.options.horizontal = true;
        self
    }

    /// The length of every item along the scroll: its height, or its width when
    /// horizontal. Without it each view is measured as it comes into sight.
    #[inline(never)]
    pub fn item_size(mut self, length: f64) -> Self {
        self.options.length = Some(length);
        self
    }

    /// Space between items (default 0).
    #[inline(never)]
    pub fn gap(mut self, gap: f64) -> Self {
        self.options.gap = Some(gap);
        self
    }

    /// Draws the scrollbar over the items, which then take the whole width (the
    /// height when horizontal). By default they end beside it while it is shown.
    #[inline(never)]
    pub fn overlay_scrollbars(mut self, overlay: bool) -> Self {
        self.options.overlay = overlay;
        self
    }

    /// Identifies items, so that a view and its state follow its item when
    /// others are inserted or removed. Keys should be unique. Items with
    /// the same key are all shown, told apart by their order.
    #[inline(never)]
    pub fn key<K: Hash + 'static>(mut self, key: impl Fn(&S::Item) -> K + 'static) -> Self {
        self.key = Some(reader(move |item| key_id(&key(item))));
        self.options.find = Some(BoxFn::new(Box::new(|wanted| wanted.get::<K>().map(key_id))));
        self
    }

    /// Shown when there are no items. A [`remote`](crate::remote) source shows a
    /// localized "No items" by default, other items show nothing.
    #[inline(never)]
    pub fn empty<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.options.status.empty = Some(RcFn::new(Rc::new(move || f().boxed())));
        self
    }

    /// Shown while a [`remote`](crate::remote) source loads, in place of the
    /// items or after them. Default: a localized "Loading". A horizontal list
    /// shows it only while there are no items.
    #[inline(never)]
    pub fn loading<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.options.status.loading = Some(RcFn::new(Rc::new(move || f().boxed())));
        self
    }

    /// Shown when loading failed, with the message and a function that tries
    /// again. Default: the message and a Retry button.
    #[inline(never)]
    pub fn failed<V: View + 'static>(
        mut self,
        f: impl Fn(String, RcFn<dyn Fn()>) -> V + 'static,
    ) -> Self {
        self.options.status.failed = Some(RcFn::new(Rc::new(move |message, retry| {
            f(message, retry).boxed()
        })));
        self
    }

    /// Stays at the end while new items arrive, as a log does. It stops when
    /// the user scrolls back, and starts again when they come back to the end
    /// or [`scroll_to_bottom`](ScrollHandle::scroll_to_bottom) is called.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::{label, virtual_list};
    /// let lines = signal(vec!["started".to_owned()]);
    /// let view = virtual_list(lines, |line| label(move || line.with(String::clone)))
    ///     .follow_end(true);
    /// ```
    #[inline(never)]
    pub fn follow_end(mut self, follow: bool) -> Self {
        self.options.follow_end = follow;
        self
    }

    /// Lets the app read and move the position. With [`key`](Self::key),
    /// [`scroll_to_key`](ScrollHandle::scroll_to_key) reveals an item.
    #[inline(never)]
    pub fn scroll_handle(mut self, handle: ScrollHandle) -> Self {
        self.options.handle = Some(handle);
        self
    }
}

impl<S: VirtualItems> View for VirtualList<S> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(move |tree| {
            let model = self.items.model(
                self.key
                    .map(|key| KeyOf(key, PhantomData, self.options.made)),
                ViewFn(self.view),
            );
            let id = build_pane(tree, model, self.options);
            self.modifiers.apply(tree, id)
        })
    }
}

/// Views in columns that fill the width. Create with [`virtual_grid`].
pub struct VirtualGrid<S: VirtualItems> {
    list: VirtualList<S>,
}

/// A scrolling grid that builds only the cells in sight. It has as many columns
/// of at least `min_item_width` as fit, sharing the width, and rows of
/// `item_height`.
///
/// Items, views and keys work as in [`virtual_list`], including what happens to
/// the state of a cell that scrolls away.
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::{label, virtual_grid};
/// let photos = signal(vec!["a.png".to_owned()]);
/// let view = virtual_grid(photos, 120., 80., |photo| {
///     label(move || photo.with(String::clone))
/// });
/// ```
#[cfg_attr(debug_assertions, track_caller)]
pub fn virtual_grid<S: VirtualItems, V: View + 'static>(
    items: S,
    min_item_width: f64,
    item_height: f64,
    view: impl Fn(S::Arg) -> V + 'static,
) -> VirtualGrid<S> {
    let mut list = virtual_list(items, view).item_size(item_height);
    list.options.min_width = Some(min_item_width.max(1.));
    VirtualGrid { list }
}

impl<S: VirtualItems> VirtualGrid<S> {
    /// Space between cells, both ways. Default: the theme's small gap.
    #[inline(never)]
    pub fn gap(mut self, gap: f64) -> Self {
        self.list = self.list.gap(gap);
        self
    }

    /// See [`VirtualList::overlay_scrollbars`].
    #[inline(never)]
    pub fn overlay_scrollbars(mut self, overlay: bool) -> Self {
        self.list = self.list.overlay_scrollbars(overlay);
        self
    }

    /// See [`VirtualList::key`].
    #[inline(never)]
    pub fn key<K: Hash + 'static>(mut self, key: impl Fn(&S::Item) -> K + 'static) -> Self {
        self.list = self.list.key(key);
        self
    }

    /// See [`VirtualList::empty`].
    #[inline(never)]
    pub fn empty<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.list = self.list.empty(f);
        self
    }

    /// See [`VirtualList::loading`].
    #[inline(never)]
    pub fn loading<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.list = self.list.loading(f);
        self
    }

    /// See [`VirtualList::failed`].
    #[inline(never)]
    pub fn failed<V: View + 'static>(
        mut self,
        f: impl Fn(String, RcFn<dyn Fn()>) -> V + 'static,
    ) -> Self {
        self.list = self.list.failed(f);
        self
    }

    /// See [`VirtualList::scroll_handle`].
    #[inline(never)]
    pub fn scroll_handle(mut self, handle: ScrollHandle) -> Self {
        self.list = self.list.scroll_handle(handle);
        self
    }

    #[inline(never)]
    pub fn size(
        mut self,
        w: impl sagui_core::reactive::IntoReactive<f64>,
        h: impl sagui_core::reactive::IntoReactive<f64>,
    ) -> Self {
        self.list = self.list.size(w, h);
        self
    }

    /// A fixed height in DIPs, instead of the height the parent gives.
    #[inline(never)]
    pub fn height(mut self, h: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
        self.list = self.list.height(h);
        self
    }

    #[inline(never)]
    pub fn flex(mut self, weight: impl sagui_core::reactive::IntoReactive<f64>) -> Self {
        self.list = self.list.flex(weight);
        self
    }

    #[inline(never)]
    pub fn accessible_label(mut self, label: impl crate::label::IntoTextSource) -> Self {
        self.list = self.list.accessible_label(label.into_text_source());
        self
    }

    #[inline(never)]
    pub fn test_id(mut self, id: impl Into<String>) -> Self {
        self.list = self.list.test_id(id);
        self
    }
}

impl<S: VirtualItems> View for VirtualGrid<S> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        self.list.build(tree)
    }
}
