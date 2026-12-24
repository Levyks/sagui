//! Keys by position, and what changed between two revisions of them.
use rustc_hash::FxHashMap;
use std::hash::Hash;

/// What happened to the rows since the widget last asked. A widget drops the
/// views of `removed` keys and refreshes the others in place.
pub(crate) struct Changed<K> {
    pub inserted: Vec<K>,
    pub removed: Vec<K>,
    /// Some surviving row may be at another position.
    pub moved: bool,
    /// Surviving items may have new content. Items have no `PartialEq`, so any
    /// write to the source counts.
    pub updated: bool,
}

impl<K> Default for Changed<K> {
    fn default() -> Self {
        Self {
            inserted: Vec::new(),
            removed: Vec::new(),
            moved: false,
            updated: false,
        }
    }
}

/// Keys by slot. A slot is a source index, and is empty while a remote row is
/// not loaded.
pub(crate) struct Keys<K> {
    pub slots: Vec<Option<K>>,
    pub by_key: FxHashMap<K, u32>,
}

impl<K> Default for Keys<K> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            by_key: FxHashMap::default(),
        }
    }
}

impl<K: Clone + Eq + Hash> Keys<K> {
    /// Takes the keys of a local model. Returns false, having hashed nothing,
    /// when every item still has the key it had at the same position.
    pub fn assign<T>(
        &mut self,
        items: &[T],
        key: &dyn Fn(&T) -> K,
        changed: &mut Changed<K>,
    ) -> bool {
        if items.len() == self.slots.len()
            && items
                .iter()
                .zip(&self.slots)
                .all(|(item, old)| old.as_ref() == Some(&key(item)))
        {
            return false;
        }
        let mut slots = Vec::with_capacity(items.len());
        let mut by_key = FxHashMap::with_capacity_and_hasher(items.len(), Default::default());
        for (index, item) in items.iter().enumerate() {
            let key = key(item);
            if let Some(other) = by_key.insert(key.clone(), index as u32) {
                panic!("duplicate item key at source positions {other} and {index}");
            }
            slots.push(Some(key));
        }
        let old = std::mem::replace(self, Self { slots, by_key });
        // Nothing is mounted for the first fill, so it lists nothing.
        if !old.by_key.is_empty() {
            self.note_changes(old, changed);
        }
        changed.moved = true;
        true
    }

    /// Records the keys that are new and gone compared with `old`.
    pub fn note_changes(&self, old: Self, changed: &mut Changed<K>) {
        for key in self.slots.iter().flatten() {
            if !old.by_key.contains_key(key) {
                changed.inserted.push(key.clone());
            }
        }
        for key in old.slots.into_iter().flatten() {
            if !self.by_key.contains_key(&key) {
                changed.removed.push(key);
            }
        }
        // Changes add up until taken: keep only what still holds.
        changed.inserted.retain(|key| self.by_key.contains_key(key));
        changed.removed.retain(|key| !self.by_key.contains_key(key));
    }
}
