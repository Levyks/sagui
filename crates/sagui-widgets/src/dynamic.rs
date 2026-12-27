//! Structural & dynamic UI combinators (equivalent to MewUI's `IsVisible`, `ContentControl`,
//! `TransitionContentControl`, `ItemsControl`, `AdornerLayer`, and `BusyIndicator`).

use crate::label::{IntoTextSource, TextSource};
use crate::repeated::{Made, Told};
use crate::stack::Orientation;
use rustc_hash::FxHashSet;
use sagui_core::animation::{AnimatedValue, Easing};
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, ReactiveScope, ReadSignal, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};
use std::f64::consts::TAU;
use std::hash::Hash;
use std::marker::PhantomData;
use std::time::Duration;

// ---------------------------------------------------------------------------
// show(cond, view) — chrome-free reactive `if` gate
// ---------------------------------------------------------------------------

/// Conditionally shows or collapses `child` based on a reactive boolean (signal, memo, or closure).
/// When `false`, the child takes `0×0` space and is skipped during paint, hit-testing, focus, and a11y.
pub struct Show {
    modifiers: sagui_core::tree::Modifiers,
    cond: ReactiveProp<bool>,
    child: sagui_core::tree::AnyView,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn show<V: View>(cond: impl IntoReactive<bool>, child: V) -> Show {
    Show {
        modifiers: Default::default(),
        cond: cond.into_reactive(),
        child: child.into_child(),
    }
}

struct ShowWidget {
    cond: ReactiveProp<bool>,
    cached: bool,
    control: Option<(f64, f64)>,
}

impl Show {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Show {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let child_id = self.child.build(tree);
            tree.insert_widget(
                ShowWidget {
                    cond: self.cond,
                    cached: true,
                    control: None,
                },
                smallvec![child_id],
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl Widget for ShowWidget {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn is_collapsed(&self) -> bool {
        !self.cached
    }
    fn is_child_visible(&self, _index: usize) -> bool {
        self.cached
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.cond.eval());
        let changed = next != self.cached;
        self.cached = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if !self.cached {
            return Size::ZERO;
        }
        let Some(&child) = children.first() else {
            return Size::ZERO;
        };
        let size = cx.measure_child(child, constraints);
        self.control = Some(cx.control_box(child, size));
        cx.wraps(&[child]);
        size
    }
    fn control_box(&self, size: Size) -> (f64, f64) {
        self.control.unwrap_or((0.0, size.height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if !self.cached {
            return;
        }
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}

// ---------------------------------------------------------------------------
// either(cond, then_view, else_view) — reactive conditional branch
// ---------------------------------------------------------------------------

/// Conditionally renders `then_view` when `cond` is `true`, or `else_view` when `false`.
pub struct Either {
    modifiers: sagui_core::tree::Modifiers,
    cond: ReactiveProp<bool>,
    then_view: sagui_core::tree::AnyView,
    else_view: sagui_core::tree::AnyView,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn either<A: View, B: View>(
    cond: impl IntoReactive<bool>,
    then_view: A,
    else_view: B,
) -> Either {
    Either {
        modifiers: Default::default(),
        cond: cond.into_reactive(),
        then_view: then_view.into_child(),
        else_view: else_view.into_child(),
    }
}

struct EitherWidget {
    cond: ReactiveProp<bool>,
    cached: bool,
    control: Option<(f64, f64)>,
}

impl Either {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Either {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let a = self.then_view.build(tree);
            let b = self.else_view.build(tree);
            tree.insert_widget(
                EitherWidget {
                    cond: self.cond,
                    cached: true,
                    control: None,
                },
                smallvec![a, b],
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl Widget for EitherWidget {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn is_child_visible(&self, index: usize) -> bool {
        if self.cached { index == 0 } else { index == 1 }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.cond.eval());
        let changed = next != self.cached;
        self.cached = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let idx = if self.cached { 0 } else { 1 };
        let Some(&child) = children.get(idx) else {
            return Size::ZERO;
        };
        let size = cx.measure_child(child, constraints);
        self.control = Some(cx.control_box(child, size));
        cx.wraps(&[child]);
        size
    }
    fn control_box(&self, size: Size) -> (f64, f64) {
        self.control.unwrap_or((0.0, size.height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let idx = if self.cached { 0 } else { 1 };
        if let Some(&c) = children.get(idx) {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}

// ---------------------------------------------------------------------------
// dyn_view(key_fn, builder) — dynamic subtree mounting/unmounting (ContentControl)
// ---------------------------------------------------------------------------

/// The key and the builder of a view that is swapped, without their types: the
/// widget over it is compiled once.
trait Swap {
    /// Reads the key, and returns whether it is another one.
    fn poll(&mut self) -> bool;
    fn build(&self, tree: &mut UiTree) -> NodeId;
}

struct ByKey<K, F, B> {
    key_fn: F,
    builder: B,
    key: Option<K>,
}

impl<K: PartialEq, V: View, F: Fn() -> K, B: Fn(&K) -> V> Swap for ByKey<K, F, B> {
    fn poll(&mut self) -> bool {
        let next = Some((self.key_fn)());
        let changed = self.key != next;
        self.key = next;
        changed
    }
    fn build(&self, tree: &mut UiTree) -> NodeId {
        let key = self
            .key
            .as_ref()
            .expect("a view is built once its key is known");
        (self.builder)(key).build(tree)
    }
}

/// Dynamically unmounts the previous subtree and mounts a freshly built view whenever `key_fn`
/// produces a new `K` (equivalent to MewUI's `ContentControl` / Solid's `<Switch>`).
pub struct DynView<K, V> {
    modifiers: sagui_core::tree::Modifiers,
    swap: Box<dyn Swap>,
    types: PhantomData<fn(K) -> (K, V)>,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn dyn_view<K: PartialEq + 'static, V: View + 'static>(
    key_fn: impl Fn() -> K + 'static,
    builder: impl Fn(&K) -> V + 'static,
) -> DynView<K, V> {
    DynView {
        modifiers: Default::default(),
        swap: Box::new(ByKey {
            key_fn,
            builder,
            key: None,
        }),
        types: PhantomData,
    }
}

struct DynViewWidget {
    swap: Box<dyn Swap>,
    needs_rebuild: bool,
    control: Option<(f64, f64)>,
}

impl<K: PartialEq + 'static, V: View + 'static> DynView<K, V> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<K: PartialEq + 'static, V: View + 'static> View for DynView<K, V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        build_dyn(tree, self.swap, self.modifiers)
    }
}

#[inline(never)]
fn build_dyn(
    tree: &mut UiTree,
    swap: Box<dyn Swap>,
    modifiers: sagui_core::tree::Modifiers,
) -> NodeId {
    let widget = DynViewWidget {
        swap,
        needs_rebuild: false,
        control: None,
    };
    let id = tree.insert_widget(widget, SmallVec::new());
    modifiers.apply(tree, id)
}

impl Widget for DynViewWidget {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (changed, deps) = reactive::track_reads(|| self.swap.poll());
        self.needs_rebuild |= changed;
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if !std::mem::take(&mut self.needs_rebuild) {
            return false;
        }
        let child_id = tree.mount(|tree| self.swap.build(tree));
        tree.replace_children(self_id, smallvec![child_id]);
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let Some(&child) = children.first() else {
            return Size::ZERO;
        };
        let size = cx.measure_child(child, constraints);
        self.control = Some(cx.control_box(child, size));
        cx.wraps(&[child]);
        size
    }
    fn control_box(&self, size: Size) -> (f64, f64) {
        self.control.unwrap_or((0.0, size.height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}

// ---------------------------------------------------------------------------
// TransitionContentControl — animated transitions on content swap
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ContentTransitionKind {
    None,
    #[default]
    Fade,
    SlideLeft,
    SlideRight,
    SlideUp,
    SlideDown,
}

/// Dynamic content container that plays a smooth slide/fade transition whenever `key_fn` changes.
pub struct TransitionContent<K, V> {
    modifiers: sagui_core::tree::Modifiers,
    swap: Box<dyn Swap>,
    kind: ContentTransitionKind,
    duration: Duration,
    types: PhantomData<fn(K) -> (K, V)>,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn transition_content<K: PartialEq + 'static, V: View + 'static>(
    key_fn: impl Fn() -> K + 'static,
    kind: ContentTransitionKind,
    builder: impl Fn(&K) -> V + 'static,
) -> TransitionContent<K, V> {
    TransitionContent {
        modifiers: Default::default(),
        swap: Box::new(ByKey {
            key_fn,
            builder,
            key: None,
        }),
        kind,
        duration: Duration::from_millis(220),
        types: PhantomData,
    }
}

impl<K, V> TransitionContent<K, V> {
    #[inline(never)]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }
}

struct TransitionContentWidget {
    swap: Box<dyn Swap>,
    /// Whether there was a view before.
    shown: bool,
    kind: ContentTransitionKind,
    duration: Duration,
    needs_rebuild: bool,
    progress: AnimatedValue,
    pending_animate: bool,
    last_now: Duration,
}

impl<K: PartialEq + 'static, V: View + 'static> TransitionContent<K, V> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<K: PartialEq + 'static, V: View + 'static> View for TransitionContent<K, V> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                TransitionContentWidget {
                    swap: self.swap,
                    shown: false,
                    kind: self.kind,
                    duration: self.duration,
                    needs_rebuild: false,
                    progress: AnimatedValue::new(1.0, self.duration, Easing::EaseOutCubic),
                    pending_animate: false,
                    last_now: Duration::ZERO,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for TransitionContentWidget {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn child_clip(&self, bounds: Rect, _child_index: usize) -> Option<sagui_core::tree::ChildClip> {
        Some(sagui_core::tree::ChildClip::rect(bounds))
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (changed, deps) = reactive::track_reads(|| self.swap.poll());
        if changed {
            self.needs_rebuild = true;
            if std::mem::replace(&mut self.shown, true) && self.kind != ContentTransitionKind::None
            {
                self.progress = AnimatedValue::new(0.0, self.duration, Easing::EaseOutCubic);
                self.pending_animate = true;
            }
        }
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if !self.needs_rebuild {
            return false;
        }
        self.needs_rebuild = false;
        if tree.reduced_motion() {
            self.progress.snap(1.0);
            self.pending_animate = false;
        }
        let child_id = tree.mount(|tree| self.swap.build(tree));
        tree.replace_children(self_id, smallvec![child_id]);
        true
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        self.last_now = now;
        if self.pending_animate {
            self.pending_animate = false;
            self.progress.animate_to(1.0);
        }
        let active = self.progress.tick(now);
        (active, active)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        cx.measure_wrapped(children, constraints)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            let t = self.progress.value();
            let offset = (1.0 - t) * 28.0;
            let shifted = match self.kind {
                ContentTransitionKind::SlideLeft => {
                    Rect::new(bounds.x0 + offset, bounds.y0, bounds.x1 + offset, bounds.y1)
                }
                ContentTransitionKind::SlideRight => {
                    Rect::new(bounds.x0 - offset, bounds.y0, bounds.x1 - offset, bounds.y1)
                }
                ContentTransitionKind::SlideUp => {
                    Rect::new(bounds.x0, bounds.y0 + offset, bounds.x1, bounds.y1 + offset)
                }
                ContentTransitionKind::SlideDown => {
                    Rect::new(bounds.x0, bounds.y0 - offset, bounds.x1, bounds.y1 - offset)
                }
                _ => bounds,
            };
            cx.arrange_child(c, shifted);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if self.kind == ContentTransitionKind::Fade && self.progress.value() < 0.99 {
            let alpha = ((1.0 - self.progress.value()) * 220.0).clamp(0.0, 220.0) as u8;
            let s = cx.theme().colors.surface;
            let bg = Color::rgba(s.r, s.g, s.b, alpha);
            cx.fill_rect(bounds, bg);
        }
    }
}

// ---------------------------------------------------------------------------
// for_each / items_control — dynamic list of arbitrary child widgets
// ---------------------------------------------------------------------------

/// Layout presenter mode for [`ItemsControl`] / [`for_each`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ItemsPresenterMode {
    Stack {
        orientation: Orientation,
        spacing: f64,
    },
    Wrap {
        h_spacing: f64,
        v_spacing: f64,
    },
}

impl Default for ItemsPresenterMode {
    fn default() -> Self {
        Self::Stack {
            orientation: Orientation::Vertical,
            spacing: 6.0,
        }
    }
}

impl IntoReactive<ItemsPresenterMode> for ItemsPresenterMode {
    fn into_reactive(self) -> ReactiveProp<Self> {
        ReactiveProp::Static(self)
    }
}

type PositionalTemplate<T, V> = BoxFn<dyn Fn(usize, &T) -> V>;
/// Reconciles the children of a node with the items; returns whether anything changed.
type KeyedReconciler<T> = BoxFn<dyn FnMut(&mut UiTree, NodeId, Vec<T>) -> bool>;

enum ItemsTemplate<T, V> {
    Positional(PositionalTemplate<T, V>),
    Keyed(KeyedReconciler<T>),
}

/// Dynamic reactive widget host (equivalent to MewUI's `ItemsControl` + `IDataTemplate`).
pub struct ItemsControl<T: 'static, V> {
    modifiers: sagui_core::tree::Modifiers,
    items: ReactiveProp<Vec<T>>,
    template: ItemsTemplate<T, V>,
    presenter: ReactiveProp<ItemsPresenterMode>,
}

/// Builds a dynamic vertical list. Each collection update rebuilds all rows.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn for_each<T: Clone + 'static, V: View + 'static>(
    items: impl IntoReactive<Vec<T>>,
    template: impl Fn(usize, &T) -> V + 'static,
) -> ItemsControl<T, V> {
    ItemsControl {
        modifiers: Default::default(),
        items: items.into_reactive(),
        template: ItemsTemplate::Positional(BoxFn::new(Box::new(template))),
        presenter: ItemsPresenterMode::default().into_reactive(),
    }
}

/// Builds each row once per key while the key remains present.
///
/// The template receives a live index and item. Keys should be unique and stable
/// across updates. Items with the same key are all shown, told apart by their
/// order; a debug build says so on standard error, and a headless test fails.
/// Removing a key unmounts the row and releases its index and item signals.
#[cfg_attr(debug_assertions, track_caller)]
pub fn for_each_keyed<T, K, V>(
    items: impl IntoReactive<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
    template: impl Fn(ReadSignal<usize>, ReadSignal<T>) -> V + 'static,
) -> ItemsControl<T, V>
where
    T: Clone + PartialEq + 'static,
    K: Eq + Hash + 'static,
    V: View + 'static,
{
    struct Row<T: 'static> {
        node: NodeId,
        index: RwSignal<usize>,
        item: RwSignal<T>,
    }
    /// The rows with one key, which is one row but for a mistake.
    struct Rows<T: 'static> {
        first: Row<T>,
        more: Vec<Row<T>>,
        /// How many of them the items of this update have so far.
        seen: usize,
    }

    let (made, told) = (Made::here("keyed list"), Told::default());
    let mut rows = sagui_core::map::Map::<K, Rows<T>>::default();
    let reconcile = move |tree: &mut UiTree, parent, items: Vec<T>| {
        let mut children = SmallVec::with_capacity(items.len());
        let mut same = None;
        for (index, item) in items.into_iter().enumerate() {
            let key = key(&item);
            let known = rows.get_mut(&key);
            let row = known.and_then(|known| {
                known.seen += 1;
                match known.seen {
                    1 => Some(&known.first),
                    nth => {
                        same = same.or_else(|| {
                            let all = children.iter();
                            let first =
                                all.enumerate().find(|(_, node)| **node == known.first.node);
                            Some((first?.0, index))
                        });
                        known.more.get(nth - 2)
                    }
                }
            });
            if let Some(row) = row {
                if row.index.get_untracked() != index {
                    row.index.set(index);
                }
                if row.item.with(|previous| previous != &item) {
                    row.item.set(item);
                }
                children.push(row.node);
                continue;
            }
            let mut scope = ReactiveScope::new();
            let index = scope.signal(index);
            let item = scope.signal(item);
            let node = tree.mount(|tree| template(index.read_only(), item.read_only()).build(tree));
            tree.attach_reactive_scope(node, scope);
            children.push(node);
            let row = Row { node, index, item };
            match rows.get_mut(&key) {
                Some(known) => known.more.push(row),
                None => {
                    let known = Rows {
                        first: row,
                        more: Vec::new(),
                        seen: 1,
                    };
                    rows.insert(key, known);
                }
            }
        }
        rows.retain(|_, known| {
            let seen = std::mem::take(&mut known.seen);
            known.more.truncate(seen.saturating_sub(1));
            seen > 0
        });
        told.check(made, same);
        if tree.children_of(parent) == children {
            return false;
        }
        tree.replace_children(parent, children);
        true
    };

    ItemsControl {
        modifiers: Default::default(),
        items: items.into_reactive(),
        template: ItemsTemplate::Keyed(BoxFn::new(Box::new(reconcile))),
        presenter: ItemsPresenterMode::default().into_reactive(),
    }
}

/// Alias for [`for_each`] matching MewUI's `ItemsControl` naming.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn items_control<T: Clone + 'static, V: View + 'static>(
    items: impl IntoReactive<Vec<T>>,
    template: impl Fn(usize, &T) -> V + 'static,
) -> ItemsControl<T, V> {
    for_each(items, template)
}

impl<T, V> ItemsControl<T, V> {
    #[inline(never)]
    pub fn presenter(mut self, presenter: impl IntoReactive<ItemsPresenterMode>) -> Self {
        self.presenter = presenter.into_reactive();
        self
    }

    #[inline(never)]
    pub fn horizontal(self, spacing: impl IntoReactive<f64>) -> Self {
        self.presenter(
            spacing
                .into_reactive()
                .map(|spacing| ItemsPresenterMode::Stack {
                    orientation: Orientation::Horizontal,
                    spacing,
                }),
        )
    }

    #[inline(never)]
    pub fn spacing(self, spacing: impl IntoReactive<f64>) -> Self {
        self.presenter(
            spacing
                .into_reactive()
                .map(|spacing| ItemsPresenterMode::Stack {
                    orientation: Orientation::Vertical,
                    spacing,
                }),
        )
    }

    /// The space between items, keeping the way they are laid out (a column by
    /// default, 6 apart).
    #[inline(never)]
    pub fn gap(self, gap: impl IntoReactive<f64>) -> Self {
        let gap = gap.into_reactive();
        let presenter = self.presenter.clone();
        self.presenter(move || {
            let gap = gap.eval();
            match presenter.eval() {
                ItemsPresenterMode::Stack { orientation, .. } => ItemsPresenterMode::Stack {
                    orientation,
                    spacing: gap,
                },
                ItemsPresenterMode::Wrap { .. } => ItemsPresenterMode::Wrap {
                    h_spacing: gap,
                    v_spacing: gap,
                },
            }
        })
    }

    #[inline(never)]
    pub fn wrap(
        self,
        h_spacing: impl IntoReactive<f64>,
        v_spacing: impl IntoReactive<f64>,
    ) -> Self {
        let h_spacing = h_spacing.into_reactive();
        let v_spacing = v_spacing.into_reactive();
        self.presenter(move || ItemsPresenterMode::Wrap {
            h_spacing: h_spacing.eval(),
            v_spacing: v_spacing.eval(),
        })
    }
}

struct ItemsControlWidget<T: 'static, V> {
    items: ReactiveProp<Vec<T>>,
    template: ItemsTemplate<T, V>,
    presenter_source: ReactiveProp<ItemsPresenterMode>,
    presenter: ItemsPresenterMode,
    presenter_changed: bool,
    pending_items: Option<Vec<T>>,
    item_dependencies: FxHashSet<SignalId>,
    item_epoch: Option<u64>,
    child_sizes: SmallVec<[Size; 16]>,
}

impl<T: Clone + 'static, V: View + 'static> ItemsControl<T, V> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<T: Clone + 'static, V: View + 'static> View for ItemsControl<T, V> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                ItemsControlWidget {
                    items: self.items,
                    template: self.template,
                    presenter_source: self.presenter,
                    presenter: ItemsPresenterMode::default(),
                    presenter_changed: false,
                    pending_items: None,
                    item_dependencies: FxHashSet::default(),
                    item_epoch: None,
                    child_sizes: SmallVec::new(),
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl<T: Clone + 'static, V: View + 'static> Widget for ItemsControlWidget<T, V> {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let items_changed = self.item_epoch.is_none_or(|epoch| {
            reactive::dependencies_changed_since(&self.item_dependencies, epoch)
        });
        if items_changed {
            let (items, deps) = reactive::track_reads(|| self.items.eval());
            self.pending_items = Some(items);
            self.item_dependencies = deps;
            self.item_epoch = Some(reactive::current_epoch());
        }
        let (presenter_changed, mut deps) =
            reactive::track_reads(|| self.presenter_source.update(&mut self.presenter));
        self.presenter_changed = presenter_changed;
        deps.extend(self.item_dependencies.iter().copied());
        (items_changed || presenter_changed, deps)
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.presenter_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let Some(snapshot) = self.pending_items.take() else {
            return false;
        };
        match &mut self.template {
            ItemsTemplate::Positional(template) => {
                let children = snapshot
                    .iter()
                    .enumerate()
                    .map(|(index, item)| tree.mount(|tree| template(index, item).build(tree)))
                    .collect();
                tree.replace_children(self_id, children);
                true
            }
            ItemsTemplate::Keyed(reconcile) => reconcile(tree, self_id, snapshot),
        }
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.child_sizes.clear();
        let children = &crate::stack::measure_present(cx, children, constraints)[..];
        match self.presenter {
            ItemsPresenterMode::Stack {
                orientation: Orientation::Vertical,
                spacing,
            } => {
                let child_c = BoxConstraints::new(
                    Size::new(constraints.min.width, 0.0),
                    Size::new(constraints.max.width, f64::INFINITY),
                );
                let mut max_w = 0.0_f64;
                let mut total_h = 0.0_f64;
                for (i, &c) in children.iter().enumerate() {
                    let sz = cx.measure_child(c, child_c);
                    self.child_sizes.push(sz);
                    max_w = max_w.max(sz.width);
                    total_h += sz.height;
                    if i > 0 {
                        total_h += spacing;
                    }
                }
                cx.wraps(children);
                constraints.constrain(Size::new(max_w, total_h))
            }
            ItemsPresenterMode::Stack {
                orientation: Orientation::Horizontal,
                spacing,
            } => {
                let child_c = BoxConstraints::new(
                    Size::new(0.0, constraints.min.height),
                    Size::new(f64::INFINITY, constraints.max.height),
                );
                let mut total_w = 0.0_f64;
                let mut max_h = 0.0_f64;
                for (i, &c) in children.iter().enumerate() {
                    let sz = cx.measure_child(c, child_c);
                    self.child_sizes.push(sz);
                    total_w += sz.width;
                    max_h = max_h.max(sz.height);
                    if i > 0 {
                        total_w += spacing;
                    }
                }
                constraints.constrain(Size::new(total_w, max_h))
            }
            ItemsPresenterMode::Wrap {
                h_spacing,
                v_spacing,
            } => {
                let max_line_w = constraints.max.width;
                let loose = BoxConstraints::loose(Size::new(max_line_w, f64::INFINITY));
                let mut line_w = 0.0_f64;
                let mut line_h = 0.0_f64;
                let mut total_w = 0.0_f64;
                let mut total_h = 0.0_f64;
                for &c in children {
                    let sz = cx.measure_child(c, loose);
                    self.child_sizes.push(sz);
                    let next_w = if line_w > 0.0 {
                        line_w + h_spacing + sz.width
                    } else {
                        sz.width
                    };
                    if line_w > 0.0 && next_w > max_line_w {
                        total_w = total_w.max(line_w);
                        total_h += line_h + v_spacing;
                        line_w = sz.width;
                        line_h = sz.height;
                    } else {
                        line_w = next_w;
                        line_h = line_h.max(sz.height);
                    }
                }
                total_w = total_w.max(line_w);
                total_h += line_h;
                constraints.constrain(Size::new(total_w, total_h))
            }
        }
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let children = &crate::stack::arrange_present(cx, children)[..];
        match self.presenter {
            ItemsPresenterMode::Stack {
                orientation: Orientation::Vertical,
                spacing,
            } => {
                let mut y = bounds.y0;
                for (i, &c) in children.iter().enumerate() {
                    let sz = self.child_sizes.get(i).copied().unwrap_or(Size::ZERO);
                    cx.arrange_child(
                        c,
                        Rect::from_origin_size(
                            Point::new(bounds.x0, y),
                            Size::new(bounds.width(), sz.height),
                        ),
                    );
                    y += sz.height + spacing;
                }
            }
            ItemsPresenterMode::Stack {
                orientation: Orientation::Horizontal,
                spacing,
            } => {
                let mut x = bounds.x0;
                for (i, &c) in children.iter().enumerate() {
                    let sz = self.child_sizes.get(i).copied().unwrap_or(Size::ZERO);
                    cx.arrange_child(
                        c,
                        Rect::from_origin_size(
                            Point::new(x, bounds.y0),
                            Size::new(sz.width, bounds.height()),
                        ),
                    );
                    x += sz.width + spacing;
                }
            }
            ItemsPresenterMode::Wrap {
                h_spacing,
                v_spacing,
            } => {
                let mut x = bounds.x0;
                let mut y = bounds.y0;
                let mut line_h = 0.0_f64;
                for (i, &c) in children.iter().enumerate() {
                    let sz = self.child_sizes.get(i).copied().unwrap_or(Size::ZERO);
                    if x > bounds.x0 && x + sz.width > bounds.x1 {
                        x = bounds.x0;
                        y += line_h + v_spacing;
                        line_h = 0.0;
                    }
                    cx.arrange_child(c, Rect::from_origin_size(Point::new(x, y), sz));
                    x += sz.width + h_spacing;
                    line_h = line_h.max(sz.height);
                }
            }
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}

// ---------------------------------------------------------------------------
// AdornerLayer — attaches an overlay adorner painted above target content
// ---------------------------------------------------------------------------

/// Wraps `content` and paints a custom adorner overlay (validation badge, selection handles,
/// drag indicators) on top of the content bounds.
pub struct AdornerLayer {
    modifiers: sagui_core::tree::Modifiers,
    content: sagui_core::tree::AnyView,
    adorner_paint: crate::custom_paint::PaintFn,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn adorner_layer<C: View>(
    content: C,
    adorner_paint: impl Fn(&mut PaintCx<'_>, Rect) + 'static,
) -> AdornerLayer {
    AdornerLayer {
        modifiers: Default::default(),
        content: content.into_child(),
        adorner_paint: BoxFn::new(Box::new(adorner_paint)),
    }
}

struct AdornerLayerWidget {
    adorner_paint: crate::custom_paint::PaintFn,
}

impl AdornerLayer {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for AdornerLayer {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let child = self.content.build(tree);
            tree.insert_widget(
                AdornerLayerWidget {
                    adorner_paint: self.adorner_paint,
                },
                smallvec![child],
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl Widget for AdornerLayerWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        cx.measure_wrapped(children, constraints)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        (self.adorner_paint)(cx, bounds);
    }
}

// ---------------------------------------------------------------------------
// BusyIndicator — modal/scrim loading overlay over any content
// ---------------------------------------------------------------------------

/// Wraps `content` and displays a translucent scrim + animated spinner + optional message while `busy` is `true`.
pub struct BusyIndicator {
    modifiers: sagui_core::tree::Modifiers,
    busy: ReactiveProp<bool>,
    message: Option<TextSource>,
    content: sagui_core::tree::AnyView,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn busy_indicator<C: View>(busy: impl IntoReactive<bool>, content: C) -> BusyIndicator {
    BusyIndicator {
        modifiers: Default::default(),
        busy: busy.into_reactive(),
        message: None,
        content: content.into_child(),
    }
}

impl BusyIndicator {
    /// Text under the spinner, also the name screen readers announce. It takes
    /// what a label takes, so it can follow the language:
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::{busy_indicator, label};
    /// let busy = signal(true);
    /// let saving = signal("Saving".to_owned());
    /// let view = busy_indicator(busy, label("Form")).message(saving);
    /// ```
    #[inline(never)]
    pub fn message(mut self, msg: impl IntoTextSource) -> Self {
        self.message = Some(msg.into_text_source());
        self
    }
}

struct BusyIndicatorWidget {
    busy: ReactiveProp<bool>,
    cached_busy: bool,
    source: Option<TextSource>,
    message: Option<String>,
    /// The message changed in the last update, so the card needs measuring.
    resized: bool,
    angle: f64,
    /// Measured so that the card can be sized around it.
    message_size: Size,
}

impl BusyIndicator {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for BusyIndicator {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let child = self.content.build(tree);
            tree.insert_widget(
                BusyIndicatorWidget {
                    busy: self.busy,
                    cached_busy: false,
                    source: self.message,
                    message: None,
                    resized: false,
                    angle: 0.0,
                    message_size: Size::ZERO,
                },
                smallvec![child],
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl Widget for BusyIndicatorWidget {
    // Only the busy scrim is painted, so only then can it be hit.
    fn hit_test_visible(&self) -> bool {
        self.cached_busy
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.resized {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    // What the scrim hides from the pointer is out of reach by other ways too.
    fn blocks_children(&self) -> bool {
        self.cached_busy
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((next, message), deps) = reactive::track_reads(|| {
            let message = self.source.as_ref().map(TextSource::eval);
            (self.busy.eval(), message)
        });
        self.resized = message != self.message;
        let changed = next != self.cached_busy || self.resized;
        self.cached_busy = next;
        self.message = message;
        (changed, deps)
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        if !self.cached_busy {
            return (false, false);
        }
        self.angle = (now.as_secs_f64() * 4.5) % TAU;
        (true, true)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if let Some(message) = &self.message {
            let style = cx.theme().typography.body;
            self.message_size = crate::chrome::measure(cx, message, style);
        }
        cx.measure_wrapped(children, constraints)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Live, Node, Role};
        if !self.cached_busy {
            return None;
        }
        let mut node = Node::new(Role::Group);
        node.set_busy();
        if let Some(message) = &self.message {
            node.set_label(message.clone());
            node.set_live(Live::Polite);
        }
        Some(node)
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if !self.cached_busy {
            return;
        }
        let theme = *cx.theme();
        // The window's own colour, so that the content dims without turning grey.
        let window = theme.colors.window;
        cx.fill_rect(bounds, window.with_alpha(166));

        let pad = f64::from(theme.container.padding);
        let gap = f64::from(theme.metrics.gap_field);
        let r = f64::from(theme.metrics.icon_size) * 0.8;
        let line = f64::from(theme.typography.body.line_height);
        let (below, text_width) = match self.message {
            Some(_) => (gap + line, self.message_size.width),
            None => (0.0, 0.0),
        };
        let center = bounds.center();
        let card = Rect::from_center_size(
            center,
            Size::new(
                text_width.max(r * 2.0) + pad * 2.0,
                r * 2.0 + below + pad * 2.0,
            ),
        );
        crate::chrome::floating(cx, card);

        let ring_center = Point::new(center.x, card.y0 + pad + r);
        let weight = r * 0.2;
        cx.stroke_circle(ring_center, r, theme.colors.track, weight);
        for i in 0..8 {
            let a = self.angle + (i as f64) * 0.28;
            let p0 = Point::new(ring_center.x + a.cos() * r, ring_center.y + a.sin() * r);
            let a2 = a + 0.26;
            let p1 = Point::new(ring_center.x + a2.cos() * r, ring_center.y + a2.sin() * r);
            cx.draw_line(p0, p1, theme.colors.accent, weight);
        }

        if let Some(ref msg) = self.message {
            crate::chrome::text(
                cx,
                msg.clone(),
                center.x - text_width * 0.5,
                card.y1 - pad - line * 0.5,
                theme.typography.body,
                theme.colors.text,
            );
        }
    }
}
/// Remount the child on each false-to-true transition.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn when<V: View + 'static>(
    condition: impl IntoReactive<bool>,
    build: impl Fn() -> V + 'static,
) -> impl View {
    let condition = condition.into_reactive();
    let visible = condition.clone();
    dyn_view(
        move || condition.eval(),
        move |visible| visible.then(&build),
    )
    .visible(visible)
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn switch<K: Clone + PartialEq + 'static, V: View + 'static>(
    key: impl IntoReactive<K>,
    build: impl Fn(&K) -> V + 'static,
) -> impl View {
    let key = key.into_reactive();
    dyn_view(move || key.eval(), build)
}
