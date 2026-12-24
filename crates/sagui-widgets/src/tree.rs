//! Keyed, virtualized tree. The check model stores branch intent separately
//! from derived state, so unseen descendants can inherit an earlier gesture.
use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::FxHashSet;
use sagui_core::{
    event::{Event, Key, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, RoundedRect, Size},
    id::{NodeId, SignalId},
    reactive::{self, RwSignal, signal},
    render::PaintCx,
    tree::{
        AnyView, ChildClip, Cx, Modifiers, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget,
    },
};
use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckState {
    #[default]
    Unchecked,
    Checked,
    Mixed,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckBehavior {
    Independent,
    #[default]
    Cascade,
    Custom,
}

#[derive(Clone, Debug)]
pub struct CheckSet<K> {
    rules: HashMap<K, bool>,
    states: HashMap<K, CheckState>,
}
impl<K: Eq + Hash> Default for CheckSet<K> {
    fn default() -> Self {
        Self {
            rules: HashMap::new(),
            states: HashMap::new(),
        }
    }
}
impl<K: Eq + Hash> CheckSet<K> {
    pub fn state(&self, key: &K) -> CheckState {
        self.states.get(key).copied().unwrap_or_else(|| {
            if self.rules.get(key) == Some(&true) {
                CheckState::Checked
            } else {
                CheckState::Unchecked
            }
        })
    }
    pub fn set(&mut self, key: K, value: bool) {
        self.states.remove(&key);
        self.rules.insert(key, value);
    }
    /// Enumerate checked keys after reconciliation with the tree, including branches.
    pub fn checked(&self) -> impl Iterator<Item = &K> {
        self.states
            .iter()
            .filter_map(|(k, v)| (*v == CheckState::Checked).then_some(k))
    }
    pub fn clear(&mut self) {
        self.states.clear();
        self.rules.clear();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow<K> {
    pub key: K,
    pub label: String,
    pub depth: usize,
    pub branch: bool,
    pub expanded: bool,
    pub selected: bool,
    pub current: bool,
    pub disabled: bool,
    pub loading: bool,
    pub checked: Option<CheckState>,
}
type Children<T> = Box<dyn Fn(&T) -> &[T]>;
type RowBuilder<K> = Box<dyn Fn(TreeRow<K>) -> AnyView>;
type Loader<T, K> = Box<dyn FnMut(&K, TreeLoad<T, K>)>;
type CheckHandler<K> = Box<dyn FnMut(&K, bool)>;

enum Load<T> {
    Pending(u64),
    Ready(Vec<T>),
    Failed,
}
type Loads<T, K> = RwSignal<HashMap<K, Load<T>>>;

/// Completion on the UI thread. A collapse, replaced model or unmount cancels it.
pub struct TreeLoad<T: 'static, K: 'static> {
    key: K,
    loads: Loads<T, K>,
    ticket: u64,
    ancestors: Vec<K>,
    source: RwSignal<Vec<T>>,
    revision: u64,
    expanded: RwSignal<HashSet<K>>,
}
impl<T, K: Eq + Hash> TreeLoad<T, K> {
    pub fn complete(self, children: Vec<T>) -> bool {
        self.finish(Load::Ready(children))
    }
    pub fn fail(self) -> bool {
        self.finish(Load::Failed)
    }
    fn finish(self, value: Load<T>) -> bool {
        if !self.loads.is_alive()
            || !self.source.is_alive()
            || !self.expanded.is_alive()
            || self.source.revision() != self.revision
            || !self
                .expanded
                .with(|s| s.contains(&self.key) && self.ancestors.iter().all(|key| s.contains(key)))
            || !self
                .loads
                .with(|m| matches!(m.get(&self.key),Some(Load::Pending(t)) if *t==self.ticket))
        {
            return false;
        }
        self.loads.update(|m| {
            m.insert(self.key, value);
        });
        true
    }
}

pub struct Tree<T: 'static, K: 'static> {
    modifiers: Modifiers,
    source: RwSignal<Vec<T>>,
    key: Box<dyn Fn(&T) -> K>,
    label: Box<dyn Fn(&T) -> String>,
    children: Children<T>,
    disabled: Box<dyn Fn(&T) -> bool>,
    checkable: Box<dyn Fn(&T) -> bool>,
    lazy: Box<dyn Fn(&T) -> bool>,
    selected: Option<RwSignal<Option<K>>>,
    expanded: Option<RwSignal<HashSet<K>>>,
    checked: Option<RwSignal<CheckSet<K>>>,
    behavior: CheckBehavior,
    local_checks: bool,
    render: Option<RowBuilder<K>>,
    loader: Option<Loader<T, K>>,
    on_check: Option<CheckHandler<K>>,
    row_height: f64,
}

pub fn tree<T: 'static, K: Clone + Eq + Hash + 'static>(
    source: RwSignal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
) -> Tree<T, K> {
    Tree {
        modifiers: Default::default(),
        source,
        key: Box::new(key),
        label: Box::new(|_| String::new()),
        children: Box::new(|_| &[]),
        disabled: Box::new(|_| false),
        checkable: Box::new(|_| true),
        lazy: Box::new(|_| false),
        selected: None,
        expanded: None,
        checked: None,
        local_checks: false,
        behavior: CheckBehavior::Cascade,
        render: None,
        loader: None,
        on_check: None,
        row_height: 32.,
    }
}
impl<T, K: Clone + Eq + Hash> Tree<T, K> {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
    pub fn children(mut self, get: impl Fn(&T) -> &[T] + 'static) -> Self {
        self.children = Box::new(get);
        self
    }
    pub fn label(mut self, get: impl Fn(&T) -> &str + 'static) -> Self {
        self.label = Box::new(move |t| get(t).into());
        self
    }
    pub fn format_label(mut self, get: impl Fn(&T) -> String + 'static) -> Self {
        self.label = Box::new(get);
        self
    }
    pub fn disabled_if(mut self, get: impl Fn(&T) -> bool + 'static) -> Self {
        self.disabled = Box::new(get);
        self
    }
    pub fn checkable_if(mut self, get: impl Fn(&T) -> bool + 'static) -> Self {
        self.checkable = Box::new(get);
        self
    }
    pub fn lazy(
        mut self,
        get: impl Fn(&T) -> bool + 'static,
        load: impl FnMut(&K, TreeLoad<T, K>) + 'static,
    ) -> Self {
        self.lazy = Box::new(get);
        self.loader = Some(Box::new(load));
        self
    }
    pub fn selected(mut self, s: RwSignal<Option<K>>) -> Self {
        self.selected = Some(s);
        self
    }
    pub fn expanded(mut self, s: RwSignal<HashSet<K>>) -> Self {
        self.expanded = Some(s);
        self
    }
    pub fn checked(mut self, s: RwSignal<CheckSet<K>>) -> Self {
        self.checked = Some(s);
        self
    }
    pub fn checkboxes(mut self) -> Self {
        self.local_checks = true;
        self
    }
    pub fn check_behavior(mut self, behavior: CheckBehavior) -> Self {
        self.behavior = behavior;
        self
    }
    pub fn on_check(mut self, f: impl FnMut(&K, bool) + 'static) -> Self {
        self.on_check = Some(Box::new(f));
        self
    }
    pub fn row_height(mut self, h: impl Into<f64>) -> Self {
        self.row_height = h.into().max(24.);
        self
    }
    pub fn row<V: View + 'static>(mut self, render: impl Fn(TreeRow<K>) -> V + 'static) -> Self {
        self.render = Some(Box::new(move |r| render(r).boxed()));
        self
    }
}

/// Number of eligible checked and unchecked leaves below an entry. Keeping
/// this on branches makes a leaf gesture proportional to its depth.
#[derive(Clone, Copy, Default)]
struct Counts {
    on: usize,
    off: usize,
}
impl Counts {
    fn state(self) -> CheckState {
        if self.on == 0 {
            CheckState::Unchecked
        } else if self.off == 0 {
            CheckState::Checked
        } else {
            CheckState::Mixed
        }
    }
    fn uniform(self, on: bool) -> Self {
        let total = self.on + self.off;
        if on {
            Self { on: total, off: 0 }
        } else {
            Self { on: 0, off: total }
        }
    }
}

struct Entry<K> {
    counts: Counts,
    key: K,
    parent: Option<usize>,
    depth: usize,
    end: usize,
    enabled: bool,
    checkable: bool,
    label: String,
    lazy: bool,
    loading: bool,
    failed: bool,
    #[cfg(feature = "a11y")]
    identity: u64,
}
impl<K> Entry<K> {
    fn branch(&self, i: usize) -> bool {
        self.lazy || self.end > i + 1
    }
}

struct TreeWidget<T: 'static, K: 'static> {
    config: Tree<T, K>,
    selected: RwSignal<Option<K>>,
    expanded: RwSignal<HashSet<K>>,
    loads: Loads<T, K>,
    next_ticket: u64,
    entries: Vec<Entry<K>>,
    index: HashMap<K, usize>,
    flat: Vec<usize>,
    current: Option<K>,
    revisions: Option<(u64, u64, u64, u64)>,
    scroll: f64,
    height: f64,
    bar: VScrollbar,
    mounted: HashMap<K, (TreeRow<K>, NodeId)>,
    hovered: Option<usize>,
}
impl<T, K: Clone + Eq + Hash> View for Tree<T, K> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        tree.mount(move |tree| {
            let modifiers = std::mem::take(&mut self.modifiers);
            if self.local_checks && self.checked.is_none() {
                self.checked = Some(signal(CheckSet::default()));
            }
            assert!(
                self.behavior != CheckBehavior::Custom || self.on_check.is_some(),
                "custom checking requires on_check"
            );
            let id = tree.insert_widget(
                TreeWidget {
                    selected: self.selected.unwrap_or_else(|| signal(None)),
                    expanded: self.expanded.unwrap_or_else(|| signal(HashSet::new())),
                    loads: signal(HashMap::new()),
                    next_ticket: 0,
                    config: self,
                    entries: vec![],
                    index: HashMap::new(),
                    flat: vec![],
                    current: None,
                    revisions: None,
                    scroll: 0.,
                    height: 0.,
                    bar: VScrollbar::default(),
                    mounted: HashMap::new(),
                    hovered: None,
                },
                Default::default(),
            );
            modifiers.apply(tree, id)
        })
    }
}

impl<T, K: Clone + Eq + Hash> TreeWidget<T, K> {
    fn collect(
        &mut self,
        items: &[T],
        parent: Option<usize>,
        depth: usize,
        loads: &HashMap<K, Load<T>>,
    ) {
        for item in items {
            let key = (self.config.key)(item);
            let index = self.entries.len();
            assert!(
                self.index.insert(key.clone(), index).is_none(),
                "duplicate tree key at position {index}"
            );
            let load = loads.get(&key);
            let children = match load {
                Some(Load::Ready(children)) => children.as_slice(),
                _ => (self.config.children)(item),
            };
            let enabled =
                !(self.config.disabled)(item) && parent.is_none_or(|p| self.entries[p].enabled);

            self.entries.push(Entry {
                counts: Counts::default(),
                #[cfg(feature = "a11y")]
                identity: {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    key.hash(&mut h);
                    std::hash::Hasher::finish(&h)
                },
                key,
                parent,
                depth,
                enabled,
                checkable: (self.config.checkable)(item),
                label: (self.config.label)(item),
                lazy: (self.config.lazy)(item)
                    && !matches!(load, Some(Load::Ready(_)))
                    && children.is_empty(),
                loading: matches!(load, Some(Load::Pending(_))),
                failed: matches!(load, Some(Load::Failed)),
                end: 0,
            });
            self.collect(children, Some(index), depth + 1, loads);
            self.entries[index].end = self.entries.len();
        }
    }
    fn refresh_checks(&mut self, c: &mut CheckSet<K>) {
        use CheckState::*;
        c.states.clear();
        let cascade = self.config.behavior == CheckBehavior::Cascade;
        for i in 0..self.entries.len() {
            self.entries[i].counts = Counts::default();
            let e = &self.entries[i];
            let inherited = cascade
                && e.enabled
                && e.parent
                    .is_some_and(|p| c.state(&self.entries[p].key) == Checked);
            let on = c.rules.get(&e.key).copied().unwrap_or(inherited);
            c.states
                .insert(e.key.clone(), if on { Checked } else { Unchecked });
        }
        if !cascade {
            return;
        }
        for i in (0..self.entries.len()).rev() {
            let entry = &mut self.entries[i];
            if !entry.enabled {
                continue;
            }
            if entry.counts.on + entry.counts.off > 0 {
                c.states.insert(entry.key.clone(), entry.counts.state());
            } else if entry.checkable {
                entry.counts = Counts { on: 1, off: 0 }.uniform(c.state(&entry.key) == Checked);
            }
            let counts = entry.counts;
            if let Some(parent) = entry.parent {
                self.entries[parent].counts.on += counts.on;
                self.entries[parent].counts.off += counts.off;
            }
        }
    }

    fn toggle_check(&mut self, i: usize) {
        let Some(checks) = self.config.checked else {
            return;
        };
        let row = &self.entries[i];
        if !row.enabled || !row.checkable {
            return;
        }
        let on = checks.with(|c| c.state(&row.key) != CheckState::Checked);
        if self.config.behavior != CheckBehavior::Custom {
            let key = row.key.clone();
            let end = row.end;
            let before = row.counts;
            checks.update(|c| {
                c.rules.insert(key.clone(), on);
                let state = if on {
                    CheckState::Checked
                } else {
                    CheckState::Unchecked
                };
                if self.config.behavior == CheckBehavior::Independent {
                    c.states.insert(key, state);
                    return;
                }
                // A parent gesture supersedes old descendant exceptions, even
                // under collapsed branches. Disabled branches remain untouched.
                for (offset, e) in self.entries[i..end].iter_mut().enumerate() {
                    if !e.enabled {
                        continue;
                    }
                    if offset > 0 {
                        c.rules.remove(&e.key);
                    }
                    e.counts = e.counts.uniform(on);
                    c.states.insert(e.key.clone(), state);
                }
                let after = self.entries[i].counts;
                let mut parent = self.entries[i].parent;
                while let Some(idx) = parent {
                    let e = &mut self.entries[idx];
                    e.counts.on = e.counts.on - before.on + after.on;
                    e.counts.off = e.counts.off - before.off + after.off;
                    c.states.insert(e.key.clone(), e.counts.state());
                    parent = e.parent;
                }
            });
            if let Some(ref mut versions) = self.revisions {
                versions.3 = checks.revision();
            }
        }
        if let Some(cb) = &mut self.config.on_check {
            cb(&self.entries[i].key, on);
        }
    }
    fn row_position(&self, key: &K) -> Option<usize> {
        // Flat indices are a sorted subsequence of the preorder traversal.
        self.flat.binary_search(self.index.get(key)?).ok()
    }
    fn enabled_at(&self, pos: usize) -> bool {
        self.entries[self.flat[pos]].enabled
    }
    fn reconcile_current(&mut self) {
        let mut cursor = self
            .current
            .as_ref()
            .and_then(|key| self.index.get(key))
            .copied();
        // An externally collapsed subtree transfers keyboard focus to the
        // closest visible ancestor, just like clicking its disclosure.
        while let Some(i) = cursor {
            if self.entries[i].enabled && self.flat.binary_search(&i).is_ok() {
                break;
            }
            cursor = self.entries[i].parent;
        }
        self.current = cursor
            .or_else(|| self.flat.iter().copied().find(|&i| self.entries[i].enabled))
            .map(|i| self.entries[i].key.clone());
    }
    fn ancestors(&self, key: &K) -> Vec<K> {
        let mut ancestors = Vec::new();
        let mut parent = self.entries[self.index[key]].parent;
        while let Some(i) = parent {
            ancestors.push(self.entries[i].key.clone());
            parent = self.entries[i].parent;
        }
        ancestors
    }
    fn expand(&mut self, i: usize, open: bool) {
        let e = &self.entries[i];
        if !e.branch(i) || !e.enabled {
            return;
        }
        self.expanded.update(|s| {
            if open {
                s.insert(e.key.clone());
            } else {
                s.remove(&e.key);
            }
        });
        if !open {
            if self
                .current
                .as_ref()
                .and_then(|k| self.index.get(k))
                .is_some_and(|&j| j > i && j < e.end)
            {
                self.current = Some(e.key.clone());
            }
            if e.lazy {
                self.loads.update(|m| {
                    m.remove(&e.key);
                });
            }
        }
    }
    fn activate(&mut self, i: usize) {
        if self.entries[i].enabled {
            self.selected.set(Some(self.entries[i].key.clone()));
        }
    }
    fn row(&self, i: usize) -> TreeRow<K> {
        let e = &self.entries[i];
        TreeRow {
            key: e.key.clone(),
            label: e.label.clone(),
            depth: e.depth,
            branch: e.branch(i),
            current: self.current.as_ref() == Some(&e.key),
            selected: self.selected.with(|s| s.as_ref() == Some(&e.key)),
            expanded: self.expanded.with(|s| s.contains(&e.key)),
            disabled: !e.enabled,
            loading: e.loading,
            checked: self
                .config
                .checked
                .filter(|_| e.checkable)
                .map(|c| c.with(|c| c.state(&e.key))),
        }
    }
    fn content_height(&self) -> f64 {
        self.flat.len() as f64 * self.config.row_height
    }
    fn range(&self) -> std::ops::Range<usize> {
        let first = (self.scroll / self.config.row_height).floor() as usize;
        first
            ..self
                .flat
                .len()
                .min(((self.scroll + self.height) / self.config.row_height).ceil() as usize)
    }
    fn parts(&self, b: Rect, pos: usize) -> (Rect, Rect, Rect, Rect) {
        let e = &self.entries[self.flat[pos]];
        let y = b.y0 + pos as f64 * self.config.row_height - self.scroll;
        let row = Rect::new(b.x0 + 2., y, b.x1 - 2., y + self.config.row_height);
        let x = b.x0 + 5. + e.depth as f64 * 20.;
        let arrow = Rect::new(x, row.y0, x + 20., row.y1);
        let check = Rect::new(arrow.x1, y, arrow.x1 + 26., row.y1);
        let start = if self.config.checked.is_some() {
            check.x1
        } else {
            arrow.x1
        };
        (
            row,
            arrow,
            check,
            Rect::new((start + 4.).min(row.x1), y, row.x1, row.y1),
        )
    }
}
impl<T, K: Clone + Eq + Hash> Widget for TreeWidget<T, K> {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn prefers_fill_width(&self) -> bool {
        true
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
        reactive::track_reads(|| {
            let model = self.config.source.revision();
            let expanded = self.expanded.revision();
            let loads = self.loads.revision();
            let checks = self.config.checked.map_or(0, |c| c.revision());
            let _ = self.selected.revision();
            let changed = self.revisions.is_none_or(|r| r.0 != model || r.2 != loads);
            if changed {
                if self.revisions.is_some_and(|r| r.0 != model) {
                    self.loads.update(HashMap::clear);
                }
                self.index.clear();
                self.entries.clear();
                self.config
                    .source
                    .with(|roots| self.loads.with(|loads| self.collect(roots, None, 0, loads)));
            }
            if self.selected.with(|sel| {
                sel.as_ref()
                    .is_some_and(|key| !self.index.contains_key(key))
            }) {
                self.selected.set(None);
            }
            if changed || self.revisions.is_none_or(|r| r.1 != expanded) {
                self.flat.clear();
                self.expanded.with(|open| {
                    let mut i = 0;
                    while i < self.entries.len() {
                        let e = &self.entries[i];
                        self.flat.push(i);
                        i = if open.contains(&e.key) { i + 1 } else { e.end };
                    }
                });
                self.hovered = None;
                self.reconcile_current();
                // Controlled expansion can bypass expand(). Drop inactive
                // tickets as soon as either the row or an ancestor collapses.
                let cancelled = self.loads.with(|loads| {
                    self.expanded.with(|open| {
                        loads
                            .iter()
                            .filter(|(k, v)| {
                                !matches!(v, Load::Ready(_))
                                    && (!open.contains(*k) || self.row_position(*k).is_none())
                            })
                            .map(|(k, _)| k.clone())
                            .collect::<Vec<_>>()
                    })
                });
                if !cancelled.is_empty() {
                    self.loads.update(|loads| {
                        for key in cancelled {
                            loads.remove(&key);
                        }
                    });
                }
                let mut pending = Vec::new();
                for &i in &self.flat {
                    let e = &self.entries[i];
                    if e.lazy
                        && e.enabled
                        && !e.loading
                        && !e.failed
                        && self.expanded.with(|s| s.contains(&e.key))
                    {
                        pending.push(e.key.clone());
                    }
                }
                for key in pending {
                    self.next_ticket += 1;
                    let ticket = self.next_ticket;
                    self.loads.update(|m| {
                        m.insert(key.clone(), Load::Pending(ticket));
                    });
                    let ancestors = self.ancestors(&key);
                    if let Some(loader) = &mut self.config.loader {
                        loader(
                            &key,
                            TreeLoad {
                                key: key.clone(),
                                ticket,
                                ancestors,
                                source: self.config.source,
                                revision: model,
                                loads: self.loads,
                                expanded: self.expanded,
                            },
                        );
                    }
                }
            }
            if let Some(c) = self.config.checked
                && (changed || self.revisions.is_none_or(|r| r.3 != checks))
            {
                // Multiple views may share one checks signal. Publishing an
                // equivalent cache would wake each view in a feedback loop.
                let mut next = CheckSet {
                    rules: c.with(|set| set.rules.clone()),
                    states: HashMap::with_capacity(self.entries.len()),
                };
                next.rules.retain(|k, _| self.index.contains_key(k));
                self.refresh_checks(&mut next);
                if c.with(|set| set.rules != next.rules || set.states != next.states) {
                    c.set(next);
                }
            }
            self.revisions = Some((
                model,
                expanded,
                loads,
                self.config.checked.map_or(0, |c| c.revision()),
            ));
            true
        })
    }
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(300., 240.))
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        self.height = bounds.height();
        self.scroll = self
            .scroll
            .clamp(0., (self.content_height() - self.height).max(0.));
        if let Some(render) = &self.config.render {
            let mut realized = HashMap::new();
            let mut ids = Vec::new();
            for pos in self.range() {
                let i = self.flat[pos];
                let row = self.row(i);
                let id = match self.mounted.remove(&row.key) {
                    Some((old, id)) if old == row => id,
                    _ => cx.mount_child(|| render(row.clone()).enabled(!row.disabled)),
                };
                let rect = self.parts(bounds, pos).3;
                cx.measure_child(id, BoxConstraints::tight(rect.size()));
                cx.arrange_child(id, rect);
                ids.push(id);
                realized.insert(row.key.clone(), (row, id));
            }
            cx.realize(ids);
            self.mounted = realized;
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, b: Rect, state: NodeFlags) {
        let t = *cx.theme();
        let frame = RoundedRect::from_rect(b, 6.);
        cx.fill_rounded_rect(frame, t.colors.surface);
        cx.stroke_rounded_rect(frame, t.colors.hairline, 1.);
        cx.with_clip(b.inset(-1.), |cx| {
            for pos in self.range() {
                let i = self.flat[pos];
                let entry = &self.entries[i];
                let r = self.row(i);
                let (rect, arrow, check, label) = self.parts(b, pos);
                let disabled = r.disabled || state.contains(NodeFlags::DISABLED);
                let color = if disabled {
                    t.colors.muted
                } else {
                    t.colors.text
                };
                crate::chrome::row(
                    cx,
                    rect,
                    state.contains(NodeFlags::FOCUSED),
                    r.selected,
                    self.hovered == Some(i),
                );
                if state.contains(NodeFlags::FOCUS_VISIBLE)
                    && self.current.as_ref() == Some(&entry.key)
                {
                    cx.stroke_rounded_rect(
                        RoundedRect::from_rect(rect.inset(-1.), 4.),
                        t.colors.focus_ring,
                        1.5,
                    );
                }
                if r.branch {
                    crate::icons::disclosure(cx, arrow.center(), r.expanded, t.colors.muted);
                }
                if let Some(value) = r.checked {
                    crate::chrome::check_box(cx, check.center(), value, disabled, false);
                }
                if self.config.render.is_none() {
                    let title = if entry.loading {
                        format!("{} …", r.label)
                    } else if entry.failed {
                        format!("{} !", r.label)
                    } else {
                        r.label
                    };
                    cx.with_clip(
                        Rect::new(label.x0, label.y0, (label.x1 - 10.).max(label.x0), label.y1),
                        |cx| {
                            cx.draw_text(
                                title,
                                Point::new(label.x0, label.center().y - 9.),
                                14.,
                                color,
                            )
                        },
                    );
                }
            }
        });
    }
    fn paint_overlay(&self, cx: &mut PaintCx<'_>, b: Rect, _: NodeFlags) {
        self.bar.paint(cx, b, self.scroll, self.content_height());
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, b: Rect, state: NodeFlags) -> Propagation {
        let max = (self.content_height() - self.height).max(0.);
        let h = self.config.row_height;
        match self
            .bar
            .handle_event(event, b, self.scroll, self.content_height())
        {
            ScrollbarOutcome::Consumed(value) => {
                if let Some(y) = value {
                    self.scroll = y;
                    self.hovered = None;
                    cx.request_layout();
                }
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            _ => {}
        }
        if let Some((_, dy)) = event.scroll_delta(h * 2.) {
            let next = (self.scroll - dy).clamp(0., max);
            if next != self.scroll {
                self.scroll = next;
                self.hovered = None;
                cx.request_layout();
                return Propagation::Stop;
            }
        }
        match *event {
            Event::PointerMove { pos, .. } => {
                let next = self
                    .flat
                    .get(((pos.y - b.y0 + self.scroll) / h) as usize)
                    .copied();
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
                ..
            } => {
                let p = ((pos.y - b.y0 + self.scroll) / h) as usize;
                let Some(&i) = self.flat.get(p) else {
                    return Propagation::Continue;
                };
                let (_, arrow, check, _) = self.parts(b, p);
                let e = &self.entries[i];
                if !e.enabled {
                    return Propagation::Stop;
                }
                self.current = Some(e.key.clone());
                if self.config.render.is_some() {
                    cx.request_layout();
                }
                if arrow.contains(pos) && e.branch(i) {
                    self.expand(i, !self.row(i).expanded);
                } else if check.contains(pos) && self.config.checked.is_some() {
                    self.toggle_check(i);
                } else {
                    self.activate(i);
                }
            }
            Event::KeyDown { key, .. }
                if state.contains(NodeFlags::FOCUSED) && !self.flat.is_empty() =>
            {
                let Some(mut p) = self.current.as_ref().and_then(|k| self.row_position(k)) else {
                    return Propagation::Continue;
                };
                let i = self.flat[p];
                let r = self.row(i);
                let last = self.flat.len();
                match key {
                    Key::Home => p = (0..last).find(|&pos| self.enabled_at(pos)).unwrap_or(p),
                    Key::End => {
                        p = (0..last)
                            .rev()
                            .find(|&pos| self.enabled_at(pos))
                            .unwrap_or(p)
                    }
                    Key::Down => p = (p + 1..last).find(|&pos| self.enabled_at(pos)).unwrap_or(p),
                    Key::Up => p = (0..p).rev().find(|&pos| self.enabled_at(pos)).unwrap_or(p),
                    Key::Space => self.toggle_check(i),
                    Key::Enter => self.activate(i),
                    Key::Left if r.expanded => self.expand(i, false),
                    Key::Left => {
                        if let Some(parent) = self.entries[i].parent {
                            p = self.flat.binary_search(&parent).unwrap_or(p);
                        }
                    }
                    Key::Right if r.branch && !r.expanded => self.expand(i, true),
                    Key::Right if r.branch => {
                        p = (p + 1..last)
                            .take_while(|&pos| self.flat[pos] < self.entries[i].end)
                            .find(|&pos| self.enabled_at(pos))
                            .unwrap_or(p);
                    }
                    _ => return Propagation::Continue,
                }
                self.current = Some(self.entries[self.flat[p]].key.clone());
                self.scroll = self
                    .scroll
                    .min(p as f64 * h)
                    .max((p + 1) as f64 * h - self.height)
                    .clamp(0., max);
                cx.request_layout();
            }
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Tree,
        ))
    }
    #[cfg(feature = "a11y")]
    fn find_virtual_items(&self, role: sagui_core::accesskit::Role, name: &str) -> Vec<usize> {
        if role != sagui_core::accesskit::Role::TreeItem {
            return Vec::new();
        }
        self.flat
            .iter()
            .enumerate()
            .filter_map(|(i, &key)| (self.entries[key].label == name).then_some(i))
            .collect()
    }
    #[cfg(feature = "a11y")]
    fn reveal_virtual_item(&mut self, i: usize) {
        let top = i as f64 * self.config.row_height;
        self.scroll = self
            .scroll
            .min(top)
            .max(top + self.config.row_height - self.height)
            .max(0.);
    }
    #[cfg(feature = "a11y")]
    fn semantic_children(&self, b: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role, Toggled};
        let range = self.range();
        let first = range.start;
        range
            .map(|pos| {
                let i = self.flat[pos];
                let e = &self.entries[i];
                let r = self.row(i);
                let (rect, arrow, check, _) = self.parts(b, pos);
                let mut node = Node::new(Role::TreeItem);
                node.set_label(r.label);
                node.set_level(e.depth + 1);
                node.set_selected(r.selected);
                if r.disabled {
                    node.set_disabled();
                } else {
                    node.add_action(Action::Click);
                }
                if r.branch {
                    node.set_expanded(r.expanded);
                    node.add_action(if r.expanded {
                        Action::Collapse
                    } else {
                        Action::Expand
                    });
                }
                if let Some(value) = r.checked {
                    node.set_toggled(match value {
                        CheckState::Checked => Toggled::True,
                        CheckState::Mixed => Toggled::Mixed,
                        CheckState::Unchecked => Toggled::False,
                    });
                }
                let mut child =
                    sagui_core::tree::SemanticChild::new(e.identity.to_string(), rect, node);
                child.current = r.current;
                child.parent = e
                    .parent
                    .filter(|&parent| parent >= self.flat[first])
                    .map(|p| self.entries[p].identity.to_string());
                child.check_bounds = r.checked.map(|_| check);
                child.disclosure_bounds = r.branch.then_some(arrow);
                child
            })
            .collect()
    }
    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        use sagui_core::accesskit::Action;
        let Ok(id) = key.parse::<u64>() else {
            return;
        };
        if let Some(i) = self
            .range()
            .map(|p| self.flat[p])
            .find(|&i| self.entries[i].identity == id)
        {
            match action {
                Action::Expand => self.expand(i, true),
                Action::Collapse => self.expand(i, false),
                Action::Click if self.row(i).checked.is_some() => self.toggle_check(i),
                Action::Click => self.activate(i),
                _ => return,
            }
            cx.request_paint();
        }
    }
}
