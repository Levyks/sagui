//! Sorting and visible order, over slot indices.
use std::cmp::Ordering;
use std::rc::Rc;

/// A value computed once per item, so sorting does not format or lowercase on
/// every comparison. Numbers sort before text.
#[derive(Debug)]
pub(crate) enum SortValue {
    Number(f64),
    Text(Box<str>),
}

impl SortValue {
    /// The order of 0.4 text columns: numbers by value, other text ignoring case.
    pub fn from_cell(cell: &str) -> Self {
        match cell.trim().parse::<f64>() {
            Ok(number) => Self::Number(number),
            Err(_) => Self::Text(cell.to_lowercase().into_boxed_str()),
        }
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Number(_), Self::Text(_)) => Ordering::Less,
            (Self::Text(_), Self::Number(_)) => Ordering::Greater,
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
        }
    }
}

type Compare<T> = Rc<dyn Fn(&T, &T) -> Ordering>;

/// How one sorted column orders two items.
pub(crate) enum SortBy<T> {
    Value(Rc<dyn Fn(&T) -> SortValue>),
    Compare(Compare<T>),
}

pub(crate) struct Sorter<T> {
    pub sort: super::Sort,
    pub by: SortBy<T>,
}

/// The sorted permutation of all slots, with the values it was made from.
#[derive(Default)]
pub(crate) struct Sorted {
    pub rows: Vec<u32>,
    values: Vec<Vec<SortValue>>,
}

impl Sorted {
    /// Source order. Returns true if the rows changed.
    pub fn reset(&mut self, len: usize) -> bool {
        self.values = Vec::new();
        let same =
            self.rows.len() == len && self.rows.iter().enumerate().all(|(i, &r)| r == i as u32);
        if !same {
            self.rows.clear();
            self.rows.extend(0..len as u32);
        }
        !same
    }

    /// Re-sorts only if a value changed, the comparators say the current order
    /// is wrong, or `force` is set. Ties keep source order. Returns true if the
    /// rows changed.
    pub fn sort<T>(&mut self, items: &[T], sorters: &[Sorter<T>], force: bool) -> bool {
        let mut stale = force || self.rows.len() != items.len();
        self.values.resize_with(sorters.len(), Vec::new);
        for (sorter, cache) in sorters.iter().zip(&mut self.values) {
            let SortBy::Value(value) = &sorter.by else {
                cache.clear();
                continue;
            };
            if cache.len() == items.len() {
                for (old, item) in cache.iter_mut().zip(items) {
                    let new = value(item);
                    if old.compare(&new) != Ordering::Equal {
                        *old = new;
                        stale = true;
                    }
                }
            } else {
                *cache = items.iter().map(|item| value(item)).collect();
                stale = true;
            }
        }
        let values = &self.values;
        let compare = |&a: &u32, &b: &u32| {
            let (i, j) = (a as usize, b as usize);
            for (column, sorter) in sorters.iter().enumerate() {
                let order = match &sorter.by {
                    SortBy::Value(_) => values[column][i].compare(&values[column][j]),
                    SortBy::Compare(compare) => compare(&items[i], &items[j]),
                };
                let order = if sorter.sort.descending {
                    order.reverse()
                } else {
                    order
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
            a.cmp(&b)
        };
        // A typed comparator has nothing to cache: one pass over the current
        // order shows whether it still holds.
        if !stale
            && sorters.iter().any(|s| matches!(s.by, SortBy::Compare(_)))
            && !self
                .rows
                .is_sorted_by(|a, b| compare(a, b) != Ordering::Greater)
        {
            stale = true;
        }
        if !stale {
            return false;
        }
        let before = self.rows.clone();
        // Still a permutation of the slots, and in order but for what changed.
        let (old, len) = (self.rows.len() as u32, items.len() as u32);
        self.rows.retain(|&row| row < len);
        self.rows.extend(old..len);
        // Starting from the previous order makes a small change close to linear.
        self.rows.sort_by(compare);
        before != self.rows
    }
}

/// The rows on screen order, and the reverse lookup from slot to row.
#[derive(Default)]
pub(crate) struct Visible {
    pub rows: Vec<u32>,
    row_of: Vec<u32>,
    /// First row and label of each group.
    pub groups: Vec<(usize, Rc<str>)>,
}

const HIDDEN: u32 = u32::MAX;

impl Visible {
    pub fn set(&mut self, rows: Vec<u32>, slots: usize) {
        self.row_of.clear();
        self.row_of.resize(slots, HIDDEN);
        for (row, &slot) in rows.iter().enumerate() {
            self.row_of[slot as usize] = row as u32;
        }
        self.rows = rows;
    }

    pub fn row_of(&self, slot: usize) -> Option<usize> {
        self.row_of
            .get(slot)
            .and_then(|&row| (row != HIDDEN).then_some(row as usize))
    }
}

/// Puts the rows of a group together, groups in order of first appearance.
pub(crate) fn group(
    rows: Vec<u32>,
    label: &dyn Fn(usize) -> String,
) -> (Vec<u32>, Vec<(usize, Rc<str>)>) {
    let mut index = rustc_hash::FxHashMap::<String, usize>::default();
    let mut members: Vec<(Rc<str>, Vec<u32>)> = Vec::new();
    for slot in rows {
        let name = label(slot as usize);
        let at = match index.get(&name) {
            Some(&at) => at,
            None => {
                members.push((name.as_str().into(), Vec::new()));
                index.insert(name, members.len() - 1);
                members.len() - 1
            }
        };
        members[at].1.push(slot);
    }
    let (mut rows, mut groups) = (Vec::new(), Vec::new());
    for (name, mut slots) in members {
        groups.push((rows.len(), name));
        rows.append(&mut slots);
    }
    (rows, groups)
}

/// The first row and name of each group.
pub(crate) type Headings = Vec<(usize, Rc<str>)>;

/// Leaves out the rows of the groups `hidden` names, unless `keep` wants one.
/// Their headings stay.
pub(crate) fn hide(
    rows: Vec<u32>,
    groups: Headings,
    hidden: &dyn Fn(&str) -> bool,
    keep: &dyn Fn(u32) -> bool,
) -> (Vec<u32>, Headings) {
    let mut shown = Vec::with_capacity(rows.len());
    shown.extend_from_slice(&rows[..groups[0].0]);
    let mut headings = Vec::with_capacity(groups.len());
    for (at, (start, name)) in groups.iter().enumerate() {
        let end = groups.get(at + 1).map_or(rows.len(), |next| next.0);
        headings.push((shown.len(), name.clone()));
        let rows = &rows[*start..end];
        if !name.is_empty() && hidden(name) {
            shown.extend(rows.iter().copied().filter(|&slot| keep(slot)));
        } else {
            shown.extend_from_slice(rows);
        }
    }
    (shown, headings)
}
