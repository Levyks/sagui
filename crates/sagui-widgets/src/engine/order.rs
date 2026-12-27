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
    #[inline(never)]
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
type IsSorted<T> = fn(&[T], &[Rank<'_, T>], &[u32]) -> bool;
type Sort<T> = fn(&[T], &[Rank<'_, T>], &mut [u32]);

/// A comparison of two items, and the sort made for their type. A sort is some
/// kilobytes, so it is named here, where a comparison is given, and not by every
/// table: sorting by cached values needs none of it.
pub(crate) struct Comparer<T> {
    compare: Compare<T>,
    is_sorted: IsSorted<T>,
    sort: Sort<T>,
}

impl<T> Comparer<T> {
    pub fn new(compare: Compare<T>) -> Self {
        // Compiled per item type, so that a comparison stays one call.
        Self {
            compare,
            is_sorted: |items, ranks, rows| {
                let at = |row: u32| (&items[row as usize], row);
                rows.is_sorted_by(|a, b| {
                    self::compare(ranks, &at(*a), &at(*b)) != Ordering::Greater
                })
            },
            sort: |items, ranks, rows| {
                let at = |row: u32| (&items[row as usize], row);
                let less = |a, b| self::compare(ranks, &at(a), &at(b)) == Ordering::Less;
                if repair(rows, &less) {
                    return;
                }
                // The items go along, which saves looking them up for every
                // comparison. Not `sort_u32_by`: a table may have many
                // thousands of rows.
                let mut sorted: Vec<(&T, u32)> = rows
                    .iter()
                    .map(|&row| (&items[row as usize], row))
                    .collect();
                sorted.sort_by(|a, b| self::compare(ranks, a, b));
                for (row, (_, sorted)) in rows.iter_mut().zip(sorted) {
                    *row = sorted;
                }
            },
        }
    }
}

/// Puts rows that were in order before in order again, in one pass: after a
/// change to a few items, or when another click on a header turns the order
/// around. Returns false when it takes a sort. Then `rows` still has all of them.
fn repair(rows: &mut [u32], less: &dyn Fn(u32, u32) -> bool) -> bool {
    const FEW: usize = 16;
    let mut moved = Vec::with_capacity(FEW);
    // How many rows at the start are in order.
    let mut kept = 0;
    for next in 0..rows.len() {
        let row = rows[next];
        if kept == 0 || !less(row, rows[kept - 1]) {
            rows[kept] = row;
            kept += 1;
        } else if moved.len() == FEW {
            rows[kept..next].copy_from_slice(&moved);
            let turned = rows.is_sorted_by(|a, b| less(*b, *a));
            if turned {
                rows.reverse();
            }
            return turned;
        } else if kept > 1 && !less(row, rows[kept - 2]) {
            // The one before it is out of place, not this one.
            moved.push(std::mem::replace(&mut rows[kept - 1], row));
        } else {
            moved.push(row);
        }
    }
    for row in moved {
        let to = rows[..kept].partition_point(|&other| less(other, row));
        rows.copy_within(to..kept, to + 1);
        rows[to] = row;
        kept += 1;
    }
    true
}

/// A column to sort by.
pub(crate) struct Sorter {
    pub sort: super::Sort,
    /// Its number among the columns of the widget.
    pub column: usize,
    /// By a comparison and not by a value. Not used for a remote source, which
    /// puts its rows in order itself.
    pub compares: bool,
}

/// How one sorted column orders two items.
struct Rank<'a, T> {
    by: RankBy<'a, T>,
    descending: bool,
}

enum RankBy<'a, T> {
    /// The cached values, by slot.
    Values(&'a [SortValue]),
    Compare(&'a dyn Fn(&T, &T) -> Ordering),
}

/// The order of two items and their slots by every column, then by source
/// position.
#[inline]
fn compare<T>(ranks: &[Rank<'_, T>], a: &(&T, u32), b: &(&T, u32)) -> Ordering {
    for rank in ranks {
        let order = match rank.by {
            RankBy::Values(values) => values[a.1 as usize].compare(&values[b.1 as usize]),
            RankBy::Compare(compare) => compare(a.0, b.0),
        };
        let order = if rank.descending {
            order.reverse()
        } else {
            order
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.1.cmp(&b.1)
}

/// What the columns of a widget sort by.
pub(crate) trait SortColumns<T> {
    /// The value of a column that has no comparison.
    fn value(&self, column: usize, item: &T) -> SortValue;
    fn comparer(&self, column: usize) -> Option<&Comparer<T>>;
}

impl<T, C: SortColumns<T>> super::SortItems<T> for C {
    fn sort(&self, items: &[T], by: &[Sorter], sorted: &mut Sorted, force: bool) -> bool {
        let columns = self;
        sorted.sort(&Sorting { items, columns, by }, by, force)
    }
}

/// The items while they are sorted. Sorting by cached values is compiled once
/// behind this, not for every item type.
trait Columns {
    fn rows(&self) -> usize;
    /// The value of a column in a slot.
    fn value(&self, column: usize, slot: usize) -> SortValue;
    /// For items with a comparator column: whether `rows` is in order, and
    /// putting it in order.
    fn is_sorted(&self, rows: &[u32], values: &[Vec<SortValue>]) -> bool;
    fn sort(&self, rows: &mut [u32], values: &[Vec<SortValue>]);
}

struct Sorting<'a, T, C> {
    items: &'a [T],
    columns: &'a C,
    by: &'a [Sorter],
}

impl<'a, T, C: SortColumns<T>> Sorting<'a, T, C> {
    fn ranks(&self, values: &'a [Vec<SortValue>]) -> SmallVec<[Rank<'a, T>; 2]> {
        let ranks = self.by.iter().zip(values).map(|(sorter, values)| Rank {
            by: match self.columns.comparer(sorter.column) {
                Some(by) if sorter.compares => RankBy::Compare(&*by.compare),
                _ => RankBy::Values(values),
            },
            descending: sorter.sort.descending,
        });
        ranks.collect()
    }

    /// The first comparison among the columns. All of them carry the same sort.
    fn comparer(&self) -> Option<&'a Comparer<T>> {
        let by = self.by.iter().find(|sorter| sorter.compares)?;
        self.columns.comparer(by.column)
    }
}

impl<T, C: SortColumns<T>> Columns for Sorting<'_, T, C> {
    fn rows(&self) -> usize {
        self.items.len()
    }

    fn value(&self, column: usize, slot: usize) -> SortValue {
        self.columns.value(column, &self.items[slot])
    }

    fn is_sorted(&self, rows: &[u32], values: &[Vec<SortValue>]) -> bool {
        self.comparer()
            .is_none_or(|by| (by.is_sorted)(self.items, &self.ranks(values), rows))
    }

    fn sort(&self, rows: &mut [u32], values: &[Vec<SortValue>]) {
        if let Some(by) = self.comparer() {
            (by.sort)(self.items, &self.ranks(values), rows);
        }
    }
}

/// Brings the cached values of a column up to date and returns whether one
/// changed.
fn refresh(cache: &mut Vec<SortValue>, columns: &dyn Columns, column: usize) -> bool {
    let rows = columns.rows();
    if cache.len() != rows {
        *cache = (0..rows).map(|slot| columns.value(column, slot)).collect();
        return true;
    }
    let mut changed = false;
    for (slot, old) in cache.iter_mut().enumerate() {
        let new = columns.value(column, slot);
        if old.compare(&new) != Ordering::Equal {
            *old = new;
            changed = true;
        }
    }
    changed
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
    fn sort(&mut self, columns: &dyn Columns, by: &[Sorter], force: bool) -> bool {
        let count = columns.rows();
        let mut stale = force || self.rows.len() != count;
        self.values.resize_with(by.len(), Vec::new);
        // `typed` once a column has a comparator, which caches nothing.
        let mut typed = false;
        for (sorter, cache) in by.iter().zip(&mut self.values) {
            if sorter.compares {
                cache.clear();
                typed = true;
            } else {
                stale |= refresh(cache, columns, sorter.column);
            }
        }
        let values = &self.values;
        // Cached values only, compiled once.
        let by_value = |&a: &u32, &b: &u32| {
            for (sorter, values) in by.iter().zip(values) {
                let order = values[a as usize].compare(&values[b as usize]);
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
        if !stale && typed && !columns.is_sorted(&self.rows, values) {
            stale = true;
        }
        if !stale {
            return false;
        }
        let before = self.rows.clone();
        // Still a permutation of the slots, and in order but for what changed.
        let (old, len) = (self.rows.len() as u32, count as u32);
        self.rows.retain(|&row| row < len);
        self.rows.extend(old..len);
        // Starting from the previous order makes a small change close to linear.
        if typed {
            columns.sort(&mut self.rows, values);
        } else {
            self.rows.sort_by(by_value);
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

    /// The slot of the row on screen.
    pub fn slot(&self, row: usize) -> Option<usize> {
        self.rows.get(row).map(|&slot| slot as usize)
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
