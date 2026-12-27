//! Sorting and visible order, over slot indices.
use smallvec::SmallVec;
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
type Values<'a> = &'a [Vec<SortValue>];
type IsSorted<T> = fn(&[T], &[Sorter<T>], &[u32], Values<'_>) -> bool;
type Sort<T> = fn(&[T], &[Sorter<T>], &mut [u32], Values<'_>);

/// A comparison of two items, and the sort made for their type. A sort is some
/// kilobytes, so it is named here, where a comparison is given, and not by every
/// table: sorting by cached values needs none of it.
pub(crate) struct Comparer<T> {
    compare: Compare<T>,
    is_sorted: IsSorted<T>,
    sort: Sort<T>,
}

impl<T> Clone for Comparer<T> {
    fn clone(&self) -> Self {
        Self {
            compare: self.compare.clone(),
            is_sorted: self.is_sorted,
            sort: self.sort,
        }
    }
}

impl<T> Comparer<T> {
    pub fn new(compare: Compare<T>) -> Self {
        // Compiled per item type, so that a comparison stays one call.
        Self {
            compare,
            is_sorted: |items, sorters, rows, values| {
                rows.is_sorted_by(|a, b| {
                    self::compare(sorters, items, values, *a, *b) != Ordering::Greater
                })
            },
            sort: |items, sorters, rows, values| {
                sagui_core::sort_u32_by(rows, &mut |a, b| {
                    self::compare(sorters, items, values, a, b)
                });
            },
        }
    }
}

/// How one sorted column orders two items.
pub(crate) enum SortBy<T> {
    Value(Rc<dyn Fn(&T) -> SortValue>),
    Compare(Comparer<T>),
    /// A remote source puts its rows in order itself.
    Source,
}

pub(crate) struct Sorter<T> {
    pub sort: super::Sort,
    pub by: SortBy<T>,
}

/// The sorted columns of a set of items, seen by slot. Sorting by cached
/// values is compiled once behind this, not for every item type.
pub(crate) trait Columns {
    fn rows(&self) -> usize;
    fn count(&self) -> usize;
    fn descending(&self, column: usize) -> bool;
    /// Brings the cached values of a column up to date and returns whether one
    /// changed. A column with a comparator caches nothing and returns `None`.
    fn refresh(&self, column: usize, cache: &mut Vec<SortValue>) -> Option<bool>;
    /// For items with a comparator column: whether `rows` is in order, and
    /// putting it in order.
    fn is_sorted(&self, rows: &[u32], values: &[Vec<SortValue>]) -> bool;
    fn sort(&self, rows: &mut [u32], values: &[Vec<SortValue>]);
}

impl<T> Columns for (&[T], &[Sorter<T>]) {
    fn rows(&self) -> usize {
        self.0.len()
    }

    fn count(&self) -> usize {
        self.1.len()
    }

    fn descending(&self, column: usize) -> bool {
        self.1[column].sort.descending
    }

    fn refresh(&self, column: usize, cache: &mut Vec<SortValue>) -> Option<bool> {
        let SortBy::Value(value) = &self.1[column].by else {
            cache.clear();
            return None;
        };
        let items = self.0;
        if cache.len() != items.len() {
            *cache = items.iter().map(|item| value(item)).collect();
            return Some(true);
        }
        let mut changed = false;
        for (old, item) in cache.iter_mut().zip(items) {
            let new = value(item);
            if old.compare(&new) != Ordering::Equal {
                *old = new;
                changed = true;
            }
        }
        Some(changed)
    }

    fn is_sorted(&self, rows: &[u32], values: &[Vec<SortValue>]) -> bool {
        comparer(self.1).is_none_or(|by| (by.is_sorted)(self.0, self.1, rows, values))
    }

    fn sort(&self, rows: &mut [u32], values: &[Vec<SortValue>]) {
        if let Some(by) = comparer(self.1) {
            (by.sort)(self.0, self.1, rows, values);
        }
    }
}

/// The first comparison among the columns. All of them carry the same sort.
fn comparer<T>(sorters: &[Sorter<T>]) -> Option<&Comparer<T>> {
    sorters.iter().find_map(|sorter| match &sorter.by {
        SortBy::Compare(by) => Some(by),
        _ => None,
    })
}

/// The order of two slots by every column, then by source position.
#[inline]
fn compare<T>(
    sorters: &[Sorter<T>],
    items: &[T],
    values: &[Vec<SortValue>],
    a: u32,
    b: u32,
) -> Ordering {
    let (i, j) = (a as usize, b as usize);
    for (column, sorter) in sorters.iter().enumerate() {
        let order = match &sorter.by {
            SortBy::Value(_) => values[column][i].compare(&values[column][j]),
            SortBy::Compare(by) => (by.compare)(&items[i], &items[j]),
            SortBy::Source => Ordering::Equal,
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
}

/// [`Sorted::sort`] for one item type.
pub(crate) fn sort_items<T>(
    sorted: &mut Sorted,
    items: &[T],
    sorters: &[Sorter<T>],
    force: bool,
) -> bool {
    sorted.sort(&(items, sorters), force)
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
    pub fn sort(&mut self, columns: &dyn Columns, force: bool) -> bool {
        let count = columns.count();
        let mut stale = force || self.rows.len() != columns.rows();
        self.values.resize_with(count, Vec::new);
        // By column, whether it is descending; `typed` once one has a comparator.
        let mut descending = SmallVec::<[bool; 4]>::new();
        let mut typed = false;
        for (column, cache) in self.values.iter_mut().enumerate() {
            let changed = columns.refresh(column, cache);
            stale |= changed == Some(true);
            typed |= changed.is_none();
            descending.push(columns.descending(column));
        }
        let values = &self.values;
        // Cached values only, compiled once.
        let by_value = |&a: &u32, &b: &u32| {
            for (column, &descending) in descending.iter().enumerate() {
                let order = values[column][a as usize].compare(&values[column][b as usize]);
                let order = if descending { order.reverse() } else { order };
                if order != Ordering::Equal {
                    return order;
                }
            }
            a.cmp(&b)
        };
        // A typed comparator has nothing to cache: one pass over the current
        // order shows whether it still holds.
        if !stale && typed && !columns.is_sorted(&self.rows, values) {
            stale = true;
        }
        if !stale {
            return false;
        }
        let before = self.rows.clone();
        // Still a permutation of the slots, and in order but for what changed.
        let (old, len) = (self.rows.len() as u32, columns.rows() as u32);
        self.rows.retain(|&row| row < len);
        self.rows.extend(old..len);
        // Starting from the previous order makes a small change close to linear.
        if typed {
            columns.sort(&mut self.rows, values);
        } else {
            sagui_core::sort_u32_by(&mut self.rows, &mut |a, b| by_value(&a, &b));
        }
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

/// Rows in screen order, and the first row and label of each group.
pub(crate) type Grouped = (Vec<u32>, Headings);

/// Puts the rows of a group together, groups in order of first appearance.
pub(crate) fn group(rows: Vec<u32>, label: &dyn Fn(usize) -> String) -> Grouped {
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

/// A heading wherever the label changes, for rows that keep their order.
/// `None` is a row that is not loaded.
pub(crate) fn headings(
    rows: usize,
    label: &dyn Fn(usize) -> Option<String>,
) -> Vec<(usize, Rc<str>)> {
    let mut groups: Vec<(usize, Rc<str>)> = Vec::new();
    for row in 0..rows {
        let Some(name) = label(row) else { continue };
        if groups.last().is_none_or(|(_, last)| **last != *name) {
            groups.push((row, name.into()));
        }
    }
    groups
}
