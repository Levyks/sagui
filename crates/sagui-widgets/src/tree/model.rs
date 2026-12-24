//! The source as a list in tree order, the checks over it, and the rows a
//! filter and the open branches leave on screen.

use super::{CheckBehavior, CheckSet, CheckState, Load, Tree};
use sagui_core::render::Icon;
use std::{collections::HashMap, hash::Hash};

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
    pub fn uniform(self, on: bool) -> Self {
        let total = self.on + self.off;
        if on {
            Self { on: total, off: 0 }
        } else {
            Self { on: 0, off: total }
        }
    }
}

pub(super) struct Entry<K> {
    pub counts: Counts,
    /// A note carries its parent's key and is in no index.
    pub key: K,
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
    pub loading: bool,
    pub failed: bool,
    pub note: Option<Note>,
    /// Accepted by the filter.
    pub matched: bool,
    /// Matched, or above a match.
    pub shown: bool,
    /// Some child is shown.
    pub child_shown: bool,
    pub open: bool,
    /// No later sibling is on screen, so its tree line ends here.
    pub last: bool,
    /// The mark from `check_state`.
    pub custom: CheckState,
    #[cfg(feature = "a11y")]
    pub identity: u64,
}
impl<K> Entry<K> {
    pub fn branch(&self, i: usize) -> bool {
        self.lazy || self.end > i + 1
    }
}

pub(super) struct Model<K> {
    pub entries: Vec<Entry<K>>,
    pub index: HashMap<K, usize>,
    /// Entries on screen, in order.
    pub flat: Vec<usize>,
    /// Rows that have a line between groups above them.
    pub dividers: Vec<usize>,
}
impl<K> Default for Model<K> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
            flat: Vec::new(),
            dividers: Vec::new(),
        }
    }
}

/// Lower case without Latin accents, for searching.
pub(super) fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        // Combining marks of decomposed text.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
            'ď' | 'đ' => 'd',
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
            'ĥ' | 'ħ' => 'h',
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
            'ĵ' => 'j',
            'ķ' => 'k',
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
            'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
            'ŕ' | 'ŗ' | 'ř' => 'r',
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
            'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
            'ŵ' => 'w',
            'ý' | 'ÿ' | 'ŷ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            other => other,
        })
        .collect()
}

/// What [`Model::push`] needs besides the item.
pub(super) struct Walk<'a, T: 'static, K: 'static> {
    pub config: &'a Tree<T, K>,
    pub loads: &'a HashMap<K, Load<T>>,
    /// Folded search text, empty when there is none.
    pub text: &'a str,
}

impl<K: Clone + Eq + Hash> Model<K> {
    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }

    /// Adds `item` and everything below it.
    pub fn push<T>(
        &mut self,
        walk: &Walk<'_, T, K>,
        item: &T,
        key: K,
        parent: Option<usize>,
        depth: usize,
    ) {
        let config = walk.config;
        let index = self.entries.len();
        assert!(
            self.index.insert(key.clone(), index).is_none(),
            "duplicate tree key at position {index}"
        );
        let load = walk.loads.get(&key);
        let children = match load {
            Some(Load::Ready(children)) => children.as_slice(),
            _ => (config.children)(item),
        };
        let lazy = (config.lazy)(item) && children.is_empty();
        let enabled = !(config.disabled)(item) && parent.is_none_or(|p| self.entries[p].enabled);
        let label = (config.label)(item);
        let matched = config.filter.as_ref().is_none_or(|keep| keep(item))
            && (walk.text.is_empty() || fold(&label).contains(walk.text));
        #[cfg(feature = "a11y")]
        let identity = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut h);
            std::hash::Hasher::finish(&h)
        };
        let ready = matches!(load, Some(Load::Ready(_)));
        self.entries.push(Entry {
            counts: Counts::default(),
            key: key.clone(),
            parent,
            depth,
            end: 0,
            enabled,
            checkable: (config.checkable)(item),
            leaf: false,
            label,
            icon: config.icon.as_ref().and_then(|icon| icon(item)),
            lazy: lazy && !ready,
            loading: matches!(load, Some(Load::Pending(_))),
            failed: matches!(load, Some(Load::Failed(_))),
            note: None,
            matched,
            shown: true,
            child_shown: false,
            open: false,
            last: false,
            custom: CheckState::Unchecked,
            #[cfg(feature = "a11y")]
            identity,
        });
        for child in children {
            self.push(walk, child, (config.key)(child), Some(index), depth + 1);
        }
        let note = match load {
            Some(Load::Pending(_)) if lazy => Some(Note::Loading),
            Some(Load::Failed(message)) if lazy => Some(Note::Failed(message.clone())),
            Some(Load::Ready(_)) if lazy => Some(Note::Empty),
            _ => None,
        };
        if let Some(note) = note {
            self.entries.push(Entry {
                counts: Counts::default(),
                key,
                parent: Some(index),
                depth: depth + 1,
                end: self.entries.len() + 1,
                enabled: false,
                checkable: false,
                leaf: false,
                label: String::new(),
                icon: None,
                lazy: false,
                loading: false,
                failed: false,
                note: Some(note),
                matched: false,
                shown: true,
                child_shown: false,
                open: false,
                last: false,
                custom: CheckState::Unchecked,
                #[cfg(feature = "a11y")]
                identity,
            });
        }
        self.entries[index].end = self.entries.len();
    }

    /// Fills `flat`. While `filtering`, branches above a match are open unless
    /// `overrides` says otherwise, and `open` is left alone.
    pub fn flatten(
        &mut self,
        filtering: bool,
        open: impl Fn(&K) -> bool,
        overrides: &HashMap<K, bool>,
        group_roots: bool,
    ) {
        // Without a filter `shown` is not read, so closed branches cost nothing.
        if filtering {
            for e in &mut self.entries {
                e.child_shown = false;
            }
            for i in (0..self.entries.len()).rev() {
                let e = &self.entries[i];
                let (shown, parent) = match &e.note {
                    // Only a branch opened by hand shows how its loading goes.
                    Some(_) => (overrides.get(&e.key) == Some(&true), None),
                    None => (e.matched || e.child_shown, e.parent),
                };
                self.entries[i].shown = shown;
                if shown && let Some(p) = parent {
                    self.entries[p].child_shown = true;
                }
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
                    overrides.get(&e.key).copied().unwrap_or(e.child_shown)
                } else {
                    open(&e.key)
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

    /// Recomputes every mark and count. `custom` marks live in the entries.
    pub fn refresh_checks(
        &mut self,
        checks: &mut CheckSet<K>,
        behavior: CheckBehavior,
        custom: bool,
    ) {
        use CheckState::*;
        checks.states.clear();
        let cascade = behavior == CheckBehavior::Cascade;
        for i in 0..self.entries.len() {
            self.entries[i].counts = Counts::default();
            let e = &self.entries[i];
            if e.note.is_some() {
                continue;
            }
            let mark = if custom {
                e.custom
            } else {
                let inherited = cascade
                    && e.enabled
                    && e.parent
                        .is_some_and(|p| checks.state(&self.entries[p].key) == Checked);
                match checks.rules.get(&e.key).copied().unwrap_or(inherited) {
                    true => Checked,
                    false => Unchecked,
                }
            };
            checks.states.insert(e.key.clone(), mark);
        }
        for i in (0..self.entries.len()).rev() {
            let entry = &mut self.entries[i];
            entry.leaf = false;
            if !entry.enabled {
                continue;
            }
            if entry.counts.on + entry.counts.off > 0 {
                if cascade {
                    checks
                        .states
                        .insert(entry.key.clone(), entry.counts.state());
                }
            } else if entry.checkable {
                entry.leaf = true;
                let on = checks.state(&entry.key) == Checked;
                entry.counts = Counts { on: 1, off: 0 }.uniform(on);
            }
            let counts = entry.counts;
            if let Some(parent) = entry.parent {
                self.entries[parent].counts.on += counts.on;
                self.entries[parent].counts.off += counts.off;
            }
        }
    }

    /// Applies a changed subtree total to the ancestors of `i`, and in cascade
    /// their marks.
    pub fn propagate(&mut self, checks: &mut CheckSet<K>, i: usize, before: Counts, marks: bool) {
        let after = self.entries[i].counts;
        let mut parent = self.entries[i].parent;
        while let Some(idx) = parent {
            let e = &mut self.entries[idx];
            e.counts.on = e.counts.on - before.on + after.on;
            e.counts.off = e.counts.off - before.off + after.off;
            if marks {
                checks.states.insert(e.key.clone(), e.counts.state());
            }
            parent = e.parent;
        }
    }

    /// The leaves under `i` a parent's box stands for while a filter lasts.
    /// Below a shown row with nothing shown under it, that is all of them.
    pub fn visible_leaves(&self, i: usize) -> Vec<usize> {
        let end = self.entries[i].end;
        let mut covered = vec![false; end - i];
        let mut leaves = Vec::new();
        for j in i..end {
            let e = &self.entries[j];
            covered[j - i] = e.shown
                || e.parent
                    .filter(|&p| p >= i)
                    .is_some_and(|p| covered[p - i] && !self.entries[p].child_shown);
            if covered[j - i] && e.leaf && e.enabled {
                leaves.push(j);
            }
        }
        leaves
    }
}
