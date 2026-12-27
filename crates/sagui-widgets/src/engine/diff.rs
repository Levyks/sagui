//! Keys by position, and what changed between two revisions of them.
use super::{AnyKey, key::Repeats};

/// What happened to the rows since the widget last asked. A widget drops the
/// views of `removed` keys and refreshes the others in place.
#[derive(Default)]
pub(crate) struct Changed {
    pub inserted: Vec<AnyKey>,
    pub removed: Vec<AnyKey>,
    /// Some surviving row may be at another position.
    pub moved: bool,
    /// Surviving items may have new content. Items have no `PartialEq`, so any
    /// write to the source counts.
    pub updated: bool,
}

/// Keys by slot. A slot is a source index, and is empty while a remote row is
/// not loaded.
#[derive(Default)]
pub(crate) struct Keys {
    pub slots: Vec<Option<AnyKey>>,
    pub by_key: sagui_core::map::Map<AnyKey, u32>,
}

/// Where a delivered page goes.
pub(crate) struct Page {
    /// The first answer to a new query replaces every row.
    pub reset: bool,
    pub offset: usize,
    pub len: usize,
    pub total: Option<usize>,
    pub more: bool,
    /// Pages land at their offset. Otherwise the list only grows.
    pub sparse: bool,
}

impl Keys {
    /// Takes the keys of a local model. Call only when one of them changed: the
    /// caller scans for that itself, so the usual answer, no, costs one call
    /// per row and hashes nothing.
    ///
    /// They come in one go, as this is compiled for keys and not for items: a
    /// closure would be a second call for each row.
    ///
    /// Returns the first two rows with the same key, if there are any.
    pub fn assign(
        &mut self,
        mut slots: Vec<Option<AnyKey>>,
        repeats: &Repeats,
        changed: &mut Changed,
    ) -> Option<(usize, usize)> {
        let mut by_key = sagui_core::map::Map::with_capacity(slots.len());
        let (mut again, mut first) = (Vec::new(), None);
        for (index, key) in slots.iter().flatten().enumerate() {
            if let Some(other) = by_key.insert(*key, index as u32) {
                // The first row keeps the key.
                by_key.insert(*key, other);
                again.push(index);
                first = first.or(Some((other as usize, index)));
            }
        }
        if !again.is_empty() || !repeats.is_empty() {
            repeats.name(&again, &mut slots, &mut by_key);
        }
        let old = std::mem::replace(self, Self { slots, by_key });
        // Nothing is mounted for the first fill, so it lists nothing.
        if !old.by_key.is_empty() {
            self.note_changes(old, changed);
        }
        changed.moved = true;
        first
    }

    /// [`place`](Self::place), after forgetting every key where the page is the first
    /// of an answer.
    pub fn replace(
        &mut self,
        page: &Page,
        key: &dyn Fn(usize) -> AnyKey,
        changed: &mut Changed,
    ) -> Vec<Option<u32>> {
        let old = page.reset.then(|| std::mem::take(self));
        let slots = self.place(page, key, changed);
        if let Some(old) = old.filter(|old| !old.by_key.is_empty()) {
            changed.moved = true;
            changed.updated = true;
            self.note_changes(old, changed);
        }
        slots
    }

    /// Places the keys of a page that starts at `offset`, and returns the slot
    /// of each of its items. `None` for one that falls past a known total.
    pub fn place(
        &mut self,
        page: &Page,
        key: &dyn Fn(usize) -> AnyKey,
        changed: &mut Changed,
    ) -> Vec<Option<u32>> {
        let &Page {
            reset,
            offset,
            len,
            total,
            more,
            sparse,
        } = page;
        if let Some(total) = total {
            self.resize(total, changed);
        } else if sparse && !more {
            self.resize(offset + len, changed);
        }
        let mut placed = Vec::with_capacity(len);
        for i in 0..len {
            let key = key(i);
            if let Some(&slot) = self.by_key.get(&key) {
                // A repeated key updates the row it already has.
                changed.updated = true;
                placed.push(Some(slot));
                continue;
            }
            let slot = if sparse { offset + i } else { self.slots.len() };
            if slot >= self.slots.len() {
                if total.is_some() {
                    placed.push(None);
                    continue;
                }
                self.resize(slot + 1, changed);
            }
            if let Some(gone) = self.slots[slot].take() {
                self.by_key.remove(&gone);
                changed.removed.push(gone);
            }
            self.by_key.insert(key, slot as u32);
            if !reset {
                changed.inserted.push(key);
            }
            self.slots[slot] = Some(key);
            placed.push(Some(slot as u32));
        }
        placed
    }

    fn resize(&mut self, len: usize, changed: &mut Changed) {
        for gone in self.slots.iter_mut().skip(len).filter_map(Option::take) {
            self.by_key.remove(&gone);
            changed.removed.push(gone);
        }
        self.slots.resize_with(len, || None);
    }

    /// Records the keys that are new and gone compared with `old`.
    pub fn note_changes(&self, old: Self, changed: &mut Changed) {
        for key in self.slots.iter().flatten() {
            if !old.by_key.contains_key(key) {
                changed.inserted.push(*key);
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
