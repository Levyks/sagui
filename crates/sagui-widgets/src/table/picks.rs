//! Where the choice of rows is written: the application's set or option, or a
//! [`TableSelection`] that can mean "all matching".
use super::TableSelection;
use crate::CheckState;
use crate::engine::{AnyKey, Names, RowKeys, Selection, Selector, Several};
use sagui_core::{
    map::Set,
    reactive::{Binding, RwSignal},
};
use std::{collections::HashSet, hash::Hash};

pub(crate) trait Picks {
    fn multiple(&self) -> bool;
    /// Tracked, like reading the model.
    fn contains(&self, key: AnyKey) -> bool;
    fn choose(&mut self, rows: &RowKeys<'_>, row: usize, toggle: bool, range: bool);
    fn toggle(&mut self, rows: &RowKeys<'_>, key: AnyKey);
    fn select_all(&mut self, rows: &RowKeys<'_>, remote: bool);
    fn clear(&mut self) -> bool;
    /// Drops keys deleted from a local source.
    fn prune(&mut self, rows: &RowKeys<'_>);
    /// What a header check box shows for the rows that pass the filter.
    fn state(&self, rows: &RowKeys<'_>) -> CheckState;
}

/// The state of a header box, from which rows are chosen.
fn state_of(rows: &RowKeys<'_>, chosen: impl Fn(AnyKey) -> bool) -> CheckState {
    let (mut some, mut all) = (false, true);
    for row in 0..rows.len() {
        if !rows.is_enabled(row) {
            continue;
        }
        if rows.key(row).is_some_and(|key| chosen(rows.shared(key))) {
            some = true;
        } else {
            all = false;
        }
        if some && !all {
            return CheckState::Mixed;
        }
    }
    if some {
        CheckState::Checked
    } else {
        CheckState::Unchecked
    }
}

/// A set or a single key, with the key last addressed reported on the side.
pub(crate) struct Chosen {
    pub selector: Selector,
    /// `.selected` next to `.selected_many`.
    pub current: Option<Binding<Option<AnyKey>>>,
}

impl Chosen {
    pub fn new(
        single: Option<Binding<Option<AnyKey>>>,
        multi: Option<Box<dyn Several>>,
        fallback: impl FnOnce() -> RwSignal<Option<AnyKey>>,
    ) -> Self {
        use sagui_core::reactive::Bind;
        match (multi, single) {
            (Some(multi), current) => Self {
                selector: Selector::new(Selection::Several(multi)),
                current,
            },
            (None, single) => Self {
                selector: Selector::new(Selection::Single(
                    single.unwrap_or_else(|| fallback().bind()),
                )),
                current: None,
            },
        }
    }

    fn follow(&self, key: Option<AnyKey>) {
        if let Some(current) = &self.current
            && current.get() != key
        {
            current.set(key);
        }
    }
}

impl Picks for Chosen {
    fn multiple(&self) -> bool {
        self.selector.is_multiple()
    }

    fn contains(&self, key: AnyKey) -> bool {
        self.selector.contains(key)
    }

    fn choose(&mut self, rows: &RowKeys<'_>, row: usize, toggle: bool, range: bool) {
        self.selector.choose_key(rows, row, toggle, range);
        if let Some(key) = rows.enabled_key(row) {
            self.follow(Some(rows.shared(key)));
        }
    }

    fn toggle(&mut self, rows: &RowKeys<'_>, key: AnyKey) {
        if let Some(row) = rows.position(key) {
            let key = rows.shared(key);
            if self.selector.is_multiple() {
                // `choose` moves the anchor of the next range.
                self.selector.choose_key(rows, row, true, false);
            } else if self.selector.contains(key) {
                self.selector.clear();
                return self.follow(None);
            } else {
                self.selector.set_only(key);
            }
            self.follow(Some(key));
        }
    }

    fn select_all(&mut self, rows: &RowKeys<'_>, _remote: bool) {
        self.selector.select_all_keys(rows);
    }

    fn clear(&mut self) -> bool {
        let had = self.selector.len() > 0;
        if had {
            self.selector.clear();
            self.follow(None);
        }
        had
    }

    fn prune(&mut self, rows: &RowKeys<'_>) {
        self.selector.prune_keys(rows);
        if let Some(current) = &self.current
            && current.get().is_some_and(|key| !rows.contains(key))
        {
            current.set(None);
        }
    }

    fn state(&self, rows: &RowKeys<'_>) -> CheckState {
        // Looked through once and not for every row.
        let chosen: Set<AnyKey> = match &self.selector.selection {
            Selection::Several(keys) => keys.keys().into_iter().collect(),
            Selection::Single(key) => key.get().into_iter().collect(),
        };
        state_of(rows, |key| chosen.contains(&key))
    }
}

/// The selection of `.selection(..)`.
pub(crate) struct Matching<K: Eq + Hash + 'static> {
    pub value: Binding<TableSelection<K>>,
    pub names: Names<K>,
    pub anchor: Option<AnyKey>,
}

impl<K: Clone + Eq + Hash + 'static> Matching<K> {
    /// Selects or unselects keys, keeping whichever form the value has.
    fn write(&self, keys: &[AnyKey], on: bool) {
        self.value.update(|value| {
            let (set, insert) = match value {
                TableSelection::Keys(set) => (set, on),
                TableSelection::AllMatching { except } => (except, !on),
            };
            for key in keys.iter().filter_map(|&key| self.names.get(key)) {
                if insert {
                    set.insert(key);
                } else {
                    set.remove(&key);
                }
            }
        });
    }
}

impl<K: Clone + Eq + Hash + 'static> Picks for Matching<K> {
    fn multiple(&self) -> bool {
        true
    }

    fn contains(&self, key: AnyKey) -> bool {
        self.value
            .with(|value| self.names.read(key, |key| value.contains(key)))
            .unwrap_or(false)
    }

    fn choose(&mut self, rows: &RowKeys<'_>, row: usize, toggle: bool, range: bool) {
        let Some(key) = rows.enabled_key(row) else {
            return;
        };
        let from = self.anchor.and_then(|key| rows.position(key));
        if range && let Some(from) = from {
            if !toggle {
                self.value.set(TableSelection::default());
            }
            self.write(&rows.enabled(from.min(row)..from.max(row) + 1), true);
        } else if toggle {
            self.write(&[key], !self.contains(key));
        } else {
            let only = self.names.get(key).into_iter().collect();
            self.value.set(TableSelection::Keys(only));
        }
        // An anchor whose row is gone, not merely filtered out, is replaced.
        if !range || self.anchor.is_none_or(|key| !rows.contains(key)) {
            self.anchor = Some(key);
        }
    }

    fn toggle(&mut self, rows: &RowKeys<'_>, key: AnyKey) {
        if let Some(row) = rows.position(key) {
            self.choose(rows, row, true, false);
        }
    }

    fn select_all(&mut self, rows: &RowKeys<'_>, remote: bool) {
        if remote {
            self.value.set(TableSelection::AllMatching {
                except: HashSet::new(),
            });
        } else {
            self.write(&rows.enabled(0..rows.len()), true);
        }
    }

    fn clear(&mut self) -> bool {
        self.anchor = None;
        let had = self.value.with(|value| !value.is_empty());
        if had {
            self.value.set(TableSelection::default());
        }
        had
    }

    fn prune(&mut self, rows: &RowKeys<'_>) {
        let here = |key: &K| rows.contains(self.names.find(key));
        let stale = self.value.with(|value| match value {
            TableSelection::Keys(set) => !set.iter().all(here),
            TableSelection::AllMatching { .. } => false,
        });
        if stale {
            self.value.update(|value| {
                if let TableSelection::Keys(set) = value {
                    set.retain(here);
                }
            });
        }
    }

    fn state(&self, rows: &RowKeys<'_>) -> CheckState {
        self.value.with(|value| match value {
            TableSelection::AllMatching { except } if except.is_empty() => CheckState::Checked,
            TableSelection::AllMatching { .. } => CheckState::Mixed,
            TableSelection::Keys(set) => state_of(rows, |key| {
                self.names.read(key, |key| set.contains(key)) == Some(true)
            }),
        })
    }
}
