//! Where the choice of rows is written: the application's set or option, or a
//! [`TableSelection`] that can mean "all matching".
use super::TableSelection;
use crate::CheckState;
use crate::engine::{RowKeys, Selection, Selector};
use sagui_core::reactive::{Binding, RwSignal};
use std::{collections::HashSet, hash::Hash};

/// Knows the keys and not the items, so a program has one for each key type.
pub(crate) trait Picks<K> {
    fn multiple(&self) -> bool;
    /// Tracked, like reading the model.
    fn contains(&self, key: &K) -> bool;
    fn choose(&mut self, rows: &RowKeys<'_, K>, row: usize, toggle: bool, range: bool);
    fn toggle(&mut self, rows: &RowKeys<'_, K>, key: K);
    fn select_all(&mut self, rows: &RowKeys<'_, K>, remote: bool);
    fn clear(&mut self) -> bool;
    /// Drops keys deleted from a local source.
    fn prune(&mut self, rows: &RowKeys<'_, K>);
    /// What a header check box shows for the rows that pass the filter.
    fn state(&self, rows: &RowKeys<'_, K>) -> CheckState;
}

/// The state of a header box, from which rows are chosen.
fn state_of<K: Eq + Hash>(rows: &RowKeys<'_, K>, chosen: impl Fn(&K) -> bool) -> CheckState {
    let (mut some, mut all) = (false, true);
    for row in 0..rows.len() {
        if !rows.is_enabled(row) {
            continue;
        }
        if rows.key(row).is_some_and(&chosen) {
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
pub(crate) struct Chosen<K: 'static> {
    pub selector: Selector<K>,
    /// `.selected` next to `.selected_many`.
    pub current: Option<Binding<Option<K>>>,
}

impl<K: Clone + Eq + Hash + 'static> Chosen<K> {
    pub fn new(
        single: Option<Binding<Option<K>>>,
        multi: Option<Selection<K>>,
        fallback: impl FnOnce() -> RwSignal<Option<K>>,
    ) -> Self {
        use sagui_core::reactive::Bind;
        match (multi, single) {
            (Some(multi), current) => Self {
                selector: Selector::new(multi),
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

    fn follow(&self, key: Option<K>) {
        if let Some(current) = &self.current
            && current.with(|c| *c != key)
        {
            current.set(key);
        }
    }
}

impl<K: Clone + Eq + Hash + 'static> Picks<K> for Chosen<K> {
    fn multiple(&self) -> bool {
        self.selector.is_multiple()
    }

    fn contains(&self, key: &K) -> bool {
        self.selector.contains(key)
    }

    fn choose(&mut self, rows: &RowKeys<'_, K>, row: usize, toggle: bool, range: bool) {
        self.selector.choose_key(rows, row, toggle, range);
        if rows.is_enabled(row) {
            self.follow(rows.key(row).cloned());
        }
    }

    fn toggle(&mut self, rows: &RowKeys<'_, K>, key: K) {
        if let Some(row) = rows.position(&key) {
            if self.selector.is_multiple() {
                // `choose` moves the anchor of the next range.
                self.selector.choose_key(rows, row, true, false);
            } else if self.selector.contains(&key) {
                self.selector.clear();
                return self.follow(None);
            } else {
                self.selector.set_only(key.clone());
            }
            self.follow(Some(key));
        }
    }

    fn select_all(&mut self, rows: &RowKeys<'_, K>, _remote: bool) {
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

    fn prune(&mut self, rows: &RowKeys<'_, K>) {
        self.selector.prune_keys(rows);
        if let Some(current) = &self.current
            && current.with(|c| c.as_ref().is_some_and(|k| !rows.contains(k)))
        {
            current.set(None);
        }
    }

    fn state(&self, rows: &RowKeys<'_, K>) -> CheckState {
        match &self.selector.selection {
            // One read of the collection for every row.
            Selection::Several(keys) => {
                let mut state = CheckState::Unchecked;
                keys.test(&mut |contains| state = state_of(rows, contains));
                state
            }
            Selection::Single(_) => state_of(rows, |k| self.selector.contains(k)),
        }
    }
}

/// The selection of `.selection(..)`.
pub(crate) struct Matching<K: Eq + Hash + 'static> {
    pub value: Binding<TableSelection<K>>,
    pub anchor: Option<K>,
}

impl<K: Clone + Eq + Hash + 'static> Matching<K> {
    /// Selects or unselects keys, keeping whichever form the value has.
    fn write(&self, keys: impl Iterator<Item = K>, on: bool) {
        self.value.update(|value| match value {
            TableSelection::Keys(set) => {
                for key in keys {
                    if on {
                        set.insert(key);
                    } else {
                        set.remove(&key);
                    }
                }
            }
            TableSelection::AllMatching { except } => {
                for key in keys {
                    if on {
                        except.remove(&key);
                    } else {
                        except.insert(key);
                    }
                }
            }
        });
    }
}

impl<K: Clone + Eq + Hash + 'static> Picks<K> for Matching<K> {
    fn multiple(&self) -> bool {
        true
    }

    fn contains(&self, key: &K) -> bool {
        self.value.with(|value| value.contains(key))
    }

    fn choose(&mut self, rows: &RowKeys<'_, K>, row: usize, toggle: bool, range: bool) {
        let Some(key) = rows.key(row).filter(|_| rows.is_enabled(row)).cloned() else {
            return;
        };
        let from = self.anchor.as_ref().and_then(|k| rows.position(k));
        if range && let Some(from) = from {
            if !toggle {
                self.value.set(TableSelection::default());
            }
            let keys = (from.min(row)..=from.max(row))
                .filter(|&row| rows.is_enabled(row))
                .filter_map(|row| rows.key(row).cloned());
            self.write(keys, true);
        } else if toggle {
            let on = !Picks::<K>::contains(self, &key);
            self.write(std::iter::once(key.clone()), on);
        } else {
            self.value
                .set(TableSelection::Keys(HashSet::from([key.clone()])));
        }
        // An anchor whose row is gone, not merely filtered out, is replaced.
        if !range || self.anchor.as_ref().is_none_or(|k| !rows.contains(k)) {
            self.anchor = Some(key);
        }
    }

    fn toggle(&mut self, rows: &RowKeys<'_, K>, key: K) {
        if let Some(row) = rows.position(&key) {
            self.choose(rows, row, true, false);
        }
    }

    fn select_all(&mut self, rows: &RowKeys<'_, K>, remote: bool) {
        if remote {
            self.value.set(TableSelection::AllMatching {
                except: HashSet::new(),
            });
        } else {
            let keys = (0..rows.len())
                .filter(|&row| rows.is_enabled(row))
                .filter_map(|row| rows.key(row).cloned());
            self.write(keys, true);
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

    fn prune(&mut self, rows: &RowKeys<'_, K>) {
        let stale = self.value.with(|value| match value {
            TableSelection::Keys(set) => set.iter().any(|k| !rows.contains(k)),
            TableSelection::AllMatching { .. } => false,
        });
        if stale {
            self.value.update(|value| {
                if let TableSelection::Keys(set) = value {
                    set.retain(|k| rows.contains(k));
                }
            });
        }
    }

    fn state(&self, rows: &RowKeys<'_, K>) -> CheckState {
        self.value.with(|value| match value {
            TableSelection::AllMatching { except } if except.is_empty() => CheckState::Checked,
            TableSelection::AllMatching { .. } => CheckState::Mixed,
            TableSelection::Keys(set) => state_of(rows, |k| set.contains(k)),
        })
    }
}
