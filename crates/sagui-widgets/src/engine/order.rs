//! Sorting and visible order, over slot indices.
use super::{AnyItem, Items};
use sagui_core::held::BoxFn;
use std::{any::Any, cmp::Ordering, rc::Rc};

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

    /// A number in the order of the values: a smaller value never has a larger
    /// one. Values with the same may still differ.
    fn rank(&self) -> u64 {
        // The top bit puts text after numbers, which costs either the last bit.
        match self {
            Self::Number(number) => {
                let bits = number.to_bits();
                let flip = if bits >> 63 == 1 { u64::MAX } else { 1 << 63 };
                (bits ^ flip) >> 1
            }
            Self::Text(text) => {
                let mut start = [0; 8];
                let len = text.len().min(8);
                start[..len].copy_from_slice(&text.as_bytes()[..len]);
                1 << 63 | u64::from_be_bytes(start) >> 1
            }
        }
    }
}

/// Puts rows in the order of their number, byte by byte from the last. A sort by
/// comparison is some kilobytes for each kind of element it is given.
fn sort_ranked(rows: &mut Vec<(u64, u32)>) {
    let mut other = rows.clone();
    for shift in (0..64).step_by(8) {
        let byte = |rank: u64| (rank >> shift) as usize & 0xff;
        let mut starts = [0; 256];
        for (rank, _) in &*rows {
            starts[byte(*rank)] += 1;
        }
        if starts.contains(&rows.len()) {
            continue;
        }
        let mut next = 0;
        for start in &mut starts {
            next += std::mem::replace(start, next);
        }
        for row in &*rows {
            let at = &mut starts[byte(row.0)];
            other[*at] = *row;
            *at += 1;
        }
        std::mem::swap(rows, &mut other);
    }
}

/// The order of the items in two slots.
type Order<'a> = BoxFn<dyn Fn(u32, u32) -> Ordering + 'a>;
/// Gives the order of some items. So their type is asked for once and not for
/// every comparison.
pub(crate) type Compare = Rc<dyn for<'a> Fn(&'a dyn Items) -> Order<'a>>;

pub(crate) fn comparer<T: 'static>(compare: impl Fn(&T, &T) -> Ordering + 'static) -> Compare {
    let compare = Rc::new(compare);
    Rc::new(move |items| {
        let items = items.whole().and_then(<dyn Any>::downcast_ref::<Vec<T>>);
        let items = items.expect("only local items are sorted");
        let compare = compare.clone();
        BoxFn::new(Box::new(move |a, b| {
            compare(&items[a as usize], &items[b as usize])
        }))
    })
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

/// What the columns of a widget sort by.
pub(crate) trait SortColumns {
    /// The value of a column that has no comparison.
    fn value(&self, column: usize, item: &AnyItem) -> SortValue;
    fn comparer(&self, column: usize) -> Option<&Compare>;
}

impl<C: SortColumns> super::SortItems for C {
    fn sort(&self, items: &dyn Items, by: &[Sorter], sorted: &mut Sorted, force: bool) -> bool {
        sorted.sort(self, items, by, force)
    }
}

/// Brings the cached values of a column up to date and returns whether one
/// changed.
fn refresh(
    cache: &mut Vec<SortValue>,
    columns: &dyn SortColumns,
    items: &dyn Items,
    column: usize,
) -> bool {
    let value = |slot| columns.value(column, items.at(slot).expect("a local row is loaded"));
    if cache.len() != items.count() {
        *cache = (0..items.count()).map(value).collect();
        return true;
    }
    let mut changed = false;
    for (slot, old) in cache.iter_mut().enumerate() {
        let new = value(slot);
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
    fn sort(
        &mut self,
        columns: &dyn SortColumns,
        items: &dyn Items,
        by: &[Sorter],
        force: bool,
    ) -> bool {
        let count = items.count();
        let mut stale = force || self.rows.len() != count;
        self.values.resize_with(by.len(), Vec::new);
        for (sorter, cache) in by.iter().zip(&mut self.values) {
            // A comparison caches nothing.
            if sorter.compares {
                cache.clear();
            } else {
                stale |= refresh(cache, columns, items, sorter.column);
            }
        }
        let ranks = by.iter().zip(&self.values).map(|(sorter, values)| {
            let comparer = columns.comparer(sorter.column);
            let order = comparer.filter(|_| sorter.compares);
            let order = order.map(|comparer| comparer(items));
            (order, values, sorter.sort.descending)
        });
        let ranks: Vec<_> = ranks.collect();
        // By every column, then by source position.
        let compare = |a: u32, b: u32| {
            for (order, values, descending) in &ranks {
                let order = match order {
                    Some(order) => order(a, b),
                    None => values[a as usize].compare(&values[b as usize]),
                };
                if order != Ordering::Equal {
                    return if *descending { order.reverse() } else { order };
                }
            }
            a.cmp(&b)
        };
        // A comparison has nothing to cache: one pass over the current order
        // shows whether it still holds.
        if !stale && by.iter().any(|sorter| sorter.compares) {
            stale = !self
                .rows
                .is_sorted_by(|&a, &b| compare(a, b) != Ordering::Greater);
        }
        if !stale {
            return false;
        }
        let before = self.rows.clone();
        // Still a permutation of the slots, and in order but for what changed.
        let (old, len) = (self.rows.len() as u32, count as u32);
        self.rows.retain(|&row| row < len);
        self.rows.extend(old..len);
        if !repair(&mut self.rows, &|a, b| compare(a, b) == Ordering::Less) {
            let sort = |rows: &mut [u32]| sagui_core::sort_u32_by(rows, &mut |a, b| compare(a, b));
            match &ranks[..] {
                // Most of the order comes from the start of the first values, which
                // leaves only those that start the same to be compared.
                [(None, values, descending), ..] => {
                    let turn = if *descending { u64::MAX } else { 0 };
                    let rank = |&row: &u32| (values[row as usize].rank() ^ turn, row);
                    let mut ranked = self.rows.iter().map(rank).collect();
                    sort_ranked(&mut ranked);
                    let mut at = 0;
                    for same in ranked.chunk_by(|a, b| a.0 == b.0) {
                        let rows = &mut self.rows[at..at + same.len()];
                        for (row, (_, sorted)) in rows.iter_mut().zip(same) {
                            *row = *sorted;
                        }
                        if rows.len() > 1 {
                            sort(rows);
                        }
                        at += rows.len();
                    }
                }
                _ => sort(&mut self.rows),
            }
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
    let mut index = sagui_core::map::Map::<String, usize>::default();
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
