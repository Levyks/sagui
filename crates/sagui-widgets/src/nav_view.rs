//! WinUI-style collapsible `NavigationView` with sidebar items and an active content pane.

use rustc_hash::FxHashSet;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// A single destination page in a `NavigationView`.
pub struct NavItem {
    title: String,
    badge: String,
    builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
}

/// Creates a `NavigationView` destination item with a short badge/icon string and content view.
pub fn nav_item<V: View + 'static>(
    title: impl Into<String>,
    content: V,
) -> NavItem {
    let title = title.into();
    let badge = title.chars().next().map(|c| c.to_string()).unwrap_or_default();
    NavItem {
        title,
        badge,
        builder: Box::new(move |tree| content.build(tree)),
    }
}

impl NavItem {
    /// Sets a custom 1–2 character icon/glyph shown when the sidebar is collapsed.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.badge = icon.into();
        self
    }
}

pub struct NavigationView {
    selected: RwSignal<usize>,
    items: Vec<NavItem>,
    pane_width: f64,
    collapsed: bool,
    out_id: Option<*mut NodeId>,
}

/// Creates a collapsible left-sidebar `NavigationView` bound to `selected`.
pub fn navigation_view(selected: RwSignal<usize>, items: Vec<NavItem>) -> NavigationView {
    NavigationView {
        selected,
        items,
        pane_width: 170.0,
        collapsed: false,
        out_id: None,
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

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct NavigationViewWidget {
    selected: RwSignal<usize>,
    cached_selected: usize,
    titles: Vec<String>,
    badges: Vec<String>,
    pane_width: f64,
    collapsed: bool,
    hovered_item: Option<usize>,
    hover_toggle: bool,
}

impl View for NavigationView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let mut children = SmallVec::new();
        let mut titles = Vec::with_capacity(self.items.len());
        let mut badges = Vec::with_capacity(self.items.len());
        for item in self.items {
            titles.push(item.title);
            badges.push(item.badge);
            children.push((item.builder)(tree));
        }
        let id = tree.insert_widget(
            NavigationViewWidget {
                selected: self.selected,
                cached_selected: self.selected.get(),
                titles,
                badges,
                pane_width: self.pane_width,
                collapsed: self.collapsed,
                hovered_item: None,
                hover_toggle: false,
            },
            children,
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl NavigationViewWidget {
    const COLLAPSED_W: f64 = 46.0;
    const ITEM_H: f64 = 34.0;
    const TOGGLE_H: f64 = 34.0;

    fn current_pane_w(&self) -> f64 {
        if self.collapsed {
            Self::COLLAPSED_W
        } else {
            self.pane_width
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
        let (next, deps) = reactive::track_reads(|| self.selected.get());
        let clamped = if self.titles.is_empty() {
            0
        } else {
            next.min(self.titles.len() - 1)
        };
        let changed = clamped != self.cached_selected;
        self.cached_selected = clamped;
        (changed, deps)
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
        cx.fill_rect(pane, theme.surface_bg);
        cx.draw_line(
            Point::new(pane.x1, bounds.y0),
            Point::new(pane.x1, bounds.y1),
            theme.border,
            1.0,
        );

        // Crisp vector hamburger toggle icon (3 horizontal bars)
        let toggle = self.toggle_rect(bounds);
        if self.hover_toggle {
            cx.fill_rounded_rect(RoundedRect::from_rect(toggle, 5.0), theme.surface_alt_bg);
        }
        let hx0 = toggle.x0 + 10.0;
        let hx1 = hx0 + 14.0;
        let hy = toggle.y0 + toggle.height() * 0.5;
        for dy in [-4.5, 0.0, 4.5] {
            cx.draw_line(
                Point::new(hx0, hy + dy),
                Point::new(hx1, hy + dy),
                theme.text,
                1.6,
            );
        }

        for (i, title) in self.titles.iter().enumerate() {
            let rect = self.item_rect(bounds, i);
            let is_sel = i == self.cached_selected;
            if is_sel {
                cx.fill_rounded_rect(RoundedRect::from_rect(rect, 5.0), theme.surface_alt_bg);
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(
                        Rect::new(rect.x0 + 2.0, rect.y0 + 7.0, rect.x0 + 5.0, rect.y1 - 7.0),
                        2.0,
                    ),
                    theme.accent,
                );
            } else if self.hovered_item == Some(i) {
                cx.fill_rounded_rect(RoundedRect::from_rect(rect, 5.0), theme.window_bg);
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
                if is_sel { theme.accent } else { theme.text },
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
                        if i != self.cached_selected {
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
}
