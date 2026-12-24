//! Typed, key-based data widgets. Filtering and sorting affect only the presentation.
//! A key must identify a single item across the entire source, including filtered rows.
//! Filtering preserves selection. Removing a key from the source clears its selection.
//! Display and cell builders borrow each item, so rows need not implement `Clone`.
use crate::{
    gridview::SortDirection,
    rich_text::{TextTrimming, trim_line},
    scroll::{ScrollbarOutcome, VScrollbar},
};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::{
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, RoundedRect, Size},
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    reactive::{self, Memo, RwSignal, signal},
    render::PaintCx,
    tree::{AnyView, ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget},
};
use std::{cmp::Ordering, collections::HashSet, hash::Hash, ops::Range, rc::Rc};

type Formatter<T> = Rc<dyn Fn(&T) -> String>;
type KeyOf<T, K> = Rc<dyn Fn(&T) -> K>;
type Predicate<T> = Rc<dyn Fn(&T) -> bool>;
type Compare<T> = Rc<dyn Fn(&T, &T) -> Ordering>;
type Cell<T> = Rc<dyn Fn(&T) -> AnyView>;

struct Column<T> {
    title: String,
    format: Formatter<T>,
    compare: Option<Compare<T>>,
    width: Option<f64>,
    view: Option<Cell<T>>,
}

struct Source<T: 'static, K> {
    items: RwSignal<Vec<T>>,
    key: KeyOf<T, K>,
    predicate: Option<Predicate<T>>,
}
impl<T, K> Clone for Source<T, K> {
    fn clone(&self) -> Self {
        Self {
            items: self.items,
            key: self.key.clone(),
            predicate: self.predicate.clone(),
        }
    }
}

/// Indices are immutable within a revision. Lookup and visual order are separate
/// so an application never has to reorder its model to display a sort.
#[derive(PartialEq)]
struct Order<K: Eq + Hash> {
    revision: u64,
    keys: Vec<K>,
    by_key: FxHashMap<K, usize>,
    rows: Vec<usize>,
}

impl<T, K: Clone + Eq + Hash + 'static> Source<T, K> {
    fn order(&self) -> Order<K> {
        self.items.with(|items| {
            let mut keys = Vec::with_capacity(items.len());
            let mut by_key = FxHashMap::default();
            let mut rows = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let key = (self.key)(item);
                if let Some(other) = by_key.insert(key.clone(), index) {
                    panic!("duplicate item key at source positions {other} and {index}");
                }
                keys.push(key);
                if self.predicate.as_ref().is_none_or(|filter| filter(item)) {
                    rows.push(index);
                }
            }
            Order {
                revision: self.items.revision(),
                keys,
                by_key,
                rows,
            }
        })
    }
}

pub struct Table<T: 'static, K: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    source: Source<T, K>,
    columns: Vec<Column<T>>,
    label: Option<Formatter<T>>,
    selection: Option<RwSignal<Option<K>>>,
    multi: Option<RwSignal<HashSet<K>>>,
    row_height: f64,
    headers: bool,
    picker: bool,
}

/// A single-column, headerless table with shared keyboard and selection behavior.
pub type List<T, K> = Table<T, K>;

/// Build a keyed table. The model stays in its original order.
pub fn table<T, K: Clone + Eq + Hash + 'static>(
    items: RwSignal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
) -> Table<T, K> {
    Table {
        modifiers: Default::default(),
        source: Source {
            items,
            key: Rc::new(key),
            predicate: None,
        },
        columns: Vec::new(),
        label: None,
        selection: None,
        multi: None,
        row_height: 32.,
        headers: true,
        picker: false,
    }
}

/// Build a keyed list. Use `.label()` for borrowed strings or `.format_label()` for owned strings.
pub fn list<T, K: Clone + Eq + Hash + 'static>(
    items: RwSignal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
) -> List<T, K> {
    let mut view = table(items, key);
    view.headers = false;
    view
}

impl<T, K: Clone + Eq + Hash> Table<T, K> {
    common_modifiers!();
    common_size!();
    common_width!();
    common_height!();
    pub fn selected(mut self, value: RwSignal<Option<K>>) -> Self {
        self.selection = Some(value);
        self
    }
    pub fn selection(self, value: RwSignal<Option<K>>) -> Self {
        self.selected(value)
    }
    /// Ctrl toggles an individual row. Shift selects a range in visible order.
    pub fn multi_selection(mut self, value: RwSignal<HashSet<K>>) -> Self {
        self.multi = Some(value);
        self
    }
    pub fn filter(mut self, predicate: impl Fn(&T) -> bool + 'static) -> Self {
        self.source.predicate = Some(Rc::new(predicate));
        self
    }
    pub fn row_height(mut self, h: impl Into<f64>) -> Self {
        self.row_height = h.into().max(20.);
        self
    }
    pub fn label(self, f: impl Fn(&T) -> &str + 'static) -> Self {
        self.format_label(move |item| f(item).to_owned())
    }
    pub fn format_label(mut self, f: impl Fn(&T) -> String + 'static) -> Self {
        self.label = Some(Rc::new(f));
        self
    }
    /// Add a text column. Values are formatted only for realized rows or while sorting.
    pub fn column(mut self, title: impl Into<String>, f: impl Fn(&T) -> String + 'static) -> Self {
        self.columns.push(Column {
            title: title.into(),
            format: Rc::new(f),
            compare: None,
            view: None,
            width: None,
        });
        self
    }
    pub fn column_text(self, title: impl Into<String>, f: impl Fn(&T) -> &str + 'static) -> Self {
        self.column(title, move |item| f(item).to_owned())
    }
    /// A fully interactive cell. Its builder runs only when realized or its source revision changes.
    pub fn column_view<V: View + 'static>(
        self,
        title: impl Into<String>,
        f: impl Fn(&T) -> V + 'static,
    ) -> Self {
        let title = title.into();
        self.column(title.clone(), move |_| title.clone())
            .cell_view(f)
    }
    /// Give the previous column a custom view while retaining its formatted string for sorting and accessibility.
    pub fn cell_view<V: View + 'static>(mut self, f: impl Fn(&T) -> V + 'static) -> Self {
        self.columns
            .last_mut()
            .expect("add a column before cell_view")
            .view = Some(Rc::new(move |item| f(item).boxed()));
        self
    }
    /// Use arbitrary content for each list item. Supply an accessible name with `.label()`.
    pub fn row<V: View + 'static>(mut self, f: impl Fn(&T) -> V + 'static) -> Self {
        self.headers = false;
        self.columns.clear();
        self.column_view("", f)
    }
    /// Override sorting for the previous column with a typed comparator.
    pub fn sort_by(mut self, f: impl Fn(&T, &T) -> Ordering + 'static) -> Self {
        self.columns
            .last_mut()
            .expect("add a column before sort_by")
            .compare = Some(Rc::new(f));
        self
    }
    /// Set the previous column's preferred width. Unspecified columns share the available space.
    pub fn column_width(mut self, width: impl Into<f64>) -> Self {
        self.columns
            .last_mut()
            .expect("add a column before column_width")
            .width = Some(width.into().max(24.));
        self
    }
}

/// Key-based dropdown. Options are read from the current model each time it opens.
pub struct Select<T: 'static, K: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    source: Source<T, K>,
    selected: Option<RwSignal<Option<K>>>,
    label: Formatter<T>,
    placeholder: String,
}
pub fn select<T, K: Clone + Eq + Hash + 'static>(
    items: RwSignal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
) -> Select<T, K> {
    Select {
        modifiers: Default::default(),
        source: Source {
            items,
            key: Rc::new(key),
            predicate: None,
        },
        selected: None,
        label: Rc::new(|_| String::new()),
        placeholder: String::new(),
    }
}
impl<T, K: Clone + Eq + Hash> Select<T, K> {
    common_modifiers!();
    common_size!();
    common_width!();
    common_height!();
    pub fn selected(mut self, value: RwSignal<Option<K>>) -> Self {
        self.selected = Some(value);
        self
    }
    pub fn selection(self, value: RwSignal<Option<K>>) -> Self {
        self.selected(value)
    }
    pub fn label(self, f: impl Fn(&T) -> &str + 'static) -> Self {
        self.format_label(move |item| f(item).to_owned())
    }
    pub fn format_label(mut self, f: impl Fn(&T) -> String + 'static) -> Self {
        self.label = Rc::new(f);
        self
    }
    pub fn placeholder(mut self, s: impl Into<String>) -> Self {
        self.placeholder = s.into();
        self
    }
    pub fn filter(mut self, predicate: impl Fn(&T) -> bool + 'static) -> Self {
        self.source.predicate = Some(Rc::new(predicate));
        self
    }
}

pub(crate) fn paint_row(
    cx: &mut PaintCx<'_>,
    rect: Rect,
    flags: NodeFlags,
    selected: bool,
    hovered: bool,
) {
    let t = *cx.theme();
    if selected {
        let focused = flags.contains(NodeFlags::FOCUSED);
        cx.fill_rounded_rect(
            RoundedRect::from_rect(rect, 4.),
            if focused {
                t.colors.selection
            } else {
                t.colors.selection_inactive
            },
        );
        let inset = (rect.height() / 4.).min(6.);
        cx.fill_rounded_rect(
            RoundedRect::from_rect(
                Rect::new(rect.x0 + 1., rect.y0 + inset, rect.x0 + 4., rect.y1 - inset),
                1.5,
            ),
            if focused {
                t.colors.accent
            } else {
                t.colors.muted
            },
        );
    } else if hovered {
        cx.fill_rounded_rect(RoundedRect::from_rect(rect, 4.), t.colors.hover);
    }
}

#[cfg(feature = "a11y")]
pub(crate) fn semantic_key(key: &impl Hash) -> String {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    format!("row:{}", h.finish())
}

const TEXT_SIZE: f64 = 14.;
/// Horizontal space before and after the content of a cell or header.
const CELL_START: f64 = 8.;
const CELL_END: f64 = 6.;

/// A string shortened for a width. Kept for the realized cells so that unchanged
/// text in an unchanged column is measured once.
struct Fitted {
    full: String,
    width: f64,
    shown: String,
}

impl Fitted {
    fn new(cx: &TreeLayoutCx<'_>, previous: Option<Fitted>, full: String, width: f64) -> Self {
        if let Some(fitted) = previous
            && fitted.width == width
            && fitted.full == full
        {
            return fitted;
        }
        let measure = |s: &str| cx.measure_text(s, TEXT_SIZE).width;
        let shown = trim_line(&full, width, TextTrimming::CharacterEllipsis, &measure);
        Self { full, width, shown }
    }

    /// The string to draw. A value that changed without a layout pass is drawn
    /// whole and clipped.
    fn text(fitted: Option<&Fitted>, full: String) -> String {
        match fitted {
            Some(fitted) if fitted.full == full => fitted.shown.clone(),
            _ => full,
        }
    }
}

struct Panel<T: 'static, K: Eq + Hash + 'static> {
    items: RwSignal<Vec<T>>,
    order: Memo<Order<K>>,
    sort: RwSignal<Option<(usize, SortDirection)>>,
    selected: RwSignal<Option<K>>,
    multi: Option<RwSignal<HashSet<K>>>,
    anchor: Option<K>,
    #[cfg(feature = "a11y")]
    label: Option<Formatter<T>>,
    columns: Rc<Vec<Column<T>>>,
    headers: bool,
    row_height: f64,
    picker: bool,
    focus: Option<usize>,
    hover: Option<usize>,
    row_count: usize,
    body: Rect,
    widths: Vec<f64>,
    resized: Vec<Option<f64>>,
    resizing: Option<(usize, f64, f64)>,
    scroll: f64,
    bar: VScrollbar,
    mounted: FxHashMap<(K, usize), NodeId>,
    clips: Vec<Rect>,
    mounted_revision: Option<u64>,
    /// Shortened text of the realized cells, by source index and column.
    fitted: FxHashMap<(usize, usize), Fitted>,
    headings: Vec<Fitted>,
    /// Size of a sample string. It changes with the text service, scale or language.
    text_probe: Size,
    /// Localized "No items" text. Only a dropdown shows it.
    empty_text: Option<String>,
}

impl<T, K: Clone + Eq + Hash> View for Table<T, K> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        tree.mount(move |tree| {
            if !self.headers {
                if self.columns.is_empty() {
                    self.columns.push(Column {
                        title: String::new(),
                        format: Rc::new(|_| String::new()),
                        view: None,
                        compare: None,
                        width: None,
                    });
                }
                if let Some(label) = &self.label {
                    self.columns[0].format = label.clone();
                }
            }
            assert!(
                !self.columns.is_empty(),
                "table() needs at least one column"
            );
            let columns = Rc::new(self.columns);
            let sorted_columns = columns.clone();
            let sort = signal(None::<(usize, SortDirection)>);
            let items = self.source.items;
            let order = Memo::new(move || {
                let mut order = self.source.order();
                if let Some((index, direction)) = sort.get() {
                    let col = &sorted_columns[index];
                    items.with(|rows| {
                        let directed = |cmp: Ordering| {
                            if direction == SortDirection::Ascending {
                                cmp
                            } else {
                                cmp.reverse()
                            }
                        };
                        if let Some(cmp) = &col.compare {
                            order
                                .rows
                                .sort_by(|&a, &b| directed(cmp(&rows[a], &rows[b])));
                        } else {
                            // Format each cell once, even when sorting many duplicate values.
                            let mut cached: Vec<_> = order
                                .rows
                                .iter()
                                .map(|&i| (i, (col.format)(&rows[i])))
                                .collect();
                            cached.sort_by(|a, b| {
                                directed(crate::gridview::compare_cells(&a.1, &b.1))
                            });
                            order.rows = cached.into_iter().map(|(i, _)| i).collect();
                        }
                    });
                }
                order
            });
            // A tree without a locale has no built-in strings to show.
            let empty_text = (self.picker && tree.language_tag().is_some())
                .then(|| tree.localization().message(Message::NoItems).to_owned());
            let id = tree.insert_widget(
                Panel {
                    items,
                    order,
                    sort,
                    selected: self.selection.unwrap_or_else(|| signal(None)),
                    multi: self.multi,
                    anchor: None,
                    #[cfg(feature = "a11y")]
                    label: self.label,
                    resized: columns.iter().map(|c| c.width).collect(),
                    columns,
                    row_height: self.row_height,
                    headers: self.headers,
                    picker: self.picker,
                    focus: None,
                    hover: None,
                    row_count: 0,
                    body: Rect::ZERO,
                    widths: Vec::new(),
                    resizing: None,
                    scroll: 0.,
                    bar: VScrollbar::default(),
                    mounted: FxHashMap::default(),
                    clips: Vec::new(),
                    mounted_revision: None,
                    fitted: FxHashMap::default(),
                    headings: Vec::new(),
                    text_probe: Size::ZERO,
                    empty_text,
                },
                Default::default(),
            );
            self.modifiers.apply(tree, id)
        })
    }
}

impl<T, K: Clone + Eq + Hash> Panel<T, K> {
    fn content(&self) -> f64 {
        self.row_count as f64 * self.row_height
    }
    fn max_scroll(&self) -> f64 {
        (self.content() - self.body.height()).max(0.)
    }
    fn visible(&self) -> Range<usize> {
        let start = (self.scroll / self.row_height).floor() as usize;
        let end = ((self.scroll + self.body.height()) / self.row_height).ceil() as usize;
        start..end.min(self.row_count)
    }
    fn row_rect(&self, visual: usize) -> Rect {
        let y = self.body.y0 + visual as f64 * self.row_height - self.scroll;
        Rect::new(self.body.x0, y, self.body.x1, y + self.row_height)
    }
    fn cell_rects(&self, row: Rect) -> impl Iterator<Item = Rect> + '_ {
        self.widths.iter().scan(row.x0, move |x, w| {
            let rect = Rect::new(*x, row.y0, *x + w, row.y1);
            *x += w;
            Some(rect)
        })
    }
    fn header(&self, b: Rect) -> Rect {
        Rect::new(self.body.x0, b.y0 + 1., self.body.x1, self.body.y0)
    }
    fn row_at(&self, p: Point) -> Option<usize> {
        let i = ((p.y - self.body.y0 + self.scroll) / self.row_height).floor() as usize;
        (self.body.contains(p) && i < self.row_count).then_some(i)
    }
    fn is_selected(&self, key: &K) -> bool {
        if let Some(multi) = self.multi {
            multi.with(|set| set.contains(key))
        } else {
            self.selected.with(|s| s.as_ref() == Some(key))
        }
    }
    fn active(&self) -> Option<usize> {
        self.selected
            .with(|s| s.as_ref().and_then(|key| self.position(key)))
    }
    fn position(&self, key: &K) -> Option<usize> {
        self.order.with(|o| {
            let index = o.by_key.get(key)?;
            o.rows.iter().position(|row| row == index)
        })
    }
    fn ensure_visible(&mut self, i: usize) {
        let top = i as f64 * self.row_height;
        self.scroll = self
            .scroll
            .min(top)
            .max(top + self.row_height - self.body.height())
            .clamp(0., self.max_scroll());
    }
    fn choose(&mut self, cx: &mut Cx<'_>, visual: usize, mods: Modifiers) {
        if visual >= self.row_count {
            return;
        }
        let key = self
            .order
            .with(|order| order.keys[order.rows[visual]].clone());
        if let Some(multi) = self.multi {
            let from = self.anchor.as_ref().and_then(|k| self.position(k));
            multi.update(|set| {
                if mods.contains(Modifiers::SHIFT)
                    && let Some(start) = from
                {
                    if !mods.contains(Modifiers::CTRL) {
                        set.clear();
                    }
                    self.order.with(|order| {
                        for &i in &order.rows[start.min(visual)..=start.max(visual)] {
                            set.insert(order.keys[i].clone());
                        }
                    });
                } else if mods.contains(Modifiers::CTRL) {
                    if !set.remove(&key) {
                        set.insert(key.clone());
                    }
                } else {
                    set.clear();
                    set.insert(key.clone());
                }
            });
        }
        if !mods.contains(Modifiers::SHIFT) || self.anchor.is_none() {
            self.anchor = Some(key.clone());
        }
        self.selected.set_if_changed(Some(key));
        self.ensure_visible(visual);
        if self.picker {
            cx.choose_popup();
        }
        cx.request_layout();
    }
    fn sort_column(&mut self, cx: &mut Cx<'_>, column: usize) {
        let next = match self.sort.get() {
            Some((i, SortDirection::Ascending)) if i == column => {
                Some((i, SortDirection::Descending))
            }
            Some((i, SortDirection::Descending)) if i == column => None,
            _ => Some((column, SortDirection::Ascending)),
        };
        self.sort.set(next);
        self.scroll = 0.;
        self.hover = None;
        cx.request_layout();
    }
    fn is_empty_picker(&self) -> bool {
        self.picker && self.row_count == 0
    }
    /// Shorten the headers and plain cells that are about to be painted.
    fn fit_text(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let probe = cx.measure_text("Ag...", TEXT_SIZE);
        if probe != self.text_probe {
            self.text_probe = probe;
            self.fitted.clear();
            self.headings.clear();
        }
        if self.headers {
            let sorted = self.sort.get().map(|(column, _)| column);
            let mut previous = std::mem::take(&mut self.headings).into_iter();
            self.headings = self
                .columns
                .iter()
                .zip(&self.widths)
                .enumerate()
                .map(|(i, (col, width))| {
                    let end = if sorted == Some(i) { 22. } else { CELL_END };
                    Fitted::new(
                        cx,
                        previous.next(),
                        col.title.clone(),
                        (width - CELL_START - end).max(0.),
                    )
                })
                .collect();
        }
        let mut previous = std::mem::take(&mut self.fitted);
        let mut next = FxHashMap::default();
        self.order.with(|order| {
            self.items.with(|items| {
                for visual in self.visible() {
                    let i = order.rows[visual];
                    for (j, (col, width)) in self.columns.iter().zip(&self.widths).enumerate() {
                        if col.view.is_none() {
                            let fitted = Fitted::new(
                                cx,
                                previous.remove(&(i, j)),
                                (col.format)(&items[i]),
                                (width - CELL_START - CELL_END).max(0.),
                            );
                            next.insert((i, j), fitted);
                        }
                    }
                }
            })
        });
        self.fitted = next;
    }
    fn realize(&mut self, cx: &mut TreeLayoutCx<'_>) {
        if self.columns.iter().all(|col| col.view.is_none()) {
            return;
        }
        let mut previous = std::mem::take(&mut self.mounted);
        let mut next = FxHashMap::default();
        let mut ids = Vec::new();
        let mut clips = Vec::new();
        self.order.with(|order| {
            self.items.with(|items| {
                if self.mounted_revision != Some(order.revision) {
                    previous.clear();
                }
                for visual in self.visible() {
                    let i = order.rows[visual];
                    for (idx, cell) in self.cell_rects(self.row_rect(visual)).enumerate() {
                        let Some(make) = &self.columns[idx].view else {
                            continue;
                        };
                        let clip = cell.intersect(self.body);
                        if clip.area() <= 0. {
                            continue;
                        }
                        let key = (order.keys[i].clone(), idx);
                        let id = previous
                            .remove(&key)
                            .unwrap_or_else(|| cx.mount_child(|| make(&items[i])));
                        let left = cell.x0 + CELL_START;
                        let inset = Rect::new(
                            left,
                            cell.y0 + 1.,
                            (cell.x1 - CELL_END).max(left),
                            cell.y1 - 1.,
                        );
                        let size = cx.measure_child(id, BoxConstraints::loose(inset.size()));
                        let y = cell.center().y - size.height * 0.5;
                        cx.arrange_child(id, Rect::new(inset.x0, y, inset.x1, y + size.height));
                        ids.push(id);
                        clips.push(clip);
                        next.insert(key, id);
                    }
                }
            })
        });
        self.mounted_revision = Some(self.items.revision());
        cx.realize(ids);
        self.clips = clips;
        self.mounted = next;
    }
}

impl<T, K: Clone + Eq + Hash> Widget for Panel<T, K> {
    fn scrolls_when_short(&self) -> bool {
        true
    }
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        if let Some(text) = &mut self.empty_text {
            *text = localization.message(Message::NoItems).to_owned();
        }
    }
    fn child_clip(&self, _: Rect, i: usize) -> Option<ChildClip> {
        self.clips.get(i).copied().map(ChildClip::rect)
    }
    fn hit_test_overlay(&self, _: Rect, p: Point) -> bool {
        self.bar
            .hit_track(self.body, p, self.scroll, self.content())
    }
    fn claims_touch_drag(&self, p: Point, _: f64, _: f64, b: Rect) -> bool {
        self.bar
            .hit_thumb(self.body, p, self.scroll, self.content())
            || (self.headers
                && self.header(b).contains(p)
                && self
                    .cell_rects(self.header(b))
                    .any(|r| (r.x1 - p.x).abs() <= 4.))
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let _ = self.sort.revision();
            self.order.with(|order| {
                self.row_count = order.rows.len();
                if self
                    .selected
                    .with(|sel| sel.as_ref().is_some_and(|k| !order.by_key.contains_key(k)))
                {
                    self.selected.set(None);
                }
                if let Some(multi) = self.multi
                    && multi.with(|set| set.iter().any(|k| !order.by_key.contains_key(k)))
                {
                    multi.update(|set| set.retain(|k| order.by_key.contains_key(k)));
                }
            });
            if self.picker {
                self.focus = self.active().or((self.row_count > 0).then_some(0));
            }
            // A formatter may read other signals. Reading one row here makes a
            // change to them lay out again, so the text is shortened again.
            self.order.with(|order| {
                if let Some(&i) = order.rows.first() {
                    self.items.with(|items| {
                        for col in self.columns.iter().filter(|col| col.view.is_none()) {
                            (col.format)(&items[i]);
                        }
                    });
                }
            });
            true
        })
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(
            if self.headers { 480. } else { 220. },
            if self.is_empty_picker() {
                self.row_height + 2.
            } else if self.picker {
                self.content().min(256.) + 2.
            } else {
                200.
            },
        ))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let mut body = bounds.inset(-1.);
        if self.headers {
            body.y0 = (body.y0 + 32.).min(body.y1);
        }
        self.body = body;
        self.scroll = self.scroll.clamp(0., self.max_scroll());
        if self.picker
            && let Some(i) = self.focus
        {
            self.ensure_visible(i);
        }
        let fixed: f64 = self.resized.iter().flatten().sum();
        let flexible = self.resized.iter().filter(|w| w.is_none()).count();
        let width = ((body.width() - fixed) / flexible.max(1) as f64).max(24.);
        self.widths = self.resized.iter().map(|w| w.unwrap_or(width)).collect();
        self.fit_text(cx);
        self.realize(cx);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, b: Rect, state: NodeFlags) {
        let t = *cx.theme();
        let frame = RoundedRect::from_rect(b, 6.);
        cx.fill_rounded_rect(frame, t.colors.surface);
        cx.stroke_rounded_rect(
            frame,
            if state.contains(NodeFlags::FOCUS_VISIBLE) {
                t.colors.focus_ring
            } else {
                t.colors.hairline
            },
            1.,
        );
        if self.headers {
            let header = self.header(b);
            cx.with_clip(header, |cx| {
                cx.fill_rect(header, t.colors.hover);
                for (i, cell) in self.cell_rects(header).enumerate() {
                    cx.with_clip(cell, |cx| {
                        let sorted = self.sort.get().filter(|(j, _)| *j == i);
                        let right = if sorted.is_some() { 22. } else { 6. };
                        cx.with_clip(
                            Rect::new(cell.x0, cell.y0, cell.x1 - right, cell.y1),
                            |cx| {
                                cx.draw_text(
                                    Fitted::text(
                                        self.headings.get(i),
                                        self.columns[i].title.clone(),
                                    ),
                                    Point::new(cell.x0 + CELL_START, cell.y0 + 6.),
                                    TEXT_SIZE,
                                    t.colors.text,
                                );
                            },
                        );
                        if let Some((_, dir)) = sorted {
                            let x = cell.x1 - 12.;
                            let y = cell.center().y;
                            let sign = if dir == SortDirection::Ascending {
                                1.
                            } else {
                                -1.
                            };
                            for dx in [-4., 4.] {
                                cx.draw_line(
                                    Point::new(x + dx, y + 2. * sign),
                                    Point::new(x, y - 2. * sign),
                                    t.colors.accent,
                                    1.5,
                                );
                            }
                        }
                    });
                    cx.fill_rect(
                        Rect::new(cell.x1 - 1., cell.y0 + 5., cell.x1, cell.y1 - 5.),
                        t.colors.hairline,
                    );
                }
                cx.fill_rect(
                    Rect::new(header.x0, header.y1 - 1., header.x1, header.y1),
                    t.colors.hairline,
                );
            });
        }
        cx.with_clip(self.body, |cx| {
            self.order.with(|order| {
                self.items.with(|rows| {
                    for pos in self.visible() {
                        let i = order.rows[pos];
                        let row = self.row_rect(pos);
                        let selected = self.is_selected(&order.keys[i]);
                        paint_row(
                            cx,
                            row,
                            state,
                            selected,
                            self.hover == Some(pos) || self.focus == Some(pos),
                        );
                        for (j, (col, cell)) in
                            self.columns.iter().zip(self.cell_rects(row)).enumerate()
                        {
                            if col.view.is_none() {
                                cx.with_clip(cell, |cx| {
                                    cx.draw_text(
                                        Fitted::text(
                                            self.fitted.get(&(i, j)),
                                            (col.format)(&rows[i]),
                                        ),
                                        Point::new(
                                            cell.x0 + CELL_START,
                                            cell.center().y - self.text_probe.height * 0.5,
                                        ),
                                        TEXT_SIZE,
                                        t.colors.text,
                                    );
                                });
                            }
                        }
                    }
                })
            });
            if self.is_empty_picker()
                && let Some(text) = &self.empty_text
            {
                let row = self.row_rect(0);
                cx.draw_text(
                    text.clone(),
                    Point::new(
                        row.x0 + CELL_START,
                        row.center().y - self.text_probe.height * 0.5,
                    ),
                    TEXT_SIZE,
                    t.colors.muted,
                );
            }
        });
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {
        self.bar.paint(cx, self.body, self.scroll, self.content());
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, b: Rect, state: NodeFlags) -> Propagation {
        if self.resizing.is_none() {
            match self
                .bar
                .handle_event(event, self.body, self.scroll, self.content())
            {
                ScrollbarOutcome::Consumed(next) => {
                    if let Some(y) = next {
                        self.scroll = y;
                        self.hover = None;
                        cx.request_layout();
                    }
                    cx.request_paint();
                    return Propagation::Stop;
                }
                ScrollbarOutcome::VisualChanged => cx.request_paint(),
                ScrollbarOutcome::Ignored => {}
            }
        }
        if let Some((_, dy)) = event.scroll_delta(self.row_height * 2.) {
            let next = (self.scroll - dy).clamp(0., self.max_scroll());
            if next == self.scroll {
                return Propagation::Continue;
            }
            self.scroll = next;
            self.hover = None;
            cx.request_layout();
            return Propagation::Stop;
        }
        match *event {
            Event::PointerMove { pos, .. } => {
                if let Some((i, origin, width)) = self.resizing {
                    self.resized[i] = Some((width + pos.x - origin).max(24.));
                    cx.request_layout();
                    return Propagation::Stop;
                }
                let next = self.row_at(pos);
                if next != self.hover {
                    self.hover = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                self.hover = None;
                cx.request_paint();
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
                ..
            } => {
                if self.headers && self.header(b).contains(pos) {
                    let header = self.header(b);
                    let resize = self
                        .cell_rects(header)
                        .position(|r| (r.x1 - pos.x).abs() <= 4.);
                    let sort = self.cell_rects(header).position(|r| r.contains(pos));
                    if let Some(i) = resize {
                        self.resizing = Some((i, pos.x, self.widths[i]));
                    } else if let Some(i) = sort {
                        self.sort_column(cx, i);
                    }
                    return Propagation::Stop;
                }
                if let Some(i) = self.row_at(pos) {
                    self.choose(cx, i, modifiers);
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::PointerUp { .. } | Event::PointerCancel if self.resizing.is_some() => {
                self.resizing = None;
                Propagation::Stop
            }
            Event::KeyDown { key, modifiers }
                if (self.picker || state.contains(NodeFlags::FOCUSED)) && self.row_count > 0 =>
            {
                let last = self.row_count - 1;
                let current = self.focus.or_else(|| self.active());
                let page = (self.body.height() / self.row_height).floor().max(1.) as usize;
                let next = match key {
                    Key::Home => 0,
                    Key::End => last,
                    Key::Up => current.unwrap_or(0).saturating_sub(1),
                    Key::Down => current.map_or(0, |v| (v + 1).min(last)),
                    Key::PageUp => current.unwrap_or(0).saturating_sub(page),
                    Key::PageDown => current.map_or(0, |v| (v + page).min(last)),
                    Key::Space | Key::Enter => current.unwrap_or(0),
                    _ => return Propagation::Continue,
                };
                if self.picker && !matches!(key, Key::Enter | Key::Space) {
                    self.focus = Some(next);
                    self.ensure_visible(next);
                    cx.request_layout();
                } else {
                    self.choose(cx, next, modifiers);
                }
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Node, Role};
        let mut node = Node::new(if self.headers {
            Role::Grid
        } else {
            Role::ListBox
        });
        if self.multi.is_some() {
            node.set_multiselectable();
        }
        Some(node)
    }
    #[cfg(feature = "a11y")]
    fn find_virtual_items(&self, role: sagui_core::accesskit::Role, name: &str) -> Vec<usize> {
        use sagui_core::accesskit::Role;
        if role
            != if self.headers {
                Role::Row
            } else {
                Role::ListBoxOption
            }
        {
            return Vec::new();
        }
        let caption = self.label.as_ref().unwrap_or(&self.columns[0].format);
        self.order.with(|order| {
            self.items.with(|rows| {
                order
                    .rows
                    .iter()
                    .enumerate()
                    .filter_map(|(pos, &i)| (caption(&rows[i]) == name).then_some(pos))
                    .collect()
            })
        })
    }
    #[cfg(feature = "a11y")]
    fn reveal_virtual_item(&mut self, i: usize) {
        self.ensure_visible(i);
    }
    #[cfg(feature = "a11y")]
    fn semantic_children(&self, b: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        use sagui_core::tree::SemanticChild;
        let mut nodes = vec![];
        if self.is_empty_picker()
            && let Some(text) = &self.empty_text
        {
            let mut node = Node::new(Role::Status);
            node.set_label(text.clone());
            node.set_disabled();
            nodes.push(SemanticChild::new("empty", self.body, node));
        }
        if self.headers {
            let header = self.header(b);
            for (j, (col, cell)) in self.columns.iter().zip(self.cell_rects(header)).enumerate() {
                let mut node = Node::new(Role::ColumnHeader);
                node.set_label(col.title.clone());
                node.add_action(Action::Click);
                nodes.push(SemanticChild::new(
                    format!("h:{j}"),
                    cell.intersect(header),
                    node,
                ));
            }
        }
        self.order.with(|order| {
            self.items.with(|rows| {
                for pos in self.visible() {
                    let i = order.rows[pos];
                    let row = self.row_rect(pos);
                    let id = semantic_key(&order.keys[i]);
                    let selected = self.is_selected(&order.keys[i]);
                    let mut node = Node::new(if self.headers {
                        Role::Row
                    } else {
                        Role::ListBoxOption
                    });
                    let caption = self.label.as_ref().unwrap_or(&self.columns[0].format);
                    node.set_label(caption(&rows[i]));
                    node.set_selected(selected);
                    node.add_action(Action::Click);
                    node.set_position_in_set(pos + 1);
                    node.set_size_of_set(self.row_count);
                    let mut item = SemanticChild::new(id.clone(), row.intersect(self.body), node);
                    item.current = self.focus.map_or_else(
                        || self.selected.with(|k| k.as_ref() == Some(&order.keys[i])),
                        |p| p == pos,
                    );
                    nodes.push(item);
                    if self.headers {
                        for (j, (col, cell)) in
                            self.columns.iter().zip(self.cell_rects(row)).enumerate()
                        {
                            let mut node = Node::new(Role::GridCell);
                            node.set_label((col.format)(&rows[i]));
                            node.add_action(Action::Click);
                            let mut child = SemanticChild::new(
                                format!("{id}/{j}"),
                                cell.intersect(self.body),
                                node,
                            );
                            child.parent = Some(id.clone());
                            nodes.push(child);
                        }
                    }
                }
            })
        });
        nodes
    }
    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        if action != sagui_core::accesskit::Action::Click {
            return;
        }
        if let Some(header) = key
            .strip_prefix("h:")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&i| i < self.columns.len())
        {
            self.sort_column(cx, header);
        } else {
            let id = key.split('/').next().unwrap_or("");
            if let Some(pos) = self.order.with(|o| {
                self.visible()
                    .find(|&p| semantic_key(&o.keys[o.rows[p]]) == id)
            }) {
                self.choose(cx, pos, Modifiers::empty());
            }
        }
    }
}

struct Picker<T: 'static, K: Eq + Hash + 'static> {
    source: Source<T, K>,
    order: Memo<Order<K>>,
    selected: RwSignal<Option<K>>,
    label: Formatter<T>,
    placeholder: String,
    shown: Option<String>,
}
impl<T, K: Clone + Eq + Hash> View for Select<T, K> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(move |tree| {
            let source = self.source.clone();
            let id = tree.insert_widget(
                Picker {
                    source: self.source,
                    order: Memo::new(move || source.order()),
                    selected: self.selected.unwrap_or_else(|| signal(None)),
                    label: self.label,
                    placeholder: self.placeholder,
                    shown: None,
                },
                Default::default(),
            );
            self.modifiers.apply(tree, id)
        })
    }
}
impl<T, K: Clone + Eq + Hash> Picker<T, K> {
    fn open(&self, cx: &mut Cx<'_>) {
        let options = Table {
            modifiers: Default::default(),
            source: self.source.clone(),
            columns: vec![],
            label: Some(self.label.clone()),
            selection: Some(self.selected),
            multi: None,
            row_height: 32.,
            headers: false,
            picker: true,
        };
        cx.popup(options).gap(2.0).match_width().open();
    }
}
impl<T, K: Clone + Eq + Hash> Widget for Picker<T, K> {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let selected = self.selected.get();
            self.shown = self.order.with(|o| {
                let key = selected.as_ref()?;
                let Some(&i) = o.by_key.get(key) else {
                    self.selected.set(None);
                    return None;
                };
                self.source
                    .items
                    .with(|items| Some((self.label)(&items[i])))
            });
            true
        })
    }
    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(
            180.,
            (cx.measure_text("Ag", crate::metrics::CONTROL_FONT_SIZE)
                .height
                + 2. * crate::metrics::CONTROL_PADDING_Y)
                .max(f64::from(cx.theme().input.height)),
        ))
    }
    fn paint(&self, cx: &mut PaintCx<'_>, b: Rect, state: NodeFlags) {
        let t = *cx.theme();
        let rounded = RoundedRect::from_rect(b, 5.);
        cx.fill_rounded_rect(rounded, t.colors.surface);
        cx.stroke_rounded_rect(
            rounded,
            if state.contains(NodeFlags::FOCUSED) {
                t.colors.focus_ring
            } else {
                t.colors.field
            },
            1.,
        );
        let text = self.shown.as_ref().unwrap_or(&self.placeholder);
        let color = if self.shown.is_some() && !state.contains(NodeFlags::DISABLED) {
            t.colors.text
        } else {
            t.colors.muted
        };
        cx.with_clip(Rect::new(b.x0, b.y0, (b.x1 - 24.).max(b.x0), b.y1), |cx| {
            cx.draw_text(
                text.clone(),
                Point::new(b.x0 + 10., b.center().y - 9.),
                14.,
                color,
            );
        });
        crate::icons::draw_chevron_down(cx, Point::new(b.x1 - 14., b.center().y), t.colors.muted);
    }
    fn event(&mut self, cx: &mut Cx<'_>, e: &Event, _: Rect, state: NodeFlags) -> Propagation {
        match *e {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {}
            Event::KeyDown {
                key: Key::Down | Key::Up | Key::Enter | Key::Space,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {}
            _ => return Propagation::Continue,
        }
        self.open(cx);
        Propagation::Stop
    }
    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut node = Node::new(Role::ComboBox);
        node.set_has_popup(sagui_core::accesskit::HasPopup::Listbox);
        if let Some(text) = &self.shown {
            node.set_value(text.clone());
        }
        if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.clone());
        }
        node.add_action(Action::Click);
        node.add_action(Action::Expand);
        Some(node)
    }
    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _: NodeFlags,
    ) {
        use sagui_core::accesskit::Action;
        if matches!(req.action, Action::Click | Action::Expand) {
            self.open(cx);
        }
    }
}
