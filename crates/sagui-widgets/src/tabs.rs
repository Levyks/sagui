use crate::label::{IntoTextSource, TextSource};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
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

pub struct TabControl {
    selected: RwSignal<usize>,
    tabs: ReactiveProp<Vec<TabItem>>,
    placement: TabPlacement,
    closable: bool,
    on_close: Option<Box<dyn FnMut(usize)>>,
}

/// Creates a `TabControl` bound to a reactive `selected` tab index.
pub fn tab_control(selected: RwSignal<usize>, tabs: impl IntoReactive<Vec<TabItem>>) -> TabControl {
    TabControl {
        selected,
        tabs: tabs.into_reactive(),
        placement: TabPlacement::Top,
        closable: false,
        on_close: None,
    }
}

impl TabControl {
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
    selected: RwSignal<usize>,
    cached_selected: usize,
    items_source: ReactiveProp<Vec<TabItem>>,
    items: Vec<TabItem>,
    mounted: FxHashMap<String, NodeId>,
    pending_items: Option<Vec<TabItem>>,
    headers: Vec<String>,
    enabled: Vec<bool>,
    header_rects: Vec<Rect>,
    header_height: f64,
    hovered_tab: Option<usize>,
    placement: TabPlacement,
    closable: bool,
    on_close: Option<Box<dyn FnMut(usize)>>,
}

impl View for TabControl {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let initial_items = self.tabs.eval();
        tree.insert_widget(
            TabControlWidget {
                selected: self.selected,
                cached_selected: self.selected.get_untracked(),
                items_source: self.tabs,
                items: initial_items.clone(),
                mounted: FxHashMap::default(),
                pending_items: Some(initial_items),
                headers: Vec::new(),
                enabled: Vec::new(),
                header_rects: Vec::new(),
                header_height: 36.0,
                hovered_tab: None,
                placement: self.placement,
                closable: self.closable,
                on_close: self.on_close,
            },
            SmallVec::new(),
        )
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
                    if next_selected != self.cached_selected {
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
                let requested = self.selected.get().min(max_idx);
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
                    *entry.insert((item.builder)(tree))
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
        let mut strip_w = 0.0_f64;
        for h in &self.headers {
            strip_w += cx.measure_text(h, 14.0).width + 28.0 + 4.0;
        }
        let content_constraints = BoxConstraints::loose(Size::new(
            constraints.max.width,
            (constraints.max.height - self.header_height).max(0.0),
        ));
        let content_size = children
            .get(self.cached_selected)
            .map(|&c| cx.measure_child(c, content_constraints))
            .unwrap_or(Size::ZERO);

        Size::new(
            content_size.width.max(strip_w),
            self.header_height + content_size.height,
        )
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        self.header_rects.clear();
        let extra_close = if self.closable { 16.0 } else { 0.0 };
        let content_rect = match self.placement {
            TabPlacement::Top => {
                let mut x = bounds.x0 + 8.0;
                for h in &self.headers {
                    let tw = cx.measure_text(h, 14.0).width + 24.0 + extra_close;
                    self.header_rects.push(Rect::from_origin_size(
                        Point::new(x, bounds.y0 + 4.0),
                        Size::new(tw, self.header_height - 5.0),
                    ));
                    x += tw + 4.0;
                }
                Rect::new(
                    bounds.x0,
                    bounds.y0 + self.header_height,
                    bounds.x1,
                    bounds.y1.max(bounds.y0 + self.header_height),
                )
            }
            TabPlacement::Bottom => {
                let strip_y = (bounds.y1 - self.header_height).max(bounds.y0);
                let mut x = bounds.x0 + 8.0;
                for h in &self.headers {
                    let tw = cx.measure_text(h, 14.0).width + 24.0 + extra_close;
                    self.header_rects.push(Rect::from_origin_size(
                        Point::new(x, strip_y + 2.0),
                        Size::new(tw, self.header_height - 5.0),
                    ));
                    x += tw + 4.0;
                }
                Rect::new(bounds.x0, bounds.y0, bounds.x1, strip_y)
            }
            TabPlacement::Left => {
                let strip_w = 128.0_f64.min(bounds.width() * 0.4);
                let mut y = bounds.y0 + 6.0;
                for _ in &self.headers {
                    self.header_rects.push(Rect::from_origin_size(
                        Point::new(bounds.x0 + 4.0, y),
                        Size::new((strip_w - 8.0).max(20.0), 30.0),
                    ));
                    y += 34.0;
                }
                Rect::new(bounds.x0 + strip_w, bounds.y0, bounds.x1, bounds.y1)
            }
            TabPlacement::Right => {
                let strip_w = 128.0_f64.min(bounds.width() * 0.4);
                let strip_x = (bounds.x1 - strip_w).max(bounds.x0);
                let mut y = bounds.y0 + 6.0;
                for _ in &self.headers {
                    self.header_rects.push(Rect::from_origin_size(
                        Point::new(strip_x + 4.0, y),
                        Size::new((strip_w - 8.0).max(20.0), 30.0),
                    ));
                    y += 34.0;
                }
                Rect::new(bounds.x0, bounds.y0, strip_x, bounds.y1)
            }
        };
        if let Some(&active) = children.get(self.cached_selected) {
            cx.arrange_child(active, content_rect);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let strip = Rect::new(
            bounds.x0,
            bounds.y0,
            bounds.x1,
            bounds.y0 + self.header_height,
        );
        cx.fill_rect(strip, theme.surface_alt_bg);
        cx.fill_rect(
            Rect::new(bounds.x0, strip.y1 - 1.0, bounds.x1, strip.y1),
            theme.border,
        );

        for (i, (label, &rect)) in self.headers.iter().zip(&self.header_rects).enumerate() {
            let active = i == self.cached_selected;
            let hovered = self.hovered_tab == Some(i);

            if active {
                let rr = RoundedRect::from_rect(rect, 5.0);
                cx.fill_rounded_rect(rr, theme.surface_bg);
                cx.stroke_rounded_rect(rr, theme.border, 1.0);
                cx.fill_rect(
                    Rect::new(rect.x0 + 8.0, rect.y1 - 2.5, rect.x1 - 8.0, rect.y1),
                    theme.accent,
                );
            } else if hovered {
                let hover_rect = Rect::new(rect.x0, rect.y0 + 1.0, rect.x1, rect.y1 - 2.0);
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(hover_rect, 5.0),
                    sagui_core::color::Color::rgba(128, 128, 128, 28),
                );
            }

            if active && state.contains(NodeFlags::FOCUS_VISIBLE) {
                cx.stroke_rounded_rect(
                    RoundedRect::from_rect(rect.inset(-1.5), 6.0),
                    theme.focus_ring,
                    1.75,
                );
            }

            let text_color = if !self.enabled.get(i).copied().unwrap_or(false) {
                theme.muted_text
            } else if active {
                theme.accent
            } else {
                theme.text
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
                    theme.muted_text,
                );
            }
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerMove { pos, .. } => {
                let next = self.header_rects.iter().position(|r| r.contains(pos));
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
                if let Some(idx) = self.header_rects.iter().position(|r| r.contains(pos)) {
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
                match key {
                    Key::Right | Key::Left => {
                        let forward = key == Key::Right;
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
