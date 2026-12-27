//! What a tree remembers of the children it loaded, so that what is selected or
//! checked among them stays so while their rows are not there. Behind a trait
//! object that only `load_children` makes, so that other trees link none of it.
//! Nodes are told apart by their identity.

use super::{CheckSet, CheckState, model::Model};
use std::hash::{Hash, Hasher};

pub(super) fn identity<K: Hash + ?Sized>(key: &K) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

pub(super) trait Remember<K> {
    /// The items were walked again.
    fn walked(&mut self, model: &Model);
    /// Whether `key` has no row, but had one that a load can bring back.
    fn holds(&self, key: &K) -> bool;
    /// The marks of held rows.
    fn marks(&self, set: &CheckSet<K>) -> usize;
    /// Drops every mark but those of held rows.
    fn keep_marks(&self, set: &mut CheckSet<K>);
    /// Gives the rows held under `branch` its mark, as its box rules them.
    fn rule(&self, set: &mut CheckSet<K>, branch: &K, mark: CheckState);
}

pub(super) type NewMemory<K> = fn() -> Box<dyn Remember<K>>;

pub(super) fn new<K: Eq + Hash>() -> Box<dyn Remember<K>> {
    Box::<Memory>::default()
}

#[derive(Default)]
struct Memory {
    /// Branch and node, as each loaded branch last answered.
    answers: Vec<(u64, u64)>,
    /// The nodes of the answers that have no row now, sorted.
    unloaded: Vec<u64>,
}

impl Memory {
    fn has(&self, id: u64) -> bool {
        self.unloaded.binary_search(&id).is_ok()
    }

    /// What is held under `branch`, however deep, sorted.
    fn under(&self, branch: u64) -> Vec<u64> {
        let mut found = vec![branch];
        let mut at = 0;
        while at < found.len() {
            for &(of, node) in &self.answers {
                if of == found[at] && self.has(node) {
                    found.push(node);
                }
            }
            at += 1;
        }
        found.remove(0);
        sagui_core::sort_slice_by(&mut found, &mut Ord::cmp);
        found
    }
}

impl<K: Eq + Hash> Remember<K> for Memory {
    fn walked(&mut self, model: &Model) {
        let entries = &model.entries;
        self.unloaded.clear();
        // What this walk tells anew: the answers it shows, and the branches the
        // source now fills itself, which have none to remember.
        let (mut fresh, mut refreshed) = (Vec::new(), Vec::new());
        for entry in entries.iter().filter(|e| e.note.is_none()) {
            if entry.answered || !entry.lazy && !self.answers.is_empty() {
                refreshed.push(entry.identity);
            }
        }
        for (at, branch) in entries.iter().enumerate().filter(|(_, e)| e.answered) {
            let mut i = at + 1;
            while i < branch.end {
                if entries[i].note.is_none() {
                    fresh.push((branch.identity, entries[i].identity));
                }
                // A branch loaded further down answers for itself.
                i = if entries[i].answered {
                    entries[i].end
                } else {
                    i + 1
                };
            }
        }
        sagui_core::sort_slice_by(&mut refreshed, &mut Ord::cmp);
        self.answers
            .retain(|(branch, _)| refreshed.binary_search(branch).is_err());
        self.answers.append(&mut fresh);
        if self.answers.is_empty() {
            return;
        }
        let mut rows: Vec<u64> = model
            .entries
            .iter()
            .filter(|e| e.note.is_none())
            .map(|e| e.identity)
            .collect();
        sagui_core::sort_slice_by(&mut rows, &mut Ord::cmp);
        let has_row = |id: &u64| rows.binary_search(id).is_ok();
        // Until a pass finds no more: a branch may itself be unloaded.
        let mut found = true;
        while std::mem::take(&mut found) {
            for (branch, node) in &self.answers {
                if !has_row(node)
                    && (has_row(branch) || self.unloaded.binary_search(branch).is_ok())
                    && let Err(at) = self.unloaded.binary_search(node)
                {
                    self.unloaded.insert(at, *node);
                    found = true;
                }
            }
        }
        let unloaded = &self.unloaded;
        self.answers
            .retain(|(branch, _)| has_row(branch) || unloaded.binary_search(branch).is_ok());
    }

    fn holds(&self, key: &K) -> bool {
        self.has(identity(key))
    }

    fn marks(&self, set: &CheckSet<K>) -> usize {
        set.states
            .keys()
            .filter(|&key| self.has(identity(key)))
            .count()
    }

    fn keep_marks(&self, set: &mut CheckSet<K>) {
        set.states.retain(|key, _| self.has(identity(key)));
    }

    fn rule(&self, set: &mut CheckSet<K>, branch: &K, mark: CheckState) {
        let under = self.under(identity(branch));
        if under.is_empty() {
            return;
        }
        let ruled = |key: &K| under.binary_search(&identity(key)).is_ok();
        set.rules.retain(|key, _| !ruled(key));
        for (key, state) in set.states.iter_mut() {
            if ruled(key) {
                *state = mark;
            }
        }
    }
}
