//! The items as a list in tree order, the checks over it, and the rows a
//! filter and the open branches leave on screen. Nothing here knows the item or
//! key types.

use super::{CheckBehavior, CheckState, items::Emit};
use crate::fold::{fold_into, has_words};
use rustc_hash::FxHashMap;
use sagui_core::render::Icon;

/// A row that reports the state of loading instead of an item.
#[derive(Clone, PartialEq)]
pub(super) enum Note {
    Loading,
    Failed(String),
    Empty,
}

/// Number of eligible checked and unchecked leaves at or below an entry. Keeping
/// this on branches makes a leaf gesture proportional to its depth.
#[derive(Clone, Copy, Default)]
pub(super) struct Counts {
    pub on: usize,
    pub off: usize,
}
impl Counts {
    pub fn state(self) -> CheckState {
        if self.on == 0 {
            CheckState::Unchecked
        } else if self.off == 0 {
            CheckState::Checked
        } else {
            CheckState::Mixed
        }
    }
    #[inline(never)]
    pub fn uniform(self, on: bool) -> Self {
        let total = self.on + self.off;
        if on {
            Self { on: total, off: 0 }
        } else {
            Self { on: 0, off: total }
        }
    }
}

/// What the walk tells about one item.
pub(super) struct Item {
    pub label: String,
    pub icon: Option<Icon>,
    pub disabled: bool,
    pub checkable: bool,
    /// Passes the application's own filter.
    pub accepted: bool,
    /// A branch whose children are loaded when it opens.
    pub lazy: bool,
    pub load: LoadState,
    /// Stays with the item across walks, for double clicks and assistive technology.
    pub identity: u64,
}

pub(super) enum LoadState {
    None,
    Pending,
    Ready,
    Failed(String),
}

/// What a row shows, whatever its key. Views are rebuilt when it changes.
#[derive(Clone, PartialEq)]
pub(super) struct RowData {
    pub label: String,
    pub depth: usize,
    pub branch: bool,
    pub expanded: bool,
    pub selected: bool,
    pub current: bool,
    pub disabled: bool,
    pub loading: bool,
    pub checked: Option<CheckState>,
    pub checked_count: usize,
    pub leaf_count: usize,
}

pub(super) struct Entry {
    pub counts: Counts,
    pub parent: Option<usize>,
    pub depth: usize,
    pub end: usize,
    pub enabled: bool,
    pub checkable: bool,
    /// Counts for itself: nothing below it does.
    pub leaf: bool,
    pub label: String,
    pub icon: Option<Icon>,
    pub lazy: bool,
    /// Shows what a load answered.
    pub answered: bool,
    pub loading: bool,
    pub failed: bool,
    /// Boxed: few entries are state rows, and every entry is walked over.
    pub note: Option<Box<Note>>,
    /// Accepted by the filter.
    pub matched: bool,
    /// Matched, above a match, or inside a match that has none below it.
    pub shown: bool,
    /// Some descendant matched.
    pub child_shown: bool,
    pub open: bool,
    /// No later sibling is on screen, so its tree line ends here.
    pub last: bool,
    pub mark: CheckState,
    pub identity: u64,
}
impl Entry {
    pub fn branch(&self, i: usize) -> bool {
        self.lazy || self.end > i + 1
    }

    fn new(parent: Option<usize>, depth: usize) -> Self {
        Self {
            counts: Counts::default(),
            parent,
            depth,
            end: 0,
            enabled: false,
            checkable: false,
            leaf: false,
            label: String::new(),
            icon: None,
            lazy: false,
            answered: false,
            loading: false,
            failed: false,
            note: None,
            matched: false,
            shown: true,
            child_shown: false,
            open: false,
            last: false,
            mark: CheckState::Unchecked,
            identity: 0,
        }
    }
}

#[derive(Default)]
pub(super) struct Model {
    pub entries: Vec<Entry>,
    /// Entries on screen, in order.
    pub flat: Vec<usize>,
    /// Rows that have a line between groups above them.
    pub dividers: Vec<usize>,
    /// The state rows of branches still open in the walk.
    pending: Vec<(usize, Note)>,
    /// Folded search text, empty when there is none.
    pub text: String,
    /// The label being matched, folded.
    folded: String,
}

impl Model {
    /// Adds an item. Its children follow, then [`close`](Self::close).
    pub fn open(&mut self, parent: Option<usize>, item: Item) {
        let above = parent.map(|p| &self.entries[p]);
        let depth = above.map_or(0, |p| p.depth + 1);
        let enabled = !item.disabled && above.is_none_or(|p| p.enabled);
        let mut entry = Entry::new(parent, depth);
        entry.enabled = enabled;
        entry.checkable = item.checkable;
        entry.matched = item.accepted
            && (self.text.is_empty() || {
                self.folded.clear();
                fold_into(&mut self.folded, &item.label);
                has_words(&self.folded, &self.text)
            });
        entry.label = item.label;
        entry.icon = item.icon;
        entry.lazy = item.lazy && !matches!(item.load, LoadState::Ready);
        entry.answered = matches!(item.load, LoadState::Ready);
        entry.loading = matches!(item.load, LoadState::Pending);
        entry.failed = matches!(item.load, LoadState::Failed(_));
        if item.lazy {
            let note = match item.load {
                LoadState::None => None,
                LoadState::Pending => Some(Note::Loading),
                LoadState::Failed(message) => Some(Note::Failed(message)),
                LoadState::Ready => Some(Note::Empty),
            };
            let at = self.entries.len();
            self.pending.extend(note.map(|note| (at, note)));
        }
        entry.identity = item.identity;
        self.entries.push(entry);
    }

    /// Ends the subtree of `index`. Returns whether it added a note row.
    pub fn close(&mut self, index: usize) -> bool {
        // Inner branches close first, so this one's note is the last, if any.
        let note = self
            .pending
            .pop_if(|(at, _)| *at == index)
            .map(|(_, note)| note);
        let added = note.is_some();
        if let Some(note) = note {
            let mut entry = Entry::new(Some(index), self.entries[index].depth + 1);
            entry.note = Some(Box::new(note));
            entry.end = self.entries.len() + 1;
            entry.identity = self.entries[index].identity;
            self.entries.push(entry);
        }
        self.entries[index].end = self.entries.len();
        added
    }

    /// Fills `flat`. While `filtering`, branches above a match are open unless
    /// `overrides` says otherwise, and `open` is left alone.
    pub fn flatten(
        &mut self,
        filtering: bool,
        open: &dyn Fn(usize) -> bool,
        overrides: &FxHashMap<usize, bool>,
        group_roots: bool,
    ) {
        // Without a filter `shown` is not read, so closed branches cost nothing.
        if filtering {
            for e in &mut self.entries {
                e.child_shown = false;
            }
            for i in (0..self.entries.len()).rev() {
                let e = &self.entries[i];
                if e.note.is_none()
                    && (e.matched || e.child_shown)
                    && let Some(p) = e.parent
                {
                    self.entries[p].child_shown = true;
                }
            }
            // A match with nothing matching below it offers all it holds.
            let mut below = vec![false; self.entries.len()];
            for i in 0..self.entries.len() {
                let e = &self.entries[i];
                let inside = e.parent.is_some_and(|p| below[p]);
                below[i] = inside || (e.matched && !e.child_shown);
                let shown = match e.note {
                    // Only a branch opened by hand shows how its loading goes.
                    Some(_) => e.parent.is_some_and(|p| overrides.get(&p) == Some(&true)),
                    None => inside || e.matched || e.child_shown,
                };
                self.entries[i].shown = shown;
            }
        }
        self.flat.clear();
        let mut i = 0;
        while i < self.entries.len() {
            let e = &self.entries[i];
            if filtering && !e.shown {
                i = e.end;
                continue;
            }
            let is_open = e.branch(i)
                && if filtering {
                    overrides.get(&i).copied().unwrap_or(e.child_shown)
                } else {
                    open(i)
                };
            self.flat.push(i);
            i = if is_open { i + 1 } else { e.end };
            let at = *self.flat.last().unwrap_or(&0);
            self.entries[at].open = is_open;
        }
        // From the end: the first row met under a parent is its last child.
        self.dividers.clear();
        let mut seen = Vec::new();
        for &i in self.flat.iter().rev() {
            let depth = self.entries[i].depth;
            seen.resize(seen.len().max(depth + 1), false);
            self.entries[i].last = !seen[depth];
            seen[depth] = true;
            seen.truncate(depth + 1);
        }
        if group_roots {
            let mut previous: Option<bool> = None;
            for (pos, &i) in self.flat.iter().enumerate() {
                let e = &self.entries[i];
                if e.depth != 0 {
                    continue;
                }
                let group = e.branch(i);
                if previous.is_some_and(|before| before || group) {
                    self.dividers.push(pos);
                }
                previous = Some(group);
            }
        }
    }

    /// Recomputes every mark and count, from what the application set for each
    /// entry, or from `custom` marks already in them.
    pub fn refresh_checks(&mut self, rules: &[Option<bool>], behavior: CheckBehavior) {
        use CheckState::*;
        let cascade = behavior == CheckBehavior::Cascade;
        for i in 0..self.entries.len() {
            self.entries[i].counts = Counts::default();
            let e = &self.entries[i];
            if e.note.is_some() || rules.is_empty() {
                continue;
            }
            let inherited =
                cascade && e.enabled && e.parent.is_some_and(|p| self.entries[p].mark == Checked);
            self.entries[i].mark = match rules[i].unwrap_or(inherited) {
                true => Checked,
                false => Unchecked,
            };
        }
        for i in (0..self.entries.len()).rev() {
            let entry = &mut self.entries[i];
            entry.leaf = false;
            if !entry.enabled {
                continue;
            }
            if entry.counts.on + entry.counts.off > 0 {
                if cascade {
                    entry.mark = entry.counts.state();
                }
            } else if entry.checkable {
                entry.leaf = true;
                entry.counts = Counts { on: 1, off: 0 }.uniform(entry.mark == Checked);
            }
            let counts = entry.counts;
            if let Some(parent) = entry.parent {
                self.entries[parent].counts.on += counts.on;
                self.entries[parent].counts.off += counts.off;
            }
        }
    }

    /// Checks or unchecks `i` as a click on its box does, and reports every
    /// rule and mark that changes.
    pub fn gesture(&mut self, i: usize, on: bool, behavior: CheckBehavior, emit: &mut Emit<'_>) {
        let value = if on {
            CheckState::Checked
        } else {
            CheckState::Unchecked
        };
        let (end, before) = (self.entries[i].end, self.entries[i].counts);
        if behavior == CheckBehavior::Independent {
            emit(i, Some(Some(on)), Some(value));
            let e = &mut self.entries[i];
            e.mark = value;
            if e.leaf {
                e.counts = before.uniform(on);
                self.propagate(i, before, None);
            }
            return;
        }
        // A parent gesture supersedes old descendant exceptions, even under
        // collapsed branches. Disabled branches remain untouched.
        for (j, e) in self.entries.iter_mut().enumerate().take(end).skip(i) {
            if !e.enabled {
                continue;
            }
            e.counts = e.counts.uniform(on);
            e.mark = value;
            emit(j, Some((j == i).then_some(on)), Some(value));
        }
        let mut above = Vec::new();
        self.propagate(i, before, Some(&mut above));
        for (j, mark) in above {
            emit(j, None, Some(mark));
        }
    }

    /// Applies a changed subtree total to the ancestors of `i`. With `marked`,
    /// their marks follow and are listed there.
    pub fn propagate(
        &mut self,
        i: usize,
        before: Counts,
        mut marked: Option<&mut Vec<(usize, CheckState)>>,
    ) {
        let after = self.entries[i].counts;
        let mut parent = self.entries[i].parent;
        while let Some(idx) = parent {
            let e = &mut self.entries[idx];
            e.counts.on = e.counts.on - before.on + after.on;
            e.counts.off = e.counts.off - before.off + after.off;
            if let Some(marked) = marked.as_deref_mut() {
                e.mark = e.counts.state();
                marked.push((idx, e.mark));
            }
            parent = e.parent;
        }
    }

    /// The leaves under `i` a parent's box stands for while a filter lasts.
    pub fn visible_leaves(&self, i: usize) -> Vec<usize> {
        (i..self.entries[i].end)
            .filter(|&j| {
                let e = &self.entries[j];
                e.shown && e.leaf && e.enabled
            })
            .collect()
    }
}
