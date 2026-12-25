//! The one part of the tree that knows the item and key types. It walks the
//! source into the model and reads and writes what is keyed, so that everything
//! else is compiled once, whatever the items are.

use super::{
    CheckState, Load, Loads, Tree, TreeLoad, TreeRow,
    model::{Item, LoadState, Model, RowData},
};
use crate::{
    engine::{Engine, Many, Status},
    scroll::RowKey,
};
use rustc_hash::FxHashMap;
use sagui_core::{
    id::NodeId,
    platform::UiDispatcher,
    reactive::{self, RwSignal, signal},
    tree::{TreeLayoutCx, ViewExt},
};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    hash::Hash,
    rc::Rc,
};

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
// make that once per value type, which is what a second kind of tree costs.
#[inline(never)]
fn read<T: 'static>(signal: RwSignal<T>, f: &mut dyn FnMut(&T)) {
    signal.with(|value| f(value));
}

#[inline(never)]
fn write<T: 'static>(signal: RwSignal<T>, f: &mut dyn FnMut(&mut T)) {
    signal.update(|value| f(value));
}

#[inline(never)]
fn revision<T: 'static>(signal: RwSignal<T>) -> u64 {
    signal.revision()
}

pub(super) struct Keyed<T: 'static, K: 'static> {
    config: Tree<T, K>,
    engine: Rc<Engine<T, K>>,
    selected: RwSignal<Option<K>>,
    multi: Option<Box<dyn Many<K>>>,
    expanded: RwSignal<HashSet<K>>,
    loads: Loads<T, K>,
    /// The key of each entry of the model. Notes have none.
    keys: Vec<Option<K>>,
    index: FxHashMap<K, usize>,
    /// The keys before the last walk.
    old: Vec<Option<K>>,
    /// What each loaded branch of a local tree last answered with, kept after
    /// its rows are dropped so that they stay selected and checked.
    /// Branch and key. Lists and maps of the kind `index` is keep this small.
    answers: Vec<(K, K)>,
    /// What the walk under way learnt, to replace what `answers` had of these
    /// branches.
    fresh: Vec<(K, K)>,
    refreshed: FxHashMap<K, usize>,
    /// The keys of the answers that have no row now.
    unloaded: FxHashMap<K, usize>,
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Keyed<T, K> {
    pub(super) fn new(mut config: Tree<T, K>, engine: Engine<T, K>) -> Self {
        Self {
            selected: config.selected.unwrap_or_else(|| signal(None)),
            multi: config.selected_many.take(),
            expanded: config.expanded.unwrap_or_else(|| signal(HashSet::new())),
            loads: signal(HashMap::new()),
            keys: Vec::new(),
            index: FxHashMap::default(),
            old: Vec::new(),
            answers: Vec::new(),
            fresh: Vec::new(),
            refreshed: FxHashMap::default(),
            unloaded: FxHashMap::default(),
            engine: Rc::new(engine),
            config,
        }
    }

    fn key(&self, i: usize) -> Option<&K> {
        self.keys.get(i)?.as_ref()
    }

    /// Room for items about to be walked, so that a long list is not copied
    /// over and over while it grows.
    fn reserve(&mut self, model: &mut Model, more: usize) {
        model.entries.reserve(more);
        self.keys.reserve(more);
        self.index.reserve(more);
    }

    fn walk(
        &mut self,
        model: &mut Model,
        loads: &HashMap<K, Load<T>>,
        item: &T,
        key: K,
        parent: Option<usize>,
    ) {
        let index = self.keys.len();
        assert!(
            self.index.insert(key.clone(), index).is_none(),
            "duplicate tree key at position {index}"
        );
        let load = loads.get(&key);
        let ready = matches!(load, Some(Load::Ready(_))) && !self.engine.is_remote();
        // A branch the source now fills itself has no answer to remember.
        if !self.answers.is_empty()
            && !((self.config.lazy)(item) && (self.config.children)(item).is_empty())
        {
            self.refreshed.insert(key.clone(), 0);
        }
        let children = match load {
            Some(Load::Ready(children)) => children.as_slice(),
            _ => (self.config.children)(item),
        };
        let config = &self.config;
        model.open(
            parent,
            Item {
                label: (config.label)(item),
                icon: config.icon.as_ref().and_then(|icon| icon(item)),
                disabled: (config.disabled)(item),
                checkable: (config.checkable)(item),
                accepted: config.filter.as_ref().is_none_or(|keep| keep(item)),
                lazy: (config.lazy)(item) && children.is_empty(),
                load: match load {
                    None => LoadState::None,
                    Some(Load::Pending(_)) => LoadState::Pending,
                    Some(Load::Ready(_)) => LoadState::Ready,
                    Some(Load::Failed(message)) => LoadState::Failed(message.clone()),
                },
                identity: {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    key.hash(&mut h);
                    std::hash::Hasher::finish(&h)
                },
            },
        );
        self.keys.push(Some(key));
        self.reserve(model, children.len());
        for child in children {
            let key = (self.config.key)(child);
            self.walk(model, loads, child, key, Some(index));
        }
        if model.close(index) {
            self.keys.push(None);
        }
        if ready && let Some(branch) = self.keys[index].clone() {
            self.refreshed.insert(branch.clone(), 0);
            let mut at = index + 1;
            while at < model.entries[index].end {
                let Some(key) = &self.keys[at] else {
                    at += 1;
                    continue;
                };
                self.fresh.push((branch.clone(), key.clone()));
                // A branch loaded further down answers for itself.
                at = match loads.get(key) {
                    Some(Load::Ready(_)) => model.entries[at].end,
                    _ => at + 1,
                };
            }
        }
    }

    /// Forgets the answers of branches that left, and notes what of the others
    /// has no row.
    fn note_unloaded(&mut self) {
        let refreshed = std::mem::take(&mut self.refreshed);
        self.answers
            .retain(|(branch, _)| !refreshed.contains_key(branch));
        self.answers.append(&mut self.fresh);
        self.unloaded.clear();
        // Until a pass finds no more: a branch may itself be unloaded.
        let mut found = true;
        while std::mem::take(&mut found) {
            for (branch, key) in &self.answers {
                if !self.index.contains_key(key)
                    && !self.unloaded.contains_key(key)
                    && self.present(branch)
                {
                    self.unloaded.insert(key.clone(), 0);
                    found = true;
                }
            }
        }
        let (index, unloaded) = (&self.index, &self.unloaded);
        self.answers
            .retain(|(branch, _)| index.contains_key(branch) || unloaded.contains_key(branch));
    }

    /// Whether `key` has a row, or had one that a load can bring back.
    fn present(&self, key: &K) -> bool {
        self.index.contains_key(key) || self.unloaded.contains_key(key)
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> TreeItems for Keyed<T, K> {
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
        std::rc::Rc::new(move || engine.retry())
    }
    fn search(&self, text: &str) {
        self.engine.set_text(text);
    }

    fn collect(&mut self, model: &mut Model) {
        self.old = std::mem::take(&mut self.keys);
        self.index.clear();
        let loads = self.loads;
        // A second handle leaves `self` free to write during the walk.
        let engine = self.engine.clone();
        engine.with(|rows| {
            read(loads, &mut |loads| {
                self.reserve(model, rows.len());
                for row in 0..rows.len() {
                    if let (Some(item), Some(key)) = (rows.item(row), rows.key(row)) {
                        self.walk(model, loads, item, key.clone(), None);
                    }
                }
            })
        });
        self.note_unloaded();
    }
    fn moved(&self, old: usize) -> Option<usize> {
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
                if !matches!(load, Load::Ready(_)) && self.index.get(key).is_none_or(|&i| !open(i))
                {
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
        write(self.loads, &mut |loads| {
            loads.insert(key.clone(), Load::Pending(ticket));
        });
        let request = TreeLoad {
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
                .filter_map(|(entry, key)| Some((key.as_ref()?, entry.mark)))
        };
        let mut stale = false;
        read(checks, &mut |set| {
            // Rows that are not loaded keep the mark they had.
            let kept = self
                .unloaded
                .iter()
                .filter(|&(key, _)| set.states.contains_key(key))
                .count();
            stale = set.states.len() != self.index.len() + kept
                || states().any(|(key, mark)| set.states.get(key) != Some(&mark))
                || prune && set.rules.keys().any(|key| !self.present(key));
        });
        if stale {
            write(checks, &mut |set| {
                if prune {
                    set.rules.retain(|key, _| self.present(key));
                }
                set.states.retain(|key, _| self.unloaded.contains_key(key));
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
                {
                    let mut branches = vec![key];
                    while let Some(branch) = branches.pop() {
                        for (of, key) in &self.answers {
                            if of == branch && self.unloaded.contains_key(key) {
                                c.rules.remove(key);
                                c.states.insert(key.clone(), mark);
                                branches.push(key);
                            }
                        }
                    }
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
        revision(checks)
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
