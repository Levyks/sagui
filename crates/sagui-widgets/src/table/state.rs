//! What a user can change in a table and an application can save: sort, column
//! widths, order and visibility. And the selection of a remote table.
use crate::engine::Sort;
use sagui_core::reactive::{RwSignal, signal};
use std::{collections::HashSet, hash::Hash};

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Saved {
    pub sort: Vec<Sort>,
    pub widths: Vec<(String, f64)>,
    pub order: Vec<String>,
    /// `None` until a table or the application says which columns are hidden.
    pub hidden: Option<Vec<String>>,
    /// Counts [`TableState::retry`] calls.
    pub retries: u64,
}

/// The layout of a table as the user left it. Create one with
/// [`table_state`] and pass it to `.state(..)`.
///
/// Every getter is tracked, so an `Effect` that reads them saves on change, and
/// the setters restore. Columns are named by their ids. A handle is `Copy` and
/// belongs to the component that created it, like a signal.
///
/// ```
/// use sagui_core::reactive::ReactiveScope;
/// use sagui_widgets::{Sort, table_state};
/// ReactiveScope::new().run(|| {
///     let state = table_state();
///     state.set_sort(vec![Sort::new("total").descending()]);
///     state.set_width("customer", 240.0);
///     state.set_order(vec!["total".into(), "customer".into()]);
///     state.set_hidden(vec!["notes".into()]);
///     assert_eq!(state.width("customer"), Some(240.0));
/// });
/// ```
#[derive(Debug, Clone, Copy)]
pub struct TableState {
    pub(crate) saved: RwSignal<SavedState>,
}

/// Opaque so that the signal can be named in the handle.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct SavedState(pub Saved);

impl std::fmt::Debug for SavedState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SavedState")
    }
}

/// A new [`TableState`]: unsorted, with the widths, order and visibility the
/// columns declare.
pub fn table_state() -> TableState {
    TableState {
        saved: signal(SavedState::default()),
    }
}

impl TableState {
    fn read<R>(self, f: impl FnOnce(&Saved) -> R) -> R {
        self.saved.with(|saved| f(&saved.0))
    }

    fn write(self, f: impl FnOnce(&mut Saved)) {
        let mut next = self.saved.get_untracked();
        f(&mut next.0);
        self.saved.set_if_changed(next);
    }

    /// The sorted columns, the main one first. Empty keeps the source order.
    pub fn sort(self) -> Vec<Sort> {
        self.read(|s| s.sort.clone())
    }

    /// Sorts by these columns, the main one first; empty restores the source's order.
    pub fn set_sort(self, sort: Vec<Sort>) {
        self.write(|s| s.sort = sort);
    }

    /// The width the user or the application gave a column.
    pub fn width(self, column: &str) -> Option<f64> {
        self.read(|s| {
            s.widths
                .iter()
                .find(|(id, _)| id == column)
                .map(|(_, width)| *width)
        })
    }

    /// Every width set, as column id and DIPs.
    pub fn widths(self) -> Vec<(String, f64)> {
        self.read(|s| s.widths.clone())
    }

    /// Sets the width of the column with this id, in DIPs.
    pub fn set_width(self, column: &str, width: f64) {
        self.write(|s| match s.widths.iter_mut().find(|(id, _)| id == column) {
            Some(entry) => entry.1 = width,
            None => s.widths.push((column.to_owned(), width)),
        });
    }

    /// Goes back to the width the column declares.
    pub fn reset_width(self, column: &str) {
        self.write(|s| s.widths.retain(|(id, _)| id != column));
    }

    /// Column ids in the order chosen. Empty means the declared order.
    pub fn order(self) -> Vec<String> {
        self.read(|s| s.order.clone())
    }

    /// Columns not listed stay next to the column declared before them.
    pub fn set_order(self, order: Vec<String>) {
        self.write(|s| s.order = order);
    }

    /// The hidden columns.
    pub fn hidden(self) -> Vec<String> {
        self.read(|s| s.hidden.clone().unwrap_or_default())
    }

    /// Replaces which columns are hidden, also those hidden by
    /// [`Column::hidden`](crate::Column::hidden).
    pub fn set_hidden(self, columns: Vec<String>) {
        self.write(|s| s.hidden = Some(columns));
    }

    /// Asks a remote source again for what failed.
    pub fn retry(self) {
        self.write(|s| s.retries += 1);
    }
}

/// The selection of a table bound with `.selection(..)`.
///
/// A remote source does not have every row, so "all rows" is its own state:
/// everything that matches the query, loaded or not, except some. A local
/// source only ever uses [`Keys`](Self::Keys). Changing the query does not
/// change the selection, so reset it when "all matching" should not carry over.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum TableSelection<K> {
    /// These rows.
    Keys(HashSet<K>),
    /// Every row that matches, except these.
    AllMatching {
        /// The rows left out.
        except: HashSet<K>,
    },
}

impl<K: Eq + Hash> PartialEq for TableSelection<K> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Keys(a), Self::Keys(b)) => a == b,
            (Self::AllMatching { except: a }, Self::AllMatching { except: b }) => a == b,
            _ => false,
        }
    }
}

impl<K: Eq + Hash> Eq for TableSelection<K> {}

impl<K: Eq + Hash> Default for TableSelection<K> {
    fn default() -> Self {
        Self::Keys(HashSet::new())
    }
}

impl<K: Eq + Hash> TableSelection<K> {
    /// Whether the row with this key is selected.
    pub fn contains(&self, key: &K) -> bool {
        match self {
            Self::Keys(keys) => keys.contains(key),
            Self::AllMatching { except } => !except.contains(key),
        }
    }

    /// Nothing is selected. `AllMatching` never counts as empty.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Keys(keys) if keys.is_empty())
    }
}
