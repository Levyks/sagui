use crate::label::{IntoTextSource, TextSource};
use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, IntoReactive, Memo, ReactiveProp, ReadSignal, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, PopupHandle, Side, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};
use std::rc::{Rc, Weak};

/// Cloneable boolean input used by menu entries. Dynamic closures are shared with cloned
/// submenu popups, so an already-open menu continues observing the original source.
#[derive(Clone)]
pub enum BoolSource {
    Static(bool),
    Dynamic(Rc<dyn Fn() -> bool + 'static>),
}

impl BoolSource {
    pub fn eval(&self) -> bool {
        match self {
            Self::Static(v) => *v,
            Self::Dynamic(f) => f(),
        }
    }
}

pub trait IntoBoolSource {
    fn into_bool_source(self) -> BoolSource;
}

impl IntoBoolSource for bool {
    fn into_bool_source(self) -> BoolSource {
        BoolSource::Static(self)
    }
}

impl IntoBoolSource for RwSignal<bool> {
    fn into_bool_source(self) -> BoolSource {
        BoolSource::Dynamic(Rc::new(move || self.get()))
    }
}

impl IntoBoolSource for ReadSignal<bool> {
    fn into_bool_source(self) -> BoolSource {
        BoolSource::Dynamic(Rc::new(move || self.get()))
    }
}

impl IntoBoolSource for Memo<bool> {
    fn into_bool_source(self) -> BoolSource {
        BoolSource::Dynamic(Rc::new(move || self.get()))
    }
}

impl<F: Fn() -> bool + 'static> IntoBoolSource for F {
    fn into_bool_source(self) -> BoolSource {
        BoolSource::Dynamic(Rc::new(self))
    }
}

/// Recursive menu entry model used by `MenuBar`, `ContextMenu`, `PopupMenu`, and `TrayIcon`.
#[derive(Clone)]
pub enum MenuItem {
    Action {
        label: TextSource,
        shortcut: Option<TextSource>,
        icon: Option<TextSource>,
        checked: Option<RwSignal<bool>>,
        enabled: BoolSource,
        on_click: Rc<dyn Fn(&mut Cx<'_>)>,
    },
    Submenu {
        label: TextSource,
        enabled: BoolSource,
        items: Vec<MenuItem>,
    },
    Separator,
}

/// A menu representation of a shared desktop action.
pub fn menu_item(action: sagui_core::command::UiAction) -> MenuItem {
    let mut item = MenuItem::action(
        move || action.label(),
        move |_| {
            action.invoke();
        },
    )
    .enabled(move || action.is_enabled());
    if let Some(icon) = action.icon_text() {
        item = item.icon(icon);
    }
    if let Some(chord) = action.key() {
        item = item.shortcut(format!("{:?} {:?}", chord.modifiers, chord.key));
    }
    item
}

impl MenuItem {
    pub fn action(label: impl IntoTextSource, on_click: impl Fn(&mut Cx<'_>) + 'static) -> Self {
        Self::Action {
            label: label.into_text_source(),
            shortcut: None,
            icon: None,
            checked: None,
            enabled: BoolSource::Static(true),
            on_click: Rc::new(on_click),
        }
    }

    pub fn checkable(label: impl IntoTextSource, checked: RwSignal<bool>) -> Self {
        Self::Action {
            label: label.into_text_source(),
            shortcut: None,
            icon: None,
            checked: Some(checked),
            enabled: BoolSource::Static(true),
            on_click: Rc::new(move |_| checked.update(|v| *v = !*v)),
        }
    }

    pub fn shortcut(mut self, shortcut: impl IntoTextSource) -> Self {
        if let Self::Action { shortcut: s, .. } = &mut self {
            *s = Some(shortcut.into_text_source());
        }
        self
    }

    pub fn icon(mut self, icon: impl IntoTextSource) -> Self {
        if let Self::Action { icon: i, .. } = &mut self {
            *i = Some(icon.into_text_source());
        }
        self
    }

    pub fn enabled(mut self, enabled: impl IntoBoolSource) -> Self {
        match &mut self {
            Self::Action { enabled: e, .. } | Self::Submenu { enabled: e, .. } => {
                *e = enabled.into_bool_source();
            }
            Self::Separator => {}
        }
        self
    }

    pub fn submenu(label: impl IntoTextSource, items: Vec<MenuItem>) -> Self {
        Self::Submenu {
            label: label.into_text_source(),
            enabled: BoolSource::Static(true),
            items,
        }
    }

    pub fn disabled(label: impl IntoTextSource) -> Self {
        Self::Action {
            label: label.into_text_source(),
            shortcut: None,
            icon: None,
            checked: None,
            enabled: BoolSource::Static(false),
            on_click: Rc::new(|_| {}),
        }
    }

    pub fn separator() -> Self {
        Self::Separator
    }
}

fn menu_signature(items: &[MenuItem], out: &mut Vec<String>) {
    for item in items {
        match item {
            MenuItem::Action {
                label,
                shortcut,
                icon,
                enabled,
                ..
            } => {
                out.push(format!(
                    "a\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
                    label.eval(),
                    shortcut.as_ref().map(TextSource::eval).unwrap_or_default(),
                    icon.as_ref().map(TextSource::eval).unwrap_or_default(),
                    enabled.eval()
                ));
            }
            MenuItem::Submenu {
                label,
                enabled,
                items,
            } => {
                out.push(format!("s\u{1f}{}\u{1f}{}", label.eval(), enabled.eval()));
                menu_signature(items, out);
            }
            MenuItem::Separator => out.push("-".to_string()),
        }
    }
}

/// Floating popup menu view rendered in `UiTree`'s overlay layer (supports nested submenus).
///
/// A menu taller than the window scrolls by wheel, touch, scrollbar and keyboard.
pub struct PopupMenu {
    modifiers: sagui_core::tree::Modifiers,
    items: ReactiveProp<Vec<MenuItem>>,
    localized_labels: Vec<Option<Message>>,
    min_width: f64,
    depth: usize,
    /// The popup holding the first menu of the chain, for a submenu.
    chain: Option<PopupHandle>,
    /// Lets the parent menu see that this submenu is gone.
    alive: Rc<()>,
}

pub fn popup_menu(items: impl IntoReactive<Vec<MenuItem>>) -> PopupMenu {
    PopupMenu {
        modifiers: Default::default(),
        items: items.into_reactive(),
        localized_labels: Vec::new(),
        min_width: 150.0,
        depth: 1,
        chain: None,
        alive: Rc::default(),
    }
}

pub(crate) fn localized_popup_menu(items: Vec<(Option<Message>, MenuItem)>) -> PopupMenu {
    let (localized_labels, items): (Vec<_>, Vec<_>) = items.into_iter().unzip();
    let mut menu = popup_menu(items);
    menu.localized_labels = localized_labels;
    menu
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
    source_items: ReactiveProp<Vec<MenuItem>>,
    items: Vec<MenuItem>,
    localized_labels: Vec<Option<Message>>,
    min_width: f64,
    depth: usize,
    item_rects: Vec<Rect>,
    signature: Vec<String>,
    hovered: Option<usize>,
    keyboard_highlight: Option<usize>,
    chain: Option<PopupHandle>,
    open_submenu: Option<usize>,
    submenu_popup: Option<PopupHandle>,
    submenu_alive: Weak<()>,
    _alive: Rc<()>,
    bounds: Rect,
    content_height: f64,
    scroll: f64,
    scrollbar: VScrollbar,
    /// Safe-triangle ("menu aim") state: last cursor position on the active submenu row
    /// and the estimated near-edge `(top, bottom)` of the open child submenu.
    aim_origin: Option<Point>,
    aim_edge: Option<(Point, Point)>,
}

impl PopupMenu {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for PopupMenu {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            if !self.localized_labels.is_empty() {
                let _ = tree.localization();
            }
            let initial_items = self.items.eval();
            tree.insert_widget(
                PopupMenuWidget {
                    source_items: self.items,
                    items: initial_items,
                    localized_labels: self.localized_labels,
                    min_width: self.min_width,
                    depth: self.depth,
                    item_rects: Vec::new(),
                    signature: Vec::new(),
                    hovered: None,
                    keyboard_highlight: None,
                    chain: self.chain,
                    open_submenu: None,
                    submenu_popup: None,
                    submenu_alive: Weak::new(),
                    _alive: self.alive,
                    bounds: Rect::ZERO,
                    content_height: 0.0,
                    scroll: 0.0,
                    scrollbar: VScrollbar::default(),
                    aim_origin: None,
                    aim_edge: None,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

/// Returns `true` if `p` lies inside (or on the edge of) triangle `(a, b, c)`.
fn point_in_triangle(p: Point, a: Point, b: Point, c: Point) -> bool {
    let cross =
        |u: Point, v: Point, w: Point| (v.x - u.x) * (w.y - u.y) - (v.y - u.y) * (w.x - u.x);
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

fn step_menu_highlight(items: &[MenuItem], current: Option<usize>, forward: bool) -> Option<usize> {
    let len = items.len();
    if len == 0 {
        return None;
    }
    for step in 1..=len {
        let idx = if forward {
            (current.unwrap_or(len - 1) + step) % len
        } else {
            (current.unwrap_or(0) + len - (step % len)) % len
        };
        match items.get(idx) {
            Some(MenuItem::Action { enabled, .. }) | Some(MenuItem::Submenu { enabled, .. })
                if enabled.eval() =>
            {
                return Some(idx);
            }
            _ => {}
        }
    }
    None
}

impl PopupMenuWidget {
    fn item_at(&self, pos: Point, bounds: Rect) -> Option<usize> {
        if !bounds.contains(pos) {
            return None;
        }
        self.item_rects.iter().position(|r| r.contains(pos))
    }

    fn place_items(&mut self, bounds: Rect) {
        self.scroll = self
            .scroll
            .clamp(0.0, (self.content_height - bounds.height()).max(0.0));
        self.item_rects.clear();
        let mut y = bounds.y0 + 4.0 - self.scroll;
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

    fn close_submenu(&mut self, cx: &mut Cx<'_>) {
        self.open_submenu = None;
        if let Some(popup) = self.submenu_popup.take() {
            cx.close_popup_of(popup);
        }
    }

    /// Returns whether the menu moved.
    fn scroll_to(&mut self, cx: &mut Cx<'_>, scroll: f64, bounds: Rect) -> bool {
        let old = self.scroll;
        self.scroll = scroll;
        self.place_items(bounds);
        if self.scroll == old {
            return false;
        }
        // An open submenu would be left beside the wrong row.
        if self.open_submenu.is_some() {
            self.close_submenu(cx);
        }
        cx.request_layout();
        true
    }

    fn reveal(&mut self, cx: &mut Cx<'_>, idx: usize, bounds: Rect) {
        if let Some(&r) = self.item_rects.get(idx) {
            let above = (bounds.y0 + 4.0 - r.y0).max(0.0);
            let below = (r.y1 - bounds.y1 + 4.0).max(0.0);
            self.scroll_to(cx, self.scroll - above + below, bounds);
        }
    }

    fn highlight(&mut self, cx: &mut Cx<'_>, idx: Option<usize>, bounds: Rect) {
        self.keyboard_highlight = idx;
        self.hovered = idx;
        if let Some(idx) = idx {
            self.reveal(cx, idx, bounds);
        }
        cx.request_paint();
    }

    /// Opens the submenu beside `row`, its first item level with it.
    fn open_child(&mut self, cx: &mut Cx<'_>, idx: usize, items: Vec<MenuItem>, row: Rect) {
        let mut menu = popup_menu(items).overlay_depth(self.depth + 1);
        menu.chain = self.chain.or(cx.current_popup());
        self.open_submenu = Some(idx);
        self.submenu_alive = Rc::downgrade(&menu.alive);
        self.submenu_popup = Some(
            cx.popup(menu)
                .anchor(row)
                .side(Side::Right)
                .gap(2.0)
                .shift(-4.0)
                .open(),
        );
    }

    fn activate_item(&mut self, cx: &mut Cx<'_>, idx: usize, bounds: Rect) -> bool {
        match self.items.get(idx) {
            Some(MenuItem::Action {
                enabled, on_click, ..
            }) if enabled.eval() => {
                on_click.clone()(cx);
                // Close the whole menu chain, but not a popup it was opened from.
                match self.chain {
                    Some(chain) => cx.choose_popup_of(chain),
                    None if cx.current_popup().is_some() => cx.choose_popup(),
                    None => cx.close_popups(),
                }
                true
            }
            Some(MenuItem::Submenu { enabled, items, .. }) if enabled.eval() => {
                let items = items.clone();
                let rect = self.item_rects.get(idx).copied().unwrap_or(bounds);
                self.open_child(cx, idx, items, rect);
                true
            }
            _ => false,
        }
    }
}

impl Widget for PopupMenuWidget {
    fn scrolls_when_short(&self) -> bool {
        true
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        if !self.source_items.is_dynamic() {
            return (false, FxHashSet::default());
        }
        reactive::track_reads(|| {
            let items = self.source_items.eval();
            let mut next = Vec::new();
            menu_signature(&items, &mut next);
            if next == self.signature && items.len() == self.items.len() {
                false
            } else {
                self.items = items;
                self.signature = next;
                true
            }
        })
    }

    fn localization_changed(&mut self, localization: &Localization) {
        for (item, &key) in self.items.iter_mut().zip(&self.localized_labels) {
            if let (Some(key), MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. }) =
                (key, item)
            {
                *label = TextSource::Static(localization.message(key).to_string());
            }
        }
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role, Toggled};
        self.items
            .iter()
            .zip(&self.item_rects)
            .enumerate()
            .filter_map(|(i, (item, &rect))| {
                let mut node = Node::new(Role::MenuItem);
                let (label, enabled) = match item {
                    MenuItem::Action {
                        label,
                        enabled,
                        checked,
                        ..
                    } => {
                        if let Some(value) = checked {
                            node.set_toggled(if value.get() {
                                Toggled::True
                            } else {
                                Toggled::False
                            });
                        }
                        (label, enabled)
                    }
                    MenuItem::Submenu { label, enabled, .. } => (label, enabled),
                    MenuItem::Separator => return None,
                };
                node.set_label(label.eval());
                if enabled.eval() {
                    node.add_action(Action::Click);
                } else {
                    node.set_disabled();
                }
                Some(sagui_core::tree::SemanticChild::new(
                    i.to_string(),
                    rect,
                    node,
                ))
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
            && let Ok(index) = key.parse::<usize>()
            && index < self.items.len()
        {
            // A submenu opens beside its row, so bring the row into view first.
            self.reveal(cx, index, self.bounds);
            self.activate_item(cx, index, self.bounds);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Menu,
        ))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let mut w = self.min_width;
        let mut h = 8.0_f64;
        for item in &self.items {
            match item {
                MenuItem::Action { label, .. } => {
                    let text = label.eval();
                    let tw = cx.measure_text(&text, 13.5).width + 28.0;
                    w = w.max(tw);
                    h += 28.0;
                }
                MenuItem::Submenu { label, .. } => {
                    let text = label.eval();
                    let tw = cx.measure_text(&text, 13.5).width + 44.0;
                    w = w.max(tw);
                    h += 28.0;
                }
                MenuItem::Separator => h += 9.0,
            }
        }
        self.content_height = h;
        constraints.constrain(Size::new(w, h))
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.bounds = bounds;
        self.place_items(bounds);
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        self.scrollbar
            .paint(cx, bounds, self.scroll, self.content_height);
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        self.scrollbar
            .hit_thumb(bounds, pos, self.scroll, self.content_height)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let shadow = RoundedRect::from_rect(
            bounds.inflate(1.0, 1.0) + sagui_core::geometry::Vec2::new(0.0, 2.0),
            7.0,
        );
        cx.fill_rounded_rect(shadow, Color::rgba(0, 0, 0, 40));

        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.colors.surface);
        cx.stroke_rounded_rect(rr, theme.colors.hairline, 1.0);

        // Rows scrolled out of view must not draw past the menu.
        cx.with_clip(bounds.inflate(-1.0, -1.0), |cx| {
            for (i, (item, &rect)) in self.items.iter().zip(&self.item_rects).enumerate() {
                match item {
                    MenuItem::Separator => {
                        let mid_y = rect.y0 + rect.height() * 0.5;
                        cx.fill_rect(
                            Rect::new(rect.x0 + 6.0, mid_y, rect.x1 - 6.0, mid_y + 1.0),
                            theme.colors.hairline,
                        );
                    }
                    MenuItem::Action { label, enabled, .. } => {
                        let is_enabled = enabled.eval();
                        let hovered = is_enabled
                            && (self.hovered == Some(i) || self.keyboard_highlight == Some(i));
                        if hovered {
                            cx.fill_rounded_rect(
                                RoundedRect::from_rect(rect, 4.0),
                                theme.colors.accent,
                            );
                        }
                        let color = if !is_enabled {
                            theme.colors.muted
                        } else if hovered {
                            theme.colors.on_accent
                        } else {
                            theme.colors.text
                        };
                        cx.draw_text(
                            label.eval(),
                            Point::new(rect.x0 + 10.0, rect.y0 + 5.0),
                            13.5,
                            color,
                        );
                    }
                    MenuItem::Submenu { label, enabled, .. } => {
                        let is_enabled = enabled.eval();
                        let highlighted = is_enabled
                            && (self.hovered == Some(i)
                                || self.keyboard_highlight == Some(i)
                                || self.open_submenu == Some(i));
                        if highlighted {
                            cx.fill_rounded_rect(
                                RoundedRect::from_rect(rect, 4.0),
                                theme.colors.accent,
                            );
                        }
                        let color = if !is_enabled {
                            theme.colors.muted
                        } else if highlighted {
                            theme.colors.on_accent
                        } else {
                            theme.colors.text
                        };
                        cx.draw_text(
                            label.eval(),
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
        });
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        if self.open_submenu.is_some() && self.submenu_alive.strong_count() == 0 {
            self.open_submenu = None;
            self.aim_origin = None;
            self.aim_edge = None;
            cx.request_paint();
        }
        match self
            .scrollbar
            .handle_event(event, bounds, self.scroll, self.content_height)
        {
            ScrollbarOutcome::Consumed(next) => {
                if let Some(next) = next {
                    self.scroll_to(cx, next, bounds);
                }
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::VisualChanged => cx.request_paint(),
            ScrollbarOutcome::Ignored => {}
        }
        if let Some((_, dy)) = event.scroll_delta(36.0) {
            if !self.scroll_to(cx, self.scroll - dy, bounds) {
                return Propagation::Continue;
            }
            // The row under the pointer changed.
            self.hovered = None;
            return Propagation::Stop;
        }
        match *event {
            Event::KeyDown { key, .. } => {
                match key {
                    Key::Down | Key::Up => {
                        let next = step_menu_highlight(
                            &self.items,
                            self.keyboard_highlight,
                            key == Key::Down,
                        );
                        self.highlight(cx, next, bounds);
                        return Propagation::Stop;
                    }
                    Key::Home | Key::End => {
                        let next = step_menu_highlight(&self.items, None, key == Key::Home);
                        self.highlight(cx, next, bounds);
                        return Propagation::Stop;
                    }
                    Key::Enter | Key::Space | Key::Right => {
                        if let Some(idx) = self.keyboard_highlight.or(self.hovered)
                            && self.activate_item(cx, idx, bounds)
                        {
                            cx.request_paint();
                            return Propagation::Stop;
                        }
                    }
                    Key::Left if self.depth > 0 => {
                        cx.close_popup();
                        return Propagation::Stop;
                    }
                    _ => {}
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hovered.is_some() {
                    self.hovered = None;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerMove { pos, .. } => {
                let next = self.item_at(pos, bounds);

                // While hovering the currently open submenu row, keep updating the aim cone apex.
                if next.is_some() && next == self.open_submenu {
                    self.aim_origin = Some(pos);
                }

                // If a submenu is open and the pointer moves diagonally over a sibling item toward
                // the submenu edge, keep the submenu open via the safe-triangle ("menu aim") cone.
                if let (Some(open_idx), Some(next_idx)) = (self.open_submenu, next)
                    && next_idx != open_idx
                    && let (Some(origin), Some((edge_top, edge_bot))) =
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

                if next != self.hovered {
                    self.hovered = next;
                    if let Some(idx) = next {
                        let enabled_submenu = match self.items.get(idx) {
                            Some(MenuItem::Submenu { enabled, items, .. }) if enabled.eval() => {
                                Some(items.clone())
                            }
                            _ => None,
                        };
                        if let Some(items) = enabled_submenu {
                            if self.open_submenu != Some(idx) {
                                let rect = self.item_rects[idx];
                                let sub_h = estimated_submenu_height(&items);
                                let top_y = rect.y0 - 4.0;
                                self.aim_origin = Some(pos);
                                self.aim_edge = Some((
                                    Point::new(bounds.x1, top_y - 6.0),
                                    Point::new(bounds.x1, top_y + sub_h + 6.0),
                                ));
                                self.open_child(cx, idx, items, rect);
                            }
                        } else if self.open_submenu.is_some() {
                            self.aim_origin = None;
                            self.aim_edge = None;
                            self.close_submenu(cx);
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
                if let Some(idx) = self.item_at(pos, bounds) {
                    self.activate_item(cx, idx, bounds);
                }
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}

/// Top-level `MenuBar` strip whose items open floating `PopupMenu` dropdowns.
pub struct MenuBar {
    modifiers: sagui_core::tree::Modifiers,
    menus: Vec<(TextSource, Vec<MenuItem>)>,
}

pub fn menu_bar(menus: Vec<(impl IntoTextSource, Vec<MenuItem>)>) -> MenuBar {
    MenuBar {
        modifiers: Default::default(),
        menus: menus
            .into_iter()
            .map(|(k, v)| (k.into_text_source(), v))
            .collect(),
    }
}

impl MenuBar {}

struct MenuBarWidget {
    menus: Vec<(TextSource, Vec<MenuItem>)>,
    item_rects: Vec<Rect>,
    signature: Vec<String>,
    hovered: Option<usize>,
}

impl MenuBar {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for MenuBar {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                MenuBarWidget {
                    menus: self.menus,
                    item_rects: Vec::new(),
                    signature: Vec::new(),
                    hovered: None,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for MenuBarWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let mut next = Vec::new();
            for (title, items) in &self.menus {
                next.push(title.eval());
                menu_signature(items, &mut next);
            }
            if next == self.signature {
                false
            } else {
                self.signature = next;
                true
            }
        })
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        self.menus
            .iter()
            .zip(&self.item_rects)
            .enumerate()
            .map(|(i, ((title, _), &rect))| {
                let mut node = Node::new(Role::MenuItem);
                node.set_label(title.eval());
                node.add_action(Action::Click);
                sagui_core::tree::SemanticChild::new(i.to_string(), rect, node)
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
            && let Ok(index) = key.parse::<usize>()
            && let Some(&rect) = self.item_rects.get(index)
        {
            cx.popup(popup_menu(self.menus[index].1.clone()))
                .anchor(rect)
                .gap(2.0)
                .open();
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::MenuBar,
        ))
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let mut w = 8.0;
        for (title, _) in &self.menus {
            w += cx.measure_text(&title.eval(), 13.5).width + 20.0;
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
            let tw = cx.measure_text(&title.eval(), 13.5).width + 18.0;
            self.item_rects.push(Rect::from_origin_size(
                Point::new(x, bounds.y0 + 2.0),
                Size::new(tw, bounds.height() - 4.0),
            ));
            x += tw + 2.0;
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        cx.fill_rect(bounds, theme.colors.surface);
        cx.fill_rect(
            Rect::new(bounds.x0, bounds.y1 - 1.0, bounds.x1, bounds.y1),
            theme.colors.hairline,
        );

        for (i, ((title, _), &rect)) in self.menus.iter().zip(&self.item_rects).enumerate() {
            if self.hovered == Some(i) {
                cx.fill_rounded_rect(RoundedRect::from_rect(rect, 4.0), theme.colors.hover);
            }
            cx.draw_text(
                title.eval(),
                Point::new(rect.x0 + 9.0, rect.y0 + 3.0),
                13.5,
                theme.colors.text,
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
                    cx.popup(popup_menu(items)).anchor(rect).gap(2.0).open();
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
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    items: Vec<MenuItem>,
}

pub fn context_menu<C: View>(child: C, items: Vec<MenuItem>) -> ContextMenu<C> {
    ContextMenu {
        modifiers: Default::default(),
        child,
        items,
    }
}

struct ContextMenuWidget {
    items: Vec<MenuItem>,
}

impl<C: View> ContextMenu<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for ContextMenu<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_id = self.child.build(tree);
            tree.insert_widget(ContextMenuWidget { items: self.items }, smallvec![child_id])
        };
        modifiers.apply(tree, id)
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
