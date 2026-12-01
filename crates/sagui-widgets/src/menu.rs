use sagui_core::color::Color;
use sagui_core::event::{Event, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};
use std::rc::Rc;

/// Recursive menu entry model used by `MenuBar`, `ContextMenu`, `PopupMenu`, and `TrayIcon`.
#[derive(Clone)]
pub enum MenuItem {
    Action {
        label: String,
        enabled: bool,
        on_click: Rc<dyn Fn(&mut Cx<'_>)>,
    },
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<MenuItem>,
    },
    Separator,
}

impl MenuItem {
    pub fn action(label: impl Into<String>, on_click: impl Fn(&mut Cx<'_>) + 'static) -> Self {
        Self::Action {
            label: label.into(),
            enabled: true,
            on_click: Rc::new(on_click),
        }
    }

    pub fn submenu(label: impl Into<String>, items: Vec<MenuItem>) -> Self {
        Self::Submenu {
            label: label.into(),
            enabled: true,
            items,
        }
    }

    pub fn disabled(label: impl Into<String>) -> Self {
        Self::Action {
            label: label.into(),
            enabled: false,
            on_click: Rc::new(|_| {}),
        }
    }

    pub fn separator() -> Self {
        Self::Separator
    }
}

/// Floating popup menu view rendered in `UiTree`'s overlay layer (supports nested submenus).
pub struct PopupMenu {
    items: Vec<MenuItem>,
    min_width: f64,
    depth: usize,
}

pub fn popup_menu(items: Vec<MenuItem>) -> PopupMenu {
    PopupMenu {
        items,
        min_width: 150.0,
        depth: 1,
    }
}

impl PopupMenu {
    pub fn min_width(mut self, w: f64) -> Self {
        self.min_width = w;
        self
    }

    /// Sets the overlay stack depth (`0` when hosted as the root of its own popup window,
    /// `1` when hosted as the first overlay inside a main window).
    pub fn overlay_depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }
}

struct PopupMenuWidget {
    items: Vec<MenuItem>,
    min_width: f64,
    depth: usize,
    item_rects: Vec<Rect>,
    hovered: Option<usize>,
    open_submenu: Option<usize>,
    /// Safe-triangle ("menu aim") state: last cursor position on the active submenu row
    /// and the estimated near-edge `(top, bottom)` of the open child submenu.
    aim_origin: Option<Point>,
    aim_edge: Option<(Point, Point)>,
}

impl View for PopupMenu {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            PopupMenuWidget {
                items: self.items,
                min_width: self.min_width,
                depth: self.depth,
                item_rects: Vec::new(),
                hovered: None,
                open_submenu: None,
                aim_origin: None,
                aim_edge: None,
            },
            SmallVec::new(),
        )
    }
}

/// Returns `true` if `p` lies inside (or on the edge of) triangle `(a, b, c)`.
fn point_in_triangle(p: Point, a: Point, b: Point, c: Point) -> bool {
    let cross = |u: Point, v: Point, w: Point| (v.x - u.x) * (w.y - u.y) - (v.y - u.y) * (w.x - u.x);
    let d1 = cross(p, a, b);
    let d2 = cross(p, b, c);
    let d3 = cross(p, c, a);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

fn estimated_submenu_height(items: &[MenuItem]) -> f64 {
    let mut h = 8.0;
    for item in items {
        h += match item {
            MenuItem::Separator => 9.0,
            MenuItem::Action { .. } | MenuItem::Submenu { .. } => 28.0,
        };
    }
    h
}

impl Widget for PopupMenuWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        let mut w = self.min_width;
        let mut h = 8.0_f64;
        for item in &self.items {
            match item {
                MenuItem::Action { label, .. } => {
                    let tw = cx.measure_text(label, 13.5).width + 28.0;
                    w = w.max(tw);
                    h += 28.0;
                }
                MenuItem::Submenu { label, .. } => {
                    let tw = cx.measure_text(label, 13.5).width + 44.0;
                    w = w.max(tw);
                    h += 28.0;
                }
                MenuItem::Separator => h += 9.0,
            }
        }
        Size::new(w, h)
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.item_rects.clear();
        let mut y = bounds.y0 + 4.0;
        for item in &self.items {
            let h = match item {
                MenuItem::Action { .. } | MenuItem::Submenu { .. } => 28.0,
                MenuItem::Separator => 9.0,
            };
            self.item_rects.push(Rect::from_origin_size(
                Point::new(bounds.x0 + 4.0, y),
                Size::new((bounds.width() - 8.0).max(0.0), h),
            ));
            y += h;
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let shadow = RoundedRect::from_rect(bounds.inflate(1.0, 1.0) + sagui_core::geometry::Vec2::new(0.0, 2.0), 7.0);
        cx.fill_rounded_rect(shadow, Color::rgba(0, 0, 0, 40));

        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.surface_bg);
        cx.stroke_rounded_rect(rr, theme.border, 1.0);

        for (i, (item, &rect)) in self.items.iter().zip(&self.item_rects).enumerate() {
            match item {
                MenuItem::Separator => {
                    let mid_y = rect.y0 + rect.height() * 0.5;
                    cx.fill_rect(
                        Rect::new(rect.x0 + 6.0, mid_y, rect.x1 - 6.0, mid_y + 1.0),
                        theme.border,
                    );
                }
                MenuItem::Action { label, enabled, .. } => {
                    let hovered = *enabled && self.hovered == Some(i);
                    if hovered {
                        cx.fill_rounded_rect(RoundedRect::from_rect(rect, 4.0), theme.accent);
                    }
                    let color = if !enabled {
                        theme.muted_text
                    } else if hovered {
                        theme.accent_text
                    } else {
                        theme.text
                    };
                    cx.draw_text(
                        label.clone(),
                        Point::new(rect.x0 + 10.0, rect.y0 + 5.0),
                        13.5,
                        color,
                    );
                }
                MenuItem::Submenu { label, enabled, .. } => {
                    let highlighted = *enabled && (self.hovered == Some(i) || self.open_submenu == Some(i));
                    if highlighted {
                        cx.fill_rounded_rect(RoundedRect::from_rect(rect, 4.0), theme.accent);
                    }
                    let color = if !enabled {
                        theme.muted_text
                    } else if highlighted {
                        theme.accent_text
                    } else {
                        theme.text
                    };
                    cx.draw_text(
                        label.clone(),
                        Point::new(rect.x0 + 10.0, rect.y0 + 5.0),
                        13.5,
                        color,
                    );
                    cx.draw_text(
                        ">".to_owned(),
                        Point::new(rect.x1 - 16.0, rect.y0 + 5.0),
                        13.0,
                        color,
                    );
                }
            }
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerLeave => {
                if self.hovered.is_some() {
                    self.hovered = None;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerMove { pos, .. } => {
                let next = self.item_rects.iter().position(|r| r.contains(pos));

                // While hovering the currently open submenu row, keep updating the aim cone apex.
                if next.is_some() && next == self.open_submenu {
                    self.aim_origin = Some(pos);
                }

                // If a submenu is open and the pointer moves diagonally over a sibling item toward
                // the submenu edge, keep the submenu open via the safe-triangle ("menu aim") cone.
                if let (Some(open_idx), Some(next_idx)) = (self.open_submenu, next) {
                    if next_idx != open_idx {
                        if let (Some(origin), Some((edge_top, edge_bot))) =
                            (self.aim_origin, self.aim_edge)
                        {
                            let moving_right = pos.x > origin.x + 1.0
                                && point_in_triangle(pos, origin, edge_top, edge_bot);
                            let left_top = Point::new(bounds.x0, edge_top.y);
                            let left_bot = Point::new(bounds.x0, edge_bot.y);
                            let moving_left = pos.x < origin.x - 1.0
                                && point_in_triangle(pos, origin, left_top, left_bot);
                            if moving_right || moving_left {
                                return Propagation::Stop;
                            }
                        }
                    }
                }

                if next != self.hovered {
                    self.hovered = next;
                    if let Some(idx) = next {
                        if let Some(MenuItem::Submenu {
                            enabled: true,
                            items,
                            ..
                        }) = self.items.get(idx)
                        {
                            if self.open_submenu != Some(idx) {
                                self.open_submenu = Some(idx);
                                let rect = self.item_rects[idx];
                                let sub_h = estimated_submenu_height(items);
                                let top_y = rect.y0 - 4.0;
                                self.aim_origin = Some(pos);
                                self.aim_edge = Some((
                                    Point::new(bounds.x1, top_y - 6.0),
                                    Point::new(bounds.x1, top_y + sub_h + 6.0),
                                ));
                                cx.open_child_popup(
                                    self.depth,
                                    Point::new(bounds.x1 - 2.0, top_y),
                                    popup_menu(items.clone()).overlay_depth(self.depth + 1),
                                );
                            }
                        } else if self.open_submenu.is_some() {
                            self.open_submenu = None;
                            self.aim_origin = None;
                            self.aim_edge = None;
                            cx.trim_popups(self.depth);
                        }
                    }
                    // Note: when `next == None` (the 4px border padding between parent and submenu),
                    // intentionally keep the open submenu alive so crossing the border never closes it.
                    cx.request_paint();
                }
                Propagation::Stop
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(idx) = self.item_rects.iter().position(|r| r.contains(pos)) {
                    match self.items.get(idx) {
                        Some(MenuItem::Action {
                            enabled: true,
                            on_click,
                            ..
                        }) => {
                            let cb = on_click.clone();
                            cb(cx);
                            cx.close_popups();
                            return Propagation::Stop;
                        }
                        Some(MenuItem::Submenu {
                            enabled: true,
                            items,
                            ..
                        }) => {
                            self.open_submenu = Some(idx);
                            let rect = self.item_rects[idx];
                            cx.open_child_popup(
                                self.depth,
                                Point::new(bounds.x1 - 2.0, rect.y0 - 4.0),
                                popup_menu(items.clone()).overlay_depth(self.depth + 1),
                            );
                            return Propagation::Stop;
                        }
                        _ => {}
                    }
                }
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}

/// Top-level `MenuBar` strip whose items open floating `PopupMenu` dropdowns.
pub struct MenuBar {
    menus: Vec<(String, Vec<MenuItem>)>,
    out_id: Option<*mut NodeId>,
}

pub fn menu_bar(menus: Vec<(impl Into<String>, Vec<MenuItem>)>) -> MenuBar {
    MenuBar {
        menus: menus.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        out_id: None,
    }
}

impl MenuBar {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct MenuBarWidget {
    menus: Vec<(String, Vec<MenuItem>)>,
    item_rects: Vec<Rect>,
    hovered: Option<usize>,
}

impl View for MenuBar {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            MenuBarWidget {
                menus: self.menus,
                item_rects: Vec::new(),
                hovered: None,
            },
            SmallVec::new(),
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for MenuBarWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let mut w = 8.0;
        for (title, _) in &self.menus {
            w += cx.measure_text(title, 13.5).width + 20.0;
        }
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            w
        };
        Size::new(width, 28.0)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.item_rects.clear();
        let mut x = bounds.x0 + 6.0;
        for (title, _) in &self.menus {
            let tw = cx.measure_text(title, 13.5).width + 18.0;
            self.item_rects.push(Rect::from_origin_size(
                Point::new(x, bounds.y0 + 2.0),
                Size::new(tw, bounds.height() - 4.0),
            ));
            x += tw + 2.0;
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        cx.fill_rect(bounds, theme.surface_bg);
        cx.fill_rect(
            Rect::new(bounds.x0, bounds.y1 - 1.0, bounds.x1, bounds.y1),
            theme.border,
        );

        for (i, ((title, _), &rect)) in self.menus.iter().zip(&self.item_rects).enumerate() {
            if self.hovered == Some(i) {
                cx.fill_rounded_rect(RoundedRect::from_rect(rect, 4.0), theme.surface_alt_bg);
            }
            cx.draw_text(
                title.clone(),
                Point::new(rect.x0 + 9.0, rect.y0 + 3.0),
                13.5,
                theme.text,
            );
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerMove { pos, .. } => {
                let next = self.item_rects.iter().position(|r| r.contains(pos));
                if next != self.hovered {
                    self.hovered = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(idx) = self.item_rects.iter().position(|r| r.contains(pos)) {
                    let rect = self.item_rects[idx];
                    let items = self.menus[idx].1.clone();
                    cx.open_popup(Point::new(rect.x0, rect.y1 + 2.0), popup_menu(items));
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            _ => Propagation::Continue,
        }
    }
}

/// Wrapper view that opens a `PopupMenu` when right-clicked.
pub struct ContextMenu<C> {
    child: C,
    items: Vec<MenuItem>,
}

pub fn context_menu<C: View>(child: C, items: Vec<MenuItem>) -> ContextMenu<C> {
    ContextMenu { child, items }
}

struct ContextMenuWidget {
    items: Vec<MenuItem>,
}

impl<C: View> View for ContextMenu<C> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child_id = self.child.build(tree);
        tree.insert_widget(ContextMenuWidget { items: self.items }, smallvec![child_id])
    }
}

impl Widget for ContextMenuWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        children
            .first()
            .map(|&c| cx.measure_child(c, constraints))
            .unwrap_or(Size::ZERO)
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        if let Event::PointerDown {
            pos,
            button: MouseButton::Right,
            ..
        } = *event
        {
            cx.open_popup(pos, popup_menu(self.items.clone()));
            return Propagation::Stop;
        }
        Propagation::Continue
    }
}
