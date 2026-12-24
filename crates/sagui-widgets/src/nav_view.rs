//! WinUI-style collapsible `NavigationView` with sidebar items and an active content pane.

use crate::label::{IntoTextSource, TextSource};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

type NavBuilder = dyn Fn(&mut UiTree) -> NodeId;

/// A keyed destination page in a `NavigationView`.
pub struct NavItem {
    key: String,
    title: TextSource,
    badge: Option<TextSource>,
    enabled: ReactiveProp<bool>,
    builder: std::rc::Rc<NavBuilder>,
}

impl Clone for NavItem {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            title: self.title.clone(),
            badge: self.badge.clone(),
            enabled: self.enabled.clone(),
            builder: self.builder.clone(),
        }
    }
}

/// Creates a `NavigationView` destination item with a reactive title and content view.
pub fn nav_item<V: View + 'static>(title: impl IntoTextSource, content: V) -> NavItem {
    static NEXT_STATIC_NAV: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let key = format!(
        "static-nav-{}",
        NEXT_STATIC_NAV.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let builder = std::rc::Rc::new(std::cell::RefCell::new(Some(Box::new(
        move |tree: &mut UiTree| content.build(tree),
    )
        as Box<dyn FnOnce(&mut UiTree) -> NodeId>)));
    let builder_fn = move |tree: &mut UiTree| {
        builder.borrow_mut().take().expect(
            "a mounted navigation page cannot be re-created after removal; use nav_factory_item",
        )(tree)
    };
    nav_factory_item(key, title, builder_fn)
}

/// Creates a keyed navigation destination whose content factory can rebuild it after removal.
pub fn nav_factory_item(
    key: impl Into<String>,
    title: impl IntoTextSource,
    builder: impl Fn(&mut UiTree) -> NodeId + 'static,
) -> NavItem {
    NavItem {
        key: key.into(),
        title: title.into_text_source(),
        badge: None,
        enabled: true.into_reactive(),
        builder: std::rc::Rc::new(builder),
    }
}

impl NavItem {
    /// Sets a custom 1–2 character icon/glyph shown when the sidebar is collapsed.
    pub fn icon(mut self, icon: impl IntoTextSource) -> Self {
        self.badge = Some(icon.into_text_source());
        self
    }

    /// Controls whether this destination can be selected interactively.
    pub fn enabled(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.enabled = enabled.into_reactive();
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaneDisplayMode {
    #[default]
    Left,
    LeftCompact,
    LeftMinimal,
    Top,
    Auto,
}

pub struct NavigationView {
    modifiers: sagui_core::tree::Modifiers,
    selected: RwSignal<usize>,
    items: ReactiveProp<Vec<NavItem>>,
    pane_width: f64,
    collapsed: bool,
    display_mode: PaneDisplayMode,
}

/// Creates a collapsible `NavigationView` bound to `selected`.
pub fn navigation_view(
    selected: RwSignal<usize>,
    items: impl IntoReactive<Vec<NavItem>>,
) -> NavigationView {
    NavigationView {
        modifiers: Default::default(),
        selected,
        items: items.into_reactive(),
        pane_width: 170.0,
        collapsed: false,
        display_mode: PaneDisplayMode::Left,
    }
}

impl NavigationView {
    pub fn pane_width(mut self, width: f64) -> Self {
        self.pane_width = width.max(80.0);
        self
    }

    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    pub fn display_mode(mut self, mode: PaneDisplayMode) -> Self {
        self.display_mode = mode;
        if mode == PaneDisplayMode::LeftCompact || mode == PaneDisplayMode::LeftMinimal {
            self.collapsed = true;
        }
        self
    }
}

struct NavigationViewWidget {
    selected: RwSignal<usize>,
    cached_selected: usize,
    items_source: ReactiveProp<Vec<NavItem>>,
    items: Vec<NavItem>,
    mounted: FxHashMap<String, NodeId>,
    pending_items: Option<Vec<NavItem>>,
    titles: Vec<String>,
    badges: Vec<String>,
    enabled: Vec<bool>,
    pane_width: f64,
    collapsed: bool,
    display_mode: PaneDisplayMode,
    hovered_item: Option<usize>,
    hover_toggle: bool,
}

impl NavigationView {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for NavigationView {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let initial_items = self.items.eval();
            tree.insert_widget(
                NavigationViewWidget {
                    selected: self.selected,
                    cached_selected: self.selected.get_untracked(),
                    items_source: self.items,
                    items: initial_items.clone(),
                    mounted: FxHashMap::default(),
                    pending_items: Some(initial_items),
                    titles: Vec::new(),
                    badges: Vec::new(),
                    enabled: Vec::new(),
                    pane_width: self.pane_width,
                    collapsed: self.collapsed,
                    display_mode: self.display_mode,
                    hovered_item: None,
                    hover_toggle: false,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl NavigationViewWidget {
    const COLLAPSED_W: f64 = 46.0;
    const ITEM_H: f64 = 34.0;
    const TOGGLE_H: f64 = 34.0;

    fn current_pane_w(&self) -> f64 {
        match self.display_mode {
            PaneDisplayMode::LeftMinimal if self.collapsed => 36.0,
            PaneDisplayMode::LeftCompact => Self::COLLAPSED_W,
            _ if self.collapsed => Self::COLLAPSED_W,
            _ => self.pane_width,
        }
    }

    fn toggle_rect(&self, bounds: Rect) -> Rect {
        Rect::new(
            bounds.x0 + 6.0,
            bounds.y0 + 6.0,
            bounds.x0 + self.current_pane_w() - 6.0,
            bounds.y0 + 6.0 + Self::TOGGLE_H,
        )
    }

    fn item_rect(&self, bounds: Rect, idx: usize) -> Rect {
        let top = bounds.y0 + 12.0 + Self::TOGGLE_H + idx as f64 * (Self::ITEM_H + 4.0);
        Rect::new(
            bounds.x0 + 6.0,
            top,
            bounds.x0 + self.current_pane_w() - 6.0,
            top + Self::ITEM_H,
        )
    }
}

impl Widget for NavigationViewWidget {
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
            self.titles.resize(self.items.len(), String::new());
            self.badges.resize(self.items.len(), String::new());
            self.enabled.resize(self.items.len(), true);
            for i in 0..self.items.len() {
                let next_title = self.items[i].title.eval();
                if self.titles[i] != next_title {
                    self.titles[i] = next_title;
                    changed = true;
                }
                let next_badge = match &self.items[i].badge {
                    Some(src) => src.eval(),
                    None => self.titles[i]
                        .chars()
                        .next()
                        .map(|c| c.to_string())
                        .unwrap_or_default(),
                };
                if self.badges[i] != next_badge {
                    self.badges[i] = next_badge;
                    changed = true;
                }
                let next_enabled = self.items[i].enabled.eval();
                if self.enabled[i] != next_enabled {
                    self.enabled[i] = next_enabled;
                    changed = true;
                }
            }
            if !self.items.is_empty() {
                let requested = self.selected.get().min(self.items.len() - 1);
                let clamped = if self.enabled[requested] {
                    requested
                } else {
                    self.enabled
                        .iter()
                        .position(|enabled| *enabled)
                        .unwrap_or(0)
                };
                if clamped != self.selected.get() {
                    self.selected.set(clamped);
                }
                if clamped != self.cached_selected {
                    self.cached_selected = clamped;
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
        assert_eq!(
            keys.len(),
            items.len(),
            "Sagui navigation keys must be unique"
        );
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
        let pane_w = self.current_pane_w();
        let content_max = Size::new(
            (constraints.max.width - pane_w - 16.0).max(0.0),
            (constraints.max.height - 16.0).max(0.0),
        );
        let mut content_sz = Size::ZERO;
        if let Some(&child) = children.get(self.cached_selected) {
            content_sz = cx.measure_child(child, BoxConstraints::loose(content_max));
        }
        let min_h = 20.0 + Self::TOGGLE_H + self.titles.len() as f64 * (Self::ITEM_H + 4.0);
        let w = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            pane_w + content_sz.width + 16.0
        };
        let h = if constraints.max.height.is_finite() {
            constraints.max.height
        } else {
            (content_sz.height + 16.0).max(min_h)
        };
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let pane_w = self.current_pane_w();
        let content_rect = Rect::new(
            (bounds.x0 + pane_w + 8.0).min(bounds.x1),
            bounds.y0 + 8.0,
            (bounds.x1 - 8.0).max(bounds.x0 + pane_w + 8.0),
            (bounds.y1 - 8.0).max(bounds.y0 + 8.0),
        );
        if let Some(&child) = children.get(self.cached_selected) {
            cx.arrange_child(child, content_rect);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let pane_w = self.current_pane_w();
        let pane = Rect::new(bounds.x0, bounds.y0, bounds.x0 + pane_w, bounds.y1);
        cx.fill_rect(pane, theme.colors.surface);
        cx.draw_line(
            Point::new(pane.x1, bounds.y0),
            Point::new(pane.x1, bounds.y1),
            theme.colors.hairline,
            1.0,
        );

        // Crisp vector hamburger toggle icon (3 horizontal bars)
        let toggle = self.toggle_rect(bounds);
        if self.hover_toggle {
            cx.fill_rounded_rect(RoundedRect::from_rect(toggle, 5.0), theme.colors.hover);
        }
        crate::icons::draw_hamburger(
            cx,
            toggle.x0 + 10.0,
            toggle.y0 + toggle.height() * 0.5,
            14.0,
            theme.colors.text,
        );

        for (i, title) in self.titles.iter().enumerate() {
            let rect = self.item_rect(bounds, i);
            let is_sel = i == self.cached_selected;
            if is_sel {
                cx.fill_rounded_rect(RoundedRect::from_rect(rect, 5.0), theme.colors.hover);
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(
                        Rect::new(rect.x0 + 2.0, rect.y0 + 7.0, rect.x0 + 5.0, rect.y1 - 7.0),
                        2.0,
                    ),
                    theme.colors.accent,
                );
            } else if self.hovered_item == Some(i) {
                cx.fill_rounded_rect(RoundedRect::from_rect(rect, 5.0), theme.colors.window);
            }
            let text = if self.collapsed {
                self.badges.get(i).cloned().unwrap_or_default()
            } else {
                title.clone()
            };
            cx.draw_text(
                text,
                Point::new(rect.x0 + 12.0, rect.y0 + 8.0),
                13.5,
                if !self.enabled.get(i).copied().unwrap_or(false) {
                    theme.colors.muted
                } else if is_sel {
                    theme.colors.accent
                } else {
                    theme.colors.text
                },
            );
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match event {
            Event::PointerMove { pos, .. } => {
                let over_toggle = self.toggle_rect(bounds).contains(*pos);
                let mut over_item = None;
                for i in 0..self.titles.len() {
                    if self.item_rect(bounds, i).contains(*pos) {
                        over_item = Some(i);
                        break;
                    }
                }
                if over_toggle != self.hover_toggle || over_item != self.hovered_item {
                    self.hover_toggle = over_toggle;
                    self.hovered_item = over_item;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hover_toggle || self.hovered_item.is_some() {
                    self.hover_toggle = false;
                    self.hovered_item = None;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.toggle_rect(bounds).contains(*pos) {
                    self.collapsed = !self.collapsed;
                    cx.request_layout();
                    return Propagation::Stop;
                }
                for i in 0..self.titles.len() {
                    if self.item_rect(bounds, i).contains(*pos) {
                        if self.enabled.get(i).copied().unwrap_or(false)
                            && i != self.cached_selected
                        {
                            self.selected.set(i);
                            cx.request_layout();
                        }
                        return Propagation::Stop;
                    }
                }
                Propagation::Continue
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Navigation);
        if let Some(title) = self.titles.get(self.cached_selected) {
            node.set_value(title.clone());
        }
        Some(node)
    }
}
