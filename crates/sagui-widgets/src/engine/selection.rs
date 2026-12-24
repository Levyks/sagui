//! Which keys are chosen. The application owns the value; this writes to it.
use super::{RowKeys, Rows};
use sagui_core::reactive::Binding;
use std::{collections::HashSet, hash::Hash};

/// What `selected_many` of [`list`](crate::list), [`table`](crate::table) and
/// [`tree`](crate::tree) can be bound to: a `Vec`, which keeps the keys in the
/// order they were chosen, or a `HashSet`.
pub trait SelectedKeys<K: 'static>: sealed::Keys<K> {}
impl<K: 'static> SelectedKeys<K> for Vec<K> {}
impl<K: 'static> SelectedKeys<K> for HashSet<K> {}

pub(crate) mod sealed {
    use super::{Binding, Hash, HashSet, Many, Selection};
    pub trait Keys<K: 'static>: Sized + 'static {
        fn selection(value: Binding<Self>) -> Selection<K>;
        /// For the tree, which links only the kind of collection in use.
        fn many(value: Binding<Self>) -> Box<dyn Many<K>>
        where
            K: Clone + Eq + Hash;
    }
    impl<K: 'static> Keys<K> for Vec<K> {
        fn selection(value: Binding<Self>) -> Selection<K> {
            Selection::Ordered(value)
        }
        fn many(value: Binding<Self>) -> Box<dyn Many<K>>
        where
            K: Clone + Eq + Hash,
        {
            Box::new(value)
        }
    }
    impl<K: 'static> Keys<K> for HashSet<K> {
        fn selection(value: Binding<Self>) -> Selection<K> {
            Selection::Set(value)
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

/// The model a selection writes to.
pub enum Selection<K: 'static> {
    Single(Binding<Option<K>>),
    /// Several, in the order they were chosen.
    Ordered(Binding<Vec<K>>),
    Set(Binding<HashSet<K>>),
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
            Selection::Ordered(value) => value.with(|v| v.contains(key)),
            Selection::Set(value) => value.with(|v| v.contains(key)),
        }
    }

    pub fn len(&self) -> usize {
        match &self.selection {
            Selection::Single(value) => value.with(|v| usize::from(v.is_some())),
            Selection::Ordered(value) => value.with(Vec::len),
            Selection::Set(value) => value.with(HashSet::len),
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
            Selection::Ordered(value) => value.set(vec![key]),
            Selection::Set(value) => value.set(HashSet::from([key])),
        }
    }

    /// Adds or removes a key. A single selection just takes it.
    pub fn toggle(&mut self, key: K) {
        let room = self.len() < self.max;
        match &self.selection {
            Selection::Single(_) => self.set_only(key),
            Selection::Ordered(value) => value.update(|v| {
                if let Some(at) = v.iter().position(|k| *k == key) {
                    v.remove(at);
                } else if room {
                    v.push(key);
                }
            }),
            Selection::Set(value) => value.update(|v| {
                if !v.remove(&key) && room {
                    v.insert(key);
                }
            }),
        }
    }

    pub fn clear(&mut self) {
        self.anchor = None;
        match &self.selection {
            Selection::Single(value) => value.set(None),
            Selection::Ordered(value) => value.set(Vec::new()),
            Selection::Set(value) => value.set(HashSet::new()),
        }
    }

    /// Adds keys, after `clear` dropping what was there.
    pub(crate) fn extend(&mut self, keys: impl Iterator<Item = K>, clear: bool) {
        let max = self.max;
        match &self.selection {
            Selection::Single(_) => {}
            Selection::Ordered(value) => value.update(|v| {
                if clear {
                    v.clear();
                }
                let mut have: HashSet<K> = v.iter().cloned().collect();
                for key in keys {
                    if v.len() < max && have.insert(key.clone()) {
                        v.push(key);
                    }
                }
            }),
            Selection::Set(value) => value.update(|v| {
                if clear {
                    v.clear();
                }
                for key in keys {
                    if v.len() < max {
                        v.insert(key);
                    }
                }
            }),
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

    fn choose_key(&mut self, rows: &RowKeys<'_, K>, row: usize, toggle: bool, range: bool) {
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
        if !range || self.anchor.is_none() {
            self.anchor = Some(key);
        }
    }

    /// Adds every enabled row that matches the current filter and is loaded.
    pub fn select_all(&mut self, rows: &Rows<'_, impl Sized, K>) {
        rows.with_keys(|rows| {
            let keys = (0..rows.len())
                .filter(|&row| rows.is_enabled(row))
                .filter_map(|row| rows.key(row).cloned());
            self.extend(keys, false);
        });
    }

    /// Drops keys that were deleted from a local source. Filtered out keys stay.
    /// Do not call it for a remote source, or for a widget that keeps missing
    /// keys.
    pub fn prune(&self, rows: &Rows<'_, impl Sized, K>) {
        rows.with_keys(|rows| self.retain(|k| rows.contains(k)));
    }

    /// Drops the keys `keep` rejects, writing only when there are any.
    pub fn retain(&self, keep: impl Fn(&K) -> bool) {
        match &self.selection {
            Selection::Single(value) => {
                if value.with(|v| v.as_ref().is_some_and(|k| !keep(k))) {
                    value.set(None);
                }
            }
            Selection::Ordered(value) => {
                if value.with(|v| v.iter().any(|k| !keep(k))) {
                    value.update(|v| v.retain(|k| keep(k)));
                }
            }
            Selection::Set(value) => {
                if value.with(|v| v.iter().any(|k| !keep(k))) {
                    value.update(|v| v.retain(|k| keep(k)));
                }
            }
        }
    }
}
