//! The one implementation of keyed items, visible order, filtering, sorting,
//! selection and navigation behind the data widgets.
//!
//! Three memos keep the work proportional to what changed: keys follow the
//! source, sorting follows keys and sort values, and the visible rows follow
//! both plus the filter. Selecting an item touches none of them.
//!
//! Most of it needs only the keys: [`Core`] and the [`Keyed`] handle are
//! compiled once for each key type, which applications have few of. What reads
//! the items is in [`Typed`], once for each item type, behind [`Items`]. Its
//! methods are whole passes over the rows, so that no loop calls through an
//! object for each item.

mod diff;
mod immutable;
mod navigation;
mod order;
mod remote;
mod row;
mod selection;
pub(crate) mod source;
#[cfg(test)]
mod tests;

pub(crate) use diff::Changed;
pub(crate) use navigation::{Move, TypeAhead, step};
pub(crate) use order::{Headings, SortBy, SortValue, Sorter, hide};
pub(crate) use remote::{Delivery, Driver, Status, request};
pub use remote::{Query, Remote, Reply, Sort, remote};
pub use row::Row;
pub(crate) use selection::Many;
pub use selection::SelectedKeys;
pub(crate) use selection::{Selection, Selector};
pub use source::IntoSource;
pub(crate) use source::Source;

use diff::{Keys, Page};
use order::{Sorted, Visible};
use sagui_core::{
    id::SignalId,
    reactive::{self, Effect, Memo, RwSignal, signal},
};
use source::{Kind, Local};
use std::{cell::RefCell, hash::Hash, rc::Rc};

type KeyOf<T, K> = Rc<dyn Fn(&T) -> K>;
type Predicate<T> = Rc<dyn Fn(&T) -> bool>;
/// Gets the item and the search text in lower case.
type Matcher<T> = Rc<dyn Fn(&T, &str) -> bool>;
type GroupOf<T> = Rc<dyn Fn(&T) -> String>;
type SortItems<T> = fn(&mut Sorted, &[T], &[Sorter<T>], bool) -> bool;
/// [`order::headings`], for rows that keep their order.
type HeadingsOf = fn(usize, &dyn Fn(usize) -> Option<String>) -> Headings;
/// Leaves rows of the sorted ones out, given the groups. The last argument says
/// which rows are not loaded yet.
type Fold = Rc<dyn Fn(Vec<u32>, Headings, &dyn Fn(u32) -> bool) -> (Vec<u32>, Headings)>;

/// Grouping, and the functions that do it. Only [`Grouping::new`] names them, so
/// that an application without groups links neither.
pub(crate) struct Grouping<T> {
    label: GroupOf<T>,
    local: fn(Vec<u32>, &dyn Fn(usize) -> String) -> order::Grouped,
    remote: HeadingsOf,
}

impl<T> Grouping<T> {
    /// Call where grouping is asked for, not where a widget is built.
    pub fn new(label: GroupOf<T>) -> Self {
        Self {
            label,
            local: order::group,
            remote: order::headings,
        }
    }
}

enum Backend<T: 'static> {
    Local(Local<T>),
    Remote(Box<dyn Driver<T>>),
}

/// The part of the engine's state that knows nothing of items or keys.
#[derive(Default)]
struct View {
    sorted: Sorted,
    visible: Visible,
    text: String,
    /// The rows the filter and the search left, those of closed groups
    /// included.
    matching: usize,
    /// Bumped with the sorters, to force a sort.
    sorters_revision: u64,
    sorted_revision: u64,
    /// When the local source was last read, once it was.
    source_epoch: Option<u64>,
}

impl View {
    /// Whether the local source was written since it was last read.
    fn read_source(&mut self, id: SignalId) -> bool {
        // Filter and sort inputs do not reach the key memo, so it runs for
        // writes to the source (and to signals the key function reads).
        let source = std::iter::once(id).collect();
        let written = self
            .source_epoch
            .is_some_and(|read| reactive::dependencies_changed_since(&source, read));
        self.source_epoch = Some(reactive::current_epoch());
        written
    }

    /// Takes the new screen order and returns whether rows moved.
    fn show(&mut self, rows: Vec<u32>, groups: Vec<(usize, Rc<str>)>, slots: usize) -> bool {
        let moved = !self.visible.rows.is_empty() && self.visible.rows != rows;
        self.visible.set(rows, slots);
        self.visible.groups = groups;
        moved
    }
}

/// The part of the engine's state that knows keys but no items.
struct Core<K: 'static> {
    items: Rc<RefCell<dyn Items<K>>>,
    keys: Keys<K>,
    view: View,
    changed: diff::Changed<K>,
    /// Closed groups, see [`Engine::set_fold`].
    fold: Option<Fold>,
}

/// The items, and what the application said about them.
struct Typed<T: 'static, K> {
    backend: Rc<Backend<T>>,
    key: KeyOf<T, K>,
    /// Loaded rows of a remote source, by slot.
    rows: Vec<Option<T>>,
    filter: Option<Predicate<T>>,
    matcher: Option<Matcher<T>>,
    /// A longer text only removes matches, see [`Engine::set_narrowing`].
    narrows: bool,
    /// The last text searched and the slots it matched, while nothing else that
    /// decides the matches has changed.
    matched: Option<(String, Vec<u32>)>,
    disabled: Option<Predicate<T>>,
    group: Option<Grouping<T>>,
    sorters: Rc<Vec<Sorter<T>>>,
    /// The sort, installed by the first `set_sort` with a column in it: an
    /// application that sorts nothing links none of it.
    sort_items: Option<SortItems<T>>,
    /// A remote source with a known total, where pages land at their offset.
    sparse: bool,
    /// With rows that never change, the answers already given.
    kept: Option<Box<dyn immutable::Kept<K>>>,
}

/// Whether the row of a slot is loaded and not disabled.
type Enabled<'a> = &'a dyn Fn(usize) -> bool;

/// What [`Core`] and [`Keyed`] ask of the items.
trait Items<K> {
    /// [`Model::take`].
    fn take(&mut self, keys: &mut Keys<K>, changed: &mut Changed<K>, view: &mut View) -> bool;
    /// [`Model::sort`].
    fn sort(&mut self, view: &mut View, slots: usize) -> bool;
    /// The slots the filter and the search leave, in screen order, grouped.
    fn shown(&mut self, view: &View, keys: &Keys<K>) -> (Vec<u32>, Headings);
    /// Forgets the remembered answers of [`Engine::set_immutable`].
    fn forget_matches(&mut self);
    /// Whether the slot is of a remote row still to come.
    fn unloaded(&self, slot: usize) -> bool;
    /// Whether no sort and no grouping was asked for.
    fn plain(&self) -> bool;
    /// Gives `f` the test for enabled rows, by slot, while the items are read.
    fn with_enabled(&self, f: &mut dyn FnMut(Enabled<'_>));
}

/// The loading of the source, whatever its items are.
trait Loading {
    fn control(&self) -> Option<&dyn remote::Control>;
    fn source_id(&self) -> Option<SignalId>;
}

impl<T: 'static> Loading for Backend<T> {
    fn control(&self) -> Option<&dyn remote::Control> {
        match self {
            Backend::Local(_) => None,
            Backend::Remote(driver) => Some(driver.control()),
        }
    }

    fn source_id(&self) -> Option<SignalId> {
        match self {
            Backend::Local(local) => Some(local.id),
            Backend::Remote(_) => None,
        }
    }
}

/// What the memos ask of the typed state.
trait Model {
    /// Reads the source or places delivered pages, tracked. Returns whether
    /// the keys changed.
    fn take(&mut self) -> bool;
    /// Returns whether the sorted order changed.
    fn sort(&mut self) -> bool;
    fn show(&mut self);
}

/// What the key memo reports: every change of the source, and whether the keys
/// were among it.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    content: u64,
    keys: u64,
}

/// The signals of one engine: two the engine writes, two memos it reads.
#[derive(Clone, Copy)]
struct Signals {
    sort_input: RwSignal<u64>,
    view_input: RwSignal<u64>,
    keys: Memo<Stamp>,
    view: Memo<u64>,
}

/// Makes the memos of an engine. Call inside the view that owns them.
fn connect(model: Rc<RefCell<dyn Model>>) -> Signals {
    let sort_input = signal(0);
    let view_input = signal(0);
    let keys = {
        let model = model.clone();
        let mut stamp = Stamp {
            content: 0,
            keys: 0,
        };
        Memo::new(move || {
            stamp.content += 1;
            stamp.keys += u64::from(model.borrow_mut().take());
            stamp
        })
    };
    let sorted = {
        let model = model.clone();
        let mut revision = 0u64;
        Memo::new(move || {
            let _ = sort_input.get();
            let _ = keys.get();
            if model.borrow_mut().sort() {
                revision += 1;
            }
            revision
        })
    };
    let view = {
        let mut revision = 0u64;
        Memo::new(move || {
            let _ = view_input.get();
            let _ = keys.get();
            let _ = sorted.get();
            model.borrow_mut().show();
            revision += 1;
            revision
        })
    };
    Signals {
        sort_input,
        view_input,
        keys,
        view,
    }
}

/// The signal of `.shown_into(..)` and what writes it.
pub(crate) type ShownInto<K> = (RwSignal<usize>, fn(Keyed<K>, RwSignal<usize>));

/// Keeps `count` at the number of rows that match. Only `.shown_into(..)`
/// links this.
pub(crate) fn count_into<K: Clone + Eq + Hash + 'static>(rows: Keyed<K>, count: RwSignal<usize>) {
    Effect::new(move || {
        let matching = rows.matching();
        reactive::untracked(|| count.set_if_changed(matching));
    });
}

/// Tells a memo that an input it cannot see changed.
fn bump(input: RwSignal<u64>) {
    input.update(|n| *n += 1);
}

/// The rows of an engine as far as their keys go. Every [`Engine`] is one.
pub(crate) struct Keyed<K: 'static> {
    source: Rc<dyn Loading>,
    core: Rc<RefCell<Core<K>>>,
    signals: Signals,
}

/// Another handle to the same rows.
impl<K: 'static> Clone for Keyed<K> {
    fn clone(&self) -> Self {
        Self {
            source: self.source.clone(),
            core: self.core.clone(),
            signals: self.signals,
        }
    }
}

pub(crate) struct Engine<T: 'static, K: 'static> {
    keyed: Keyed<K>,
    backend: Rc<Backend<T>>,
    typed: Rc<RefCell<Typed<T, K>>>,
}

/// Another handle to the same rows.
impl<T: 'static, K: 'static> Clone for Engine<T, K> {
    fn clone(&self) -> Self {
        Self {
            keyed: self.keyed.clone(),
            backend: self.backend.clone(),
            typed: self.typed.clone(),
        }
    }
}

impl<T: 'static, K: 'static> std::ops::Deref for Engine<T, K> {
    type Target = Keyed<K>;

    fn deref(&self) -> &Keyed<K> {
        &self.keyed
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Engine<T, K> {
    /// Create inside a mounted view, which owns the engine's memos. Set the
    /// initial sort and filters, then call [`Keyed::start`].
    pub fn new(source: impl IntoSource<T>, key: impl Fn(&T) -> K + 'static) -> Self {
        let backend = Rc::new(match source.into_source().0 {
            Kind::Local(local) => Backend::Local(local),
            Kind::Remote(connect) => Backend::Remote(connect()),
        });
        let typed = Rc::new(RefCell::new(Typed {
            backend: backend.clone(),
            key: Rc::new(key),
            rows: Vec::new(),
            filter: None,
            matcher: None,
            narrows: false,
            matched: None,
            disabled: None,
            group: None,
            sorters: Rc::default(),
            sort_items: None,
            sparse: false,
            kept: None,
        }));
        let keyed = Keyed::new(backend.clone(), typed.clone());
        Self {
            keyed,
            backend,
            typed,
        }
    }

    /// Reads the current rows. Tracked, like a signal. Do not call back into the
    /// engine from `f`.
    pub fn with<R>(&self, f: impl FnOnce(Rows<'_, T, K>) -> R) -> R {
        // A shell around `read`: there are many closures and every item type
        // would repeat the rest for each of them.
        let (mut f, mut result) = (Some(f), None);
        self.read(&mut |rows| result = f.take().map(|f| f(rows)));
        result.expect("a source reads its items once")
    }

    fn read(&self, f: &mut dyn FnMut(Rows<'_, T, K>)) {
        let _ = self.signals.view.get();
        let core = self.core.borrow();
        let typed = self.typed.borrow();
        match &*self.backend {
            Backend::Local(local) => local.with(|items| {
                f(Rows {
                    core: &core,
                    typed: &typed,
                    local: Some(items),
                })
            }),
            Backend::Remote(_) => f(Rows {
                core: &core,
                typed: &typed,
                local: None,
            }),
        }
    }

    /// The handle a row view reads this key through. Create inside the scope
    /// that owns the view, and [`Row::touch`] it when the rows change.
    pub fn row(&self, key: K) -> Row<T> {
        let engine = self.clone();
        Row::new(move |read| {
            engine.with(|rows| {
                if let Some(item) = rows.item_of(&key) {
                    read(item);
                }
            })
        })
    }

    fn refilter(&self, change: impl FnOnce(&mut Typed<T, K>)) {
        change(&mut self.typed.borrow_mut());
        bump(self.signals.view_input);
    }

    /// Hides local items the predicate rejects. Signals it reads are tracked.
    /// A remote source is never filtered.
    pub fn set_filter(&self, filter: Option<Predicate<T>>) {
        self.refilter(|typed| {
            typed.matched = None;
            typed.filter = filter;
            typed.forget_answers();
        });
    }

    /// How [`Keyed::set_text`] matches local items.
    pub fn set_matcher(&self, matcher: Option<Matcher<T>>) {
        self.refilter(|typed| {
            typed.matched = None;
            typed.narrows = false;
            typed.matcher = matcher;
            typed.forget_answers();
        });
    }

    /// The application promises that a key never names other content, so what
    /// the filter and the search said about it holds until a signal they read
    /// changes, and rows that stay are not read again.
    pub fn set_immutable(&self) {
        self.refilter(|typed| typed.kept = Some(immutable::memory()));
    }

    /// Says that the matcher looks for the text inside the item's, so that a
    /// text extending the last one only has to look at what that one matched.
    /// Not true of a rule in general. Call after [`set_matcher`](Self::set_matcher).
    pub fn set_narrowing(&self) {
        self.typed.borrow_mut().narrows = true;
    }

    pub fn set_disabled(&self, disabled: Option<Predicate<T>>) {
        self.refilter(|typed| typed.disabled = disabled);
    }

    /// Puts rows with the same label together. Remote rows keep their order and
    /// get a heading wherever the label changes.
    pub fn set_group(&self, group: Option<Grouping<T>>) {
        self.refilter(|typed| typed.group = group);
    }

    /// Orders by the first entry, then the next ones. Empty restores source
    /// order.
    pub fn set_sort(&self, sorters: Vec<Sorter<T>>) {
        let query = sorters.iter().map(|s| s.sort.clone()).collect();
        {
            let mut typed = self.typed.borrow_mut();
            if !sorters.is_empty() {
                typed.sort_items = Some(order::sort_items);
            }
            typed.sorters = Rc::new(sorters);
        }
        self.core.borrow_mut().view.sorters_revision += 1;
        match &*self.backend {
            Backend::Local(_) => bump(self.signals.sort_input),
            Backend::Remote(driver) => driver.control().set_sort(query),
        }
    }
}

impl<K: Clone + Eq + Hash + 'static> Keyed<K> {
    fn new(source: Rc<dyn Loading>, items: Rc<RefCell<dyn Items<K>>>) -> Self {
        let core = Rc::new(RefCell::new(Core {
            items,
            keys: Keys::default(),
            view: View::default(),
            changed: Default::default(),
            fold: None,
        }));
        let signals = connect(core.clone());
        Self {
            source,
            core,
            signals,
        }
    }

    /// Begins loading a remote source. Does nothing for local items.
    pub fn start(&self) {
        if let Some(control) = self.source.control() {
            control.start(false);
        }
    }

    /// [`start`](Self::start) for rows that are not on screen yet: a remote
    /// source is asked at the first [`want`](Self::want), unless it preloads.
    pub fn start_lazy(&self) {
        if let Some(control) = self.source.control() {
            control.start(true);
        }
    }

    /// The rows of a lazy engine are about to be shown. `now` sends text that
    /// is still waiting for typing to pause.
    pub fn want(&self, now: bool) {
        if let Some(control) = self.source.control() {
            control.want(now);
        }
    }

    /// Forgets search text a remote source was not sent yet.
    pub fn cancel_text(&self) {
        if let Some(control) = self.source.control() {
            control.cancel_text();
        }
    }

    /// Whether the rows on screen are the source's, all of them and in its order:
    /// local, unsorted, ungrouped and with nothing filtered out. Tracked.
    pub fn in_source_order(&self) -> bool {
        let _ = self.signals.view.get();
        let core = self.core.borrow();
        !self.is_remote()
            && core.items.borrow().plain()
            && core.view.visible.rows.len() == core.keys.by_key.len()
    }

    pub fn is_remote(&self) -> bool {
        self.source.control().is_some()
    }

    /// The rows the filter and the search leave, those of closed groups
    /// included. Tracked.
    pub fn matching(&self) -> usize {
        self.peek(|core| core.view.matching)
    }

    /// Asks about every row again, after something outside signals changed
    /// what matches.
    pub fn forget_matches(&self) {
        let items = self.core.borrow().items.clone();
        items.borrow_mut().forget_matches();
        bump(self.signals.view_input);
    }

    /// How many rows on screen are at or before the key's. With the source
    /// order kept, a row the filter hides still says where it was.
    pub fn rows_through(&self, key: &K) -> Option<usize> {
        self.peek(|core| {
            let slot = *core.keys.by_key.get(key)?;
            let visible = &core.view.visible;
            if core.items.borrow().plain() {
                Some(visible.rows.partition_point(|&row| row <= slot))
            } else {
                Some(visible.row_of(slot as usize)? + 1)
            }
        })
    }

    /// For `RowViews::held`: the first of `keys` still here, and its row, or
    /// with `newest` how many rows are at or before it.
    pub fn held(&self, keys: &[Option<K>], newest: bool) -> Option<(usize, usize)> {
        keys.iter().enumerate().find_map(|(nth, key)| {
            let key = key.as_ref()?;
            let at = if newest {
                self.rows_through(key)
            } else {
                self.position(key)
            };
            Some((nth, at?))
        })
    }

    /// The signal behind a local source, to tell whether it was written since a
    /// request was made. `None` for a remote source.
    pub fn source_id(&self) -> Option<SignalId> {
        self.source.source_id()
    }

    /// Changes whenever the rows, their content or the loading state do. Reading
    /// it subscribes the caller.
    pub fn revision(&self) -> u64 {
        self.signals.view.get()
    }

    /// What the keys alone answer. Tracked, like [`Engine::with`].
    fn peek<R>(&self, f: impl FnOnce(&Core<K>) -> R) -> R {
        let _ = self.signals.view.get();
        f(&self.core.borrow())
    }

    /// How many rows are on screen.
    pub(crate) fn len(&self) -> usize {
        self.peek(|core| core.view.visible.rows.len())
    }

    /// Reads the key of the row on screen where it is, without a clone.
    pub(crate) fn with_key<R>(&self, row: usize, f: impl FnOnce(&K) -> R) -> Option<R> {
        self.peek(|core| {
            let &slot = core.view.visible.rows.get(row)?;
            core.keys.slots.get(slot as usize)?.as_ref().map(f)
        })
    }

    /// The key of the row on screen.
    pub(crate) fn key(&self, row: usize) -> Option<K> {
        self.with_key(row, K::clone)
    }

    /// Where the key is on screen. `None` when it is filtered out or unknown.
    pub(crate) fn position(&self, key: &K) -> Option<usize> {
        self.peek(|core| {
            let &slot = core.keys.by_key.get(key)?;
            core.view.visible.row_of(slot as usize)
        })
    }

    /// Whether the source has the key, shown or not.
    pub(crate) fn contains(&self, key: &K) -> bool {
        self.peek(|core| core.keys.by_key.contains_key(key))
    }

    /// Reads the first row and label of each group.
    pub(crate) fn with_groups<R>(&self, f: impl FnOnce(&[(usize, Rc<str>)]) -> R) -> R {
        self.peek(|core| f(&core.view.visible.groups))
    }

    /// The rows without their items, so that what only needs keys is compiled
    /// once for each key type. Tracked. Do not call back into the engine from
    /// `f`.
    pub(crate) fn with_keys(&self, f: &mut dyn FnMut(&RowKeys<'_, K>)) {
        let _ = self.signals.view.get();
        let core = self.core.borrow();
        core.items.borrow().with_enabled(&mut |enabled| {
            let enabled = |row: usize| {
                core.view
                    .visible
                    .rows
                    .get(row)
                    .is_some_and(|&slot| enabled(slot as usize))
            };
            f(&RowKeys {
                visible: &core.view.visible,
                keys: &core.keys,
                enabled: &enabled,
            })
        });
    }

    /// Drops selected keys that were deleted from a local source. A remote source
    /// never prunes, and a widget that keeps missing keys does not call this.
    pub fn prune(&self, selector: &Selector<K>) {
        if !self.is_remote() {
            self.with_keys(&mut |rows| selector.prune_keys(rows));
        }
    }

    /// The changes since the last call.
    pub fn take_changes(&self) -> Changed<K> {
        let _ = self.signals.view.get();
        let mut core = self.core.borrow_mut();
        let mut changed = std::mem::take(&mut core.changed);
        // A row that was replaced may have come back since.
        changed
            .removed
            .retain(|key| !core.keys.by_key.contains_key(key));
        changed
    }

    /// Leaves rows of closed groups out, keeping their headings. Call again
    /// when what is closed changes.
    pub fn set_fold(&self, fold: Option<Fold>) {
        self.core.borrow_mut().fold = fold;
        bump(self.signals.view_input);
    }

    /// The search text: filters local items, or asks a remote source again.
    pub fn set_text(&self, text: &str) {
        match self.source.control() {
            None => {
                let text = text.to_lowercase();
                if self.core.borrow().view.text != text {
                    self.core.borrow_mut().view.text = text;
                    bump(self.signals.view_input);
                }
            }
            Some(control) => control.set_text(text),
        }
    }

    pub fn status(&self) -> Status {
        let _ = self.signals.view.get();
        self.source
            .control()
            .map_or(Status::Ready, |control| control.status())
    }

    /// Rows matching the current query, if that is known.
    pub fn total(&self) -> Option<usize> {
        let _ = self.signals.view.get();
        match self.source.control() {
            None => Some(self.core.borrow().view.visible.rows.len()),
            Some(control) => {
                control.total().or_else(|| {
                    // The last page told how long the list is.
                    (!control.has_more() && control.status() == Status::Ready)
                        .then(|| self.core.borrow().keys.slots.len())
                })
            }
        }
    }

    pub fn has_more(&self) -> bool {
        let _ = self.signals.keys.get();
        self.source
            .control()
            .is_some_and(|control| control.has_more())
    }

    /// Asks for the next page, unless one is on its way or the last one failed.
    pub fn load_more(&self) {
        if let Some(control) = self.source.control() {
            control.load_more();
        }
    }

    /// Asks for whatever is missing to show these rows.
    pub fn ensure_range(&self, range: std::ops::Range<usize>) {
        let Some(control) = self.source.control() else {
            return;
        };
        let core = self.core.borrow();
        let range = if core.fold.is_some() {
            // The source counts the rows that are left out too.
            let slot = |row: usize| core.view.visible.rows.get(row).map(|&slot| slot as usize);
            let (Some(start), Some(end)) = (slot(range.start), slot(range.end.wrapping_sub(1)))
            else {
                return;
            };
            start..end + 1
        } else {
            range
        };
        drop(core);
        control.ensure_range(range);
    }

    pub fn retry(&self) {
        if let Some(control) = self.source.control() {
            control.retry();
        }
    }
}

impl<T: 'static, K> Typed<T, K> {
    fn forget_answers(&mut self) {
        if let Some(kept) = &mut self.kept {
            kept.reset();
        }
    }
}

impl<T: 'static, K: Clone + Eq + Hash> Typed<T, K> {
    fn take_remote(
        &mut self,
        deliveries: Vec<Delivery<T>>,
        keys: &mut Keys<K>,
        changed: &mut Changed<K>,
    ) -> bool {
        let mut any = false;
        for delivery in deliveries {
            any = true;
            match delivery {
                Delivery::Clear => {
                    self.rows.clear();
                    let old = std::mem::take(keys);
                    keys.note_changes(old, changed);
                }
                Delivery::Page {
                    reset,
                    offset,
                    items,
                    total,
                    more,
                } => {
                    let page = Page {
                        reset,
                        offset,
                        len: items.len(),
                        total,
                        more,
                        sparse: false,
                    };
                    self.place(page, items, keys, changed)
                }
            }
        }
        any
    }

    fn place(
        &mut self,
        mut page: Page,
        items: Vec<T>,
        keys: &mut Keys<K>,
        changed: &mut Changed<K>,
    ) {
        let old = page.reset.then(|| {
            self.rows.clear();
            std::mem::take(keys)
        });
        // With a total the list is sparse and pages land where they were asked
        // for. Without one it only grows.
        self.sparse = page.total.is_some() || self.sparse && !page.reset;
        page.sparse = self.sparse;
        let key = &self.key;
        let slots = keys.place(&page, &|i| key(&items[i]), changed);
        self.rows.resize_with(keys.slots.len(), || None);
        for (item, slot) in items.into_iter().zip(slots) {
            if let Some(slot) = slot {
                self.rows[slot as usize] = Some(item);
            }
        }
        match old {
            Some(old) if !old.by_key.is_empty() => {
                changed.moved = true;
                changed.updated = true;
                keys.note_changes(old, changed);
            }
            _ => {}
        }
    }
}

impl<T: 'static, K: Clone + Eq + Hash> Items<K> for Typed<T, K> {
    fn take(&mut self, keys: &mut Keys<K>, changed: &mut Changed<K>, view: &mut View) -> bool {
        let backend = self.backend.clone();
        match &*backend {
            Backend::Local(local) => {
                let written = view.read_source(local.id);
                changed.updated |= written;
                // Any write to the items: what matched before says nothing now.
                self.matched = None;
                let key = &self.key;
                local.with(|items| {
                    let same = items.len() == keys.slots.len()
                        && items
                            .iter()
                            .zip(&keys.slots)
                            .all(|(item, old)| old.as_ref() == Some(&key(item)));
                    if !same {
                        keys.assign(items.len(), &|i| key(&items[i]), changed);
                        if let Some(kept) = &mut self.kept {
                            kept.forget(&changed.removed);
                        }
                    }
                    // Rows that never change have nothing new to show, moved
                    // or not.
                    changed.updated &= self.kept.is_none();
                    !same
                })
            }
            Backend::Remote(driver) => {
                let _ = driver.control().version();
                self.take_remote(driver.drain(), keys, changed)
            }
        }
    }

    fn sort(&mut self, view: &mut View, slots: usize) -> bool {
        match &*self.backend {
            Backend::Local(local) if !self.sorters.is_empty() => {
                let sort_items = self.sort_items.expect("set with the sorters");
                let sorters = self.sorters.clone();
                // New keys alone do not force a sort: the values decide.
                let force = view.sorted_revision != view.sorters_revision;
                view.sorted_revision = view.sorters_revision;
                let moved =
                    local.with(|items| sort_items(&mut view.sorted, items, &sorters, force));
                if moved {
                    self.matched = None;
                }
                moved
            }
            _ => {
                view.sorted_revision = 0;
                view.sorted.reset(slots)
            }
        }
    }

    fn forget_matches(&mut self) {
        self.forget_answers();
    }

    fn shown(&mut self, view: &View, keys: &Keys<K>) -> (Vec<u32>, Headings) {
        match &*self.backend {
            Backend::Local(local) => local.with(|items| {
                let search = self.matcher.as_ref().filter(|_| !view.text.is_empty());
                // A filter reads what it likes, so it always sees every item.
                let narrows = self.narrows && self.filter.is_none() && search.is_some();
                let rows = if self.filter.is_none() && search.is_none() {
                    view.sorted.rows.clone()
                } else {
                    let keep = |&slot: &u32| {
                        let item = &items[slot as usize];
                        self.filter.as_ref().is_none_or(|keep| keep(item))
                            && search.is_none_or(|matches| matches(item, &view.text))
                    };
                    match &mut self.kept {
                        Some(kept) => {
                            let text = search.map_or("", |_| &view.text);
                            let all = &view.sorted.rows;
                            let keys = &keys.slots;
                            kept.select(all, keys, text, self.narrows, &|slot| keep(&slot))
                        }
                        None => {
                            let from = match &self.matched {
                                Some((text, rows)) if narrows && view.text.starts_with(text) => {
                                    rows
                                }
                                _ => &view.sorted.rows,
                            };
                            from.iter().copied().filter(keep).collect()
                        }
                    }
                };
                let remember = narrows && self.kept.is_none();
                self.matched = remember.then(|| (view.text.clone(), rows.clone()));
                match &self.group {
                    Some(group) => (group.local)(rows, &|slot| (group.label)(&items[slot])),
                    None => (rows, Vec::new()),
                }
            }),
            Backend::Remote(_) => {
                let groups = self.group.as_ref().map_or_else(Vec::new, |group| {
                    let items = &self.rows;
                    (group.remote)(items.len(), &|row| {
                        items[row].as_ref().map(|i| (group.label)(i))
                    })
                });
                (view.sorted.rows.clone(), groups)
            }
        }
    }

    fn unloaded(&self, slot: usize) -> bool {
        matches!(&*self.backend, Backend::Remote(_))
            && self.rows.get(slot).is_none_or(Option::is_none)
    }

    fn plain(&self) -> bool {
        self.sorters.is_empty() && self.group.is_none()
    }

    fn with_enabled(&self, f: &mut dyn FnMut(Enabled<'_>)) {
        let test = |item: Option<&T>| {
            item.is_some_and(|item| self.disabled.as_ref().is_none_or(|off| !off(item)))
        };
        match &*self.backend {
            Backend::Local(local) => {
                local.with(|items| f(&|slot| test(items.get(slot))));
            }
            Backend::Remote(_) => {
                f(&|slot| test(self.rows.get(slot).and_then(Option::as_ref)));
            }
        }
    }
}

impl<K: Clone + Eq + Hash> Model for Core<K> {
    fn take(&mut self) -> bool {
        let items = self.items.clone();
        items
            .borrow_mut()
            .take(&mut self.keys, &mut self.changed, &mut self.view)
    }

    fn sort(&mut self) -> bool {
        let slots = self.keys.slots.len();
        self.items.borrow_mut().sort(&mut self.view, slots)
    }

    fn show(&mut self) {
        let (rows, groups) = self.items.borrow_mut().shown(&self.view, &self.keys);
        self.view.matching = rows.len();
        let (rows, groups) = match &self.fold {
            Some(fold) if !groups.is_empty() => {
                // A remote row still to come is in no group yet.
                let items = self.items.borrow();
                fold(rows, groups, &|slot| items.unloaded(slot as usize))
            }
            _ => (rows, groups),
        };
        let len = self.keys.slots.len();
        self.changed.moved |= self.view.show(rows, groups, len);
    }
}

/// The rows as a widget sees them. Row numbers are positions on screen.
pub(crate) struct Rows<'a, T: 'static, K: 'static> {
    core: &'a Core<K>,
    typed: &'a Typed<T, K>,
    local: Option<&'a [T]>,
}

impl<'a, T, K: Eq + Hash> Rows<'a, T, K> {
    pub fn len(&self) -> usize {
        self.core.view.visible.rows.len()
    }

    fn slot_item(&self, slot: usize) -> Option<&'a T> {
        match self.local {
            Some(items) => items.get(slot),
            None => self.typed.rows.get(slot)?.as_ref(),
        }
    }

    fn slot(&self, row: usize) -> Option<usize> {
        self.core
            .view
            .visible
            .rows
            .get(row)
            .map(|&slot| slot as usize)
    }

    /// `None` past the end and for a row that is not loaded.
    pub fn item(&self, row: usize) -> Option<&'a T> {
        self.slot_item(self.slot(row)?)
    }

    pub fn key(&self, row: usize) -> Option<&'a K> {
        self.core.keys.slots.get(self.slot(row)?)?.as_ref()
    }

    /// Where the key is on screen. `None` when it is filtered out or unknown.
    pub fn position(&self, key: &K) -> Option<usize> {
        let slot = *self.core.keys.by_key.get(key)?;
        self.core.view.visible.row_of(slot as usize)
    }

    /// Whether the source has the key, shown or not.
    pub fn contains(&self, key: &K) -> bool {
        self.core.keys.by_key.contains_key(key)
    }

    /// The item with this key, shown or not.
    pub fn item_of(&self, key: &K) -> Option<&'a T> {
        self.slot_item(*self.core.keys.by_key.get(key)? as usize)
    }

    /// Loaded and not disabled: it can be highlighted and chosen.
    pub fn is_enabled(&self, row: usize) -> bool {
        self.item(row)
            .is_some_and(|item| self.typed.disabled.as_ref().is_none_or(|off| !off(item)))
    }

    /// The first row and label of each group.
    pub fn groups(&self) -> &'a [(usize, Rc<str>)] {
        &self.core.view.visible.groups
    }

    /// The same rows without their items, so that what only needs keys is
    /// compiled once for each key type.
    pub(crate) fn with_keys<R>(&self, f: impl FnOnce(&RowKeys<'_, K>) -> R) -> R {
        let enabled = |row| self.is_enabled(row);
        f(&RowKeys {
            visible: &self.core.view.visible,
            keys: &self.core.keys,
            enabled: &enabled,
        })
    }
}

/// [`Rows`] as selection sees them.
pub(crate) struct RowKeys<'a, K> {
    visible: &'a Visible,
    keys: &'a Keys<K>,
    enabled: &'a dyn Fn(usize) -> bool,
}

impl<'a, K: Eq + Hash> RowKeys<'a, K> {
    pub(crate) fn len(&self) -> usize {
        self.visible.rows.len()
    }

    pub(crate) fn key(&self, row: usize) -> Option<&'a K> {
        let slot = *self.visible.rows.get(row)?;
        self.keys.slots.get(slot as usize)?.as_ref()
    }

    pub(crate) fn position(&self, key: &K) -> Option<usize> {
        self.visible.row_of(*self.keys.by_key.get(key)? as usize)
    }

    pub(crate) fn contains(&self, key: &K) -> bool {
        self.keys.by_key.contains_key(key)
    }

    pub(crate) fn is_enabled(&self, row: usize) -> bool {
        (self.enabled)(row)
    }
}
