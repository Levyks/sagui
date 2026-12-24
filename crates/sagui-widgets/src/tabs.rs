use crate::label::{IntoTextSource, TextSource};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

type TabBuilder = dyn Fn(&mut UiTree) -> NodeId;

/// Cloneable tab descriptor. Keys are stable identity used when a reactive tab list is reordered.
pub struct TabItem {
    key: String,
    header: TextSource,
    enabled: ReactiveProp<bool>,
    builder: std::rc::Rc<TabBuilder>,
}

impl Clone for TabItem {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            header: self.header.clone(),
            enabled: self.enabled.clone(),
            builder: self.builder.clone(),
        }
    }
}

/// Creates a tab entry with a reactive header label and content view.
pub fn tab_item<V: View + 'static>(header: impl IntoTextSource, content: V) -> TabItem {
    static NEXT_STATIC_TAB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let key = format!(
        "static-tab-{}",
        NEXT_STATIC_TAB.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let builder = std::rc::Rc::new(std::cell::RefCell::new(Some(Box::new(
        move |tree: &mut UiTree| content.build(tree),
    )
        as Box<dyn FnOnce(&mut UiTree) -> NodeId>)));
    let builder_fn = {
        let builder = builder.clone();
        move |tree: &mut UiTree| {
            builder
                .borrow_mut()
                .take()
                .expect("a mounted tab content builder cannot be re-created after removal; use tab_factory_item")(
                    tree,
                )
        }
    };
    tab_factory_item(key, header, builder_fn)
}

/// Creates a keyed tab entry whose content factory can rebuild the page if it is removed and re-added.
pub fn tab_factory_item(
    key: impl Into<String>,
    header: impl IntoTextSource,
    builder: impl Fn(&mut UiTree) -> NodeId + 'static,
) -> TabItem {
    TabItem {
        key: key.into(),
        header: header.into_text_source(),
        enabled: true.into_reactive(),
        builder: std::rc::Rc::new(builder),
    }
}

impl TabItem {
    /// Controls whether this tab can be selected interactively or through keyboard navigation.
    pub fn enabled(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.enabled = enabled.into_reactive();
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabPlacement {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabStyle {
    #[default]
    Underline,
    Card,
    Pill,
}

pub struct TabControl {
    modifiers: sagui_core::tree::Modifiers,
    selected: Binding<usize>,
    keyed: bool,
    tabs: ReactiveProp<Vec<TabItem>>,
    style: TabStyle,
    placement: TabPlacement,
    closable: bool,
    on_close: Option<Box<dyn FnMut(usize)>>,
}

/// Creates a `TabControl` bound to a reactive `selected` tab index.
pub fn tab_control(selected: RwSignal<usize>, tabs: impl IntoReactive<Vec<TabItem>>) -> TabControl {
    TabControl {
        modifiers: Default::default(),
        selected: selected.bind(),
        keyed: false,
        tabs: tabs.into_reactive(),
        style: TabStyle::Underline,
        placement: TabPlacement::Top,
        closable: false,
        on_close: None,
    }
}

/// Dynamic pages selected by application key. Page builders are called once per
/// live key. The selected key is preserved through reorder, and removal selects
/// the first remaining page. A page may read the source by key for live details.
pub fn keyed_tabs<T: 'static, K: Clone + Eq + std::hash::Hash + 'static, V: View + 'static>(
    items: RwSignal<Vec<T>>,
    selected: RwSignal<Option<K>>,
    key: impl Fn(&T) -> K + 'static,
    title: impl Fn(&T) -> String + 'static,
    page: impl Fn(K) -> V + 'static,
) -> TabControl {
    use std::hash::Hasher;
    use std::rc::Rc;
    let key = Rc::new(key);
    let read = key.clone();
    let write = key.clone();
    let page = Rc::new(page);
    let selected = Binding::new(
        move || {
            selected.with(|sel| {
                items.with(|rows| {
                    rows.iter()
                        .position(|r| Some(&read(r)) == sel.as_ref())
                        .unwrap_or(if rows.is_empty() && sel.is_some() {
                            0
                        } else {
                            usize::MAX
                        })
                })
            })
        },
        move |i| selected.set(items.with(|rows| rows.get(i).map(|r| write(r)))),
    );
    let tabs = ReactiveProp::Dynamic(Rc::new(move || {
        items.with(|rows| {
            let mut keys = FxHashSet::default();
            rows.iter()
                .map(|item| {
                    let k = key(item);
                    assert!(keys.insert(k.clone()), "duplicate tab key");
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    k.hash(&mut hasher);
                    let page = page.clone();
                    tab_factory_item(hasher.finish().to_string(), title(item), move |tree| {
                        page(k.clone()).build(tree)
                    })
                })
                .collect()
        })
    }));
    TabControl {
        modifiers: Default::default(),
        selected,
        keyed: true,
        tabs,
        style: TabStyle::Underline,
        placement: TabPlacement::Top,
        closable: false,
        on_close: None,
    }
}

impl TabControl {
    pub fn style(mut self, style: TabStyle) -> Self {
        self.style = style;
        self
    }
    pub fn placement(mut self, placement: TabPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    pub fn on_close(mut self, f: impl FnMut(usize) + 'static) -> Self {
        self.closable = true;
        self.on_close = Some(Box::new(f));
        self
    }
}

struct TabControlWidget {
    selected: Binding<usize>,
    keyed: bool,
    cached_selected: usize,
    items_source: ReactiveProp<Vec<TabItem>>,
    items: Vec<TabItem>,
    mounted: FxHashMap<String, NodeId>,
    pending_items: Option<Vec<TabItem>>,
    headers: Vec<String>,
    enabled: Vec<bool>,
    header_rects: Vec<Rect>,
    header_height: f64,
    strip: Rect,
    hovered_tab: Option<usize>,
    style: TabStyle,
    placement: TabPlacement,
    closable: bool,
    on_close: Option<Box<dyn FnMut(usize)>>,
}

impl TabControl {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for TabControl {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let initial_items = self.tabs.eval();
            tree.insert_widget(
                TabControlWidget {
                    cached_selected: self.selected.get(),
                    selected: self.selected,
                    keyed: self.keyed,
                    items_source: self.tabs,
                    items: initial_items.clone(),
                    mounted: FxHashMap::default(),
                    pending_items: Some(initial_items),
                    headers: Vec::new(),
                    enabled: Vec::new(),
                    header_rects: Vec::new(),
                    header_height: 36.0,
                    strip: Rect::ZERO,
                    hovered_tab: None,
                    style: self.style,
                    placement: self.placement,
                    closable: self.closable,
                    on_close: self.on_close,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for TabControlWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn is_child_visible(&self, index: usize) -> bool {
        index == self.cached_selected
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_items = self.items_source.eval();
            let old_selected_key = self
                .items
                .get(self.cached_selected)
                .map(|item| item.key.clone());
            let same_keys = self.items.len() == next_items.len()
                && self
                    .items
                    .iter()
                    .zip(&next_items)
                    .all(|(old, new)| old.key == new.key);
            let mut changed = false;
            if !same_keys {
                self.pending_items = Some(next_items.clone());
                let next_selected = old_selected_key
                    .and_then(|key| next_items.iter().position(|item| item.key == key))
                    .unwrap_or(0)
                    .min(next_items.len().saturating_sub(1));
                if next_items.is_empty() {
                    self.cached_selected = 0;
                } else {
                    if !self.keyed && next_selected != self.cached_selected {
                        self.selected.set(next_selected);
                    }
                    self.cached_selected = next_selected;
                }
                changed = true;
            }
            self.items = next_items;
            self.headers.resize(self.items.len(), String::new());
            self.enabled.resize(self.items.len(), true);
            for (index, item) in self.items.iter().enumerate() {
                let next_header = item.header.eval();
                if self.headers[index] != next_header {
                    self.headers[index] = next_header;
                    changed = true;
                }
                let next_enabled = item.enabled.eval();
                if self.enabled[index] != next_enabled {
                    self.enabled[index] = next_enabled;
                    changed = true;
                }
            }
            if !self.items.is_empty() {
                let max_idx = self.items.len() - 1;
                let raw = self.selected.get();
                let requested = if self.keyed && raw > max_idx {
                    0
                } else {
                    raw.min(max_idx)
                };
                let next = if self.enabled[requested] {
                    requested
                } else {
                    self.enabled
                        .iter()
                        .position(|enabled| *enabled)
                        .unwrap_or(0)
                };
                if next != self.selected.get() {
                    self.selected.set(next);
                }
                if next != self.cached_selected {
                    self.cached_selected = next;
                    changed = true;
                }
            } else if self.keyed && self.selected.get() != usize::MAX {
                self.selected.set(usize::MAX);
                self.cached_selected = 0;
                changed = true;
            } else if self.cached_selected != 0 {
                self.cached_selected = 0;
                changed = true;
            }
            changed
        })
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let Some(items) = self.pending_items.take() else {
            return false;
        };
        let keys: FxHashSet<&str> = items.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(keys.len(), items.len(), "Sagui tab keys must be unique");
        self.mounted.retain(|key, _| keys.contains(key.as_str()));
        let mut children = SmallVec::with_capacity(items.len());
        for item in items {
            let node = match self.mounted.entry(item.key.clone()) {
                std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    *entry.insert(tree.mount(|tree| (item.builder)(tree)))
                }
            };
            children.push(node);
        }
        if tree.children_of(self_id) == children {
            return false;
        }
        tree.replace_children(self_id, children);
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let horizontal = matches!(self.placement, TabPlacement::Top | TabPlacement::Bottom);
        let extra = if self.closable { 16. } else { 0. };
        let total = self
            .headers
            .iter()
            .map(|h| cx.measure_text(h, 14.).width + 28. + extra)
            .sum::<f64>();
        let space = if horizontal {
            Size::new(
                constraints.max.width,
                (constraints.max.height - self.header_height).max(0.),
            )
        } else {
            Size::new(
                (constraints.max.width - 128.0_f64.min(constraints.max.width * 0.4)).max(0.),
                constraints.max.height,
            )
        };
        let page = children
            .get(self.cached_selected)
            .map(|&child| cx.measure_child(child, BoxConstraints::loose(space)))
            .unwrap_or(Size::ZERO);
        constraints.constrain(if horizontal {
            Size::new(
                page.width.max(total + 12.),
                page.height + self.header_height,
            )
        } else {
            Size::new(
                page.width + 128.,
                page.height.max(self.headers.len() as f64 * 34. + 8.),
            )
        })
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let h = self.header_height.min(bounds.height());
        let w = 128.0_f64.min(bounds.width() * 0.4);
        let mut page = bounds;
        let mut strip = bounds;
        match self.placement {
            TabPlacement::Top => {
                strip.y1 = bounds.y0 + h;
                page.y0 = strip.y1;
            }
            TabPlacement::Bottom => {
                strip.y0 = bounds.y1 - h;
                page.y1 = strip.y0;
            }
            TabPlacement::Left => {
                strip.x1 = bounds.x0 + w;
                page.x0 = strip.x1;
            }
            TabPlacement::Right => {
                strip.x0 = bounds.x1 - w;
                page.x1 = strip.x0;
            }
        }
        self.strip = strip;
        self.header_rects.clear();
        let extra = if self.closable { 16. } else { 0. };
        let horizontal = matches!(self.placement, TabPlacement::Top | TabPlacement::Bottom);
        let mut cursor = if horizontal {
            strip.x0 + 8.
        } else {
            strip.y0 + 6.
        };
        for title in &self.headers {
            let rect = if horizontal {
                let width = cx.measure_text(title, 14.).width + 24. + extra;
                let y = strip.y0
                    + if self.placement == TabPlacement::Top {
                        4.
                    } else {
                        2.
                    };
                let rect = Rect::from_origin_size(
                    Point::new(cursor, y),
                    Size::new(width, (h - 5.).max(0.)),
                );
                cursor += width + 4.;
                rect
            } else {
                let rect = Rect::from_origin_size(
                    Point::new(strip.x0 + 4., cursor),
                    Size::new((w - 8.).max(0.), 30.),
                );
                cursor += 34.;
                rect
            };
            self.header_rects.push(rect);
        }
        if let Some(active) = self.header_rects.get(self.cached_selected).copied() {
            // Keep keyboard selection reachable even in a very narrow strip.
            let offset = if horizontal {
                (active.x1 - strip.x1 + 4.)
                    .max(0.)
                    .min(active.x0 - strip.x0)
            } else {
                (active.y1 - strip.y1 + 4.)
                    .max(0.)
                    .min(active.y0 - strip.y0)
            };
            for rect in &mut self.header_rects {
                if horizontal {
                    rect.x0 -= offset;
                    rect.x1 -= offset;
                } else {
                    rect.y0 -= offset;
                    rect.y1 -= offset;
                }
                *rect = rect.intersect(strip);
            }
        }
        if let Some(&child) = children.get(self.cached_selected) {
            cx.arrange_child(child, page);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, _bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let strip = self.strip;
        let edge = |r: Rect, t: f64, inset: f64| match self.placement {
            TabPlacement::Top => Rect::new(r.x0 + inset, r.y1 - t, r.x1 - inset, r.y1),
            TabPlacement::Bottom => Rect::new(r.x0 + inset, r.y0, r.x1 - inset, r.y0 + t),
            TabPlacement::Left => Rect::new(r.x1 - t, r.y0 + inset, r.x1, r.y1 - inset),
            TabPlacement::Right => Rect::new(r.x0, r.y0 + inset, r.x0 + t, r.y1 - inset),
        };
        if self.style != TabStyle::Pill {
            cx.fill_rect(edge(strip, 1., 0.), theme.colors.hairline);
        }
        cx.with_clip(strip, |cx| {
            for (i, (label, &rect)) in self.headers.iter().zip(&self.header_rects).enumerate() {
                if rect.width() < 16. || rect.height() < 16. {
                    continue;
                }
                let active = i == self.cached_selected;
                let hovered = self.hovered_tab == Some(i);

                if active && self.enabled[i] {
                    match self.style {
                        TabStyle::Underline => {
                            let mut marker = edge(strip, 2., 0.);
                            if matches!(self.placement, TabPlacement::Top | TabPlacement::Bottom) {
                                marker.x0 = rect.x0 + 12.;
                                marker.x1 = (rect.x1 - 12. - if self.closable { 16. } else { 0. })
                                    .max(marker.x0);
                            } else {
                                marker.y0 = rect.y0 + 4.;
                                marker.y1 = rect.y1 - 4.;
                            }
                            cx.fill_rect(marker, theme.colors.accent);
                        }
                        TabStyle::Pill => cx.fill_rounded_rect(
                            RoundedRect::from_rect(rect, 14.),
                            theme.colors.selection,
                        ),
                        TabStyle::Card => {
                            let mut card = rect;
                            match self.placement {
                                TabPlacement::Top => card.y1 = strip.y1,
                                TabPlacement::Bottom => card.y0 = strip.y0,
                                TabPlacement::Left => card.x1 = strip.x1,
                                TabPlacement::Right => card.x0 = strip.x0,
                            }
                            cx.fill_rect(card, theme.colors.surface);
                            cx.stroke_rect(card, theme.colors.hairline, 1.);
                            cx.fill_rect(edge(card, 1.5, 0.5), theme.colors.surface);
                        }
                    }
                } else if hovered && self.style == TabStyle::Pill {
                    cx.fill_rounded_rect(RoundedRect::from_rect(rect, 14.), theme.colors.hover);
                }
                if active && state.contains(NodeFlags::FOCUS_VISIBLE) {
                    cx.stroke_rounded_rect(
                        RoundedRect::from_rect(rect.inset(-1.5), 6.0),
                        theme.colors.focus_ring,
                        1.75,
                    );
                }

                let text_color = if !self.enabled.get(i).copied().unwrap_or(false) {
                    theme.colors.muted
                } else if active {
                    theme.colors.accent_ink
                } else if hovered {
                    theme.colors.text
                } else {
                    theme.colors.muted
                };
                // Tab header text is interior-clipped to its own header rect —
                // squeezed tabs must not ink over neighboring tabs.
                let close_reserve = if self.closable { 18.0 } else { 4.0 };
                let text_clip = Rect::new(
                    rect.x0 + 4.0,
                    rect.y0,
                    (rect.x1 - close_reserve).max(rect.x0 + 4.0),
                    rect.y1,
                );
                cx.with_clip(text_clip, |cx| {
                    cx.draw_text(
                        label.clone(),
                        Point::new(rect.x0 + 12.0, rect.y0 + 6.5),
                        14.0,
                        text_color,
                    );
                });
                if self.closable {
                    crate::icons::draw_close_x(
                        cx,
                        Point::new(rect.x1 - 12.0, rect.center().y),
                        3.5,
                        theme.colors.muted,
                    );
                }
            }
        });
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerWheel { pos, delta_y, .. }
                if self.strip.contains(pos) && delta_y != 0. =>
            {
                let range = if delta_y < 0. {
                    self.cached_selected + 1..self.headers.len()
                } else {
                    0..self.cached_selected
                };
                let next = if delta_y < 0. {
                    range.into_iter().find(|&i| self.enabled[i])
                } else {
                    range.rev().find(|&i| self.enabled[i])
                };
                if let Some(i) = next {
                    self.selected.set(i);
                    cx.request_layout();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::PointerMove { pos, .. } => {
                let next = self
                    .header_rects
                    .iter()
                    .position(|r| r.width() >= 16. && r.height() >= 16. && r.contains(pos));
                if next != self.hovered_tab {
                    self.hovered_tab = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(idx) = self
                    .header_rects
                    .iter()
                    .position(|r| r.width() >= 16. && r.height() >= 16. && r.contains(pos))
                {
                    if !self.enabled[idx] {
                        return Propagation::Stop;
                    }
                    if self.closable
                        && pos.x >= self.header_rects[idx].x1 - 22.0
                        && let Some(cb) = self.on_close.as_mut()
                    {
                        cb(idx);
                        cx.request_layout();
                        return Propagation::Stop;
                    }
                    if self.enabled.get(idx).copied().unwrap_or(false) {
                        self.selected.set(idx);
                        cx.request_layout();
                    }
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => {
                let count = self.headers.len();
                if count == 0 {
                    return Propagation::Continue;
                }
                let vertical = matches!(self.placement, TabPlacement::Left | TabPlacement::Right);
                match (vertical, key) {
                    (false, Key::Right | Key::Left) | (true, Key::Down | Key::Up) => {
                        let forward = matches!(key, Key::Right | Key::Down);
                        for step in 1..=count {
                            let idx = if forward {
                                (self.cached_selected + step) % count
                            } else {
                                (self.cached_selected + count - (step % count)) % count
                            };
                            if self.enabled.get(idx).copied().unwrap_or(false) {
                                self.selected.set(idx);
                                cx.request_layout();
                                break;
                            }
                        }
                        Propagation::Stop
                    }
                    _ => Propagation::Continue,
                }
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        self.headers
            .iter()
            .zip(&self.header_rects)
            .enumerate()
            .map(|(i, (title, &rect))| {
                let mut node = Node::new(Role::Tab);
                node.set_label(title.clone());
                node.set_selected(i == self.cached_selected);
                if self.enabled[i] {
                    node.add_action(Action::Click);
                } else {
                    node.set_disabled();
                }
                {
                    let mut tab =
                        sagui_core::tree::SemanticChild::new(self.items[i].key.clone(), rect, node);
                    tab.current = i == self.cached_selected;
                    tab
                }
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
        if action == sagui_core::accesskit::Action::Click
            && let Some(i) = self.items.iter().position(|item| item.key == key)
            && self.enabled[i]
        {
            self.selected.set(i);
            cx.request_layout();
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::TabList);
        if let Some(title) = self.headers.get(self.cached_selected) {
            node.set_value(title.clone());
        }
        Some(node)
    }
}
