//! The one implementation of keyed items, visible order, filtering, sorting,
//! selection and navigation behind the data widgets.
//!
//! Three memos keep the work proportional to what changed: keys follow the
//! source, sorting follows keys and sort values, and the visible rows follow
//! both plus the filter. Selecting an item touches none of them.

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

use diff::Keys;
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
/// Leaves rows of the sorted ones out, given the groups. The last argument says
/// which rows are not loaded yet.
type Fold = Rc<dyn Fn(Vec<u32>, Headings, &dyn Fn(u32) -> bool) -> (Vec<u32>, Headings)>;

enum Backend<T: 'static> {
    Local(Local<T>),
    Remote(Box<dyn Driver<T>>),
}

struct Core<T: 'static, K> {
    key: KeyOf<T, K>,
    keys: Keys<K>,
    /// Loaded rows of a remote source, by slot.
    rows: Vec<Option<T>>,
    sorted: Sorted,
    visible: Visible,
    changed: diff::Changed<K>,
    filter: Option<Predicate<T>>,
    matcher: Option<Matcher<T>>,
    text: String,
    /// A longer text only removes matches, see [`Engine::set_narrowing`].
    narrows: bool,
    /// The last text searched and the slots it matched, while nothing else that
    /// decides the matches has changed.
    matched: Option<(String, Vec<u32>)>,
    disabled: Option<Predicate<T>>,
    group: Option<GroupOf<T>>,
    /// Closed groups, see [`Engine::set_fold`].
    fold: Option<Fold>,
    sorters: Rc<Vec<Sorter<T>>>,
    /// Bumped with `sorters`, to force a sort.
    sorters_revision: u64,
    sorted_revision: u64,
    /// A remote source with a known total, where pages land at their offset.
    sparse: bool,
    /// When the source was last read, once it was.
    source_epoch: Option<u64>,
}

/// What the key memo reports: every change of the source, and whether the keys
/// were among it.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    content: u64,
    keys: u64,
}

pub(crate) struct Engine<T: 'static, K: 'static> {
    backend: Rc<Backend<T>>,
    core: Rc<RefCell<Core<T, K>>>,
    sort_input: RwSignal<u64>,
    view_input: RwSignal<u64>,
    keys: Memo<Stamp>,
    view: Memo<u64>,
}

/// Another handle to the same rows.
impl<T: 'static, K: 'static> Clone for Engine<T, K> {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            core: self.core.clone(),
            sort_input: self.sort_input,
            view_input: self.view_input,
            keys: self.keys,
            view: self.view,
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
            key: Rc::new(key),
            keys: Keys::default(),
            rows: Vec::new(),
            sorted: Sorted::default(),
            visible: Visible::default(),
            changed: Default::default(),
            filter: None,
            matcher: None,
            text: String::new(),
            narrows: false,
            matched: None,
            disabled: None,
            group: None,
            fold: None,
            sorters: Rc::default(),
            sorters_revision: 0,
            sorted_revision: 0,
            sparse: false,
            source_epoch: None,
        }));
        let sort_input = signal(0);
        let view_input = signal(0);
        let keys = {
            let (backend, core) = (backend.clone(), core.clone());
            let mut stamp = Stamp {
                content: 0,
                keys: 0,
            };
            Memo::new(move || {
                stamp.content += 1;
                let changed_keys = match &*backend {
                    Backend::Local(local) => core.borrow_mut().take_local(local),
                    Backend::Remote(driver) => {
                        let _ = driver.version();
                        core.borrow_mut().take_remote(driver.drain())
                    }
                };
                stamp.keys += u64::from(changed_keys);
                stamp
            })
        };
        let sorted = {
            let (backend, core) = (backend.clone(), core.clone());
            let mut revision = 0u64;
            Memo::new(move || {
                let _ = sort_input.get();
                let _ = keys.get();
                if core.borrow_mut().sort(&backend) {
                    revision += 1;
                }
                revision
            })
        };
        let view = {
            let (backend, core) = (backend.clone(), core.clone());
            let mut revision = 0u64;
            Memo::new(move || {
                let _ = view_input.get();
                let _ = keys.get();
                let _ = sorted.get();
                core.borrow_mut().show(&backend);
                revision += 1;
                revision
            })
        };
        Self {
            backend,
            core,
            sort_input,
            view_input,
            keys,
            view,
        }
    }

    /// Begins loading a remote source. Does nothing for local items.
    pub fn start(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.start(false);
        }
    }

    /// [`start`](Self::start) for rows that are not on screen yet: a remote
    /// source is asked at the first [`want`](Self::want), unless it preloads.
    pub fn start_lazy(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.start(true);
        }
    }

    /// The rows of a lazy engine are about to be shown. `now` sends text that
    /// is still waiting for typing to pause.
    pub fn want(&self, now: bool) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.want(now);
        }
    }

    /// Forgets search text a remote source was not sent yet.
    pub fn cancel_text(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.cancel_text();
        }
    }

    /// Whether the rows on screen are the source's, all of them and in its order:
    /// local, unsorted, ungrouped and with nothing filtered out. Tracked.
    pub fn in_source_order(&self) -> bool {
        let _ = self.view.get();
        let core = self.core.borrow();
        !self.is_remote()
            && core.sorters.is_empty()
            && core.group.is_none()
            && core.visible.rows.len() == core.keys.by_key.len()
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
        self.view.get()
    }

    /// Reads the current rows. Tracked, like a signal. Do not call back into the
    /// engine from `f`.
    pub fn with<R>(&self, f: impl FnOnce(Rows<'_, T, K>) -> R) -> R {
        let _ = self.view.get();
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
        let _ = self.view.get();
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
        self.view_input.update(|n| *n += 1);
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
    pub fn set_group(&self, group: Option<GroupOf<T>>) {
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
                if self.core.borrow().text != text {
                    self.refilter(|core| core.text = text);
                }
            }
            Backend::Remote(driver) => driver.set_text(text),
        }
    }

    /// Orders by the first entry, then the next ones. Empty restores source
    /// order.
    pub fn set_sort(&self, sorters: Vec<Sorter<T>>) {
        let query = sorters.iter().map(|s| s.sort.clone()).collect();
        {
            let mut core = self.core.borrow_mut();
            core.sorters = Rc::new(sorters);
            core.sorters_revision += 1;
        }
        match &*self.backend {
            Backend::Local(_) => self.sort_input.update(|n| *n += 1),
            Backend::Remote(driver) => driver.set_sort(query),
        }
    }

    pub fn status(&self) -> Status {
        let _ = self.view.get();
        match &*self.backend {
            Backend::Local(_) => Status::Ready,
            Backend::Remote(driver) => driver.status(),
        }
    }

    /// Rows matching the current query, if that is known.
    pub fn total(&self) -> Option<usize> {
        let _ = self.view.get();
        match &*self.backend {
            Backend::Local(_) => Some(self.core.borrow().visible.rows.len()),
            Backend::Remote(driver) => driver.total().or_else(|| {
                // The last page told how long the list is.
                (!driver.has_more() && driver.status() == Status::Ready)
                    .then(|| self.core.borrow().keys.slots.len())
            }),
        }
    }

    pub fn has_more(&self) -> bool {
        let _ = self.keys.get();
        match &*self.backend {
            Backend::Local(_) => false,
            Backend::Remote(driver) => driver.has_more(),
        }
    }

    /// Asks for the next page, unless one is on its way or the last one failed.
    pub fn load_more(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.load_more();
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
            let slot = |row: usize| core.visible.rows.get(row).map(|&slot| slot as usize);
            let (Some(start), Some(end)) = (slot(range.start), slot(range.end.wrapping_sub(1)))
            else {
                return;
            };
            start..end + 1
        } else {
            range
        };
        drop(core);
        driver.ensure_range(range);
    }

    pub fn retry(&self) {
        if let Backend::Remote(driver) = &*self.backend {
            driver.retry();
        }
    }
}

impl<T: 'static, K: Clone + Eq + Hash> Core<T, K> {
    fn take_local(&mut self, local: &Local<T>) -> bool {
        // Filter and sort inputs do not reach this memo, so it runs for writes
        // to the source (and to signals the key function reads).
        let source = std::iter::once(local.id).collect();
        self.changed.updated |= self
            .source_epoch
            .is_some_and(|read| reactive::dependencies_changed_since(&source, read));
        self.source_epoch = Some(reactive::current_epoch());
        // Any write to the items: what matched before says nothing now.
        self.matched = None;
        local.with(|items| self.keys.assign(items, &*self.key, &mut self.changed))
    }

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
        let sparse = total.is_some() || self.sparse && !reset;
        self.sparse = sparse;
        let end = offset + items.len();
        if let Some(total) = total {
            self.resize(total);
        } else if sparse && !more {
            self.resize(end);
        }
        for (i, item) in items.into_iter().enumerate() {
            let key = (self.key)(&item);
            if let Some(&slot) = self.keys.by_key.get(&key) {
                // A repeated key updates the row it already has.
                self.rows[slot as usize] = Some(item);
                self.changed.updated = true;
                continue;
            }
            let slot = if sparse { offset + i } else { self.rows.len() };
            if slot >= self.rows.len() {
                if total.is_some() {
                    continue;
                }
                self.resize(slot + 1);
            }
            if let Some(gone) = self.keys.slots[slot].take() {
                self.keys.by_key.remove(&gone);
                self.changed.removed.push(gone);
            }
            self.keys.by_key.insert(key.clone(), slot as u32);
            if !reset {
                self.changed.inserted.push(key.clone());
            }
            self.keys.slots[slot] = Some(key);
            self.rows[slot] = Some(item);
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

    fn resize(&mut self, len: usize) {
        for gone in self
            .keys
            .slots
            .iter_mut()
            .skip(len)
            .filter_map(Option::take)
        {
            self.keys.by_key.remove(&gone);
            self.changed.removed.push(gone);
        }
        self.keys.slots.resize_with(len, || None);
        self.rows.resize_with(len, || None);
    }

    fn sort(&mut self, backend: &Backend<T>) -> bool {
        let len = self.keys.slots.len();
        match backend {
            Backend::Local(local) if !self.sorters.is_empty() => {
                let sorters = self.sorters.clone();
                // New keys alone do not force a sort: the values decide.
                let force = self.sorted_revision != self.sorters_revision;
                self.sorted_revision = self.sorters_revision;
                let moved = local.with(|items| self.sorted.sort(items, &sorters, force));
                if moved {
                    self.matched = None;
                }
                moved
            }
            _ => {
                self.sorted_revision = 0;
                self.sorted.reset(len)
            }
        }
    }

    fn show(&mut self, backend: &Backend<T>) {
        let len = self.keys.slots.len();
        let previous = std::mem::take(&mut self.visible.rows);
        let (rows, groups) = match backend {
            Backend::Local(local) => local.with(|items| {
                let search = self.matcher.as_ref().filter(|_| !self.text.is_empty());
                // A filter reads what it likes, so it always sees every item.
                let narrows = self.narrows && self.filter.is_none() && search.is_some();
                let rows = if self.filter.is_none() && search.is_none() {
                    self.sorted.rows.clone()
                } else {
                    let keep = |&slot: &u32| {
                        let item = &items[slot as usize];
                        self.filter.as_ref().is_none_or(|keep| keep(item))
                            && search.is_none_or(|matches| matches(item, &self.text))
                    };
                    let from = match &self.matched {
                        Some((text, rows)) if narrows && self.text.starts_with(text) => rows,
                        _ => &self.sorted.rows,
                    };
                    from.iter().copied().filter(keep).collect()
                };
                self.matched = narrows.then(|| (self.text.clone(), rows.clone()));
                match &self.group {
                    Some(label) => order::group(rows, &|slot| label(&items[slot])),
                    None => (rows, Vec::new()),
                }
            }),
            Backend::Remote(_) => {
                let rows = self.sorted.rows.clone();
                let mut groups: Vec<(usize, Rc<str>)> = Vec::new();
                if let Some(label) = &self.group {
                    for (row, item) in self.rows.iter().enumerate() {
                        let Some(item) = item else { continue };
                        let name = label(item);
                        if groups.last().is_none_or(|(_, last)| **last != *name) {
                            groups.push((row, name.into()));
                        }
                    }
                }
                (rows, groups)
            }
        };
        let (rows, groups) = match &self.fold {
            Some(fold) if !groups.is_empty() => {
                // A remote row still to come is in no group yet.
                let unloaded = |slot: u32| {
                    matches!(backend, Backend::Remote(_))
                        && self.rows.get(slot as usize).is_none_or(Option::is_none)
                };
                fold(rows, groups, &unloaded)
            }
            _ => (rows, groups),
        };
        if !previous.is_empty() && previous != rows {
            self.changed.moved = true;
        }
        self.visible.set(rows, len);
        self.visible.groups = groups;
    }
}

/// The rows as a widget sees them. Row numbers are positions on screen.
pub(crate) struct Rows<'a, T: 'static, K> {
    core: &'a Core<T, K>,
    local: Option<&'a [T]>,
}

impl<'a, T, K: Eq + Hash> Rows<'a, T, K> {
    pub fn len(&self) -> usize {
        self.core.visible.rows.len()
    }

    fn slot_item(&self, slot: usize) -> Option<&'a T> {
        match self.local {
            Some(items) => items.get(slot),
            None => self.core.rows.get(slot)?.as_ref(),
        }
    }

    fn slot(&self, row: usize) -> Option<usize> {
        self.core.visible.rows.get(row).map(|&slot| slot as usize)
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
        self.core.visible.row_of(slot as usize)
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
        &self.core.visible.groups
    }
}
