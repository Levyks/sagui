//! The one implementation of keyed items, visible order, filtering, sorting,
//! selection and navigation behind the data widgets.
//!
//! Three memos keep the work proportional to what changed: keys follow the
//! source, sorting follows keys and sort values, and the visible rows follow
//! both plus the filter. Selecting an item touches none of them.
//!
//! An application pays for the item and key types only in [`Core`] and the
//! thin handles over it. The memos, the sort, the screen order and the remote
//! paging are compiled once and reach the items through [`Model`].

mod diff;
mod navigation;
mod order;
mod remote;
mod row;
mod selection;
mod source;
#[cfg(test)]
mod tests;

pub(crate) use diff::Changed;
pub(crate) use navigation::{Move, TypeAhead, step};
pub(crate) use order::{Headings, SortBy, SortValue, Sorter, hide};
pub use remote::{Query, Remote, Reply, Sort, remote};
pub(crate) use remote::{Status, request};
pub use row::Row;
pub(crate) use selection::Many;
pub use selection::SelectedKeys;
pub(crate) use selection::{Selection, Selector};
pub use source::IntoSource;
pub(crate) use source::Source;

use diff::{Keys, Page};
use order::{Sorted, Visible};
use remote::{Delivery, Driver};
use sagui_core::{
    id::SignalId,
    reactive::{self, Memo, RwSignal, signal},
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

struct Core<T: 'static, K> {
    backend: Rc<Backend<T>>,
    key: KeyOf<T, K>,
    keys: Keys<K>,
    /// Loaded rows of a remote source, by slot.
    rows: Vec<Option<T>>,
    view: View,
    changed: diff::Changed<K>,
    filter: Option<Predicate<T>>,
    matcher: Option<Matcher<T>>,
    /// A longer text only removes matches, see [`Engine::set_narrowing`].
    narrows: bool,
    /// The last text searched and the slots it matched, while nothing else that
    /// decides the matches has changed.
    matched: Option<(String, Vec<u32>)>,
    disabled: Option<Predicate<T>>,
    group: Option<Grouping<T>>,
    /// Closed groups, see [`Engine::set_fold`].
    fold: Option<Fold>,
    sorters: Rc<Vec<Sorter<T>>>,
    /// The sort, installed by the first `set_sort` with a column in it: an
    /// application that sorts nothing links none of it.
    sort_items: Option<SortItems<T>>,
    /// A remote source with a known total, where pages land at their offset.
    sparse: bool,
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

/// Tells a memo that an input it cannot see changed.
fn bump(input: RwSignal<u64>) {
    input.update(|n| *n += 1);
}

pub(crate) struct Engine<T: 'static, K: 'static> {
    backend: Rc<Backend<T>>,
    core: Rc<RefCell<Core<T, K>>>,
    signals: Signals,
}

/// Another handle to the same rows.
impl<T: 'static, K: 'static> Clone for Engine<T, K> {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            core: self.core.clone(),
            signals: self.signals,
        }
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Engine<T, K> {
    /// Create inside a mounted view, which owns the engine's memos. Set the
    /// initial sort and filters, then call [`Engine::start`].
    pub fn new(source: impl IntoSource<T>, key: impl Fn(&T) -> K + 'static) -> Self {
        let backend = Rc::new(match source.into_source().0 {
            Kind::Local(local) => Backend::Local(local),
            Kind::Remote(connect) => Backend::Remote(connect()),
        });
        let core = Rc::new(RefCell::new(Core {
            backend: backend.clone(),
            key: Rc::new(key),
            keys: Keys::default(),
            rows: Vec::new(),
            view: View::default(),
            changed: Default::default(),
            filter: None,
            matcher: None,
            narrows: false,
            matched: None,
            disabled: None,
            group: None,
            fold: None,
            sorters: Rc::default(),
            sort_items: None,
            sparse: false,
        }));
        let signals = connect(core.clone());
        Self {
            backend,
            core,
            signals,
        }
    }

    /// Begins loading a remote source. Does nothing for local items.
    pub fn start(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.control().start(false);
        }
    }

    /// [`start`](Self::start) for rows that are not on screen yet: a remote
    /// source is asked at the first [`want`](Self::want), unless it preloads.
    pub fn start_lazy(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.control().start(true);
        }
    }

    /// The rows of a lazy engine are about to be shown. `now` sends text that
    /// is still waiting for typing to pause.
    pub fn want(&self, now: bool) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.control().want(now);
        }
    }

    /// Forgets search text a remote source was not sent yet.
    pub fn cancel_text(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.control().cancel_text();
        }
    }

    /// Whether the rows on screen are the source's, all of them and in its order:
    /// local, unsorted, ungrouped and with nothing filtered out. Tracked.
    pub fn in_source_order(&self) -> bool {
        let _ = self.signals.view.get();
        let core = self.core.borrow();
        !self.is_remote()
            && core.sorters.is_empty()
            && core.group.is_none()
            && core.view.visible.rows.len() == core.keys.by_key.len()
    }

    pub fn is_remote(&self) -> bool {
        matches!(*self.backend, Backend::Remote(_))
    }

    /// The signal behind a local source, to tell whether it was written since a
    /// request was made. `None` for a remote source.
    pub fn source_id(&self) -> Option<SignalId> {
        match &*self.backend {
            Backend::Local(local) => Some(local.id),
            Backend::Remote(_) => None,
        }
    }

    /// Changes whenever the rows, their content or the loading state do. Reading
    /// it subscribes the caller.
    pub fn revision(&self) -> u64 {
        self.signals.view.get()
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
        match &*self.backend {
            Backend::Local(local) => local.with(|items| {
                f(Rows {
                    core: &core,
                    local: Some(items),
                })
            }),
            Backend::Remote(_) => f(Rows {
                core: &core,
                local: None,
            }),
        }
    }

    /// Drops selected keys that were deleted from a local source. A remote source
    /// never prunes, and a widget that keeps missing keys does not call this.
    pub fn prune(&self, selector: &Selector<K>) {
        if !self.is_remote() {
            self.with(|rows| selector.prune(&rows));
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

    fn refilter(&self, change: impl FnOnce(&mut Core<T, K>)) {
        change(&mut self.core.borrow_mut());
        bump(self.signals.view_input);
    }

    /// Hides local items the predicate rejects. Signals it reads are tracked.
    /// A remote source is never filtered.
    pub fn set_filter(&self, filter: Option<Predicate<T>>) {
        self.refilter(|core| {
            core.matched = None;
            core.filter = filter;
        });
    }

    /// How [`Engine::set_text`] matches local items.
    pub fn set_matcher(&self, matcher: Option<Matcher<T>>) {
        self.refilter(|core| {
            core.matched = None;
            core.narrows = false;
            core.matcher = matcher;
        });
    }

    /// Says that the matcher looks for the text inside the item's, so that a
    /// text extending the last one only has to look at what that one matched.
    /// Not true of a rule in general. Call after [`set_matcher`](Self::set_matcher).
    pub fn set_narrowing(&self) {
        self.core.borrow_mut().narrows = true;
    }

    pub fn set_disabled(&self, disabled: Option<Predicate<T>>) {
        self.refilter(|core| core.disabled = disabled);
    }

    /// Puts rows with the same label together. Remote rows keep their order and
    /// get a heading wherever the label changes.
    pub fn set_group(&self, group: Option<Grouping<T>>) {
        self.refilter(|core| core.group = group);
    }

    /// Leaves rows of closed groups out, keeping their headings. Call again
    /// when what is closed changes.
    pub fn set_fold(&self, fold: Option<Fold>) {
        self.refilter(|core| core.fold = fold);
    }

    /// The search text: filters local items, or asks a remote source again.
    pub fn set_text(&self, text: &str) {
        match &*self.backend {
            Backend::Local(_) => {
                let text = text.to_lowercase();
                if self.core.borrow().view.text != text {
                    self.refilter(|core| core.view.text = text);
                }
            }
            Backend::Remote(driver) => driver.control().set_text(text),
        }
    }

    /// Orders by the first entry, then the next ones. Empty restores source
    /// order.
    pub fn set_sort(&self, sorters: Vec<Sorter<T>>) {
        let query = sorters.iter().map(|s| s.sort.clone()).collect();
        {
            let mut core = self.core.borrow_mut();
            if !sorters.is_empty() {
                core.sort_items = Some(order::sort_items);
            }
            core.sorters = Rc::new(sorters);
            core.view.sorters_revision += 1;
        }
        match &*self.backend {
            Backend::Local(_) => bump(self.signals.sort_input),
            Backend::Remote(driver) => driver.control().set_sort(query),
        }
    }

    pub fn status(&self) -> Status {
        let _ = self.signals.view.get();
        match &*self.backend {
            Backend::Local(_) => Status::Ready,
            Backend::Remote(driver) => driver.control().status(),
        }
    }

    /// Rows matching the current query, if that is known.
    pub fn total(&self) -> Option<usize> {
        let _ = self.signals.view.get();
        match &*self.backend {
            Backend::Local(_) => Some(self.core.borrow().view.visible.rows.len()),
            Backend::Remote(driver) => {
                let control = driver.control();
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
        match &*self.backend {
            Backend::Local(_) => false,
            Backend::Remote(driver) => driver.control().has_more(),
        }
    }

    /// Asks for the next page, unless one is on its way or the last one failed.
    pub fn load_more(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.control().load_more();
        }
    }

    /// Asks for whatever is missing to show these rows.
    pub fn ensure_range(&self, range: std::ops::Range<usize>) {
        let Backend::Remote(driver) = &*self.backend else {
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
        driver.control().ensure_range(range);
    }

    pub fn retry(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.control().retry();
        }
    }
}

impl<T: 'static, K: Clone + Eq + Hash> Core<T, K> {
    fn take_remote(&mut self, deliveries: Vec<Delivery<T>>) -> bool {
        let mut any = false;
        for delivery in deliveries {
            any = true;
            match delivery {
                Delivery::Clear => {
                    self.rows.clear();
                    let old = std::mem::take(&mut self.keys);
                    self.keys.note_changes(old, &mut self.changed);
                }
                Delivery::Page {
                    reset,
                    offset,
                    items,
                    total,
                    more,
                } => self.place(reset, offset, items, total, more),
            }
        }
        any
    }

    fn place(
        &mut self,
        reset: bool,
        offset: usize,
        items: Vec<T>,
        total: Option<usize>,
        more: bool,
    ) {
        let old = reset.then(|| {
            self.rows.clear();
            std::mem::take(&mut self.keys)
        });
        // With a total the list is sparse and pages land where they were asked
        // for. Without one it only grows.
        self.sparse = total.is_some() || self.sparse && !reset;
        let page = Page {
            reset,
            offset,
            len: items.len(),
            total,
            more,
            sparse: self.sparse,
        };
        let key = &self.key;
        let slots = self
            .keys
            .place(&page, &|i| key(&items[i]), &mut self.changed);
        self.rows.resize_with(self.keys.slots.len(), || None);
        for (item, slot) in items.into_iter().zip(slots) {
            if let Some(slot) = slot {
                self.rows[slot as usize] = Some(item);
            }
        }
        match old {
            Some(old) if !old.by_key.is_empty() => {
                self.changed.moved = true;
                self.changed.updated = true;
                self.keys.note_changes(old, &mut self.changed);
            }
            _ => {}
        }
    }
}

impl<T: 'static, K: Clone + Eq + Hash> Model for Core<T, K> {
    fn take(&mut self) -> bool {
        let backend = self.backend.clone();
        match &*backend {
            Backend::Local(local) => {
                self.changed.updated |= self.view.read_source(local.id);
                // Any write to the items: what matched before says nothing now.
                self.matched = None;
                let key = &self.key;
                local.with(|items| {
                    let same = items.len() == self.keys.slots.len()
                        && items
                            .iter()
                            .zip(&self.keys.slots)
                            .all(|(item, old)| old.as_ref() == Some(&key(item)));
                    if !same {
                        self.keys
                            .assign(items.len(), &|i| key(&items[i]), &mut self.changed);
                    }
                    !same
                })
            }
            Backend::Remote(driver) => {
                let _ = driver.control().version();
                self.take_remote(driver.drain())
            }
        }
    }

    fn sort(&mut self) -> bool {
        let view = &mut self.view;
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
                view.sorted.reset(self.keys.slots.len())
            }
        }
    }

    fn show(&mut self) {
        let len = self.keys.slots.len();
        let view = &mut self.view;
        let (rows, groups) = match &*self.backend {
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
                    let from = match &self.matched {
                        Some((text, rows)) if narrows && view.text.starts_with(text) => rows,
                        _ => &view.sorted.rows,
                    };
                    from.iter().copied().filter(keep).collect()
                };
                self.matched = narrows.then(|| (view.text.clone(), rows.clone()));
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
        };
        let (rows, groups) = match &self.fold {
            Some(fold) if !groups.is_empty() => {
                // A remote row still to come is in no group yet.
                let unloaded = |slot: u32| {
                    matches!(&*self.backend, Backend::Remote(_))
                        && self.rows.get(slot as usize).is_none_or(Option::is_none)
                };
                fold(rows, groups, &unloaded)
            }
            _ => (rows, groups),
        };
        self.changed.moved |= view.show(rows, groups, len);
    }
}

/// The rows as a widget sees them. Row numbers are positions on screen.
pub(crate) struct Rows<'a, T: 'static, K> {
    core: &'a Core<T, K>,
    local: Option<&'a [T]>,
}

impl<'a, T, K: Eq + Hash> Rows<'a, T, K> {
    pub fn len(&self) -> usize {
        self.core.view.visible.rows.len()
    }

    fn slot_item(&self, slot: usize) -> Option<&'a T> {
        match self.local {
            Some(items) => items.get(slot),
            None => self.core.rows.get(slot)?.as_ref(),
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
            .is_some_and(|item| self.core.disabled.as_ref().is_none_or(|off| !off(item)))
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
