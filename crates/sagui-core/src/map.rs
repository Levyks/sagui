//! A map and a set for the insides of sagui.
//!
//! The entries are in a list, in the order they came until one is removed, beside a
//! table of their places. The table knows nothing of keys and values, so its code is in
//! a program once and not once for each kind of map.

use std::{
    borrow::Borrow,
    fmt,
    hash::{Hash, Hasher},
};

const FREE: u32 = u32::MAX;

/// Where the entry with a hash is in the list.
#[derive(Clone, Copy)]
struct Place {
    hash: u32,
    at: u32,
}

/// Open addressing with linear probing. The length is zero or a power of two, and at
/// least a quarter is free.
#[derive(Clone, Default)]
struct Places(Vec<Place>);

impl Places {
    /// The place whose hash is `hash` and whose entry `is` the one meant.
    #[inline(never)]
    fn find(&self, hash: u32, is: &mut dyn FnMut(usize) -> bool) -> Option<usize> {
        let mask = self.0.len().wrapping_sub(1);
        let mut i = hash as usize & mask;
        loop {
            let place = self.0.get(i)?;
            if place.at == FREE {
                return None;
            }
            if place.hash == hash && is(place.at as usize) {
                return Some(i);
            }
            i = (i + 1) & mask;
        }
    }

    fn put(&mut self, place: Place) {
        let mask = self.0.len() - 1;
        let mut i = place.hash as usize & mask;
        while self.0[i].at != FREE {
            i = (i + 1) & mask;
        }
        self.0[i] = place;
    }

    /// Makes room for `count` entries.
    #[inline(never)]
    fn reserve(&mut self, count: usize) {
        if count * 4 <= self.0.len() * 3 {
            return;
        }
        assert!(count < FREE as usize, "too many entries");
        let free = Place { hash: 0, at: FREE };
        let size = (count * 4 / 3 + 1).next_power_of_two().max(8);
        for place in std::mem::replace(&mut self.0, vec![free; size]) {
            if place.at != FREE {
                self.put(place);
            }
        }
    }

    /// Adds the entry `at`, which is the last one of the list.
    #[inline(never)]
    fn add(&mut self, hash: u32, at: usize) {
        self.reserve(at + 1);
        self.put(Place {
            hash,
            at: at as u32,
        });
    }

    /// The place of the entry `at`.
    fn of(&self, hash: u32, at: usize) -> usize {
        let place = self.find(hash, &mut |other| other == at);
        place.expect("every entry has a place")
    }

    /// The entry `from` is now at `to`.
    #[inline(never)]
    fn rename(&mut self, hash: u32, from: usize, to: usize) {
        let place = self.of(hash, from);
        self.0[place].at = to as u32;
    }

    /// Forgets the entry `at`, and closes the gap for those that were put after it.
    #[inline(never)]
    fn free(&mut self, hash: u32, at: usize) {
        let mut hole = self.of(hash, at);
        let mask = self.0.len() - 1;
        let mut i = hole;
        loop {
            i = (i + 1) & mask;
            let place = self.0[i];
            if place.at == FREE {
                break;
            }
            let wanted = place.hash as usize & mask;
            if i.wrapping_sub(wanted) & mask >= i.wrapping_sub(hole) & mask {
                self.0[hole] = place;
                hole = i;
            }
        }
        self.0[hole].at = FREE;
    }

    #[inline(never)]
    fn clear(&mut self) {
        for place in &mut self.0 {
            place.at = FREE;
        }
    }
}

#[inline]
fn hash_of<Q: Hash + ?Sized>(key: &Q) -> u32 {
    let mut hasher = rustc_hash::FxHasher::default();
    key.hash(&mut hasher);
    let hash = hasher.finish();
    (hash ^ (hash >> 32)) as u32
}

#[derive(Clone)]
pub struct Map<K, V> {
    entries: Vec<(K, V)>,
    places: Places,
}

impl<K, V> Default for Map<K, V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            places: Places::default(),
        }
    }
}

impl<K, V> Map<K, V> {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.places.clear();
        self.entries.clear();
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&K, &V)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    pub fn iter_mut(&mut self) -> impl ExactSizeIterator<Item = (&K, &mut V)> {
        self.entries.iter_mut().map(|(k, v)| (&*k, v))
    }

    pub fn keys(&self) -> impl ExactSizeIterator<Item = &K> {
        self.entries.iter().map(|(k, _)| k)
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = &V> {
        self.entries.iter().map(|(_, v)| v)
    }

    pub fn values_mut(&mut self) -> impl ExactSizeIterator<Item = &mut V> {
        self.entries.iter_mut().map(|(_, v)| v)
    }
}

impl<K: Hash + Eq, V> Map<K, V> {
    pub fn with_capacity(count: usize) -> Self {
        let mut map = Self::default();
        map.reserve(count);
        map
    }

    pub fn reserve(&mut self, more: usize) {
        self.entries.reserve(more);
        self.places.reserve(self.entries.len() + more);
    }

    fn at<Q: Hash + Eq + ?Sized>(&self, key: &Q, hash: u32) -> Option<usize>
    where
        K: Borrow<Q>,
    {
        self.places
            .find(hash, &mut |at| self.entries[at].0.borrow() == key)
            .map(|place| self.places.0[place].at as usize)
    }

    pub fn get<Q: Hash + Eq + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.at(key, hash_of(key)).map(|at| &self.entries[at].1)
    }

    pub fn get_mut<Q: Hash + Eq + ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        self.at(key, hash_of(key)).map(|at| &mut self.entries[at].1)
    }

    pub fn contains_key<Q: Hash + Eq + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.at(key, hash_of(key)).is_some()
    }

    /// Adds a key that is not in it, with its hash.
    fn push(&mut self, key: K, value: V, hash: u32) {
        self.places.add(hash, self.entries.len());
        self.entries.push((key, value));
    }

    /// Sets the value of `key` and returns the one it had.
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let hash = hash_of(&key);
        if let Some(at) = self.at(&key, hash) {
            return Some(std::mem::replace(&mut self.entries[at].1, value));
        }
        self.push(key, value, hash);
        None
    }

    /// The value of `key`, which is `make` first if there is none.
    pub fn or_insert_with(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        let hash = hash_of(&key);
        let at = self.at(&key, hash).unwrap_or_else(|| {
            self.push(key, make(), hash);
            self.entries.len() - 1
        });
        &mut self.entries[at].1
    }

    pub fn or_default(&mut self, key: K) -> &mut V
    where
        V: Default,
    {
        self.or_insert_with(key, V::default)
    }

    /// Takes `key` out. The last entry of the list takes its position.
    pub fn remove<Q: Hash + Eq + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let hash = hash_of(key);
        let at = self.at(key, hash)?;
        self.places.free(hash, at);
        let last = self.entries.len() - 1;
        if at != last {
            self.places.rename(hash_of(&self.entries[last].0), last, at);
        }
        Some(self.entries.swap_remove(at).1)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K, &mut V) -> bool) {
        let count = self.entries.len();
        self.entries.retain_mut(|(k, v)| keep(k, v));
        if self.entries.len() != count {
            self.places.clear();
            for (at, (key, _)) in self.entries.iter().enumerate() {
                self.places.add(hash_of(key), at);
            }
        }
    }
}

impl<K, V> IntoIterator for Map<K, V> {
    type Item = (K, V);
    type IntoIter = std::vec::IntoIter<(K, V)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<'a, K, V> IntoIterator for &'a Map<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = std::iter::Map<std::slice::Iter<'a, (K, V)>, fn(&'a (K, V)) -> (&'a K, &'a V)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter().map(|(k, v)| (k, v))
    }
}

impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for Map<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self).finish()
    }
}

impl<K: Hash + Eq, V: PartialEq> PartialEq for Map<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().all(|(k, v)| other.get(k) == Some(v))
    }
}

impl<K: Hash + Eq, V: Eq> Eq for Map<K, V> {}

impl<K: Hash + Eq, V> Extend<(K, V)> for Map<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, items: I) {
        for (key, value) in items {
            self.insert(key, value);
        }
    }
}

impl<K: Hash + Eq, V> FromIterator<(K, V)> for Map<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(items: I) -> Self {
        let mut map = Self::default();
        map.extend(items);
        map
    }
}

#[derive(Clone)]
pub struct Set<K>(Map<K, ()>);

impl<K> Default for Set<K> {
    fn default() -> Self {
        Self(Map::default())
    }
}

impl<K> Set<K> {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &K> {
        self.0.keys()
    }
}

impl<K: Hash + Eq> Set<K> {
    pub fn contains<Q: Hash + Eq + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.0.contains_key(key)
    }

    /// Whether `key` is new.
    pub fn insert(&mut self, key: K) -> bool {
        self.0.insert(key, ()).is_none()
    }

    /// Whether `key` was in it.
    pub fn remove<Q: Hash + Eq + ?Sized>(&mut self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.0.remove(key).is_some()
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.0.retain(|key, _| keep(key));
    }
}

impl<K> IntoIterator for Set<K> {
    type Item = K;
    type IntoIter = std::iter::Map<std::vec::IntoIter<(K, ())>, fn((K, ())) -> K>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter().map(|(key, ())| key)
    }
}

impl<'a, K> IntoIterator for &'a Set<K> {
    type Item = &'a K;
    type IntoIter = std::iter::Map<std::slice::Iter<'a, (K, ())>, fn(&'a (K, ())) -> &'a K>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.entries.iter().map(|(key, ())| key)
    }
}

impl<K: fmt::Debug> fmt::Debug for Set<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self).finish()
    }
}

impl<K: Hash + Eq> PartialEq for Set<K> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<K: Hash + Eq> Extend<K> for Set<K> {
    fn extend<I: IntoIterator<Item = K>>(&mut self, keys: I) {
        for key in keys {
            self.insert(key);
        }
    }
}

impl<K: Hash + Eq> FromIterator<K> for Set<K> {
    fn from_iter<I: IntoIterator<Item = K>>(keys: I) -> Self {
        let mut set = Self::default();
        set.extend(keys);
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A key of which many have the same hash.
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct Same(u32);
    impl Hash for Same {
        fn hash<H: Hasher>(&self, state: &mut H) {
            (self.0 % 5).hash(state);
        }
    }

    fn against_std<K: Hash + Eq + Clone + std::fmt::Debug>(key: impl Fn(u32) -> K, kinds: u32) {
        let mut seed = 7_u32;
        let mut next = move |below: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % below
        };
        let (mut ours, mut theirs) = (Map::default(), HashMap::<u32, u32>::new());
        for step in 0..60_000 {
            let n = next(kinds);
            // Grows for a while, then shrinks.
            if next(10) < if step / 5_000 % 2 == 0 { 7 } else { 3 } {
                assert_eq!(ours.insert(key(n), step), theirs.insert(n, step));
            } else {
                assert_eq!(ours.remove(&key(n)), theirs.remove(&n));
            }
            let n = next(kinds);
            assert_eq!(ours.get(&key(n)), theirs.get(&n));
            assert_eq!(ours.len(), theirs.len());
            match next(9_000) {
                0 => {
                    ours.clear();
                    theirs.clear();
                }
                1..4 => {
                    ours.retain(|_, v| *v % 3 != 0);
                    theirs.retain(|_, v| *v % 3 != 0);
                }
                4..8 => {
                    for n in 0..kinds {
                        assert_eq!(ours.get(&key(n)), theirs.get(&n));
                    }
                    ours = ours.clone();
                }
                _ => {}
            }
        }
    }

    #[test]
    fn a_map_answers_as_that_of_std() {
        against_std(|n| n, 3_000);
        against_std(|n| u64::from(n) << 40, 3_000);
        against_std(|n| n.to_string(), 300);
        against_std(Same, 40);
        against_std(|n| n, 4);
    }

    #[test]
    fn an_empty_map_has_nothing_to_find_or_remove() {
        let mut map = Map::<String, u32>::default();
        assert!(map.get("a").is_none() && map.remove("a").is_none());
        *map.or_default("a".into()) += 2;
        *map.or_default("a".into()) += 2;
        assert_eq!(map.remove("a"), Some(4));
        assert!(map.is_empty() && !map.contains_key("a"));
    }
}
