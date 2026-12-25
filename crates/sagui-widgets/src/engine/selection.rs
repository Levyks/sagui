//! Which keys are chosen. The application owns the value; this writes to it.
use super::{RowKeys, Rows};
use sagui_core::reactive::Binding;
use std::{collections::HashSet, hash::Hash};

/// What `selected_many` of [`list`](crate::list()), [`table`](crate::table()) and
/// [`tree`](crate::tree()) can be bound to: a `Vec`, which keeps the keys in the
/// order they were chosen, or a `HashSet`.
pub trait SelectedKeys<K: 'static>: sealed::Keys<K> {}
impl<K: 'static> SelectedKeys<K> for Vec<K> {}
impl<K: 'static> SelectedKeys<K> for HashSet<K> {}

pub(crate) mod sealed {
    use super::{Binding, Hash, HashSet, Many, Selection};
    pub trait Keys<K: 'static>: Sized + 'static {
        fn selection(value: Binding<Self>) -> Selection<K>
        where
            K: Clone + Eq + Hash;
        /// For the tree, which links only the kind of collection in use.
        fn many(value: Binding<Self>) -> Box<dyn Many<K>>
        where
            K: Clone + Eq + Hash;
    }
    impl<K: 'static> Keys<K> for Vec<K> {
        fn selection(value: Binding<Self>) -> Selection<K>
        where
            K: Clone + Eq + Hash,
        {
            Selection::Several(Box::new(value))
        }
        fn many(value: Binding<Self>) -> Box<dyn Many<K>>
        where
            K: Clone + Eq + Hash,
        {
            Box::new(value)
        }
    }
    impl<K: 'static> Keys<K> for HashSet<K> {
        fn selection(value: Binding<Self>) -> Selection<K>
        where
            K: Clone + Eq + Hash,
        {
            Selection::Several(Box::new(value))
        }
        fn many(value: Binding<Self>) -> Box<dyn Many<K>>
        where
            K: Clone + Eq + Hash,
        {
            Box::new(value)
        }
    }
}

/// A collection of chosen keys, whichever kind it is.
pub trait Many<K> {
    /// Reads it, so that a tracked caller wakes when it changes.
    fn touch(&self);
    fn contains(&self, key: &K) -> bool;
    /// Drops the keys `keep` rejects, writing only when there are any.
    fn retain(&self, keep: &dyn Fn(&K) -> bool);
    /// A click on `key`: added or removed with `toggle`, together with `range`
    /// when one is given.
    fn choose(&self, key: &K, toggle: bool, range: Option<&mut dyn Iterator<Item = K>>);
}

impl<K: Clone + Eq + Hash + 'static> Many<K> for Binding<HashSet<K>> {
    fn touch(&self) {
        self.with(|_| {});
    }
    fn contains(&self, key: &K) -> bool {
        self.with(|set| set.contains(key))
    }
    fn retain(&self, keep: &dyn Fn(&K) -> bool) {
        if self.with(|set| set.iter().any(|k| !keep(k))) {
            self.update(|set| set.retain(|k| keep(k)));
        }
    }
    fn choose(&self, key: &K, toggle: bool, range: Option<&mut dyn Iterator<Item = K>>) {
        self.update(|set| {
            if !toggle {
                set.clear();
            }
            if let Some(range) = range {
                set.extend(range);
            } else if !set.remove(key) {
                set.insert(key.clone());
            }
        });
    }
}

impl<K: Clone + Eq + Hash + 'static> Many<K> for Binding<Vec<K>> {
    fn touch(&self) {
        self.with(|_| {});
    }
    fn contains(&self, key: &K) -> bool {
        self.with(|keys| keys.contains(key))
    }
    fn retain(&self, keep: &dyn Fn(&K) -> bool) {
        if self.with(|keys| keys.iter().any(|k| !keep(k))) {
            self.update(|keys| keys.retain(|k| keep(k)));
        }
    }
    fn choose(&self, key: &K, toggle: bool, range: Option<&mut dyn Iterator<Item = K>>) {
        self.update(|keys| {
            if !toggle {
                keys.clear();
            }
            if let Some(range) = range {
                let mut have: HashSet<K> = keys.iter().cloned().collect();
                keys.extend(range.filter(|k| have.insert(k.clone())));
            } else if let Some(at) = keys.iter().position(|k| k == key) {
                keys.remove(at);
            } else {
                keys.push(key.clone());
            }
        });
    }
}

/// Whether a key is in a collection.
type Contains<'a, K> = &'a dyn Fn(&K) -> bool;

/// What a multiple [`Selector`] does to its collection. An object for each
/// kind, so that an application links only the kind it binds, if any.
pub trait Several<K> {
    fn contains(&self, key: &K) -> bool;
    fn len(&self) -> usize;
    /// The key chosen first, or `None` for a collection without an order.
    fn first(&self) -> Option<Option<K>>;
    fn set_only(&self, key: K);
    /// Removes the key, or adds it if there is `room`.
    fn toggle(&self, key: K, room: bool);
    fn clear(&self);
    /// Adds keys up to `max`, after `clear` dropping what was there.
    fn extend(&self, keys: Vec<K>, clear: bool, max: usize);
    /// Drops the keys `keep` rejects, writing only when there are any.
    fn retain(&self, keep: &dyn Fn(&K) -> bool);
    /// Runs `with` with a quick test for membership, for asking about many keys.
    fn test(&self, with: &mut dyn FnMut(Contains<'_, K>));
}

impl<K: Clone + Eq + Hash + 'static> Several<K> for Binding<Vec<K>> {
    fn contains(&self, key: &K) -> bool {
        self.with(|keys| keys.contains(key))
    }
    fn len(&self) -> usize {
        self.with(Vec::len)
    }
    fn first(&self) -> Option<Option<K>> {
        Some(self.with(|keys| keys.first().cloned()))
    }
    fn set_only(&self, key: K) {
        self.set(vec![key]);
    }
    fn toggle(&self, key: K, room: bool) {
        self.update(|keys| {
            if let Some(at) = keys.iter().position(|k| *k == key) {
                keys.remove(at);
            } else if room {
                keys.push(key);
            }
        });
    }
    fn clear(&self) {
        self.set(Vec::new());
    }
    fn extend(&self, keys: Vec<K>, clear: bool, max: usize) {
        self.update(|chosen| {
            if clear {
                chosen.clear();
            }
            let mut have: HashSet<K> = chosen.iter().cloned().collect();
            for key in keys {
                if chosen.len() < max && have.insert(key.clone()) {
                    chosen.push(key);
                }
            }
        });
    }
    fn retain(&self, keep: &dyn Fn(&K) -> bool) {
        Many::retain(self, keep);
    }
    fn test(&self, with: &mut dyn FnMut(Contains<'_, K>)) {
        self.with(|keys| {
            let set: HashSet<&K> = keys.iter().collect();
            with(&|key| set.contains(key));
        });
    }
}

impl<K: Clone + Eq + Hash + 'static> Several<K> for Binding<HashSet<K>> {
    fn contains(&self, key: &K) -> bool {
        self.with(|set| set.contains(key))
    }
    fn len(&self) -> usize {
        self.with(HashSet::len)
    }
    fn first(&self) -> Option<Option<K>> {
        None
    }
    fn set_only(&self, key: K) {
        self.set(HashSet::from([key]));
    }
    fn toggle(&self, key: K, room: bool) {
        self.update(|set| {
            if !set.remove(&key) && room {
                set.insert(key);
            }
        });
    }
    fn clear(&self) {
        self.set(HashSet::new());
    }
    fn extend(&self, keys: Vec<K>, clear: bool, max: usize) {
        self.update(|set| {
            if clear {
                set.clear();
            }
            for key in keys {
                if set.len() < max {
                    set.insert(key);
                }
            }
        });
    }
    fn retain(&self, keep: &dyn Fn(&K) -> bool) {
        Many::retain(self, keep);
    }
    fn test(&self, with: &mut dyn FnMut(Contains<'_, K>)) {
        self.with(|set| with(&|key| set.contains(key)));
    }
}

/// The model a selection writes to.
pub enum Selection<K: 'static> {
    Single(Binding<Option<K>>),
    /// Several keys, see [`Several`].
    Several(Box<dyn Several<K>>),
}

/// Short spellings for the tests, which name the kind of collection.
#[cfg(test)]
#[allow(non_snake_case)]
impl<K: Clone + Eq + Hash + 'static> Selection<K> {
    pub(crate) fn Ordered(value: Binding<Vec<K>>) -> Self {
        Self::Several(Box::new(value))
    }
    pub(crate) fn Set(value: Binding<HashSet<K>>) -> Self {
        Self::Several(Box::new(value))
    }
}

/// A selection and the row a Shift range starts from.
pub(crate) struct Selector<K: 'static> {
    pub selection: Selection<K>,
    anchor: Option<K>,
    /// Most keys a multiple selection takes.
    pub max: usize,
}

impl<K: Clone + Eq + Hash + 'static> Selector<K> {
    pub fn new(selection: Selection<K>) -> Self {
        Self {
            selection,
            anchor: None,
            max: usize::MAX,
        }
    }

    pub fn is_multiple(&self) -> bool {
        !matches!(self.selection, Selection::Single(_))
    }

    /// Tracked, like reading the model.
    pub fn contains(&self, key: &K) -> bool {
        match &self.selection {
            Selection::Single(value) => value.with(|v| v.as_ref() == Some(key)),
            Selection::Several(keys) => keys.contains(key),
        }
    }

    pub fn len(&self) -> usize {
        match &self.selection {
            Selection::Single(value) => value.with(|v| usize::from(v.is_some())),
            Selection::Several(keys) => keys.len(),
        }
    }

    /// Selects only this key.
    pub fn set_only(&mut self, key: K) {
        match &self.selection {
            Selection::Single(value) => {
                if !value.with(|v| v.as_ref() == Some(&key)) {
                    value.set(Some(key));
                }
            }
            Selection::Several(keys) => keys.set_only(key),
        }
    }

    /// Adds or removes a key. A single selection just takes it.
    pub fn toggle(&mut self, key: K) {
        let room = self.len() < self.max;
        match &self.selection {
            Selection::Single(_) => self.set_only(key),
            Selection::Several(keys) => keys.toggle(key, room),
        }
    }

    pub fn clear(&mut self) {
        self.anchor = None;
        match &self.selection {
            Selection::Single(value) => value.set(None),
            Selection::Several(keys) => keys.clear(),
        }
    }

    /// Adds keys, after `clear` dropping what was there.
    pub(crate) fn extend(&mut self, keys: impl Iterator<Item = K>, clear: bool) {
        if let Selection::Several(chosen) = &self.selection {
            // Collected here, where the iterator is known: a call per key
            // through an object would cost more than the list.
            chosen.extend(keys.collect(), clear, self.max);
        }
    }

    /// A click or key press on a row. With several allowed, `toggle` (Ctrl)
    /// flips one row and `range` (Shift) takes everything from the anchor in
    /// screen order, keeping the rest when both are held. Rows that are
    /// disabled or not loaded are never taken.
    pub fn choose(
        &mut self,
        rows: &Rows<'_, impl Sized, K>,
        row: usize,
        toggle: bool,
        range: bool,
    ) {
        rows.with_keys(|rows| self.choose_key(rows, row, toggle, range));
    }

    pub(crate) fn choose_key(
        &mut self,
        rows: &RowKeys<'_, K>,
        row: usize,
        toggle: bool,
        range: bool,
    ) {
        let Some(key) = rows.key(row).filter(|_| rows.is_enabled(row)).cloned() else {
            return;
        };
        if self.is_multiple() {
            let from = self.anchor.as_ref().and_then(|k| rows.position(k));
            if range && let Some(from) = from {
                let keys = (from.min(row)..=from.max(row))
                    .filter(|&row| rows.is_enabled(row))
                    .filter_map(|row| rows.key(row).cloned());
                self.extend(keys, !toggle);
            } else if toggle {
                self.toggle(key.clone());
            } else {
                self.set_only(key.clone());
            }
        } else {
            self.set_only(key.clone());
        }
        // An anchor whose row is gone, not merely filtered out, is replaced.
        if !range || self.anchor.as_ref().is_none_or(|k| !rows.contains(k)) {
            self.anchor = Some(key);
        }
    }

    /// Adds every enabled row that matches the current filter and is loaded.
    pub fn select_all(&mut self, rows: &Rows<'_, impl Sized, K>) {
        rows.with_keys(|rows| self.select_all_keys(rows));
    }

    pub(crate) fn select_all_keys(&mut self, rows: &RowKeys<'_, K>) {
        let keys = (0..rows.len())
            .filter(|&row| rows.is_enabled(row))
            .filter_map(|row| rows.key(row).cloned());
        self.extend(keys, false);
    }

    /// Drops keys that were deleted from a local source. Filtered out keys stay.
    /// Do not call it for a remote source, or for a widget that keeps missing
    /// keys.
    pub fn prune(&self, rows: &Rows<'_, impl Sized, K>) {
        rows.with_keys(|rows| self.prune_keys(rows));
    }

    pub(crate) fn prune_keys(&self, rows: &RowKeys<'_, K>) {
        self.retain(|k| rows.contains(k));
    }

    /// Drops the keys `keep` rejects, writing only when there are any.
    pub fn retain(&self, keep: impl Fn(&K) -> bool) {
        match &self.selection {
            Selection::Single(value) => {
                if value.with(|v| v.as_ref().is_some_and(|k| !keep(k))) {
                    value.set(None);
                }
            }
            Selection::Several(keys) => keys.retain(&keep),
        }
    }
}
