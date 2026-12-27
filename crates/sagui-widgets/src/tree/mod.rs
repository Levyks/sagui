//! Keyed, virtualized tree. The check model stores branch intent separately
//! from derived state, so unseen descendants can inherit an earlier gesture.
//!
//! `items` is the only part compiled for each key type: it walks the source and
//! reads and writes what is keyed. `model` holds the entries and
//! visible rows, `widget` handles state and input, `paint` draws and describes.

mod items;
mod memory;
mod model;
mod motion;
mod paint;
mod reorder;
mod widget;

use crate::{
    IntoSource, Reply, ScrollHandle,
    engine::{
        AnyItem, Engine, Items, KeyOf, Many, Names, Predicate, Read, Rules, SelectedKeys, named,
        reader, source::Kind, typed,
    },
    repeated::Made,
    status::StatusViews,
};
use sagui_core::held::{BoxFn, RcFn};
use sagui_core::{
    id::{NodeId, SignalId},
    platform::UiDispatcher,
    reactive::{self, Bind, IntoReactive, ReactiveProp, RwSignal},
    render::Icon,
    task::{self, MaybeSend},
    tree::{AnyView, Modifiers, UiTree, View, ViewExt},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    future::Future,
    hash::Hash,
    marker::PhantomData,
    rc::Rc,
};

/// The mark of a check box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckState {
    #[default]
    Unchecked,
    Checked,
    Mixed,
}

/// Who decides what a check toggle changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckBehavior {
    /// Every row is checked on its own.
    Independent,
    /// A toggle applies to all descendants, and a parent shows what they hold.
    #[default]
    Cascade,
    /// The application writes the decision in [`Tree::on_check`].
    Custom,
}

/// What happens to the scroll position when the items of the source change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollBehavior {
    /// Stay where the view was, for live updates.
    #[default]
    Keep,
    /// Go to the first row, for a new set of results.
    Top,
}

/// The checks of a tree.
#[derive(Clone, Debug)]
pub struct CheckSet<K> {
    rules: sagui_core::map::Map<K, bool>,
    states: sagui_core::map::Map<K, CheckState>,
}
impl<K: Eq + Hash> Default for CheckSet<K> {
    fn default() -> Self {
        Self {
            rules: Default::default(),
            states: Default::default(),
        }
    }
}
impl<K: Eq + Hash> CheckSet<K> {
    /// The mark of `key`. A parent's mark summarizes all of its descendants,
    /// shown or hidden by a filter.
    pub fn state(&self, key: &K) -> CheckState {
        self.states.get(key).copied().unwrap_or_else(|| {
            if self.rules.get(key) == Some(&true) {
                CheckState::Checked
            } else {
                CheckState::Unchecked
            }
        })
    }
    pub fn set(&mut self, key: K, value: bool) {
        self.states.remove(&key);
        self.rules.insert(key, value);
    }
    /// Enumerate checked keys after reconciliation with the tree, including
    /// branches, and keys kept by [`Tree::keep_missing_checks`].
    pub fn checked(&self) -> impl Iterator<Item = &K> {
        let kept = self
            .rules
            .iter()
            .filter(|(k, on)| **on && !self.states.contains_key(k));
        self.states
            .iter()
            .filter_map(|(k, v)| (*v == CheckState::Checked).then_some(k))
            .chain(kept.map(|(k, _)| k))
    }
    pub fn clear(&mut self) {
        self.states.clear();
        self.rules.clear();
    }
}

/// What a custom row or a trailing view is built from. It is rebuilt when any
/// of these change.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TreeRow<K> {
    pub key: K,
    pub label: String,
    pub depth: usize,
    pub branch: bool,
    /// Open on screen, also when only a filter opened it.
    pub expanded: bool,
    pub selected: bool,
    pub current: bool,
    pub disabled: bool,
    pub loading: bool,
    pub checked: Option<CheckState>,
    /// Checked leaves at or below this row. Zero when the tree has no checks.
    pub checked_count: usize,
    /// Leaves at or below this row that can be checked, hidden ones included.
    /// Disabled and non-checkable rows are not counted, and a branch that is not
    /// loaded yet counts as one. Zero when the tree has no checks.
    pub leaf_count: usize,
}

impl<K> TreeRow<K> {
    /// A root leaf with nothing chosen or checked, to try a row view with.
    /// Change the fields that are to be otherwise.
    pub fn new(key: K, label: impl Into<String>) -> Self {
        Self {
            key,
            label: label.into(),
            depth: 0,
            branch: false,
            expanded: false,
            selected: false,
            current: false,
            disabled: false,
            loading: false,
            checked: None,
            checked_count: 0,
            leaf_count: 0,
        }
    }
}

/// Gives the children of an item to a function.
type Children = BoxFn<dyn Fn(&AnyItem, &mut dyn FnMut(&dyn Items))>;
type RowBuilder<K> = BoxFn<dyn Fn(TreeRow<K>) -> AnyView>;
/// Gets the dispatcher of the tree, for [`Tree::load_children`].
type Loader<K> = BoxFn<dyn FnMut(&K, Loading<K>, Option<&UiDispatcher>)>;
type KeyHandler<K> = BoxFn<dyn FnMut(&K)>;
type CheckHandler<K> = BoxFn<dyn FnMut(&K, bool)>;
type StateOf<K> = BoxFn<dyn Fn(&K) -> CheckState>;

enum Load {
    Pending(u64),
    Ready(Rc<dyn Items>),
    Failed(String),
}
type Loads<K> = RwSignal<sagui_core::map::Map<K, Load>>;

/// Completion on the UI thread. A collapse, replaced model or unmount cancels it.
pub struct TreeLoad<T: 'static, K: 'static> {
    load: Loading<K>,
    item: PhantomData<fn(T) -> T>,
}
impl<T, K: Eq + Hash> TreeLoad<T, K> {
    pub fn complete(self, children: Vec<T>) -> bool {
        self.load.finish(Load::Ready(Rc::new(children)))
    }
    pub fn fail(self) -> bool {
        self.load.finish(Load::Failed(String::new()))
    }
}

/// [`TreeLoad`] without the type of the items.
struct Loading<K: 'static> {
    key: K,
    loads: Loads<K>,
    ticket: u64,
    ancestors: Vec<K>,
    /// The local source, and when the request was made.
    source: Option<SignalId>,
    epoch: u64,
    expanded: RwSignal<HashSet<K>>,
    /// Set while a filter opens branches without touching `expanded`.
    filtering: Rc<Cell<bool>>,
}
impl<K: Eq + Hash> Loading<K> {
    fn typed<T>(self) -> TreeLoad<T, K> {
        TreeLoad {
            load: self,
            item: PhantomData,
        }
    }
    fn finish(self, value: Load) -> bool {
        let replaced = || {
            self.source.is_some_and(|id| {
                reactive::dependencies_changed_since(&std::iter::once(id).collect(), self.epoch)
            })
        };
        let open = || {
            self.filtering.get()
                || self.expanded.with(|s| {
                    s.contains(&self.key) && self.ancestors.iter().all(|key| s.contains(key))
                })
        };
        if !self.loads.is_alive()
            || !self.expanded.is_alive()
            || replaced()
            || !open()
            || !self
                .loads
                .with(|m| matches!(m.get(&self.key), Some(Load::Pending(t)) if *t == self.ticket))
        {
            return false;
        }
        self.loads.update(|m| {
            m.insert(self.key, value);
        });
        true
    }
}

/// What the widget needs to know besides the items themselves.
struct Options {
    several_keys: Option<widget::SeveralKeys>,
    behavior: CheckBehavior,
    check_visible_only: bool,
    activate_on_click: bool,
    toggle_on_label_click: bool,
    expand_on_click: bool,
    status: StatusViews,
    on_source_change: ScrollBehavior,
    scroll_handle: Option<ScrollHandle>,
    filter_text: Option<ReactiveProp<String>>,
    row_height: Option<f64>,
    lines: bool,
    group_roots: bool,
    has_checks: bool,
    /// The marks come from `check_state`.
    custom_marks: bool,
    has_filter: bool,
    has_row: bool,
    has_trailing: bool,
}

/// A keyed tree of rows. Create one with [`tree`].
///
/// In a box, so that a chain of modifiers moves one pointer.
pub struct Tree<T: 'static, K: 'static> {
    plain: Box<Plain<K>>,
    item: PhantomData<fn(T) -> T>,
}

// For the modifiers every view has.
impl<T, K> std::ops::Deref for Tree<T, K> {
    type Target = Plain<K>;

    fn deref(&self) -> &Plain<K> {
        &self.plain
    }
}

impl<T, K> std::ops::DerefMut for Tree<T, K> {
    fn deref_mut(&mut self) -> &mut Plain<K> {
        &mut self.plain
    }
}

/// What was said about a tree. It does not name the item type, so that the code
/// which reads it is compiled once for each key type.
#[doc(hidden)]
pub struct Plain<K: 'static> {
    modifiers: Modifiers,
    /// Taken when the tree is built.
    source: Option<Kind>,
    made: Made,
    /// For the items of the source, which the engine reads.
    name: Rc<dyn KeyOf>,
    names: Names<K>,
    /// For the items under them.
    key: Read<K>,
    label: Option<Read<String>>,
    children: Option<Children>,
    disabled: Option<Predicate>,
    checkable: Option<Predicate>,
    lazy: Option<Predicate>,
    filter: Option<Predicate>,
    filter_text: Option<ReactiveProp<String>>,
    icon: Option<Read<Option<Icon>>>,
    selected: Option<RwSignal<Option<K>>>,
    selected_many: Option<Box<dyn Many<K>>>,
    /// Set with `selected_many`.
    several_keys: Option<widget::SeveralKeys>,
    expanded: Option<RwSignal<HashSet<K>>>,
    checked: Option<RwSignal<CheckSet<K>>>,
    check_state: Option<StateOf<K>>,
    behavior: CheckBehavior,
    local_checks: bool,
    check_visible_only: bool,
    keep_missing: bool,
    render: Option<RowBuilder<K>>,
    trailing: Option<RowBuilder<K>>,
    loader: Option<Loader<K>>,
    /// Set with `loader` for children.
    memory: Option<memory::NewMemory<K>>,
    on_check: Option<CheckHandler<K>>,
    on_activate: Option<KeyHandler<K>>,
    activate_on_click: bool,
    toggle_on_label_click: bool,
    expand_on_click: bool,
    status: StatusViews,
    on_source_change: ScrollBehavior,
    scroll_handle: Option<ScrollHandle>,
    row_height: Option<f64>,
    lines: bool,
    group_roots: bool,
    reorder: Option<reorder::Make<K>>,
    can_drop: Option<reorder::CanDrop<K>>,
    reorder_any_view: bool,
}

/// A tree over `source`, a `Vec` signal, a memo or a [`remote`](crate::remote)
/// loader of the top rows. `key` should be unique in the whole tree and stable.
/// Items with the same key are all shown, and what is chosen, checked or open counts
/// for each of them. A debug build says so on standard error, and a headless test
/// fails. What an item loaded is not shown again for one inside it with its key.
///
/// A remote source shows loading, error with retry and empty rows, asks for the
/// next page when the end comes into view, and gets [`Tree::filter_text`] as its
/// search text.
#[cfg_attr(debug_assertions, track_caller)]
pub fn tree<T: 'static, K: Clone + Eq + Hash + 'static>(
    source: impl IntoSource<T>,
    key: impl Fn(&T) -> K + 'static,
) -> Tree<T, K> {
    let names = Names::new();
    let key = Rc::new(key);
    let same = key.clone();
    let name = named(move |item| same(item), &names);
    let key = reader(move |item| key(item));
    Tree {
        plain: Plain::new(source.into_source().0, name, names, key, Made::here("tree")),
        item: PhantomData,
    }
}

impl<K: 'static> Plain<K> {
    #[inline(never)]
    #[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
    fn new(
        source: Kind,
        name: Rc<dyn KeyOf>,
        names: Names<K>,
        key: Read<K>,
        made: Made,
    ) -> Box<Self> {
        Box::new(Self {
            modifiers: Default::default(),
            source: Some(source),
            made,
            name,
            names,
            key,
            label: None,
            children: None,
            disabled: None,
            checkable: None,
            lazy: None,
            filter: None,
            filter_text: None,
            icon: None,
            selected: None,
            selected_many: None,
            several_keys: None,
            expanded: None,
            checked: None,
            check_state: None,
            behavior: CheckBehavior::Cascade,
            local_checks: false,
            check_visible_only: false,
            keep_missing: false,
            render: None,
            trailing: None,
            loader: None,
            memory: None,
            on_check: None,
            on_activate: None,
            activate_on_click: false,
            toggle_on_label_click: false,
            expand_on_click: false,
            status: StatusViews::default(),
            on_source_change: ScrollBehavior::Keep,
            scroll_handle: None,
            row_height: None,
            lines: true,
            group_roots: false,
            reorder: None,
            can_drop: None,
            reorder_any_view: false,
        })
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Tree<T, K> {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();

    #[inline(never)]
    pub fn children(mut self, get: impl Fn(&T) -> &[T] + 'static) -> Self {
        self.children = Some(BoxFn::new(Box::new(move |item, f| f(&get(typed(item))))));
        self
    }
    #[inline(never)]
    pub fn label(mut self, get: impl Fn(&T) -> &str + 'static) -> Self {
        self.label = Some(reader(move |t| get(t).into()));
        self
    }
    #[inline(never)]
    pub fn format_label(mut self, get: impl Fn(&T) -> String + 'static) -> Self {
        self.label = Some(reader(get));
        self
    }
    /// An icon before the label. Rows that get `None` have no room for one.
    #[inline(never)]
    pub fn icon(mut self, get: impl Fn(&T) -> Option<Icon> + 'static) -> Self {
        self.icon = Some(reader(get));
        self
    }
    #[inline(never)]
    pub fn disabled_if(mut self, get: impl Fn(&T) -> bool + 'static) -> Self {
        self.disabled = Some(reader(get));
        self
    }
    #[inline(never)]
    pub fn checkable_if(mut self, get: impl Fn(&T) -> bool + 'static) -> Self {
        self.checkable = Some(reader(get));
        self
    }

    /// Shows only the items `keep` accepts, and their ancestors, which open
    /// while the filter lasts. A matching branch with no match below it starts
    /// closed and opens to all it holds. `expanded` is not written, so what was
    /// open comes back when every item is accepted again. Signals read by `keep` are
    /// tracked. Hidden rows keep their checks and still count for their parents.
    /// Items of a lazy branch that is not loaded are not searched.
    #[inline(never)]
    pub fn filter(mut self, keep: impl Fn(&T) -> bool + 'static) -> Self {
        self.filter = Some(reader(keep));
        self
    }
    /// Like [`filter`](Self::filter), matching labels that have every word of
    /// `text`, in any order, ignoring case and accents. A new text scrolls to the top. Empty text
    /// shows everything. With a remote source the text is sent to the loader
    /// instead.
    #[inline(never)]
    pub fn filter_text(mut self, text: impl IntoReactive<String>) -> Self {
        self.filter_text = Some(text.into_reactive());
        self
    }

    /// Children fetched when a branch that has none is first opened. `has`
    /// tells which items are branches. Complete the [`TreeLoad`] on the UI
    /// thread. See [`load_children`](Self::load_children) to answer from another
    /// thread.
    #[inline(never)]
    pub fn lazy(
        mut self,
        has: impl Fn(&T) -> bool + 'static,
        mut load: impl FnMut(&K, TreeLoad<T, K>) + 'static,
    ) -> Self {
        self.lazy = Some(reader(has));
        self.loader = Some(BoxFn::new(Box::new(move |key, request, _| {
            load(key, request.typed())
        })));
        self
    }
    /// Like [`lazy`](Self::lazy), answered with a [`Reply`], which can move to a
    /// worker thread when `T` is `Send`. Dropping it unanswered is a failure.
    /// All children are expected in one answer: `has_more`, totals and cursors
    /// are ignored.
    ///
    /// # Panics
    ///
    /// When a branch is opened in a tree whose host has set no dispatcher, as a bare
    /// `UiTree` has none.
    #[inline(never)]
    pub fn load_children(
        self,
        has: impl Fn(&T) -> bool + 'static,
        mut load: impl FnMut(&K, Reply<T>) + 'static,
    ) -> Self {
        self.answered(has, move |key, dispatcher, request| {
            let reply = crate::engine::request(dispatcher.clone(), move |answer| {
                match answer {
                    Ok(children) => request.finish(Load::Ready(Rc::new(children))),
                    Err(message) => request.finish(Load::Failed(message)),
                };
            });
            load(key, reply);
        })
    }

    /// Like [`lazy`](Self::lazy), with a future that gives the children or an error, as
    /// for [`load`](crate::load). Collapsing the branch forgets the answer; the futures
    /// stop when the tree goes away.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::tree;
    /// #[derive(Clone, PartialEq)]
    /// struct Folder {
    ///     path: String,
    ///     children: Vec<Folder>,
    /// }
    /// async fn read(path: String) -> Result<Vec<Folder>, String> {
    ///     Ok(vec![Folder { path: path + "/a", children: Vec::new() }])
    /// }
    /// let roots = signal(Vec::<Folder>::new());
    /// let view = tree(roots, |folder: &Folder| folder.path.clone())
    ///     .label(|folder| &folder.path)
    ///     .children(|folder| &folder.children)
    ///     .await_children(|_| true, |path| read(path.clone()));
    /// ```
    ///
    /// # Panics
    ///
    /// As [`load_children`](Self::load_children).
    pub fn await_children<E, Fut>(
        self,
        has: impl Fn(&T) -> bool + 'static,
        mut load: impl FnMut(&K) -> Fut + 'static,
    ) -> Self
    where
        T: MaybeSend,
        E: std::fmt::Display + MaybeSend + 'static,
        Fut: Future<Output = Result<Vec<T>, E>> + MaybeSend + 'static,
    {
        let tasks = Rc::new(RefCell::new(Vec::new()));
        let mut last = 0_u64;
        self.answered(has, move |key, dispatcher, request| {
            last += 1;
            let (id, running) = (last, Rc::downgrade(&tasks));
            let future = load(key);
            let task = task::start(dispatcher, future, move |answer| {
                // Its own task has ended, and is dropped outside the borrow.
                let ended = running.upgrade().and_then(|tasks| {
                    let mut tasks = tasks.borrow_mut();
                    let at = tasks.iter().position(|(other, _)| *other == id)?;
                    Some(tasks.swap_remove(at))
                });
                drop(ended);
                match answer {
                    Some(Ok(children)) => request.finish(Load::Ready(Rc::new(children))),
                    Some(Err(error)) => request.finish(Load::Failed(error.to_string())),
                    None => request.finish(Load::Failed(String::new())),
                };
            });
            if let Some(task) = task {
                tasks.borrow_mut().push((id, task));
            }
        })
    }

    /// What [`load_children`](Self::load_children) and
    /// [`await_children`](Self::await_children) share.
    fn answered(
        mut self,
        has: impl Fn(&T) -> bool + 'static,
        mut load: impl FnMut(&K, &UiDispatcher, Loading<K>) + 'static,
    ) -> Self {
        self.lazy = Some(reader(has));
        self.memory = Some(memory::new);
        self.loader = Some(BoxFn::new(Box::new(move |key, request, dispatcher| {
            let dispatcher = dispatcher
                .expect("children that are loaded need a tree whose host set a dispatcher");
            load(key, dispatcher, request);
        })));
        self
    }

    /// Lets nodes be moved, by drag (the whole selection, if the node is part of
    /// it), by finger after a long press, and by keys: Alt+Up and Alt+Down among
    /// siblings, Alt+Right into the sibling above and Alt+Left out after the
    /// parent. The tree reports the move in keys and changes nothing itself.
    ///
    /// [`crate::DropEdge::Into`] is offered on branches, and on every node when
    /// [`Tree::can_drop`] is set, so that it can say which. A node never goes
    /// into itself or under itself.
    ///
    /// Nodes do not move while a filter hides some, nor in a remote tree. See
    /// [`Tree::reorder_in_any_view`].
    #[inline(never)]
    pub fn on_reorder(mut self, report: impl Fn(crate::Reorder<K>) + 'static) -> Self {
        self.reorder = Some(reorder::plugin(RcFn::new(Rc::new(report))));
        self
    }
    /// Which moves `on_reorder` takes. Asked while dragging, so keep it quick.
    #[inline(never)]
    pub fn can_drop(mut self, allow: impl Fn(&crate::Reorder<K>) -> bool + 'static) -> Self {
        self.can_drop = Some(Rc::new(allow));
        self
    }
    /// Lets `on_reorder` move nodes while filtered or remote too.
    #[inline(never)]
    pub fn reorder_in_any_view(mut self, any: bool) -> Self {
        self.reorder_any_view = any;
        self
    }

    /// The selected row, or with [`selected_many`](Self::selected_many) the row
    /// chosen last. A key that leaves a local source is dropped.
    #[inline(never)]
    pub fn selected(mut self, s: RwSignal<Option<K>>) -> Self {
        self.selected = Some(s);
        self
    }
    /// Several selected rows: Ctrl adds or removes one, Shift takes a range of
    /// the rows on screen, by pointer or arrow keys.
    #[inline(never)]
    pub fn selected_many<C: SelectedKeys<K>>(mut self, s: impl Bind<C>) -> Self {
        self.selected_many = Some(C::many(s.bind()));
        self.several_keys = Some(widget::several_keys);
        self
    }
    #[inline(never)]
    pub fn expanded(mut self, s: RwSignal<HashSet<K>>) -> Self {
        self.expanded = Some(s);
        self
    }
    #[inline(never)]
    pub fn checked(mut self, s: RwSignal<CheckSet<K>>) -> Self {
        self.checked = Some(s);
        self
    }
    #[inline(never)]
    pub fn checkboxes(mut self) -> Self {
        self.local_checks = true;
        self
    }
    #[inline(never)]
    pub fn check_behavior(mut self, behavior: CheckBehavior) -> Self {
        self.behavior = behavior;
        self
    }
    /// The marks of a [`CheckBehavior::Custom`] tree, mixed included. It is
    /// called for every item, also hidden ones, and signals it reads are
    /// tracked. It replaces the marks of [`checked`](Self::checked).
    #[inline(never)]
    pub fn check_state(mut self, state: impl Fn(&K) -> CheckState + 'static) -> Self {
        self.check_state = Some(BoxFn::new(Box::new(state)));
        self
    }
    /// While a filter hides rows, a parent's check box changes only the leaves
    /// on screen. By default it changes all descendants, hidden ones included,
    /// because that is what the parent's mark stands for. A matching group with
    /// no matching item under it stands for all of them.
    #[inline(never)]
    pub fn check_visible_only(mut self) -> Self {
        self.check_visible_only = true;
        self
    }
    /// Keeps the checks of keys that leave the source, so they return with the
    /// item. By default a local source drops them. A remote source never does.
    #[inline(never)]
    pub fn keep_missing_checks(mut self) -> Self {
        self.keep_missing = true;
        self
    }
    #[inline(never)]
    pub fn on_check(mut self, f: impl FnMut(&K, bool) + 'static) -> Self {
        self.on_check = Some(BoxFn::new(Box::new(f)));
        self
    }
    /// Runs for Enter and for a double click on a row's label.
    #[inline(never)]
    pub fn on_activate(mut self, f: impl FnMut(&K) + 'static) -> Self {
        self.on_activate = Some(BoxFn::new(Box::new(f)));
        self
    }
    /// A single click on the label activates, instead of a double click.
    #[inline(never)]
    pub fn activate_on_click(mut self) -> Self {
        self.activate_on_click = true;
        self
    }
    /// A click on the label also toggles the row's check box.
    #[inline(never)]
    pub fn toggle_on_label_click(mut self) -> Self {
        self.toggle_on_label_click = true;
        self
    }
    /// A click on a branch's name, or Enter on it, opens or closes it. With or
    /// without a filter. A double click does it once.
    #[inline(never)]
    pub fn expand_on_click(mut self) -> Self {
        self.expand_on_click = true;
        self
    }
    /// Shown when there are no rows. Default: a row saying "No items".
    #[inline(never)]
    pub fn empty<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.status.empty = Some(RcFn::new(Rc::new(move || f().boxed())));
        self
    }
    /// Shown while a [`remote`](crate::remote) source loads its first rows.
    /// Branches that load keep their own row.
    #[inline(never)]
    pub fn loading<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.status.loading = Some(RcFn::new(Rc::new(move || f().boxed())));
        self
    }
    /// Shown when a remote source failed before giving rows. Gets the message
    /// (localized when the loader gave none) and a function that asks again.
    #[inline(never)]
    pub fn failed<V: View + 'static>(
        mut self,
        f: impl Fn(String, std::rc::Rc<dyn Fn()>) -> V + 'static,
    ) -> Self {
        self.status.failed = Some(RcFn::new(Rc::new(move |message, retry| {
            f(message, retry).boxed()
        })));
        self
    }
    /// What the scroll position does when the source's items change (default
    /// [`ScrollBehavior::Keep`]).
    #[inline(never)]
    pub fn on_source_change(mut self, behavior: ScrollBehavior) -> Self {
        self.on_source_change = behavior;
        self
    }
    /// Lets the app read and move the position. `scroll_to_key` waits until the
    /// row is shown: it does not open its ancestors.
    #[inline(never)]
    pub fn scroll_handle(mut self, handle: ScrollHandle) -> Self {
        self.scroll_handle = Some(handle);
        self
    }
    /// Height of a row, at least 24 (default: the theme's row height).
    #[inline(never)]
    pub fn row_height(mut self, h: impl Into<f64>) -> Self {
        self.row_height = Some(h.into().max(24.));
        self
    }
    /// Lines that connect children to their parent (default true).
    #[inline(never)]
    pub fn lines(mut self, lines: bool) -> Self {
        self.lines = lines;
        self
    }
    /// Sets top rows in semibold, with a line between top-level groups.
    #[inline(never)]
    pub fn group_roots(mut self) -> Self {
        self.group_roots = true;
        self
    }
    /// Replaces the label with a view. Disclosure, check box and icon remain.
    #[inline(never)]
    pub fn row<V: View + 'static>(mut self, render: impl Fn(TreeRow<K>) -> V + 'static) -> Self {
        self.render = Some(BoxFn::new(Box::new(move |r| render(r).boxed())));
        self
    }
    /// A view at the end of each row, such as a count. Return an empty view for
    /// rows that show nothing.
    #[inline(never)]
    pub fn trailing<V: View + 'static>(
        mut self,
        render: impl Fn(TreeRow<K>) -> V + 'static,
    ) -> Self {
        self.trailing = Some(BoxFn::new(Box::new(move |r| render(r).boxed())));
        self
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> View for Tree<T, K> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        build(tree, self.plain)
    }
}

#[inline(never)]
fn build<K: Clone + Eq + Hash + 'static>(tree: &mut UiTree, mut plain: Box<Plain<K>>) -> NodeId {
    tree.mount(move |tree| {
        let modifiers = std::mem::take(&mut plain.modifiers);
        if plain.local_checks && plain.checked.is_none() {
            plain.checked = Some(reactive::signal(CheckSet::default()));
        }
        assert!(
            plain.behavior != CheckBehavior::Custom || plain.on_check.is_some(),
            "custom checking requires on_check"
        );
        assert!(
            plain.behavior == CheckBehavior::Custom || plain.check_state.is_none(),
            "check_state requires CheckBehavior::Custom"
        );
        let source = plain.source.take().expect("a tree is built once");
        let engine = Engine::over(source, plain.name.clone(), Rules::default());
        engine.start();
        let options = Options {
            behavior: plain.behavior,
            several_keys: plain.several_keys,
            check_visible_only: plain.check_visible_only,
            activate_on_click: plain.activate_on_click,
            toggle_on_label_click: plain.toggle_on_label_click,
            expand_on_click: plain.expand_on_click,
            status: std::mem::take(&mut plain.status),
            on_source_change: plain.on_source_change,
            scroll_handle: plain.scroll_handle,
            filter_text: plain.filter_text.take(),
            row_height: plain.row_height,
            lines: plain.lines,
            group_roots: plain.group_roots,
            has_checks: plain.checked.is_some() || plain.check_state.is_some(),
            custom_marks: plain.check_state.is_some(),
            has_filter: plain.filter.is_some(),
            has_row: plain.render.is_some(),
            has_trailing: plain.trailing.is_some(),
        };
        let can_drop = plain.can_drop.take();
        let any_view = plain.reorder_any_view;
        let reorder = plain
            .reorder
            .take()
            .map(|make| make(tree, can_drop, any_view));
        let items = Box::new(items::Keyed::new(plain, engine));
        widget::insert(options, items, tree, modifiers, reorder)
    })
}
