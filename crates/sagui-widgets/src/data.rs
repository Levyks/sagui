//! Typed, key-based data widgets. Filtering and sorting affect only the presentation.
//! A key must identify a single item across the entire source, including filtered rows.
//! Filtering preserves selection. Removing a key from the source clears its selection.
//! Display and cell builders borrow each item, so rows need not implement `Clone`.
use crate::{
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
use std::{collections::HashSet, hash::Hash, ops::Range, rc::Rc};

type Formatter<T> = Rc<dyn Fn(&T) -> String>;
type KeyOf<T, K> = Rc<dyn Fn(&T) -> K>;
type Predicate<T> = Rc<dyn Fn(&T) -> bool>;
type Cell<T> = Rc<dyn Fn(&T) -> AnyView>;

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
/// so an application never has to reorder its model to filter it.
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

/// A single column of keyed rows. See [`list`].
pub struct Table<T: 'static, K: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    source: Source<T, K>,
    /// The view of `.row()`. Without one, rows are their label.
    view: Option<Cell<T>>,
    label: Option<Formatter<T>>,
    selection: Option<RwSignal<Option<K>>>,
    multi: Option<RwSignal<HashSet<K>>>,
    row_height: f64,
    picker: bool,
}

/// A single-column list with keyboard and selection behavior.
pub type List<T, K> = Table<T, K>;

/// Build a keyed list. Use `.label()` for borrowed strings or `.format_label()` for owned strings.
pub fn list<T, K: Clone + Eq + Hash + 'static>(
    items: RwSignal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
) -> List<T, K> {
    Table {
        modifiers: Default::default(),
        source: Source {
            items,
            key: Rc::new(key),
            predicate: None,
        },
        view: None,
        label: None,
        selection: None,
        multi: None,
        row_height: 32.,
        picker: false,
    }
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
    /// Use arbitrary content for each list item. Supply an accessible name with `.label()`.
    pub fn row<V: View + 'static>(mut self, f: impl Fn(&T) -> V + 'static) -> Self {
        self.view = Some(Rc::new(move |item| f(item).boxed()));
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
    selected: RwSignal<Option<K>>,
    multi: Option<RwSignal<HashSet<K>>>,
    anchor: Option<K>,
    format: Formatter<T>,
    view: Option<Cell<T>>,
    row_height: f64,
    picker: bool,
    focus: Option<usize>,
    hover: Option<usize>,
    row_count: usize,
    body: Rect,
    scroll: f64,
    bar: VScrollbar,
    mounted: FxHashMap<K, NodeId>,
    clips: Vec<Rect>,
    mounted_revision: Option<u64>,
    /// Shortened text of the realized rows, by source index.
    fitted: FxHashMap<usize, Fitted>,
    /// Size of a sample string. It changes with the text service, scale or language.
    text_probe: Size,
    /// Localized "No items" text. Only a dropdown shows it.
    empty_text: Option<String>,
}

impl<T, K: Clone + Eq + Hash> View for Table<T, K> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(move |tree| {
            let source = self.source.clone();
            let items = self.source.items;
            let order = Memo::new(move || source.order());
            // A tree without a locale has no built-in strings to show.
            let empty_text = (self.picker && tree.language_tag().is_some())
                .then(|| tree.localization().message(Message::NoItems).to_owned());
            let format = self
                .label
                .clone()
                .unwrap_or_else(|| Rc::new(|_| String::new()));
            let id = tree.insert_widget(
                Panel {
                    items,
                    order,
                    selected: self.selection.unwrap_or_else(|| signal(None)),
                    multi: self.multi,
                    anchor: None,
                    format,
                    view: self.view,
                    row_height: self.row_height,
                    picker: self.picker,
                    focus: None,
                    hover: None,
                    row_count: 0,
                    body: Rect::ZERO,
                    scroll: 0.,
                    bar: VScrollbar::default(),
                    mounted: FxHashMap::default(),
                    clips: Vec::new(),
                    mounted_revision: None,
                    fitted: FxHashMap::default(),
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
    fn is_empty_picker(&self) -> bool {
        self.picker && self.row_count == 0
    }
    /// Shorten the labels that are about to be painted.
    fn fit_text(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let probe = cx.measure_text("Ag...", TEXT_SIZE);
        if probe != self.text_probe {
            self.text_probe = probe;
            self.fitted.clear();
        }
        if self.view.is_some() {
            return;
        }
        let width = (self.body.width() - CELL_START - CELL_END).max(0.);
        let mut previous = std::mem::take(&mut self.fitted);
        let mut next = FxHashMap::default();
        self.order.with(|order| {
            self.items.with(|items| {
                for visual in self.visible() {
                    let i = order.rows[visual];
                    let text = (self.format)(&items[i]);
                    next.insert(i, Fitted::new(cx, previous.remove(&i), text, width));
                }
            })
        });
        self.fitted = next;
    }
    fn realize(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let Some(make) = self.view.clone() else {
            return;
        };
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
                    let row = self.row_rect(visual);
                    let clip = row.intersect(self.body);
                    if clip.area() <= 0. {
                        continue;
                    }
                    let key = order.keys[i].clone();
                    let id = previous
                        .remove(&key)
                        .unwrap_or_else(|| cx.mount_child(|| make(&items[i])));
                    let left = row.x0 + CELL_START;
                    let inset = Rect::new(
                        left,
                        row.y0 + 1.,
                        (row.x1 - CELL_END).max(left),
                        row.y1 - 1.,
                    );
                    let size = cx.measure_child(id, BoxConstraints::loose(inset.size()));
                    let y = row.center().y - size.height * 0.5;
                    cx.arrange_child(id, Rect::new(inset.x0, y, inset.x1, y + size.height));
                    ids.push(id);
                    clips.push(clip);
                    next.insert(key, id);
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
    fn claims_touch_drag(&self, p: Point, _: f64, _: f64, _: Rect) -> bool {
        self.bar
            .hit_thumb(self.body, p, self.scroll, self.content())
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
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
                if let Some(&i) = order.rows.first()
                    && self.view.is_none()
                {
                    self.items.with(|items| (self.format)(&items[i]));
                }
            });
            true
        })
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(
            220.,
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
        self.body = bounds.inset(-1.);
        self.scroll = self.scroll.clamp(0., self.max_scroll());
        if self.picker
            && let Some(i) = self.focus
        {
            self.ensure_visible(i);
        }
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
        cx.with_clip(self.body, |cx| {
            self.order.with(|order| {
                self.items.with(|rows| {
                    for pos in self.visible() {
                        let i = order.rows[pos];
                        let row = self.row_rect(pos);
                        let selected = self.is_selected(&order.keys[i]);
                        crate::chrome::row(
                            cx,
                            row,
                            state.contains(NodeFlags::FOCUSED),
                            selected,
                            self.hover == Some(pos) || self.focus == Some(pos),
                        );
                        if self.view.is_none() {
                            cx.with_clip(row, |cx| {
                                cx.draw_text(
                                    Fitted::text(self.fitted.get(&i), (self.format)(&rows[i])),
                                    Point::new(
                                        row.x0 + CELL_START,
                                        row.center().y - self.text_probe.height * 0.5,
                                    ),
                                    TEXT_SIZE,
                                    t.colors.text,
                                );
                            });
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

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, state: NodeFlags) -> Propagation {
        {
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
                if let Some(i) = self.row_at(pos) {
                    self.choose(cx, i, modifiers);
                    return Propagation::Stop;
                }
                Propagation::Continue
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
        let mut node = Node::new(Role::ListBox);
        if self.multi.is_some() {
            node.set_multiselectable();
        }
        Some(node)
    }
    #[cfg(feature = "a11y")]
    fn find_virtual_items(&self, role: sagui_core::accesskit::Role, name: &str) -> Vec<usize> {
        use sagui_core::accesskit::Role;
        if role != Role::ListBoxOption {
            return Vec::new();
        }
        let caption = &self.format;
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
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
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
        self.order.with(|order| {
            self.items.with(|rows| {
                for pos in self.visible() {
                    let i = order.rows[pos];
                    let row = self.row_rect(pos);
                    let id = semantic_key(&order.keys[i]);
                    let selected = self.is_selected(&order.keys[i]);
                    let mut node = Node::new(Role::ListBoxOption);
                    node.set_label((self.format)(&rows[i]));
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
        if let Some(pos) = self.order.with(|o| {
            self.visible()
                .find(|&p| semantic_key(&o.keys[o.rows[p]]) == key)
        }) {
            self.choose(cx, pos, Modifiers::empty());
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
            view: None,
            label: Some(self.label.clone()),
            selection: Some(self.selected),
            multi: None,
            row_height: 32.,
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
