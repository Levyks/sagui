//! Which keys are chosen. The application owns the value; this writes to it.
use super::{AnyKey, Names, RowKeys};
use sagui_core::{
    map::Set,
    reactive::{Bind, Binding, signal},
};
use std::{collections::HashSet, hash::Hash};

/// What `selected_many` of [`list`](crate::list()), [`table`](crate::table()) and
/// [`tree`](crate::tree()) can be bound to: a `Vec`, which keeps the keys in the
/// order they were chosen, or a `HashSet`.
pub trait SelectedKeys<K: 'static>: sealed::Keys<K> {}
impl<K: 'static> SelectedKeys<K> for Vec<K> {}
impl<K: 'static> SelectedKeys<K> for HashSet<K> {}

pub(crate) mod sealed {
    use super::{Binding, Hash, HashSet, Many, Names, Several};
    pub trait Keys<K: 'static>: Sized + 'static {
        fn several(value: Binding<Self>, names: &Names<K>) -> Box<dyn Several>
        where
            K: Clone + Eq + Hash;
        /// For the tree, which keeps its keys as they are.
        fn many(value: Binding<Self>) -> Box<dyn Many<K>>
        where
            K: Clone + Eq + Hash;
    }
    impl<K: 'static> Keys<K> for Vec<K> {
        fn several(value: Binding<Self>, names: &Names<K>) -> Box<dyn Several>
        where
            K: Clone + Eq + Hash,
        {
            super::several(value, names)
        }
        fn many(value: Binding<Self>) -> Box<dyn Many<K>>
        where
            K: Clone + Eq + Hash,
        {
            Box::new(value)
        }
    }
    impl<K: 'static> Keys<K> for HashSet<K> {
        fn several(value: Binding<Self>, names: &Names<K>) -> Box<dyn Several>
        where
            K: Clone + Eq + Hash,
        {
            super::several(value, names)
        }
        fn many(value: Binding<Self>) -> Box<dyn Many<K>>
        where
            K: Clone + Eq + Hash,
        {
            Box::new(value)
        }
    }
}

/// What the kinds of collections do in their own way.
pub trait Collection<K: 'static>: Clone + 'static {
    /// Whether it keeps the order the keys were chosen in.
    const ORDERED: bool;
    fn len(&self) -> usize;
    fn has(&self, key: &K) -> bool;
    fn iter(&self) -> impl Iterator<Item = &K>;
    /// Adds a key that is not there yet.
    fn add(&mut self, key: K);
    /// Returns whether it was there.
    fn take(&mut self, key: &K) -> bool;
    fn clear(&mut self);
    fn keep(&mut self, keep: impl FnMut(&K) -> bool);
}

impl<K: Clone + Eq + 'static> Collection<K> for Vec<K> {
    const ORDERED: bool = true;
    fn len(&self) -> usize {
        self.len()
    }
    fn has(&self, key: &K) -> bool {
        self.contains(key)
    }
    fn iter(&self) -> impl Iterator<Item = &K> {
        <[K]>::iter(self)
    }
    fn add(&mut self, key: K) {
        self.push(key);
    }
    fn take(&mut self, key: &K) -> bool {
        let at = self.as_slice().iter().position(|k| k == key);
        at.map(|at| self.remove(at)).is_some()
    }
    fn clear(&mut self) {
        self.clear();
    }
    fn keep(&mut self, keep: impl FnMut(&K) -> bool) {
        self.retain(keep);
    }
}

impl<K: Clone + Eq + Hash + 'static> Collection<K> for HashSet<K> {
    const ORDERED: bool = false;
    fn len(&self) -> usize {
        self.len()
    }
    fn has(&self, key: &K) -> bool {
        self.contains(key)
    }
    fn iter(&self) -> impl Iterator<Item = &K> {
        self.iter()
    }
    fn add(&mut self, key: K) {
        self.insert(key);
    }
    fn take(&mut self, key: &K) -> bool {
        self.remove(key)
    }
    fn clear(&mut self) {
        self.clear();
    }
    fn keep(&mut self, keep: impl FnMut(&K) -> bool) {
        self.retain(keep);
    }
}

/// A collection of chosen keys, whichever kind it is, for the tree.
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

impl<K: Clone + Eq + Hash + 'static, C: Collection<K>> Many<K> for Binding<C> {
    fn touch(&self) {
        self.with(|_| {});
    }
    fn contains(&self, key: &K) -> bool {
        self.with(|keys| keys.has(key))
    }
    fn retain(&self, keep: &dyn Fn(&K) -> bool) {
        if self.with(|keys| keys.iter().any(|k| !keep(k))) {
            self.update(|keys| keys.keep(keep));
        }
    }
    fn choose(&self, key: &K, toggle: bool, range: Option<&mut dyn Iterator<Item = K>>) {
        self.update(|keys| {
            if !toggle {
                keys.clear();
            }
            if let Some(range) = range {
                let mut have: Set<K> = keys.iter().cloned().collect();
                for key in range {
                    if have.insert(key.clone()) {
                        keys.add(key);
                    }
                }
            } else if !keys.take(key) {
                keys.add(key.clone());
            }
        });
    }
}

/// A change to a collection. One method takes them all, as writing a signal is
/// compiled again for each place that does.
pub enum Change<'a> {
    Clear,
    Only(AnyKey),
    /// Removes the key, or adds it if there is room.
    Toggle(AnyKey, bool),
    /// Adds keys up to a number, after dropping what was there if asked to.
    Add(&'a [AnyKey], bool, usize),
    /// Drops the keys it rejects.
    Keep(&'a dyn Fn(AnyKey) -> bool),
}

/// What a multiple [`Selector`] does to its collection. An object for each
/// kind, so that an application links only the kind it binds, if any.
pub trait Several {
    fn len(&self) -> usize;
    fn contains(&self, key: AnyKey) -> bool;
    fn keys(&self) -> Vec<AnyKey>;
    /// Whether they are in the order they were chosen in.
    fn ordered(&self) -> bool;
    /// Whether it has only such keys.
    fn all(&self, f: &dyn Fn(AnyKey) -> bool) -> bool;
    fn change(&self, change: Change<'_>);
}

struct Bound<C: 'static, K> {
    value: Binding<C>,
    names: Names<K>,
}

pub(crate) fn several<K: Clone + Eq + Hash + 'static, C: Collection<K>>(
    value: Binding<C>,
    names: &Names<K>,
) -> Box<dyn Several> {
    Box::new(Bound {
        value,
        names: names.clone(),
    })
}

/// For a table with check boxes that nothing is bound to.
pub(crate) fn unbound() -> Box<dyn Several> {
    several::<AnyKey, _>(signal(HashSet::new()).bind(), &Names::new())
}

impl<K: Clone + Eq + Hash + 'static, C: Collection<K>> Several for Bound<C, K> {
    fn len(&self) -> usize {
        self.value.with(C::len)
    }
    fn contains(&self, key: AnyKey) -> bool {
        // Read first, so that it is tracked for any key.
        self.value
            .with(|keys| self.names.read(key, |key| keys.has(key)))
            .unwrap_or(false)
    }
    fn keys(&self) -> Vec<AnyKey> {
        let find = |key: &K| self.names.find(key);
        self.value.with(|keys| keys.iter().map(find).collect())
    }
    fn ordered(&self) -> bool {
        C::ORDERED
    }
    fn all(&self, f: &dyn Fn(AnyKey) -> bool) -> bool {
        self.value
            .with(|keys| keys.iter().all(|key| f(self.names.find(key))))
    }
    fn change(&self, change: Change<'_>) {
        let names = &self.names;
        // Not inside the update: it looks through the whole of a list.
        let mut have: Set<AnyKey> = match change {
            Change::Add(_, false, _) if C::ORDERED => self.keys().into_iter().collect(),
            _ => Set::default(),
        };
        self.value.update(|keys| match change {
            Change::Clear => keys.clear(),
            Change::Only(key) => {
                keys.clear();
                names.get(key).into_iter().for_each(|key| keys.add(key));
            }
            Change::Toggle(key, room) => {
                let Some(key) = names.get(key) else { return };
                if !keys.take(&key) && room {
                    keys.add(key);
                }
            }
            Change::Add(new, clear, max) => {
                if clear {
                    keys.clear();
                }
                for key in new {
                    if keys.len() < max && (!C::ORDERED || have.insert(*key)) {
                        names.get(*key).into_iter().for_each(|key| keys.add(key));
                    }
                }
            }
            Change::Keep(keep) => keys.keep(|key| keep(names.find(key))),
        });
    }
}

/// One key of the application, as the widgets see it.
pub(crate) fn single<K: Clone + Eq + Hash + 'static>(
    value: Binding<Option<K>>,
    names: &Names<K>,
) -> Binding<Option<AnyKey>> {
    let (read, names) = (value.clone(), names.clone());
    let known = names.clone();
    Binding::new(
        move || read.with(|key| key.as_ref().map(|key| known.find(key))),
        move |key| value.set(key.and_then(|key| names.get(key))),
    )
}

/// The model a selection writes to.
pub(crate) enum Selection {
    Single(Binding<Option<AnyKey>>),
    /// Several keys, see [`Several`].
    Several(Box<dyn Several>),
}

/// Short spellings for the tests, which name the kind of collection.
#[cfg(test)]
#[allow(non_snake_case)]
impl Selection {
    pub(crate) fn Ordered(value: Binding<Vec<u32>>) -> Self {
        Self::Several(several(value, &Names::new()))
    }
    pub(crate) fn Set(value: Binding<HashSet<u32>>) -> Self {
        Self::Several(several(value, &Names::new()))
    }
}

/// A selection and the row a Shift range starts from.
pub(crate) struct Selector {
    pub selection: Selection,
    anchor: Option<AnyKey>,
    /// Most keys a multiple selection takes.
    pub max: usize,
}

impl Selector {
    pub fn new(selection: Selection) -> Self {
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
    pub fn contains(&self, key: AnyKey) -> bool {
        match &self.selection {
            Selection::Single(value) => value.get() == Some(key),
            Selection::Several(keys) => keys.contains(key),
        }
    }

    pub fn len(&self) -> usize {
        match &self.selection {
            Selection::Single(value) => usize::from(value.get().is_some()),
            Selection::Several(keys) => keys.len(),
        }
    }

    /// Selects only this key.
    pub fn set_only(&mut self, key: AnyKey) {
        match &self.selection {
            Selection::Single(value) => {
                if value.get() != Some(key) {
                    value.set(Some(key));
                }
            }
            Selection::Several(keys) => keys.change(Change::Only(key)),
        }
    }

    /// Adds or removes a key. A single selection just takes it.
    pub fn toggle(&mut self, key: AnyKey) {
        let room = self.len() < self.max;
        match &self.selection {
            Selection::Single(_) => self.set_only(key),
            Selection::Several(keys) => keys.change(Change::Toggle(key, room)),
        }
    }

    pub fn clear(&mut self) {
        self.anchor = None;
        match &self.selection {
            Selection::Single(value) => value.set(None),
            Selection::Several(keys) => keys.change(Change::Clear),
        }
    }

    /// Adds keys, after `clear` dropping what was there.
    fn add(&mut self, keys: &[AnyKey], clear: bool) {
        if let Selection::Several(chosen) = &self.selection {
            chosen.change(Change::Add(keys, clear, self.max));
        }
    }

    /// A click or key press on a row. With several allowed, `toggle` (Ctrl)
    /// flips one row and `range` (Shift) takes everything from the anchor in
    /// screen order, keeping the rest when both are held. Rows that are
    /// disabled or not loaded are never taken.
    pub(crate) fn choose_key(&mut self, rows: &RowKeys<'_>, row: usize, toggle: bool, range: bool) {
        let Some(own) = rows.enabled_key(row) else {
            return;
        };
        let key = rows.shared(own);
        let from = self.anchor.and_then(|k| rows.position(k));
        match from.filter(|_| range && self.is_multiple()) {
            Some(from) => self.add(&rows.enabled(from.min(row)..from.max(row) + 1), !toggle),
            None if toggle => self.toggle(key),
            None => self.set_only(key),
        }
        // An anchor whose row is gone, not merely filtered out, is replaced.
        if !range || self.anchor.is_none_or(|k| !rows.contains(k)) {
            self.anchor = Some(own);
        }
    }

    /// Adds every enabled row that matches the current filter and is loaded.
    pub(crate) fn select_all_keys(&mut self, rows: &RowKeys<'_>) {
        self.add(&rows.enabled(0..rows.len()), false);
    }

    /// Drops keys that were deleted from a local source. Filtered out keys stay.
    /// Do not call it for a remote source, or for a widget that keeps missing
    /// keys. Writes only when there are any.
    pub(crate) fn prune_keys(&self, rows: &RowKeys<'_>) {
        let keep = |key| rows.contains(key);
        match &self.selection {
            Selection::Single(value) => {
                if value.get().is_some_and(|key| !keep(key)) {
                    value.set(None);
                }
            }
            Selection::Several(keys) => {
                if !keys.all(&keep) {
                    keys.change(Change::Keep(&keep));
                }
            }
        }
    }
}
