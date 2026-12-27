//! What the tree keeps between frames: following the source and the signals,
//! placing rows and handling input.

use super::reorder::TreeReorder;
use super::{
    CheckBehavior, CheckState, Options, ScrollBehavior,
    items::TreeItems,
    model::{Model, Note, RowData},
    motion::{Motion, Toggle},
};
use crate::{
    engine::{Move, Status, step},
    fold::fold,
    rich_text::{TextTrimming, trim_line},
    scroll::{Reveal, ScrollLink, ScrollbarOutcome, VScrollbar, reveal_offset},
};
use rustc_hash::FxHashSet;
use sagui_core::{
    animation::RevealFrame,
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, Size, Vec2},
    host::ui_dispatcher,
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    platform::UiDispatcher,
    reactive::{self, ReactiveProp, RwSignal, signal},
    render::PaintCx,
    style::{FontSpec, FontWeight, Theme},
    tree::{ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, Widget},
};
use std::{cell::Cell, rc::Rc};

/// The size of a tree whose parent does not say how big to be.
const UNBOUNDED: Size = Size::new(300., 240.);

/// Sizes taken from the theme at the last layout, for paint and input.
#[derive(Clone, Copy, Default, PartialEq)]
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
    pub check: f64,
    /// Room for the scrollbar while the rows scroll.
    pub gutter: f64,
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
            gutter: crate::chrome::scrollbar_gutter(theme),
            check: f64::from(theme.check.size),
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

/// What shortened labels depend on, besides the rows themselves.
type Placed = (std::ops::Range<usize>, f64, f64, Geo, u64);

struct Mounted {
    row: RowData,
    content: Option<NodeId>,
    trailing: Option<NodeId>,
}

impl Mounted {
    fn views(&self) -> impl Iterator<Item = NodeId> {
        [self.content, self.trailing].into_iter().flatten()
    }
}

struct Seen {
    source: u64,
    expanded: u64,
    loads: u64,
    checks: u64,
    reflow: u64,
}

pub(super) struct TreeWidget {
    clicks: crate::clicks::Clicks,
    pub(super) options: Options,
    pub(super) items: Box<dyn TreeItems>,
    /// Where a Shift range starts. This and every other index is an entry of the
    /// model, translated after each walk.
    anchor: Option<usize>,
    pub(super) reorder: Option<Box<dyn TreeReorder>>,
    next_ticket: u64,
    pub(super) model: Model,
    /// Branches opened or closed by hand while a filter lasts.
    overrides: sagui_core::map::Map<usize, bool>,
    /// Bumped to lay the rows out again after `overrides` changed.
    reflow: RwSignal<u64>,
    filtering: Rc<Cell<bool>>,
    filter_text: Option<ReactiveProp<String>>,
    /// The search text as typed.
    typed: String,
    /// What the last walk of the items read, and when.
    deps: FxHashSet<SignalId>,
    epoch: u64,
    seen: Option<Seen>,
    dispatcher: Option<UiDispatcher>,
    /// The state of loading the top rows, shown after the last one.
    pub(super) footer: Option<Note>,
    /// A state for a view of the application, in place of the footer's note,
    /// and that view once mounted.
    own: Option<Note>,
    own_view: Option<(Note, NodeId)>,
    pub(super) current: Option<usize>,
    pub(super) scroll: f64,
    pub(super) height: f64,
    pub(super) bar: VScrollbar,
    link: ScrollLink,
    mounted: sagui_core::map::Map<usize, Mounted>,
    pub(super) motion: Motion,
    /// The row of each mounted view, kept while rows move.
    view_rows: Vec<usize>,
    /// Children from this one on are views of rows that are leaving.
    leaving: usize,
    /// Set while the shortened labels are up to date.
    placed: Option<Placed>,
    /// A sample as last measured. It differs under another text measurer.
    text_probe: Size,
    /// Shortened labels of the realized rows.
    pub(super) fitted: sagui_core::map::Map<usize, Fitted>,
    /// The row under the pointer, and whether it is on the check box.
    pub(super) hovered: Option<(usize, bool)>,
    pub(super) geo: Geo,
    pub(super) strings: Strings,
    pub(super) retry_width: f64,
    /// The font size `retry_width` was measured at.
    retry_size: f64,
}

/// The keys of a tree that keeps several rows, as a list has them. Set by
/// `selected_many`, so that other trees link none of it.
pub(super) type SeveralKeys = fn(&mut TreeWidget, Key, Modifiers) -> bool;

pub(super) fn several_keys(tree: &mut TreeWidget, key: Key, modifiers: Modifiers) -> bool {
    if matches!(key, Key::Char('a' | 'A'))
        && modifiers.intersects(Modifiers::CTRL | Modifiers::META)
    {
        // Every row on screen.
        let shown: Vec<usize> = (0..tree.model.flat.len())
            .filter(|&pos| tree.enabled_at(pos))
            .map(|pos| tree.model.flat[pos])
            .collect();
        if let Some(&first) = shown.first() {
            let on = tree.current.unwrap_or(first);
            tree.items.select(on, true, Some(&shown));
        }
        return true;
    }
    let Some((i, pos)) = tree.current.and_then(|i| Some((i, tree.row_position(i)?))) else {
        return false;
    };
    match key {
        // Without a box to tick, Space takes the row in or out.
        Key::Space if tree.mark(i).is_none() => tree.select(pos, Modifiers::CTRL),
        // A plain Enter on a selected row keeps the others.
        Key::Enter if modifiers.is_empty() && tree.items.is_selected(i) => {
            tree.activate(i);
            tree.expand_clicked(i);
        }
        _ => return false,
    }
    true
}

pub(super) fn insert(
    mut options: Options,
    items: Box<dyn TreeItems>,
    tree: &mut UiTree,
    modifiers: sagui_core::tree::Modifiers,
    reorder: Option<Box<dyn TreeReorder>>,
) -> NodeId {
    let strings = tree
        .language_tag()
        .map(|_| Strings::new(tree.localization()))
        .unwrap_or_default();
    let id = tree.insert_widget(
        TreeWidget {
            filter_text: options.filter_text.take(),
            link: ScrollLink::new(options.scroll_handle),
            options,
            items,
            anchor: None,
            reorder,
            next_ticket: 0,
            model: Model::default(),
            overrides: sagui_core::map::Map::default(),
            reflow: signal(0),
            filtering: Rc::default(),
            typed: String::new(),
            deps: FxHashSet::default(),
            epoch: 0,
            seen: None,
            dispatcher: ui_dispatcher(),
            footer: None,
            own: None,
            own_view: None,
            current: None,
            scroll: 0.,
            height: 0.,
            bar: VScrollbar::default(),
            mounted: sagui_core::map::Map::default(),
            motion: Motion::default(),
            view_rows: Vec::new(),
            leaving: usize::MAX,
            placed: None,
            fitted: sagui_core::map::Map::default(),
            hovered: None,
            clicks: Default::default(),
            geo: Geo::default(),
            strings,
            retry_width: 0.,
            text_probe: Size::ZERO,
            retry_size: 0.,
        },
        Default::default(),
    );
    modifiers.apply(tree, id)
}

impl TreeWidget {
    /// Whether the row of `i` is drawn by a mounted view of the application.
    pub(super) fn has_view(&self, i: usize) -> bool {
        self.mounted.get(&i).is_some_and(|m| m.content.is_some())
    }

    pub(super) fn has_checks(&self) -> bool {
        self.options.has_checks
    }

    /// Walks the source again, and follows the rows that are remembered.
    fn collect(&mut self) {
        self.model.entries.clear();
        self.items.collect(&mut self.model);
        let items = &self.items;
        let moved = |i| items.moved(i);
        self.motion.moved(moved);
        self.current = self.current.and_then(moved);
        self.anchor = self.anchor.and_then(moved);
        self.overrides = std::mem::take(&mut self.overrides)
            .into_iter()
            .filter_map(|(i, open)| Some((moved(i)?, open)))
            .collect();
        self.mounted = std::mem::take(&mut self.mounted)
            .into_iter()
            .filter_map(|(i, views)| Some((moved(i)?, views)))
            .collect();
        self.fitted.clear();
    }

    fn refresh(&mut self) {
        let source = self.items.revision();
        let expanded = self.items.expanded_revision();
        let reflow = self.reflow.revision();
        let checks = self.items.checks_revision();
        self.items.watch_selection();
        let mut top = false;
        let typed = self
            .filter_text
            .as_mut()
            .is_some_and(|text| text.update(&mut self.typed));
        if typed {
            if self.items.is_remote() {
                self.items.search(&self.typed);
            } else {
                self.model.text = fold(self.typed.trim());
            }
            self.overrides.clear();
            top = self.seen.is_some();
        }
        let replaced = self.seen.as_ref().is_none_or(|s| s.source != source);
        if typed || replaced {
            self.motion.stop();
        }
        if replaced {
            let new_rows = self.items.replaced();
            if self.seen.is_some() && new_rows {
                self.items.clear_loads();
                top |= self.options.on_source_change == ScrollBehavior::Top;
            }
        }
        let loads = self.items.loads_revision();
        let rebuild = replaced
            || typed
            || self.seen.as_ref().is_some_and(|s| s.loads != loads)
            || reactive::dependencies_changed_since(&self.deps, self.epoch);
        if rebuild {
            self.epoch = reactive::current_epoch();
            self.deps = reactive::track_reads(|| self.collect()).1;
        }
        self.items.prune_selection();
        let relaid = rebuild
            || self
                .seen
                .as_ref()
                .is_none_or(|s| s.expanded != expanded || s.reflow != reflow);
        if relaid {
            self.placed = None;
            self.reflow_rows();
            self.rows_changed();
        }
        let custom = self.options.custom_marks;
        if self.has_checks()
            && (rebuild || custom || self.seen.as_ref().is_none_or(|s| s.checks != checks))
        {
            self.refresh_checks();
        }
        self.footer = match self.items.status() {
            Status::Loading | Status::LoadingMore => Some(Note::Loading),
            Status::Failed(message) => Some(Note::Failed(message)),
            Status::Ready => self.model.flat.is_empty().then_some(Note::Empty),
            Status::Idle => None,
        };
        let (views, rows) = (&self.options.status, self.model.flat.len());
        self.own = self.footer.take_if(|note| {
            rows == 0
                && match note {
                    Note::Empty => views.empty.is_some(),
                    Note::Loading => views.loading.is_some(),
                    Note::Failed(_) => views.failed.is_some(),
                }
        });
        if top {
            self.scroll = 0.;
            self.link.user_scrolled(Point::ZERO, self.max_offset());
        }
        self.seen = Some(Seen {
            source,
            expanded,
            loads,
            reflow,
            checks: self.items.checks_revision(),
        });
        if relaid {
            self.start_loads();
        }
    }

    fn reflow_rows(&mut self) {
        let filtering = !self.model.text.is_empty()
            || self.options.has_filter
                && self
                    .model
                    .entries
                    .iter()
                    .any(|e| e.note.is_none() && !e.matched);
        if !filtering {
            self.overrides.clear();
        }
        self.filtering.set(filtering);
        let (model, overrides, group) =
            (&mut self.model, &self.overrides, self.options.group_roots);
        self.items
            .with_expanded(&mut |open| model.flatten(filtering, open, overrides, group));
        self.hovered = None;
        self.reconcile_current();
    }

    /// Drops requests of branches that closed and makes those of open ones.
    fn start_loads(&mut self) {
        // Controlled expansion can bypass set_open(). Drop inactive tickets as
        // soon as either the row or an ancestor collapses. A filter only hides
        // rows for a while, so it cancels nothing.
        if !self.filtering.get() {
            let model = &self.model;
            self.items
                .cancel_loads(&|i| model.entries[i].open && model.flat.binary_search(&i).is_ok());
        }
        let pending: Vec<usize> = self
            .model
            .flat
            .iter()
            .copied()
            .filter(|&i| {
                let e = &self.model.entries[i];
                e.lazy && e.enabled && !e.loading && !e.failed && e.open
            })
            .collect();
        for i in pending {
            self.next_ticket += 1;
            let ancestors = std::iter::successors(self.model.entries[i].parent, |&p| {
                self.model.entries[p].parent
            })
            .collect::<Vec<_>>();
            self.items.start_load(
                i,
                self.next_ticket,
                &ancestors,
                self.filtering.clone(),
                self.dispatcher.as_ref(),
            );
        }
    }

    fn refresh_checks(&mut self) {
        let rules = if self.options.custom_marks {
            for (i, e) in self.model.entries.iter_mut().enumerate() {
                if let Some(mark) = self.items.custom_mark(i) {
                    e.mark = mark;
                }
            }
            Vec::new()
        } else {
            self.items.rules(self.model.entries.len())
        };
        self.model.refresh_checks(&rules, self.options.behavior);
        self.items.publish_checks(&self.model);
    }

    pub(super) fn mark(&self, i: usize) -> Option<CheckState> {
        let e = &self.model.entries[i];
        (self.has_checks() && e.checkable && e.note.is_none()).then_some(e.mark)
    }

    fn toggle_check(&mut self, i: usize) {
        if !self.model.entries[i].enabled {
            return;
        }
        let Some(mark) = self.mark(i) else {
            return;
        };
        let mut on = mark != CheckState::Checked;
        let behavior = self.options.behavior;
        if behavior != CheckBehavior::Custom {
            let leaves = if behavior == CheckBehavior::Cascade
                && self.options.check_visible_only
                && self.filtering.get()
                // With no match below it, a row stands for all it holds, what
                // is still to be loaded included.
                && self.model.entries[i].child_shown
            {
                self.model.visible_leaves(i)
            } else {
                Vec::new()
            };
            let model = &mut self.model;
            if !leaves.is_empty() {
                on = leaves
                    .iter()
                    .any(|&j| model.entries[j].mark != CheckState::Checked);
                // Marked stale on purpose: the parents are worked out again.
                self.items.apply_checks(&mut |emit| {
                    for &j in &leaves {
                        emit(j, Some(Some(on)), None);
                    }
                });
            } else {
                let revision = self
                    .items
                    .apply_checks(&mut |emit| model.gesture(i, on, behavior, emit));
                if let Some(seen) = &mut self.seen {
                    seen.checks = revision;
                }
            }
        }
        self.items.on_check(i, on);
    }

    pub(super) fn row_position(&self, i: usize) -> Option<usize> {
        // Flat indices are a sorted subsequence of the preorder traversal.
        self.model.flat.binary_search(&i).ok()
    }

    fn enabled_at(&self, pos: usize) -> bool {
        self.model.entries[self.model.flat[pos]].enabled
    }

    fn reconcile_current(&mut self) {
        let model = &self.model;
        let mut cursor = self.current;
        // An externally collapsed subtree transfers keyboard focus to the
        // closest visible ancestor, just like clicking its disclosure.
        while let Some(i) = cursor {
            if model.entries[i].enabled && model.flat.binary_search(&i).is_ok() {
                break;
            }
            cursor = model.entries[i].parent;
        }
        self.current = cursor.or_else(|| {
            model
                .flat
                .iter()
                .copied()
                .find(|&i| model.entries[i].enabled)
        });
    }

    /// Remembers the rows as they are, so that the branch the user is about to
    /// toggle can slide from them.
    fn remember(&mut self, i: usize, open: bool, by_key: bool) {
        // A key held down is faster than the rows.
        if (by_key && self.motion.reveal.is_running()) || self.filtering.get() {
            self.motion.stop();
            return;
        }
        let flat = &self.model.flat;
        let Ok(pos) = flat.binary_search(&i) else {
            return;
        };
        let end = self.model.entries[i].end;
        let below = flat.partition_point(|&j| j < end);
        let bottom = self.scroll + self.height;
        let leaving = if open {
            Vec::new()
        } else {
            (pos + 1..below)
                .take_while(|&p| self.top(p) < bottom)
                .map(|p| flat[p])
                .collect()
        };
        self.motion.toggle = Some(Toggle {
            branch: i,
            open,
            rows: flat.len(),
            after: flat.get(below).copied(),
            leaving,
        });
    }

    /// Starts the movement of a toggled branch once its rows are in. Any other
    /// change of the rows jumps.
    fn rows_changed(&mut self) {
        let Some(toggle) = self.motion.toggle.take() else {
            self.motion.stop();
            return;
        };
        let flat = &self.model.flat;
        let Ok(pos) = flat.binary_search(&toggle.branch) else {
            self.motion.stop();
            return;
        };
        let first = pos + 1;
        let count = if toggle.open {
            flat.len().checked_sub(toggle.rows)
        } else {
            toggle.rows.checked_sub(flat.len())
        };
        let entry = &self.model.entries[toggle.branch];
        match count {
            // The loading row is not there yet.
            Some(0) if toggle.open && (entry.lazy || entry.loading) => {
                self.motion.toggle = Some(toggle);
            }
            // One block of rows and nothing else came or went.
            Some(count)
                if count > 0
                    && flat
                        .get(first + if toggle.open { count } else { 0 })
                        .copied()
                        == toggle.after
                    && self.scroll <= self.max_offset().y =>
            {
                let height = count as f64 * self.geo.row;
                if !toggle.open {
                    self.motion.ghosts = toggle.leaving;
                }
                self.motion
                    .start(first, count, height, self.height, toggle.open);
            }
            _ => self.motion.stop(),
        }
    }

    /// The rows out of the layout's sight that are drawn while rows move: those
    /// that were in view before a branch above them opened.
    pub(super) fn displaced(&self, frame: &RevealFrame) -> std::ops::Range<usize> {
        if frame.count == 0 {
            return 0..0;
        }
        let from = (frame.first + frame.count).max(self.range().end);
        let rows = (self.height / self.geo.row).ceil() as usize + 1;
        from..(frame.first + frame.count + rows)
            .min(self.count())
            .max(from)
    }

    pub(super) fn set_open(&mut self, i: usize, open: bool) {
        self.open_branch(i, open, false);
    }

    fn open_branch(&mut self, i: usize, open: bool, by_key: bool) {
        let e = &self.model.entries[i];
        if !e.branch(i) || !e.enabled {
            return;
        }
        let (end, lazy) = (e.end, e.lazy);
        if e.open != open {
            self.remember(i, open, by_key);
        }
        if self.filtering.get() {
            self.overrides.insert(i, open);
            self.reflow.update(|n| *n += 1);
        } else {
            self.items.set_expanded(i, open);
        }
        if !open {
            if self.current.is_some_and(|j| j > i && j < end) {
                self.current = Some(i);
            }
            if lazy {
                self.items.drop_load(i);
            }
        }
    }

    /// Asks again for what failed: the children above a note, or the top rows.
    pub(super) fn retry(&mut self, note: Option<usize>) {
        match note.and_then(|i| self.model.entries[i].parent) {
            Some(branch) => self.items.drop_load(branch),
            None => self.items.retry(),
        }
    }

    /// A click or Enter on the row at `pos`, with Ctrl and Shift.
    fn select(&mut self, pos: usize, modifiers: Modifiers) {
        let entries = &self.model.entries;
        let i = self.model.flat[pos];
        if !entries[i].enabled {
            return;
        }
        let range = modifiers.contains(Modifiers::SHIFT);
        let toggle = modifiers.intersects(Modifiers::CTRL | Modifiers::META);
        let from = self.anchor.and_then(|k| self.row_position(k));
        let keys = from
            .filter(|_| range && self.items.is_multiple())
            .map(|from| {
                self.model.flat[from.min(pos)..=from.max(pos)]
                    .iter()
                    .copied()
                    .filter(|&i| entries[i].enabled)
                    .collect::<Vec<_>>()
            });
        if !range || self.anchor.is_none() {
            self.anchor = Some(i);
        }
        self.items.select(i, toggle, keys.as_deref());
    }

    fn activate(&mut self, i: usize) {
        if self.model.entries[i].enabled {
            self.items.activate(i);
        }
    }

    pub(super) fn row(&self, i: usize) -> RowData {
        let e = &self.model.entries[i];
        let checks = self.has_checks();
        RowData {
            label: e.label.clone(),
            depth: e.depth,
            branch: e.branch(i),
            current: self.current == Some(i),
            selected: self.items.is_selected(i),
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

    /// Moving rows are drawn below here: the end of the toggled branch's row.
    pub(super) fn moving_top(&self, b: Rect, frame: &RevealFrame) -> f64 {
        b.y0 + self.top(frame.first.saturating_sub(1)) + self.geo.row - self.scroll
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

    pub(super) fn row_at(&self, b: Rect, y: f64) -> Option<usize> {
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

    pub(super) fn is_filtering(&self) -> bool {
        self.filtering.get()
    }

    pub(super) fn on_scrollbar(&self, b: Rect, p: Point) -> bool {
        self.bar.hit_track(b, p, self.scroll, self.content_height())
    }

    pub(super) fn scroll_by_user(&mut self, y: f64) -> bool {
        let max = self.max_offset();
        let y = y.clamp(0., max.y);
        if y == self.scroll {
            return false;
        }
        self.scroll = y;
        self.link.user_scrolled(Point::new(0., y), max);
        self.hovered = None;
        true
    }

    /// What `expand_on_click` adds to a click on a row's name.
    fn expand_clicked(&mut self, i: usize) {
        if self.options.expand_on_click {
            let open = self.model.entries[i].open;
            self.set_open(i, !open);
        }
    }

    pub(super) fn max_offset(&self) -> Point {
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
        let room = if self.content_height() > self.height + 0.5 {
            g.gutter
        } else {
            0.
        };
        let row = Rect::new(b.x0 + g.inset, y, b.x1 - g.inset - room, y + g.row);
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
        let weight: FontWeight = if self.options.group_roots && depth == 0 {
            theme.typography.label.weight
        } else {
            theme.typography.body.weight
        };
        FontSpec::new(Default::default(), weight)
    }

    /// Shortens the label of `i` to `width`, or keeps the one from `before`.
    fn fit_label(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        theme: &Theme,
        i: usize,
        width: f64,
        before: &mut sagui_core::map::Map<usize, Fitted>,
    ) {
        let e = &self.model.entries[i];
        let font = self.font(theme, e.depth);
        let size = f64::from(theme.typography.body.size);
        let fit = before.remove(&i).filter(|f| {
            f.width == width && f.size == size && f.weight == font.weight && f.full == e.label
        });
        let fit = fit.unwrap_or_else(|| {
            let measure = |s: &str| cx.measure_text_styled(s, size, &font).width;
            Fitted {
                shown: trim_line(&e.label, width, TextTrimming::CharacterEllipsis, &measure),
                full: e.label.clone(),
                weight: font.weight,
                width,
                size,
            }
        });
        self.fitted.insert(i, fit);
    }

    /// Arranges the views of one row. Returns the room left for its label.
    fn arrange_views(&self, cx: &mut TreeLayoutCx<'_>, mounted: &Mounted, parts: &Parts) -> Rect {
        let mut label = parts.label;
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
        label
    }

    /// Mounts the application's view of the state, in the middle of the tree.
    fn place_own(&mut self, cx: &mut TreeLayoutCx<'_>, bounds: Rect) -> bool {
        let Some(note) = &self.own else {
            self.own_view = None;
            return false;
        };
        let id = match &self.own_view {
            Some((shown, id)) if shown == note => *id,
            _ => {
                let views = &self.options.status;
                let id = match note {
                    Note::Empty => views.empty.as_ref().map(|make| cx.mount_child(&**make)),
                    Note::Loading => views.loading.as_ref().map(|make| cx.mount_child(&**make)),
                    Note::Failed(message) => views.failed.as_ref().map(|make| {
                        let message = if message.is_empty() {
                            self.strings.failed.clone()
                        } else {
                            message.clone()
                        };
                        let retry = self.items.retrier();
                        cx.mount_child(|| make(message, retry))
                    }),
                };
                let Some(id) = id else { return false };
                self.own_view = Some((note.clone(), id));
                id
            }
        };
        let size = cx.measure_child(id, BoxConstraints::new(Size::ZERO, bounds.size()));
        cx.arrange_child(id, Rect::from_center_size(bounds.center(), size));
        self.mounted.clear();
        self.view_rows.clear();
        self.placed = None;
        self.leaving = 1;
        cx.realize(vec![id]);
        true
    }

    /// Mounts the views of the rows in sight and fits their labels.
    fn place(&mut self, cx: &mut TreeLayoutCx<'_>, bounds: Rect) {
        if self.place_own(cx, bounds) {
            return;
        }
        let theme = *cx.theme();
        let views = self.options.has_row || self.options.has_trailing;
        // Without views of its own a row only has its label to shorten, which a
        // new selection or a scroll within the same rows leaves as it is.
        let size = f64::from(theme.typography.body.size);
        let placed = (
            self.range(),
            bounds.width(),
            size,
            self.geo,
            self.motion.run,
        );
        if !views && self.placed.as_ref() == Some(&placed) {
            return;
        }
        self.placed = Some(placed);
        let mut fitted = std::mem::take(&mut self.fitted);
        let mut realized = sagui_core::map::Map::default();
        let mut ids = Vec::new();
        let frame = self.motion.painted();
        self.view_rows.clear();
        // Rows on their way out keep their views until they are there.
        let ghosts = std::mem::take(&mut self.motion.ghosts);
        let outgoing: Vec<_> = ghosts
            .iter()
            .enumerate()
            .filter(|_| frame.is_some())
            .filter_map(|(k, &i)| Some((k, i, self.mounted.remove(&i)?)))
            .collect();
        // First, so that the rows built below show where focus went.
        for (i, mounted) in outgoing.iter().map(|(_, i, m)| (i, m)).chain(&self.mounted) {
            if self.row_position(*i).is_none() && mounted.views().any(|id| cx.take_focus_from(id)) {
                let entries = &self.model.entries;
                self.current = std::iter::successors(entries[*i].parent, |&p| entries[p].parent)
                    .find(|&p| self.model.flat.binary_search(&p).is_ok());
            }
        }
        let displaced = frame.map_or(0..0, |frame| self.displaced(&frame));
        for pos in self.range().chain(displaced) {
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
                let mounted = match self.mounted.remove(&i) {
                    Some(mounted) if mounted.row == row => mounted,
                    _ => {
                        let (content, trailing) = self.items.views(cx, i, &row);
                        Mounted {
                            row,
                            content,
                            trailing,
                        }
                    }
                };
                label = self.arrange_views(cx, &mounted, &parts);
                for id in mounted.views() {
                    ids.push(id);
                    if frame.is_some() {
                        self.view_rows.push(pos);
                    }
                }
                realized.insert(i, mounted);
            }
            if !self.options.has_row {
                self.fit_label(cx, &theme, i, label.width(), &mut fitted);
            }
        }
        self.leaving = ids.len();
        // Their views stay where they were, and are drawn on their way.
        let mut outgoing = outgoing.into_iter().peekable();
        for (k, &i) in ghosts.iter().enumerate() {
            let e = &self.model.entries[i];
            let parent = frame.map_or(0, |frame| frame.first.saturating_sub(1));
            let down = Vec2::new(0., (k + 1) as f64 * self.geo.row);
            let parts = self.parts(bounds + down, parent, e.depth, e.icon.is_some());
            let mut label = parts.label;
            if let Some((_, _, mounted)) = outgoing.next_if(|row| row.0 == k) {
                label = self.arrange_views(cx, &mounted, &parts);
                ids.extend(mounted.views());
                realized.insert(i, mounted);
            }
            if !self.options.has_row {
                self.fit_label(cx, &theme, i, label.width(), &mut fitted);
            }
        }
        self.motion.ghosts = ghosts;
        cx.realize(ids);
        self.mounted = realized;
    }

    pub(super) fn scroll_to_show(&mut self, pos: usize) {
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
        if let Some(several) = self.options.several_keys
            && several(self, key, modifiers)
        {
            return true;
        }
        let Some(mut p) = self.current.and_then(|i| self.row_position(i)) else {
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
                    self.expand_clicked(i);
                }
                Key::Left if open => self.open_branch(i, false, true),
                Key::Left => {
                    if let Some(parent) = parent {
                        p = self.model.flat.binary_search(&parent).unwrap_or(p);
                    }
                }
                // A failed branch has no children: the note follows it.
                Key::Right if open && failed => self.retry(Some(i + 1)),
                Key::Right if branch && !open => self.open_branch(i, true, true),
                Key::Right if branch => {
                    p = (p + 1..self.model.flat.len())
                        .take_while(|&pos| self.model.flat[pos] < end)
                        .find(|&pos| self.enabled_at(pos))
                        .unwrap_or(p);
                }
                _ => return false,
            }
        }
        self.current = Some(self.model.flat[p]);
        if by.is_some() && self.items.is_multiple() && modifiers.contains(Modifiers::SHIFT) {
            if self.anchor.is_none() {
                self.anchor = Some(self.model.flat[from]);
            }
            self.select(p, modifiers);
        }
        self.scroll_to_show(p);
        true
    }
}

impl Widget for TreeWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        self.strings = Strings::new(localization);
        self.retry_size = 0.;
        if let Some(reorder) = &mut self.reorder {
            reorder.localize(localization);
        }
    }
    fn child_clip(&self, b: Rect, child: usize) -> Option<ChildClip> {
        let mut clip = b.inset(-1.);
        if let Some(frame) = self.motion.painted()
            && (child >= self.leaving
                || self.view_rows.get(child).is_some_and(|&p| p >= frame.first))
        {
            clip.y0 = clip.y0.max(self.moving_top(b, &frame));
        }
        Some(ChildClip::rect(clip))
    }
    fn child_paint_offset(&self, child: usize) -> f64 {
        match (self.motion.painted(), self.view_rows.get(child)) {
            (Some(frame), _) if child >= self.leaving => frame.ghost_offset(),
            (Some(frame), Some(&pos)) => frame.offset(pos),
            _ => 0.,
        }
    }
    fn is_child_visible(&self, child: usize) -> bool {
        child < self.leaving
    }
    // What is on its way out is drawn, but can no longer be reached.
    fn paints_hidden_child(&self, child: usize) -> bool {
        child >= self.leaving && self.motion.painted().is_some()
    }
    fn hit_test_overlay(&self, b: Rect, p: Point) -> bool {
        self.bar.hit_track(b, p, self.scroll, self.content_height())
    }
    fn keeps_focus_on_press(&self, p: Point, b: Rect) -> bool {
        self.bar.hit_track(b, p, self.scroll, self.content_height())
    }
    fn touch_info(&self, bounds: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::scrolls(
            bounds,
            false,
            self.content_height() > bounds.height() + 0.5,
        )
        .at(Point::new(0., self.scroll), self.max_offset())
    }

    fn claims_touch_drag(&self, p: Point, _: f64, _: f64, b: Rect) -> bool {
        self.bar.hit_thumb(b, p, self.scroll, self.content_height())
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (_, mut reads) = self.link.poll();
        let ((), more) = reactive::track_reads(|| {
            self.refresh();
            if let Some(mut reorder) = self.reorder.take() {
                reorder.sync(self);
                self.reorder = Some(reorder);
            }
        });
        reads.reserve(more.len() + self.deps.len());
        reads.extend(more);
        reads.extend(self.deps.iter().copied());
        (true, reads)
    }

    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        self.geo = Geo::new(cx.theme(), self.options.row_height);
        c.constrain(UNBOUNDED)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        self.geo = Geo::new(cx.theme(), self.options.row_height);
        self.height = bounds.height();
        let size = f64::from(cx.theme().typography.body.size);
        let probe = cx.measure_text("Ag... 0123456789", size);
        if self.text_probe != probe {
            self.text_probe = probe;
            self.fitted.clear();
            self.placed = None;
            self.retry_size = 0.;
        }
        if self.retry_size != size {
            self.retry_size = size;
            self.retry_width = cx.measure_text(&self.strings.retry, size).width;
        }
        let mut offset = Point::new(0., self.scroll);
        self.link.restore(&mut offset);
        let max = self.max_offset();
        self.scroll = offset.y.clamp(0., max.y);
        self.place(cx, bounds);
        let next = self
            .link
            .requested(Point::new(0., self.scroll), max, |reveal| match reveal {
                Reveal::Key(key) => {
                    let i = self.items.position(key)?;
                    let pos = self.model.flat.binary_search(&i).ok()?;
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
        self.link.publish_viewport(bounds.size());
        // The cheap test first: asking the source reads a signal.
        if self.range().end >= self.model.flat.len() && self.items.has_more() {
            self.items.load_more();
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, b: Rect, state: NodeFlags) {
        self.paint_rows(cx, b, state);
        if let Some(reorder) = &self.reorder {
            reorder.paint(self, cx, b);
        }
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, b: Rect, _: NodeFlags) {
        self.bar.paint(cx, b, self.scroll, self.content_height());
    }

    fn has_pending_change(&self) -> bool {
        self.reorder.as_ref().is_some_and(|r| r.unsettled())
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, b: Rect, state: NodeFlags) -> Propagation {
        let max = self.max_offset();
        match self
            .bar
            .handle_event(event, b, self.scroll, self.content_height())
        {
            ScrollbarOutcome::Consumed(value) => {
                if matches!(event, Event::PointerDown { .. }) {
                    cx.keep_pointer();
                }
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
        if let Some(mut reorder) = self.reorder.take() {
            let taken = if matches!(event, Event::PendingChange) {
                reorder.settle(self, cx);
                Some(Propagation::Stop)
            } else {
                reorder.event(self, cx, event, b, state)
            };
            self.reorder = Some(reorder);
            if let Some(taken) = taken {
                return taken;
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
                    for (pos, _) in self.hovered.into_iter().chain(next) {
                        cx.request_paint_in(self.parts(b, pos, 0, false).row);
                    }
                    self.hovered = next;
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
                if let Some(Note::Failed(_)) = self.model.entries[i].note.as_deref() {
                    self.retry(Some(i));
                }
                let e = &self.model.entries[i];
                if !e.enabled {
                    return Propagation::Stop;
                }
                let (branch, open) = (e.branch(i), e.open);
                let parts = self.parts(b, p, e.depth, e.icon.is_some());
                let on_arrow = parts.arrow.contains(pos) && branch;
                let on_row = !on_arrow && !parts.check.contains(pos);
                let identity = e.identity;
                let click_count = if on_row {
                    match self.clicks.press(identity, pos, click_count) {
                        Some(count) => count,
                        None => return Propagation::Stop,
                    }
                } else {
                    self.clicks.clear();
                    click_count
                };
                self.current = Some(i);
                if on_arrow {
                    self.set_open(i, !open);
                } else if !on_row {
                    self.toggle_check(i);
                } else {
                    self.select(p, modifiers);
                    if self.options.toggle_on_label_click {
                        self.toggle_check(i);
                    }
                    let clicks = if self.options.activate_on_click { 1 } else { 2 };
                    if click_count == clicks {
                        self.activate(i);
                    }
                    // Last: it moves the rows below.
                    if click_count == 1 {
                        self.expand_clicked(i);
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
        if self.items.is_multiple() {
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
    fn on_child_custom_action(&mut self, cx: &mut Cx<'_>, key: &str, id: i32) {
        let at = (self
            .range()
            .filter_map(|pos| self.model.flat.get(pos).copied()))
        .find(|&i| key == self.model.entries[i].identity.to_string());
        if let (Some(i), Some(chord)) = (at, crate::reorder::actions::key(id)) {
            self.current = Some(i);
            self.event(cx, &chord, Rect::ZERO, NodeFlags::FOCUSED);
        }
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
                    // As in a list: a screen reader has no Ctrl, so a multiple
                    // selection is ticked one by one.
                    let ctrl = self.items.is_multiple().then_some(Modifiers::CTRL);
                    self.select(pos, ctrl.unwrap_or_default());
                }
                if self.options.activate_on_click {
                    self.activate(i);
                }
                self.expand_clicked(i);
            }
            _ => return,
        }
        cx.request_layout();
    }
}
