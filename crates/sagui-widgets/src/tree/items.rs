//! The one part of the tree that knows the key type. It walks the
//! source into the model and reads and writes what is keyed, so that everything
//! else is compiled once, whatever the items are.

use super::{
    CheckState, Load, Loading, Loads, Plain, TreeRow,
    memory::{Remember, identity},
    model::{Item, LoadState, Model, RowData},
};
use crate::{
    engine::{AnyItem, Engine, Items, Many, Predicate, Status},
    repeated::Told,
    scroll::RowKey,
};
use sagui_core::held::RcFn;
use sagui_core::{
    id::NodeId,
    platform::UiDispatcher,
    reactive::{self, RwSignal, signal},
    tree::{TreeLayoutCx, ViewExt},
};
use std::{cell::Cell, collections::HashSet, hash::Hash, rc::Rc};

/// Takes one item's new rule (set, or removed) and new mark.
pub(super) type Emit<'a> = dyn FnMut(usize, Option<Option<bool>>, Option<CheckState>) + 'a;
/// Produces the changes of one gesture, as they are worked out.
pub(super) type Changes<'a> = dyn FnMut(&mut Emit<'_>) + 'a;

/// Reads which items the application has open.
pub(super) type OpenReader<'a> = dyn FnMut(&dyn Fn(usize) -> bool) + 'a;

/// Items by their place in the model. An index is valid until the next
/// [`collect`](Self::collect), and [`moved`](Self::moved) translates it.
pub(super) trait TreeItems {
    /// Changes when the source does. Tracked.
    fn revision(&self) -> u64;
    fn is_remote(&self) -> bool;
    /// Whether rows were replaced, not just added. Call once per new revision.
    fn replaced(&mut self) -> bool;
    fn status(&self) -> Status;
    fn has_more(&self) -> bool;
    fn load_more(&self);
    fn retry(&self);
    /// [`retry`](Self::retry) for a view of the application to call later.
    fn retrier(&self) -> crate::status::Retry;
    fn search(&self, text: &str);

    /// Walks every item into `model`.
    fn collect(&mut self, model: &mut Model);
    /// Where the item at `old` before the last walk is now.
    fn moved(&self, old: usize) -> Option<usize>;
    fn position(&self, key: RowKey<'_>) -> Option<usize>;
    /// The key of an item, and where a key is, for reordering.
    fn key_ref(&self, i: usize) -> Option<&dyn std::any::Any>;
    fn index_of(&self, key: &dyn std::any::Any) -> Option<usize>;
    /// Whether another item has the key of this one.
    fn repeated(&self, i: usize) -> bool;

    fn expanded_revision(&self) -> u64;
    fn with_expanded(&self, f: &mut OpenReader<'_>);
    fn set_expanded(&self, i: usize, open: bool);

    fn loads_revision(&self) -> u64;
    fn clear_loads(&self);
    fn drop_load(&self, i: usize);
    /// Drops unfinished loads of items that `open` rejects.
    fn cancel_loads(&self, open: &dyn Fn(usize) -> bool);
    fn start_load(
        &mut self,
        i: usize,
        ticket: u64,
        ancestors: &[usize],
        filtering: Rc<Cell<bool>>,
        dispatcher: Option<&UiDispatcher>,
    );

    /// Subscribes to the selection.
    fn watch_selection(&self);
    fn is_multiple(&self) -> bool;
    fn is_selected(&self, i: usize) -> bool;
    fn prune_selection(&self);
    /// Selects `i`: added or removed with `toggle`, together with `range` when
    /// one is given.
    fn select(&mut self, i: usize, toggle: bool, range: Option<&[usize]>);

    fn checks_revision(&self) -> u64;
    /// What the application set for each item.
    fn rules(&self, len: usize) -> Vec<Option<bool>>;
    fn custom_mark(&self, i: usize) -> Option<CheckState>;
    /// Writes the marks of the model to the check set, if they differ.
    fn publish_checks(&self, model: &Model);
    /// Adds or removes rules and marks, and returns the new revision.
    fn apply_checks(&self, changes: &mut Changes<'_>) -> u64;

    fn on_check(&mut self, i: usize, on: bool);
    fn activate(&mut self, i: usize);
    /// Mounts the custom and trailing views of a row.
    fn views(
        &self,
        cx: &mut TreeLayoutCx<'_>,
        i: usize,
        row: &RowData,
    ) -> (Option<NodeId>, Option<NodeId>);
}

// Every `with` and `update` of a signal is compiled once per closure. These
// make that once per value type, which is what a second kind of key costs.
#[inline(always)]
fn read<T: 'static>(signal: RwSignal<T>, f: &mut dyn FnMut(&T)) {
    signal.with(|value| f(value));
}

#[inline(always)]
fn write<T: 'static>(signal: RwSignal<T>, f: &mut dyn FnMut(&mut T)) {
    signal.update(|value| f(value));
}

#[inline(always)]
fn revision<T: 'static>(signal: RwSignal<T>) -> u64 {
    signal.revision()
}

pub(super) struct Keyed<K: 'static> {
    config: Box<Plain<K>>,
    engine: Engine,
    selected: RwSignal<Option<K>>,
    multi: Option<Box<dyn Many<K>>>,
    expanded: RwSignal<HashSet<K>>,
    loads: Loads<K>,
    /// The key of each entry of the model. Notes have none.
    keys: Vec<Option<K>>,
    index: sagui_core::map::Map<K, usize>,
    /// The keys before the last walk.
    old: Vec<Option<K>>,
    repeats: Repeats<K>,
    old_repeats: Repeats<K>,
    told: Told,
    /// Set in a local tree that loads children.
    memory: Option<Box<dyn Remember<K>>>,
}

impl<K: Clone + Eq + Hash + 'static> Keyed<K> {
    pub(super) fn new(mut config: Box<Plain<K>>, engine: Engine) -> Self {
        Self {
            selected: config.selected.unwrap_or_else(|| signal(None)),
            multi: config.selected_many.take(),
            expanded: config.expanded.unwrap_or_else(|| signal(HashSet::new())),
            loads: signal(Default::default()),
            keys: Vec::new(),
            index: sagui_core::map::Map::default(),
            old: Vec::new(),
            repeats: Repeats::default(),
            old_repeats: Repeats::default(),
            told: Told::default(),
            memory: config
                .memory
                .filter(|_| !engine.is_remote())
                .map(|new| new()),
            engine,
            config,
        }
    }

    fn key(&self, i: usize) -> Option<&K> {
        self.keys.get(i)?.as_ref()
    }

    /// Whether `key` has a row, or had one that a load can bring back.
    fn present(&self, key: &K) -> bool {
        self.index.contains_key(key) || self.memory.as_ref().is_some_and(|memory| memory.holds(key))
    }
}

/// The entries whose key one before them has. Empty but for a mistake.
struct Repeats<K> {
    /// Each with an identity of its own, in order.
    entries: Vec<(usize, u64)>,
    by_identity: sagui_core::map::Map<u64, usize>,
    times: sagui_core::map::Map<K, u32>,
    /// The first two with the same key.
    first: Option<(usize, usize)>,
}

impl<K> Default for Repeats<K> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            by_identity: Default::default(),
            times: Default::default(),
            first: None,
        }
    }
}

impl<K: Clone + Eq + Hash> Repeats<K> {
    /// Notes the entry `at`, whose key `first` has, and returns its identity.
    #[cold]
    fn add(&mut self, key: &K, first: usize, at: usize) -> u64 {
        self.first = self.first.or(Some((first, at)));
        let time = self.times.or_default(key.clone());
        *time += 1;
        let identity = identity(&(identity(key), *time));
        self.entries.push((at, identity));
        self.by_identity.insert(identity, at);
        identity
    }

    fn identity(&self, entry: usize) -> Option<u64> {
        let at = self.entries.binary_search_by_key(&entry, |entry| entry.0);
        Some(self.entries[at.ok()?].1)
    }
}

/// One walk over the items.
struct Walk<'a, K: 'static> {
    config: &'a Plain<K>,
    loads: &'a sagui_core::map::Map<K, Load>,
    keys: &'a mut Vec<Option<K>>,
    index: &'a mut sagui_core::map::Map<K, usize>,
    repeats: &'a mut Repeats<K>,
    model: &'a mut Model,
}

impl<K: Clone + Eq + Hash + 'static> Walk<'_, K> {
    /// Room for items about to be walked, so that a long list is not copied
    /// over and over while it grows.
    fn reserve(&mut self, more: usize) {
        self.model.entries.reserve(more);
        self.keys.reserve(more);
        self.index.reserve(more);
    }

    fn item(&mut self, item: &AnyItem, key: K, parent: Option<usize>) {
        let (config, loads) = (self.config, self.loads);
        let index = self.keys.len();
        let mut place = Place {
            parent,
            identity: identity(&key),
            inside_itself: false,
        };
        if let Some(first) = self.index.insert(key.clone(), index) {
            // The first one keeps the key.
            self.index.insert(key.clone(), first);
            place.identity = self.repeats.add(&key, first, index);
            let mut above = std::iter::successors(parent, |&i| self.model.entries[i].parent);
            place.inside_itself = above.any(|i| self.keys[i].as_ref() == Some(&key));
        }
        let load = loads.get(&key).filter(|_| !place.inside_itself);
        self.keys.push(Some(key));
        if let Some(Load::Ready(children)) = load {
            return self.with_children(item, place, load, &**children);
        }
        let Some(children) = &config.children else {
            return self.with_children(item, place, load, &NONE);
        };
        children(item, &mut |children| {
            self.with_children(item, place, load, children);
        });
    }

    fn with_children(
        &mut self,
        item: &AnyItem,
        place: Place,
        load: Option<&Load>,
        children: &dyn Items,
    ) {
        let index = self.keys.len() - 1;
        let config = self.config;
        let is = |rule: &Option<Predicate>| rule.as_ref().map(|rule| rule(item));
        let count = children.count();
        self.model.open(
            place.parent,
            Item {
                label: config.label.as_ref().map_or_else(String::new, |f| f(item)),
                icon: config.icon.as_ref().and_then(|icon| icon(item)),
                disabled: is(&config.disabled).unwrap_or(false),
                checkable: is(&config.checkable).unwrap_or(true),
                accepted: is(&config.filter).unwrap_or(true),
                lazy: !place.inside_itself && is(&config.lazy).unwrap_or(false) && count == 0,
                load: match load {
                    None => LoadState::None,
                    Some(Load::Pending(_)) => LoadState::Pending,
                    Some(Load::Ready(_)) => LoadState::Ready,
                    Some(Load::Failed(message)) => LoadState::Failed(message.clone()),
                },
                identity: place.identity,
            },
        );
        self.reserve(count);
        for child in (0..count).filter_map(|at| children.at(at)) {
            self.item(child, (config.key)(child), Some(index));
        }
        if self.model.close(index) {
            self.keys.push(None);
        }
    }
}

/// Where an item is, and what tells it from the others.
#[derive(Clone, Copy)]
struct Place {
    parent: Option<usize>,
    identity: u64,
    /// One of the items above has its key. What was loaded for that is not shown
    /// here again, which would have no end.
    inside_itself: bool,
}

/// The children of a leaf.
const NONE: &[()] = &[];

impl<K: Clone + Eq + Hash + 'static> TreeItems for Keyed<K> {
    fn revision(&self) -> u64 {
        self.engine.revision()
    }
    fn is_remote(&self) -> bool {
        self.engine.is_remote()
    }
    fn replaced(&mut self) -> bool {
        let changed = self.engine.take_changes();
        // Another page of a remote source only inserts.
        !self.engine.is_remote() || changed.updated || !changed.removed.is_empty()
    }
    fn status(&self) -> Status {
        self.engine.status()
    }
    fn has_more(&self) -> bool {
        self.engine.has_more()
    }
    fn load_more(&self) {
        self.engine.load_more();
    }
    fn retry(&self) {
        self.engine.retry();
    }
    fn retrier(&self) -> crate::status::Retry {
        let engine = self.engine.clone();
        RcFn::new(std::rc::Rc::new(move || engine.retry()))
    }
    fn search(&self, text: &str) {
        self.engine.set_text(text);
    }

    fn collect(&mut self, model: &mut Model) {
        self.old = std::mem::take(&mut self.keys);
        self.index.clear();
        self.old_repeats = std::mem::take(&mut self.repeats);
        let repeats = &mut self.repeats;
        let (config, keys, index) = (&*self.config, &mut self.keys, &mut self.index);
        self.engine.with(&mut |rows| {
            read(self.loads, &mut |loads| {
                let mut walk = Walk {
                    config,
                    loads,
                    keys,
                    index,
                    repeats,
                    model,
                };
                walk.reserve(rows.len());
                for row in 0..rows.len() {
                    let key = rows.key(row).and_then(|key| config.names.get(key));
                    if let (Some(item), Some(key)) = (rows.item(row), key) {
                        walk.item(item, key, None);
                    }
                }
            })
        });
        self.told.check(self.config.made, self.repeats.first);
        if let Some(memory) = &mut self.memory {
            memory.walked(model);
        }
    }
    fn moved(&self, old: usize) -> Option<usize> {
        // A repeat follows its own item, or the only one left.
        let own = self.old_repeats.identity(old);
        let own = own.and_then(|own| self.repeats.by_identity.get(&own));
        if let Some(&own) = own {
            return Some(own);
        }
        self.index.get(self.old.get(old)?.as_ref()?).copied()
    }
    fn position(&self, key: RowKey<'_>) -> Option<usize> {
        self.index.get(key.get::<K>()?).copied()
    }
    fn key_ref(&self, i: usize) -> Option<&dyn std::any::Any> {
        Some(self.key(i)?)
    }
    fn index_of(&self, key: &dyn std::any::Any) -> Option<usize> {
        self.index.get(key.downcast_ref::<K>()?).copied()
    }

    fn repeated(&self, i: usize) -> bool {
        let times = &self.repeats.times;
        !times.is_empty() && self.key(i).is_some_and(|key| times.contains_key(key))
    }

    fn expanded_revision(&self) -> u64 {
        revision(self.expanded)
    }
    fn with_expanded(&self, f: &mut OpenReader<'_>) {
        read(self.expanded, &mut |open| {
            f(&|i| self.key(i).is_some_and(|key| open.contains(key)));
        });
    }
    fn set_expanded(&self, i: usize, open: bool) {
        if let Some(key) = self.key(i) {
            write(self.expanded, &mut |s| {
                if open {
                    s.insert(key.clone());
                } else {
                    s.remove(key);
                }
            });
        }
    }

    fn loads_revision(&self) -> u64 {
        revision(self.loads)
    }
    fn clear_loads(&self) {
        write(self.loads, &mut |loads| loads.clear());
    }
    fn drop_load(&self, i: usize) {
        if let Some(key) = self.key(i) {
            write(self.loads, &mut |loads| {
                loads.remove(key);
            });
        }
    }
    fn cancel_loads(&self, open: &dyn Fn(usize) -> bool) {
        let mut cancelled: Vec<K> = Vec::new();
        read(self.loads, &mut |loads| {
            for (key, load) in loads {
                let is_open = |key: &K| {
                    self.index.get(key).is_some_and(|&i| {
                        open(i) || {
                            self.repeated(i)
                                && (0..self.keys.len()).any(|i| self.key(i) == Some(key) && open(i))
                        }
                    })
                };
                if !matches!(load, Load::Ready(_)) && !is_open(key) {
                    cancelled.push(key.clone());
                }
            }
        });
        if !cancelled.is_empty() {
            write(self.loads, &mut |loads| {
                for key in &cancelled {
                    loads.remove(key);
                }
            });
        }
    }
    fn start_load(
        &mut self,
        i: usize,
        ticket: u64,
        ancestors: &[usize],
        filtering: Rc<Cell<bool>>,
        dispatcher: Option<&UiDispatcher>,
    ) {
        let Some(key) = self.key(i).cloned() else {
            return;
        };
        if self.repeated(i) {
            // One answer is for all of them.
            let mut asked = false;
            read(self.loads, &mut |loads| asked = loads.contains_key(&key));
            if asked {
                return;
            }
        }
        write(self.loads, &mut |loads| {
            loads.insert(key.clone(), Load::Pending(ticket));
        });
        let request = Loading {
            key: key.clone(),
            ticket,
            ancestors: ancestors
                .iter()
                .filter_map(|&a| self.key(a).cloned())
                .collect(),
            source: self.engine.source_id(),
            epoch: reactive::current_epoch(),
            loads: self.loads,
            expanded: self.expanded,
            filtering,
        };
        if let Some(loader) = &mut self.config.loader {
            loader(&key, request, dispatcher);
        }
    }

    fn watch_selection(&self) {
        let _ = revision(self.selected);
        if let Some(multi) = &self.multi {
            multi.touch();
        }
    }
    fn is_multiple(&self) -> bool {
        self.multi.is_some()
    }
    fn is_selected(&self, i: usize) -> bool {
        let Some(key) = self.key(i) else {
            return false;
        };
        match &self.multi {
            Some(multi) => multi.contains(key),
            None => {
                let mut selected = false;
                read(self.selected, &mut |s| selected = s.as_ref() == Some(key));
                selected
            }
        }
    }
    fn prune_selection(&self) {
        if self.engine.is_remote() {
            return;
        }
        let mut gone = false;
        read(self.selected, &mut |s| {
            gone = s.as_ref().is_some_and(|key| !self.present(key));
        });
        if gone {
            write(self.selected, &mut |s| *s = None);
        }
        if let Some(multi) = &self.multi {
            multi.retain(&|key| self.present(key));
        }
    }
    fn select(&mut self, i: usize, toggle: bool, range: Option<&[usize]>) {
        let Some(key) = self.key(i).cloned() else {
            return;
        };
        if let Some(multi) = &self.multi {
            let keys = &self.keys;
            let mut range = range.map(|range| range.iter().filter_map(|&i| keys[i].clone()));
            let range = range.as_mut().map(|r| r as &mut dyn Iterator<Item = K>);
            multi.choose(&key, toggle, range);
        }
        let mut key = Some(key);
        write(self.selected, &mut |s| *s = key.take());
    }

    fn checks_revision(&self) -> u64 {
        self.config.checked.map_or(0, revision)
    }
    fn rules(&self, len: usize) -> Vec<Option<bool>> {
        let mut rules = vec![None; len];
        if let Some(checks) = self.config.checked {
            read(checks, &mut |c| {
                for (rule, key) in rules.iter_mut().zip(&self.keys) {
                    *rule = key.as_ref().and_then(|key| c.rules.get(key).copied());
                }
            });
        }
        rules
    }
    fn custom_mark(&self, i: usize) -> Option<CheckState> {
        Some(self.config.check_state.as_ref()?(self.key(i)?))
    }
    fn publish_checks(&self, model: &Model) {
        let Some(checks) = self.config.checked else {
            return;
        };
        // Multiple views may share one checks signal. Publishing an equivalent
        // cache would wake each view in a feedback loop.
        let prune = !self.config.keep_missing && !self.engine.is_remote();
        let states = || {
            model
                .entries
                .iter()
                .zip(&self.keys)
                .enumerate()
                // The mark of a key is that of its first item.
                .filter(|(i, _)| self.repeats.identity(*i).is_none())
                .filter_map(|(_, (entry, key))| Some((key.as_ref()?, entry.mark)))
        };
        let mut stale = false;
        read(checks, &mut |set| {
            // Rows that are not loaded keep the mark they had.
            let kept = self.memory.as_ref().map_or(0, |memory| memory.marks(set));
            stale = set.states.len() != self.index.len() + kept
                || states().any(|(key, mark)| set.states.get(key) != Some(&mark))
                || prune && set.rules.keys().any(|key| !self.present(key));
        });
        if stale {
            write(checks, &mut |set| {
                if prune {
                    set.rules.retain(|key, _| self.present(key));
                }
                match &self.memory {
                    Some(memory) => memory.keep_marks(set),
                    None => set.states.clear(),
                }
                set.states.reserve(self.index.len());
                set.states
                    .extend(states().map(|(key, mark)| (key.clone(), mark)));
            });
        }
    }
    fn apply_checks(&self, changes: &mut Changes<'_>) -> u64 {
        let Some(checks) = self.config.checked else {
            return 0;
        };
        write(checks, &mut |c| {
            changes(&mut |i, rule, mark| {
                let Some(key) = self.key(i) else {
                    return;
                };
                match rule {
                    Some(Some(on)) => {
                        c.rules.insert(key.clone(), on);
                    }
                    // Removing from an empty map still hashes the key.
                    Some(None) if !c.rules.is_empty() => {
                        c.rules.remove(key);
                    }
                    Some(None) | None => {}
                }
                // A box that rules all under it rules the rows not loaded too.
                if rule.is_some()
                    && let Some(mark) = mark
                    && self.config.behavior == super::CheckBehavior::Cascade
                    && let Some(memory) = &self.memory
                {
                    memory.rule(c, key, mark);
                }
                if let Some(mark) = mark {
                    // Most items have a mark already, and keeping it spares
                    // the copy of the key.
                    match c.states.get_mut(key) {
                        Some(old) => *old = mark,
                        None => {
                            c.states.insert(key.clone(), mark);
                        }
                    }
                }
            });
        });
        if self.repeats.entries.is_empty() {
            revision(checks)
        } else {
            // The other items with these keys are still to be marked.
            0
        }
    }

    fn on_check(&mut self, i: usize, on: bool) {
        if let Some(Some(key)) = self.keys.get(i)
            && let Some(f) = &mut self.config.on_check
        {
            f(key, on);
        }
    }
    fn activate(&mut self, i: usize) {
        if let Some(Some(key)) = self.keys.get(i)
            && let Some(f) = &mut self.config.on_activate
        {
            f(key);
        }
    }
    fn views(
        &self,
        cx: &mut TreeLayoutCx<'_>,
        i: usize,
        data: &RowData,
    ) -> (Option<NodeId>, Option<NodeId>) {
        let Some(key) = self.key(i) else {
            return (None, None);
        };
        let row = TreeRow {
            key: key.clone(),
            label: data.label.clone(),
            depth: data.depth,
            branch: data.branch,
            expanded: data.expanded,
            selected: data.selected,
            current: data.current,
            disabled: data.disabled,
            loading: data.loading,
            checked: data.checked,
            checked_count: data.checked_count,
            leaf_count: data.leaf_count,
        };
        let mut mount = |render: &Option<super::RowBuilder<K>>| {
            render
                .as_ref()
                .map(|render| cx.mount_child(|| render(row.clone()).enabled(!row.disabled)))
        };
        (mount(&self.config.render), mount(&self.config.trailing))
    }
}
