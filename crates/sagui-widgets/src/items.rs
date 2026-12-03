//! Shared generic items source & selection primitives (equivalent to MewUI's `ItemsView<T>`,
//! `ItemsSelectionMode`, and `ScrollableItemsBase`).

use rustc_hash::FxHashSet;
use sagui_core::reactive::RwSignal;

/// Selection mode shared by `ListBox`, `GridView`, `TreeView`, and `ItemsControl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ItemsSelectionMode {
    #[default]
    Single,
    Multiple,
    Extended,
    None,
}

/// Shared multi-selection helper that tracks a primary selected index plus an optional multi-select set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionSet {
    pub primary: Option<usize>,
    pub selected: FxHashSet<usize>,
}

impl SelectionSet {
    pub fn single(index: usize) -> Self {
        let mut selected = FxHashSet::default();
        selected.insert(index);
        Self {
            primary: Some(index),
            selected,
        }
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.contains(&index) || self.primary == Some(index)
    }

    pub fn select_only(&mut self, index: usize) {
        self.selected.clear();
        self.selected.insert(index);
        self.primary = Some(index);
    }

    pub fn toggle(&mut self, index: usize) {
        if self.selected.contains(&index) {
            self.selected.remove(&index);
            if self.primary == Some(index) {
                self.primary = self.selected.iter().next().copied();
            }
        } else {
            self.selected.insert(index);
            self.primary = Some(index);
        }
    }

    pub fn select_range(&mut self, from: usize, to: usize) {
        let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
        self.selected.clear();
        for idx in lo..=hi {
            self.selected.insert(idx);
        }
        self.primary = Some(to);
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.primary = None;
    }

    pub fn len(&self) -> usize {
        self.selected.len()
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }
}

/// Generic reactive items view backed by `RwSignal<Vec<T>>` with zero-copy read access (no full
/// `Vec` cloning on every reactive tick).
pub struct ItemsView<T: 'static> {
    source: RwSignal<Vec<T>>,
}

impl<T: 'static> Clone for ItemsView<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for ItemsView<T> {}

impl<T: 'static> ItemsView<T> {
    pub fn new(source: RwSignal<Vec<T>>) -> Self {
        Self { source }
    }

    pub fn signal(self) -> RwSignal<Vec<T>> {
        self.source
    }

    pub fn len(self) -> usize {
        self.source.with(Vec::len)
    }

    pub fn is_empty(self) -> bool {
        self.source.with(Vec::is_empty)
    }

    pub fn with_item<R>(self, index: usize, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.source.with(|v| v.get(index).map(f))
    }

    pub fn with_slice<R>(self, f: impl FnOnce(&[T]) -> R) -> R {
        self.source.with(|v| f(v.as_slice()))
    }
}
