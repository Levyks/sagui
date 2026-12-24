//! What the tree keeps between frames: following the source and the signals,
//! placing rows and handling input.

use super::{
    CheckBehavior, CheckSet, CheckState, Load, Loads, ScrollBehavior, Tree, TreeLoad, TreeRow,
    model::{Model, Note, Walk, fold},
};
use crate::{
    engine::{Engine, Move, Selection, Selector, Status, step},
    rich_text::{TextTrimming, trim_line},
    scroll::{Reveal, ScrollLink, ScrollbarOutcome, VScrollbar, reveal_offset},
};
use rustc_hash::FxHashSet;
use sagui_core::{
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size},
    host::ui_dispatcher,
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    platform::UiDispatcher,
    reactive::{self, RwSignal, signal},
    render::PaintCx,
    style::{FontSpec, FontWeight, Theme},
    tree::{ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, ViewExt, Widget},
};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    hash::Hash,
    rc::Rc,
};

/// The size of a tree whose parent does not say how big to be.
const UNBOUNDED: Size = Size::new(300., 240.);

/// Sizes taken from the theme at the last layout, for paint and input.
#[derive(Clone, Copy, Default)]
pub(super) struct Geo {
    pub row: f64,
    pub icon: f64,
    /// Width of the disclosure, check and icon columns, and of one level.
    pub slot: f64,
    /// Space between the card's edge and the rows.
    pub inset: f64,
    /// Space between two top-level groups, the line included.
    pub gap: f64,
    pub label_gap: f64,
    pub pad: f64,
}

impl Geo {
    fn new(theme: &Theme, row_height: Option<f64>) -> Self {
        let m = theme.metrics;
        let inset = f64::from(theme.floating.padding);
        Self {
            row: row_height.unwrap_or(f64::from(theme.row.height)),
            icon: f64::from(m.icon_size),
            slot: f64::from(m.icon_size + theme.check.gap),
            inset,
            gap: inset * 2. + 1.,
            label_gap: f64::from(m.gap_label),
            pad: f64::from(theme.row.padding_x),
        }
    }
}

/// Built-in strings.
pub(super) struct Strings {
    pub loading: String,
    pub retry: String,
    pub failed: String,
    pub empty: String,
}

/// Marks without words, for a tree without a locale.
impl Default for Strings {
    fn default() -> Self {
        Self {
            loading: "\u{2026}".into(),
            retry: "\u{21bb}".into(),
            failed: "!".into(),
            empty: "\u{2013}".into(),
        }
    }
}

impl Strings {
    fn new(locale: &Localization) -> Self {
        let get = |key| locale.message(key).to_owned();
        Self {
            loading: get(Message::Loading),
            retry: get(Message::Retry),
            failed: get(Message::LoadFailed),
            empty: get(Message::NoItems),
        }
    }
}

/// The parts of a row, left to right.
pub(super) struct Parts {
    pub row: Rect,
    pub arrow: Rect,
    pub check: Rect,
    pub icon: Rect,
    pub label: Rect,
}

/// A label shortened for a width, kept so that unchanged rows are measured once.
pub(super) struct Fitted {
    full: String,
    width: f64,
    weight: FontWeight,
    size: f64,
    pub shown: String,
}

impl Fitted {
    pub(super) fn matches(&self, label: &str) -> bool {
        self.full == label
    }
}

struct Mounted<K> {
    row: TreeRow<K>,
    content: Option<NodeId>,
    trailing: Option<NodeId>,
}

struct Seen {
    source: u64,
    expanded: u64,
    loads: u64,
    checks: u64,
    reflow: u64,
}

pub(super) struct TreeWidget<T: 'static, K: 'static> {
    pub(super) config: Tree<T, K>,
    pub(super) engine: Engine<T, K>,
    pub(super) selected: RwSignal<Option<K>>,
    pub(super) multi: Option<Selector<K>>,
    /// Where a Shift range starts.
    anchor: Option<K>,
    pub(super) expanded: RwSignal<HashSet<K>>,
    loads: Loads<T, K>,
    next_ticket: u64,
    pub(super) model: Model<K>,
    /// Branches opened or closed by hand while a filter lasts.
    overrides: HashMap<K, bool>,
    /// Bumped to lay the rows out again after `overrides` changed.
    reflow: RwSignal<u64>,
    filtering: Rc<Cell<bool>>,
    /// The search text as typed, and folded for matching.
    typed: String,
    text: String,
    /// What the last walk of the items read, and when.
    deps: FxHashSet<SignalId>,
    epoch: u64,
    seen: Option<Seen>,
    dispatcher: Option<UiDispatcher>,
    /// The state of loading the top rows, shown after the last one.
    pub(super) footer: Option<Note>,
    pub(super) current: Option<K>,
    pub(super) scroll: f64,
    pub(super) height: f64,
    pub(super) bar: VScrollbar,
    link: ScrollLink,
    mounted: HashMap<K, Mounted<K>>,
    /// Shortened labels of the realized rows.
    pub(super) fitted: HashMap<usize, Fitted>,
    /// The row under the pointer, and whether it is on the check box.
    pub(super) hovered: Option<(usize, bool)>,
    pub(super) geo: Geo,
    pub(super) strings: Strings,
    pub(super) retry_width: f64,
}

pub(super) fn insert<T: 'static, K: Clone + Eq + Hash + 'static>(
    mut config: Tree<T, K>,
    engine: Engine<T, K>,
    tree: &mut UiTree,
    modifiers: sagui_core::tree::Modifiers,
) -> NodeId {
    let strings = tree
        .language_tag()
        .map(|_| Strings::new(tree.localization()))
        .unwrap_or_default();
    let id = tree.insert_widget(
        TreeWidget {
            selected: config.selected.unwrap_or_else(|| signal(None)),
            multi: config
                .selected_many
                .take()
                .map(|set| Selector::new(Selection::Set(set))),
            anchor: None,
            expanded: config.expanded.unwrap_or_else(|| signal(HashSet::new())),
            loads: signal(HashMap::new()),
            next_ticket: 0,
            model: Model::default(),
            overrides: HashMap::new(),
            reflow: signal(0),
            filtering: Rc::default(),
            typed: String::new(),
            text: String::new(),
            deps: FxHashSet::default(),
            epoch: 0,
            seen: None,
            dispatcher: ui_dispatcher(),
            footer: None,
            current: None,
            scroll: 0.,
            height: 0.,
            bar: VScrollbar::default(),
            link: ScrollLink::new(config.scroll_handle),
            mounted: HashMap::new(),
            fitted: HashMap::new(),
            hovered: None,
            geo: Geo::default(),
            strings,
            retry_width: 0.,
            engine,
            config,
        },
        Default::default(),
    );
    modifiers.apply(tree, id)
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> TreeWidget<T, K> {
    pub(super) fn has_checks(&self) -> bool {
        self.config.checked.is_some() || self.config.check_state.is_some()
    }

    /// Walks the source again.
    fn collect(&mut self) {
        self.model.clear();
        let loads = self.loads;
        let (config, model, text) = (&self.config, &mut self.model, self.text.as_str());
        self.engine.with(|rows| {
            loads.with(|loads| {
                let walk = Walk {
                    config,
                    loads,
                    text,
                };
                for row in 0..rows.len() {
                    if let (Some(item), Some(key)) = (rows.item(row), rows.key(row)) {
                        model.push(&walk, item, key.clone(), None, 0);
                    }
                }
            })
        });
    }

    fn refresh(&mut self) {
        let source = self.engine.revision();
        let expanded = self.expanded.revision();
        let reflow = self.reflow.revision();
        let checks = self.config.checked.map_or(0, |c| c.revision());
        let _ = self.selected.revision();
        if let Some(multi) = &self.multi
            && let Selection::Set(set) = &multi.selection
        {
            set.with(|_| {});
        }
        let mut top = false;
        let typed = self
            .config
            .filter_text
            .as_mut()
            .is_some_and(|text| text.update(&mut self.typed));
        if typed {
            if self.engine.is_remote() {
                self.engine.set_text(&self.typed);
            } else {
                self.text = fold(self.typed.trim());
            }
            self.overrides.clear();
            top = self.seen.is_some();
        }
        let replaced = self.seen.as_ref().is_none_or(|s| s.source != source);
        if replaced {
            let changed = self.engine.take_changes();
            // Another page of a remote source only inserts. A new query
            // replaces rows, and their loaded children with them.
            let new_rows =
                !self.engine.is_remote() || changed.updated || !changed.removed.is_empty();
            if self.seen.is_some() && new_rows {
                self.loads.update(HashMap::clear);
                top |= self.config.on_source_change == ScrollBehavior::Top;
            }
        }
        let loads = self.loads.revision();
        let rebuild = replaced
            || typed
            || self.seen.as_ref().is_some_and(|s| s.loads != loads)
            || reactive::dependencies_changed_since(&self.deps, self.epoch);
        if rebuild {
            self.epoch = reactive::current_epoch();
            self.deps = reactive::track_reads(|| self.collect()).1;
        }
        self.prune_selection();
        let relaid = rebuild
            || self
                .seen
                .as_ref()
                .is_none_or(|s| s.expanded != expanded || s.reflow != reflow);
        if relaid {
            self.reflow_rows();
        }
        let custom = self.config.check_state.is_some();
        if self.has_checks()
            && (rebuild || custom || self.seen.as_ref().is_none_or(|s| s.checks != checks))
        {
            self.refresh_checks();
        }
        self.footer = match self.engine.status() {
            Status::Loading | Status::LoadingMore => Some(Note::Loading),
            Status::Failed(message) => Some(Note::Failed(message)),
            Status::Ready => self.model.flat.is_empty().then_some(Note::Empty),
            Status::Idle => None,
        };
        if top {
            self.scroll = 0.;
            self.link.user_scrolled(Point::ZERO, self.max_offset());
        }
        self.seen = Some(Seen {
            source,
            expanded,
            loads,
            reflow,
            checks: self.config.checked.map_or(0, |c| c.revision()),
        });
        if relaid {
            self.start_loads();
        }
    }

    fn prune_selection(&mut self) {
        if self.engine.is_remote() {
            return;
        }
        let index = &self.model.index;
        if self
            .selected
            .with(|s| s.as_ref().is_some_and(|key| !index.contains_key(key)))
        {
            self.selected.set(None);
        }
        if let Some(multi) = &self.multi
            && let Selection::Set(set) = &multi.selection
            && set.with(|s| s.iter().any(|key| !index.contains_key(key)))
        {
            set.update(|s| s.retain(|key| index.contains_key(key)));
        }
    }

    fn reflow_rows(&mut self) {
        let filtering = !self.text.is_empty()
            || self.config.filter.is_some()
                && self
                    .model
                    .entries
                    .iter()
                    .any(|e| e.note.is_none() && !e.matched);
        if !filtering {
            self.overrides.clear();
        }
        self.filtering.set(filtering);
        let expanded = self.expanded;
        let (model, overrides, group) = (&mut self.model, &self.overrides, self.config.group_roots);
        expanded.with(|open| model.flatten(filtering, |k| open.contains(k), overrides, group));
        self.hovered = None;
        self.reconcile_current();
    }

    /// Drops requests of branches that closed and makes those of open ones.
    fn start_loads(&mut self) {
        // Controlled expansion can bypass set_open(). Drop inactive tickets as
        // soon as either the row or an ancestor collapses. A filter only hides
        // rows for a while, so it cancels nothing.
        let cancelled: Vec<K> = if self.filtering.get() {
            Vec::new()
        } else {
            self.loads.with(|loads| {
                loads
                    .iter()
                    .filter(|(key, load)| {
                        !matches!(load, Load::Ready(_))
                            && self
                                .row_position(key)
                                .is_none_or(|pos| !self.model.entries[self.model.flat[pos]].open)
                    })
                    .map(|(key, _)| key.clone())
                    .collect()
            })
        };
        if !cancelled.is_empty() {
            self.loads.update(|loads| {
                for key in cancelled {
                    loads.remove(&key);
                }
            });
        }
        let pending: Vec<K> = self
            .model
            .flat
            .iter()
            .map(|&i| &self.model.entries[i])
            .filter(|e| e.lazy && e.enabled && !e.loading && !e.failed && e.open)
            .map(|e| e.key.clone())
            .collect();
        for key in pending {
            self.next_ticket += 1;
            let ticket = self.next_ticket;
            self.loads.update(|m| {
                m.insert(key.clone(), Load::Pending(ticket));
            });
            let ancestors = self.ancestors(&key);
            let request = TreeLoad {
                key: key.clone(),
                ticket,
                ancestors,
                source: self.engine.source_id(),
                epoch: reactive::current_epoch(),
                loads: self.loads,
                expanded: self.expanded,
                filtering: self.filtering.clone(),
            };
            if let Some(loader) = &mut self.config.loader {
                loader(&key, request, self.dispatcher.as_ref());
            }
        }
    }

    fn refresh_checks(&mut self) {
        if let Some(state) = &self.config.check_state {
            for e in self.model.entries.iter_mut().filter(|e| e.note.is_none()) {
                e.custom = state(&e.key);
            }
        }
        // Multiple views may share one checks signal. Publishing an equivalent
        // cache would wake each view in a feedback loop.
        let checked = self.config.checked;
        let mut next = CheckSet {
            rules: checked.map_or_else(HashMap::new, |c| c.with(|set| set.rules.clone())),
            states: HashMap::with_capacity(self.model.entries.len()),
        };
        if !self.config.keep_missing && !self.engine.is_remote() {
            let index = &self.model.index;
            next.rules.retain(|k, _| index.contains_key(k));
        }
        self.model.refresh_checks(
            &mut next,
            self.config.behavior,
            self.config.check_state.is_some(),
        );
        if let Some(c) = checked
            && c.with(|set| set.rules != next.rules || set.states != next.states)
        {
            c.set(next);
        }
    }

    pub(super) fn mark(&self, i: usize) -> Option<CheckState> {
        let e = &self.model.entries[i];
        if !self.has_checks() || !e.checkable || e.note.is_some() {
            None
        } else if self.config.check_state.is_some() {
            Some(e.custom)
        } else {
            self.config.checked.map(|c| c.with(|c| c.state(&e.key)))
        }
    }

    fn toggle_check(&mut self, i: usize) {
        let row = &self.model.entries[i];
        if !row.enabled {
            return;
        }
        let Some(mark) = self.mark(i) else {
            return;
        };
        let mut on = mark != CheckState::Checked;
        let behavior = self.config.behavior;
        let value = |on| {
            if on {
                CheckState::Checked
            } else {
                CheckState::Unchecked
            }
        };
        if behavior != CheckBehavior::Custom
            && let Some(checks) = self.config.checked
        {
            let leaves = if behavior == CheckBehavior::Cascade
                && self.config.check_visible_only
                && self.filtering.get()
            {
                self.model.visible_leaves(i)
            } else {
                Vec::new()
            };
            if !leaves.is_empty() {
                let entries = &self.model.entries;
                on = checks.with(|c| {
                    leaves
                        .iter()
                        .any(|&j| c.state(&entries[j].key) != CheckState::Checked)
                });
                // Marked stale on purpose: the parents are worked out again.
                checks.update(|c| {
                    for &j in &leaves {
                        c.rules.insert(entries[j].key.clone(), on);
                    }
                });
            } else {
                let key = row.key.clone();
                let (end, before) = (row.end, row.counts);
                let model = &mut self.model;
                checks.update(|c| {
                    c.rules.insert(key.clone(), on);
                    if behavior == CheckBehavior::Independent {
                        c.states.insert(key, value(on));
                        if model.entries[i].leaf {
                            model.entries[i].counts = before.uniform(on);
                            model.propagate(c, i, before, false);
                        }
                        return;
                    }
                    // A parent gesture supersedes old descendant exceptions,
                    // even under collapsed branches. Disabled branches remain
                    // untouched.
                    for (offset, e) in model.entries[i..end].iter_mut().enumerate() {
                        if !e.enabled {
                            continue;
                        }
                        if offset > 0 {
                            c.rules.remove(&e.key);
                        }
                        e.counts = e.counts.uniform(on);
                        c.states.insert(e.key.clone(), value(on));
                    }
                    model.propagate(c, i, before, true);
                });
                if let Some(seen) = &mut self.seen {
                    seen.checks = checks.revision();
                }
            }
        }
        if let Some(cb) = &mut self.config.on_check {
            cb(&self.model.entries[i].key, on);
        }
    }

    pub(super) fn row_position(&self, key: &K) -> Option<usize> {
        // Flat indices are a sorted subsequence of the preorder traversal.
        self.model
            .flat
            .binary_search(self.model.index.get(key)?)
            .ok()
    }

    fn enabled_at(&self, pos: usize) -> bool {
        self.model.entries[self.model.flat[pos]].enabled
    }

    fn reconcile_current(&mut self) {
        let model = &self.model;
        let mut cursor = self
            .current
            .as_ref()
            .and_then(|key| model.index.get(key))
            .copied();
        // An externally collapsed subtree transfers keyboard focus to the
        // closest visible ancestor, just like clicking its disclosure.
        while let Some(i) = cursor {
            if model.entries[i].enabled && model.flat.binary_search(&i).is_ok() {
                break;
            }
            cursor = model.entries[i].parent;
        }
        self.current = cursor
            .or_else(|| {
                model
                    .flat
                    .iter()
                    .copied()
                    .find(|&i| model.entries[i].enabled)
            })
            .map(|i| model.entries[i].key.clone());
    }

    fn ancestors(&self, key: &K) -> Vec<K> {
        let entries = &self.model.entries;
        let mut ancestors = Vec::new();
        let mut parent = entries[self.model.index[key]].parent;
        while let Some(i) = parent {
            ancestors.push(entries[i].key.clone());
            parent = entries[i].parent;
        }
        ancestors
    }

    pub(super) fn set_open(&mut self, i: usize, open: bool) {
        let e = &self.model.entries[i];
        if !e.branch(i) || !e.enabled {
            return;
        }
        let (key, end, lazy) = (e.key.clone(), e.end, e.lazy);
        if self.filtering.get() {
            self.overrides.insert(key.clone(), open);
            self.reflow.update(|n| *n += 1);
        } else {
            self.expanded.update(|s| {
                if open {
                    s.insert(key.clone());
                } else {
                    s.remove(&key);
                }
            });
        }
        if !open {
            if self
                .current
                .as_ref()
                .and_then(|k| self.model.index.get(k))
                .is_some_and(|&j| j > i && j < end)
            {
                self.current = Some(key.clone());
            }
            if lazy {
                self.loads.update(|m| {
                    m.remove(&key);
                });
            }
        }
    }

    /// Asks again for what failed: the children of a note, or the top rows.
    pub(super) fn retry(&mut self, note: Option<usize>) {
        match note {
            Some(i) => {
                let key = &self.model.entries[i].key;
                self.loads.update(|m| {
                    m.remove(key);
                });
            }
            None => self.engine.retry(),
        }
    }

    pub(super) fn is_selected(&self, key: &K) -> bool {
        match &self.multi {
            Some(multi) => multi.contains(key),
            None => self.selected.with(|s| s.as_ref() == Some(key)),
        }
    }

    /// A click or Enter on the row at `pos`, with Ctrl and Shift.
    fn select(&mut self, pos: usize, modifiers: Modifiers) {
        let entries = &self.model.entries;
        let i = self.model.flat[pos];
        if !entries[i].enabled {
            return;
        }
        let key = entries[i].key.clone();
        let range = modifiers.contains(Modifiers::SHIFT);
        let toggle = modifiers.contains(Modifiers::CTRL);
        let from = self.anchor.as_ref().and_then(|k| self.row_position(k));
        if let Some(multi) = &mut self.multi {
            if range && let Some(from) = from {
                let flat = &self.model.flat;
                let keys = flat[from.min(pos)..=from.max(pos)]
                    .iter()
                    .map(|&i| &entries[i])
                    .filter(|e| e.enabled)
                    .map(|e| e.key.clone());
                multi.extend(keys, !toggle);
            } else if toggle {
                multi.toggle(key.clone());
            } else {
                multi.set_only(key.clone());
            }
        }
        if !range || self.anchor.is_none() {
            self.anchor = Some(key.clone());
        }
        self.selected.set(Some(key));
    }

    fn activate(&mut self, i: usize) {
        let e = &self.model.entries[i];
        if e.enabled
            && let Some(f) = &mut self.config.on_activate
        {
            f(&e.key);
        }
    }

    pub(super) fn row(&self, i: usize) -> TreeRow<K> {
        let e = &self.model.entries[i];
        let checks = self.has_checks();
        TreeRow {
            key: e.key.clone(),
            label: e.label.clone(),
            depth: e.depth,
            branch: e.branch(i),
            current: self.current.as_ref() == Some(&e.key),
            selected: self.is_selected(&e.key),
            expanded: e.open,
            disabled: !e.enabled,
            loading: e.loading,
            checked: self.mark(i),
            checked_count: if checks { e.counts.on } else { 0 },
            leaf_count: if checks {
                e.counts.on + e.counts.off
            } else {
                0
            },
        }
    }

    /// Rows on screen, the state of the top rows included.
    pub(super) fn count(&self) -> usize {
        self.model.flat.len() + usize::from(self.footer.is_some())
    }

    /// The top of a row, from the top of the content.
    pub(super) fn top(&self, pos: usize) -> f64 {
        let groups = self.model.dividers.partition_point(|&d| d <= pos);
        self.geo.inset + pos as f64 * self.geo.row + groups as f64 * self.geo.gap
    }

    /// The first row that ends below `y`.
    fn first_below(&self, y: f64) -> usize {
        let (mut low, mut high) = (0, self.count());
        while low < high {
            let mid = (low + high) / 2;
            if self.top(mid) + self.geo.row <= y {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        low
    }

    fn row_at(&self, b: Rect, y: f64) -> Option<usize> {
        let y = y - b.y0 + self.scroll;
        let pos = self.first_below(y);
        (pos < self.count() && y >= self.top(pos)).then_some(pos)
    }

    pub(super) fn content_height(&self) -> f64 {
        match self.count() {
            0 => 0.,
            n => self.top(n - 1) + self.geo.row + self.geo.inset,
        }
    }

    fn max_offset(&self) -> Point {
        Point::new(0., (self.content_height() - self.height).max(0.))
    }

    pub(super) fn range(&self) -> std::ops::Range<usize> {
        let first = self.first_below(self.scroll);
        let mut last = first;
        while last < self.count() && self.top(last) < self.scroll + self.height {
            last += 1;
        }
        first..last
    }

    /// `icon` is whether the row has one: a row without it keeps no room.
    pub(super) fn parts(&self, b: Rect, pos: usize, depth: usize, icon: bool) -> Parts {
        let g = self.geo;
        let y = b.y0 + self.top(pos) - self.scroll;
        let row = Rect::new(b.x0 + g.inset, y, b.x1 - g.inset, y + g.row);
        let column = |x: f64, shown: bool| {
            let width = if shown { g.slot } else { 0. };
            Rect::new(x, row.y0, x + width, row.y1)
        };
        let arrow = column(row.x0 + g.inset + depth as f64 * g.slot, true);
        let check = column(arrow.x1, self.has_checks());
        let icon = column(check.x1, icon);
        let label = Rect::new(
            (icon.x1 + g.label_gap).min(row.x1),
            row.y0,
            (row.x1 - g.pad).max(icon.x1 + g.label_gap).min(row.x1),
            row.y1,
        );
        Parts {
            row,
            arrow,
            check,
            icon,
            label,
        }
    }

    pub(super) fn font(&self, theme: &Theme, depth: usize) -> FontSpec {
        let weight: FontWeight = if self.config.group_roots && depth == 0 {
            theme.typography.label.weight
        } else {
            theme.typography.body.weight
        };
        FontSpec {
            weight,
            ..Default::default()
        }
    }

    /// Mounts the views of the rows in sight and fits their labels.
    fn place(&mut self, cx: &mut TreeLayoutCx<'_>, bounds: Rect) {
        let mut fitted = std::mem::take(&mut self.fitted);
        let theme = *cx.theme();
        let views = self.config.render.is_some() || self.config.trailing.is_some();
        let mut realized = HashMap::new();
        let mut ids = Vec::new();
        for pos in self.range() {
            let Some(&i) = self.model.flat.get(pos) else {
                continue;
            };
            let e = &self.model.entries[i];
            if e.note.is_some() {
                continue;
            }
            let parts = self.parts(bounds, pos, e.depth, e.icon.is_some());
            let mut label = parts.label;
            if views {
                let row = self.row(i);
                let mounted = match self.mounted.remove(&row.key) {
                    Some(mounted) if mounted.row == row => mounted,
                    _ => {
                        let mut mount = |render: &Option<super::RowBuilder<K>>| {
                            render.as_ref().map(|render| {
                                cx.mount_child(|| render(row.clone()).enabled(!row.disabled))
                            })
                        };
                        Mounted {
                            content: mount(&self.config.render),
                            trailing: mount(&self.config.trailing),
                            row: row.clone(),
                        }
                    }
                };
                if let Some(id) = mounted.trailing {
                    let max = Size::new(label.width(), parts.row.height());
                    let size = cx.measure_child(id, BoxConstraints::new(Size::ZERO, max));
                    let x = label.x1 - size.width;
                    let y = parts.row.center().y - size.height / 2.;
                    cx.arrange_child(id, Rect::from_origin_size((x, y), size));
                    if size.width > 0. {
                        label.x1 = (x - self.geo.label_gap).max(label.x0);
                    }
                }
                if let Some(id) = mounted.content {
                    cx.measure_child(id, BoxConstraints::tight(label.size()));
                    cx.arrange_child(id, label);
                }
                ids.extend(mounted.content);
                ids.extend(mounted.trailing);
                realized.insert(row.key.clone(), mounted);
            }
            if self.config.render.is_none() {
                let e = &self.model.entries[i];
                let font = self.font(&theme, e.depth);
                let size = f64::from(theme.typography.body.size);
                let width = label.width();
                let fit = fitted.remove(&i).filter(|f| {
                    f.width == width
                        && f.size == size
                        && f.weight == font.weight
                        && f.full == e.label
                });
                let fit = fit.unwrap_or_else(|| {
                    let measure = |s: &str| cx.measure_text_styled(s, size, &font).width;
                    Fitted {
                        shown: trim_line(
                            &e.label,
                            width,
                            TextTrimming::CharacterEllipsis,
                            &measure,
                        ),
                        full: e.label.clone(),
                        weight: font.weight,
                        width,
                        size,
                    }
                });
                self.fitted.insert(i, fit);
            }
        }
        cx.realize(ids);
        self.mounted = realized;
    }

    fn scroll_to_show(&mut self, pos: usize) {
        let top = self.top(pos);
        self.scroll = self
            .scroll
            .min(top - self.geo.inset)
            .max(top + self.geo.row + self.geo.inset - self.height)
            .clamp(0., self.max_offset().y);
        self.link
            .user_scrolled(Point::new(0., self.scroll), self.max_offset());
    }

    fn key_down(&mut self, key: Key, modifiers: Modifiers) -> bool {
        let Some(mut p) = self.current.as_ref().and_then(|k| self.row_position(k)) else {
            let failed = matches!(self.footer, Some(Note::Failed(_)));
            if failed && matches!(key, Key::Enter | Key::Space) {
                self.retry(None);
                return true;
            }
            return false;
        };
        let i = self.model.flat[p];
        let (branch, open, failed, end, parent) = {
            let e = &self.model.entries[i];
            (e.branch(i), e.open, e.failed, e.end, e.parent)
        };
        let page = (self.height / self.geo.row).floor().max(1.) as usize;
        let by = match key {
            Key::Home => Some(Move::Home),
            Key::End => Some(Move::End),
            Key::Up => Some(Move::Up),
            Key::Down => Some(Move::Down),
            Key::PageUp => Some(Move::PageUp),
            Key::PageDown => Some(Move::PageDown),
            _ => None,
        };
        let from = p;
        if let Some(by) = by {
            let len = self.model.flat.len();
            p = step(Some(p), by, page, len, |pos| self.enabled_at(pos)).unwrap_or(p);
        } else {
            match key {
                Key::Space => self.toggle_check(i),
                Key::Enter => {
                    self.select(p, modifiers);
                    self.activate(i);
                }
                Key::Left if open => self.set_open(i, false),
                Key::Left => {
                    if let Some(parent) = parent {
                        p = self.model.flat.binary_search(&parent).unwrap_or(p);
                    }
                }
                // A failed branch has no children: the note follows it.
                Key::Right if open && failed => self.retry(Some(i + 1)),
                Key::Right if branch && !open => self.set_open(i, true),
                Key::Right if branch => {
                    p = (p + 1..self.model.flat.len())
                        .take_while(|&pos| self.model.flat[pos] < end)
                        .find(|&pos| self.enabled_at(pos))
                        .unwrap_or(p);
                }
                _ => return false,
            }
        }
        self.current = Some(self.model.entries[self.model.flat[p]].key.clone());
        if by.is_some() && self.multi.is_some() && modifiers.contains(Modifiers::SHIFT) {
            if self.anchor.is_none() {
                self.anchor = Some(self.model.entries[self.model.flat[from]].key.clone());
            }
            self.select(p, modifiers);
        }
        self.scroll_to_show(p);
        true
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> Widget for TreeWidget<T, K> {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        self.strings = Strings::new(localization);
    }
    fn child_clip(&self, b: Rect, _: usize) -> Option<ChildClip> {
        Some(ChildClip::rect(b.inset(-1.)))
    }
    fn hit_test_overlay(&self, b: Rect, p: Point) -> bool {
        self.bar.hit_track(b, p, self.scroll, self.content_height())
    }
    fn claims_touch_drag(&self, p: Point, _: f64, _: f64, b: Rect) -> bool {
        self.bar.hit_thumb(b, p, self.scroll, self.content_height())
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (_, mut reads) = self.link.poll();
        let ((), more) = reactive::track_reads(|| self.refresh());
        reads.extend(more);
        reads.extend(self.deps.iter().copied());
        (true, reads)
    }

    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        self.geo = Geo::new(cx.theme(), self.config.row_height);
        c.constrain(UNBOUNDED)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        self.geo = Geo::new(cx.theme(), self.config.row_height);
        self.height = bounds.height();
        let size = f64::from(cx.theme().typography.body.size);
        self.retry_width = cx.measure_text(&self.strings.retry, size).width;
        let mut offset = Point::new(0., self.scroll);
        self.link.restore(&mut offset);
        let max = self.max_offset();
        self.scroll = offset.y.clamp(0., max.y);
        self.place(cx, bounds);
        let next = self
            .link
            .requested(Point::new(0., self.scroll), max, |reveal| match reveal {
                Reveal::Key(key) => {
                    let pos = self
                        .model
                        .index
                        .get(key.get::<K>()?)
                        .and_then(|i| self.model.flat.binary_search(i).ok())?;
                    let groups = self.model.dividers.partition_point(|&d| d <= pos);
                    let top =
                        self.geo.inset + pos as f64 * self.geo.row + groups as f64 * self.geo.gap;
                    let y = self
                        .scroll
                        .min(top - self.geo.inset)
                        .max(top + self.geo.row + self.geo.inset - self.height);
                    Some(Point::new(0., y))
                }
                Reveal::View(node) => {
                    let target = cx.descendant_bounds(node)?;
                    Some(reveal_offset(Point::new(0., self.scroll), bounds, target))
                }
            });
        if let Some(next) = next {
            let next = next.y.clamp(0., max.y);
            if next != self.scroll {
                self.scroll = next;
                self.place(cx, bounds);
            }
        }
        self.link.publish(Point::new(0., self.scroll), max);
        if self.engine.has_more() && self.range().end >= self.model.flat.len() {
            self.engine.load_more();
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, b: Rect, state: NodeFlags) {
        self.paint_rows(cx, b, state);
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, b: Rect, _: NodeFlags) {
        self.bar.paint(cx, b, self.scroll, self.content_height());
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, b: Rect, state: NodeFlags) -> Propagation {
        let max = self.max_offset();
        match self
            .bar
            .handle_event(event, b, self.scroll, self.content_height())
        {
            ScrollbarOutcome::Consumed(value) => {
                if let Some(y) = value {
                    self.scroll = y;
                    self.link.user_scrolled(Point::new(0., y), max);
                    self.hovered = None;
                    cx.request_layout();
                }
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            _ => {}
        }
        if let Some((_, dy)) = event.scroll_delta(self.geo.row * 2.) {
            let next = (self.scroll - dy).clamp(0., max.y);
            if next != self.scroll {
                self.scroll = next;
                self.link.user_scrolled(Point::new(0., next), max);
                self.hovered = None;
                cx.request_layout();
                return Propagation::Stop;
            }
        }
        match *event {
            Event::PointerMove { pos, .. } => {
                let next = self.row_at(b, pos.y).map(|p| {
                    let depth = self
                        .model
                        .flat
                        .get(p)
                        .map_or(0, |&i| self.model.entries[i].depth);
                    (p, self.parts(b, p, depth, false).check.contains(pos))
                });
                if next != self.hovered {
                    self.hovered = next;
                    cx.request_paint();
                }
                return Propagation::Continue;
            }
            Event::PointerLeave => {
                self.hovered = None;
                cx.request_paint();
                return Propagation::Continue;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                click_count,
                modifiers,
            } => {
                let Some(p) = self.row_at(b, pos.y) else {
                    return Propagation::Continue;
                };
                let Some(&i) = self.model.flat.get(p) else {
                    if matches!(self.footer, Some(Note::Failed(_))) {
                        self.retry(None);
                    }
                    return Propagation::Stop;
                };
                if let Some(Note::Failed(_)) = self.model.entries[i].note {
                    self.retry(Some(i));
                }
                let e = &self.model.entries[i];
                if !e.enabled {
                    return Propagation::Stop;
                }
                let (branch, open) = (e.branch(i), e.open);
                let parts = self.parts(b, p, e.depth, e.icon.is_some());
                self.current = Some(e.key.clone());
                if parts.arrow.contains(pos) && branch {
                    self.set_open(i, !open);
                } else if parts.check.contains(pos) {
                    self.toggle_check(i);
                } else {
                    self.select(p, modifiers);
                    if self.config.toggle_on_label_click {
                        self.toggle_check(i);
                    }
                    let clicks = if self.config.activate_on_click { 1 } else { 2 };
                    if click_count == clicks {
                        self.activate(i);
                    }
                }
                // Custom and trailing views show the row's state.
                cx.request_layout();
            }
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                if !self.key_down(key, modifiers) {
                    return Propagation::Continue;
                }
                cx.request_layout();
            }
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Tree);
        if self.multi.is_some() {
            node.set_multiselectable();
        }
        Some(node)
    }
    #[cfg(feature = "a11y")]
    fn find_virtual_items(&self, role: sagui_core::accesskit::Role, name: &str) -> Vec<usize> {
        if role != sagui_core::accesskit::Role::TreeItem {
            return Vec::new();
        }
        self.model
            .flat
            .iter()
            .enumerate()
            .filter(|&(_, &i)| {
                let e = &self.model.entries[i];
                e.note.is_none() && e.label == name
            })
            .map(|(pos, _)| pos)
            .collect()
    }
    #[cfg(feature = "a11y")]
    fn reveal_virtual_item(&mut self, pos: usize) {
        self.scroll_to_show(pos);
    }
    #[cfg(feature = "a11y")]
    fn semantic_children(&self, b: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        self.describe(b)
    }
    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        use sagui_core::accesskit::Action;
        if key == "footer" {
            self.retry(None);
            return;
        }
        let note = key.starts_with('s');
        let Ok(id) = key.trim_start_matches('s').parse::<u64>() else {
            return;
        };
        let Some(i) = self
            .range()
            .filter_map(|pos| self.model.flat.get(pos).copied())
            .find(|&i| {
                let e = &self.model.entries[i];
                e.identity == id && e.note.is_some() == note
            })
        else {
            return;
        };
        match action {
            Action::Click if note => self.retry(Some(i)),
            Action::Expand => self.set_open(i, true),
            Action::Collapse => self.set_open(i, false),
            Action::Click if self.mark(i).is_some() => self.toggle_check(i),
            Action::Click => {
                if let Ok(pos) = self.model.flat.binary_search(&i) {
                    self.select(pos, Modifiers::empty());
                }
                if self.config.activate_on_click {
                    self.activate(i);
                }
            }
            _ => return,
        }
        cx.request_layout();
    }
}
