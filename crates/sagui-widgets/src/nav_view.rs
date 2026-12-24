//! WinUI-style collapsible `NavigationView` with sidebar items and an active content pane.

use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use crate::menu::{IntoItemIcon, ItemIcon};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::timer::{Debounced, debounce};
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// How long after a letter the next one still extends the same word.
const TYPE_AHEAD_PAUSE: Duration = Duration::from_millis(1000);
/// Names the pane button among the semantic children.
#[cfg(feature = "a11y")]
const TOGGLE_KEY: &str = "\u{0}toggle";

type NavBuilder = dyn Fn(&mut UiTree) -> NodeId;

/// A keyed destination page in a `NavigationView`.
pub struct NavItem {
    key: String,
    title: TextSource,
    icon: Option<ItemIcon>,
    badge: Option<TextSource>,
    enabled: ReactiveProp<bool>,
    builder: std::rc::Rc<NavBuilder>,
}

impl Clone for NavItem {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            title: self.title.clone(),
            icon: self.icon.clone(),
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
        icon: None,
        badge: None,
        enabled: true.into_reactive(),
        builder: std::rc::Rc::new(builder),
    }
}

impl NavItem {
    /// A picture before the title, shown alone when the pane is collapsed: a vector
    /// icon, or a short text. Without one a collapsed pane shows the first letter.
    pub fn icon(mut self, icon: impl IntoItemIcon) -> Self {
        self.icon = Some(icon.into_item_icon());
        self
    }

    /// A short note at the end of the row, such as a count. Nothing is shown while it is
    /// empty or the pane is collapsed.
    pub fn badge(mut self, badge: impl IntoTextSource) -> Self {
        self.badge = Some(badge.into_text_source());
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
    pane_width: Option<f64>,
    collapsed: bool,
    display_mode: PaneDisplayMode,
}

/// Creates a collapsible `NavigationView` bound to `selected`.
///
/// The pane is one Tab stop: Up, Down, Home and End move through it (Up from the
/// first destination reaches the pane button), typing goes to a destination by
/// name, and Enter or Space opens it.
pub fn navigation_view(
    selected: RwSignal<usize>,
    items: impl IntoReactive<Vec<NavItem>>,
) -> NavigationView {
    NavigationView {
        modifiers: Default::default(),
        selected,
        items: items.into_reactive(),
        pane_width: None,
        collapsed: false,
        display_mode: PaneDisplayMode::Left,
    }
}

impl NavigationView {
    pub fn pane_width(mut self, width: f64) -> Self {
        self.pane_width = Some(width.max(80.0));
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
    badge_widths: Vec<f64>,
    enabled: Vec<bool>,
    pane_width: Option<f64>,
    /// Sizes taken from the theme at the last measure.
    look: NavLook,
    collapsed: bool,
    display_mode: PaneDisplayMode,
    hovered_item: Option<usize>,
    hover_toggle: bool,
    pane: sagui_core::animation::Transition,
    /// Width of the pane as it is on screen, on its way to where it is going.
    shown_w: f64,
    jump: bool,
    /// Where the arrow keys are: a destination, or `None` for the pane button.
    active: Option<usize>,
    toggle_name: String,
    /// Letters typed for type-ahead, forgotten after a pause.
    typed: Rc<RefCell<String>>,
    forget: Debounced,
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
            tree.mount(|tree| {
                let typed = Rc::new(RefCell::new(String::new()));
                let forget = debounce(TYPE_AHEAD_PAUSE, {
                    let typed = typed.clone();
                    move || typed.borrow_mut().clear()
                });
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
                        badge_widths: Vec::new(),
                        look: NavLook::default(),
                        enabled: Vec::new(),
                        pane_width: self.pane_width,
                        collapsed: self.collapsed,
                        display_mode: self.display_mode,
                        hovered_item: None,
                        hover_toggle: false,
                        pane: Default::default(),
                        shown_w: 0.0,
                        jump: false,
                        active: None,
                        toggle_name: String::new(),
                        typed,
                        forget,
                    },
                    SmallVec::new(),
                )
            })
        };
        modifiers.apply(tree, id)
    }
}

/// Sizes of the pane, from the theme.
#[derive(Clone, Copy, Default)]
struct NavLook {
    row: f64,
    space: f64,
    margin: f64,
    pad_x: f64,
    gap: f64,
    icon: f64,
    collapsed: f64,
    pane: f64,
    inset: f64,
}

impl NavLook {
    fn new(theme: &Theme) -> Self {
        let m = theme.metrics;
        let control = f64::from(m.control_height);
        let margin = f64::from(theme.floating.padding);
        let pad_x = f64::from(theme.row.padding_x);
        let icon = f64::from(m.icon_size);
        Self {
            row: f64::from(m.row_height),
            space: f64::from(m.gap_label) * 0.5,
            margin,
            pad_x,
            gap: f64::from(theme.check.gap),
            icon,
            collapsed: icon + (pad_x + margin) * 2.0,
            pane: control * 5.5,
            inset: f64::from(theme.container.padding),
        }
    }
}

impl NavigationViewWidget {
    fn current_pane_w(&self) -> f64 {
        match self.display_mode {
            PaneDisplayMode::LeftCompact => self.look.collapsed,
            _ if self.collapsed => self.look.collapsed,
            _ => self.pane_width.unwrap_or(self.look.pane),
        }
    }

    fn row_rect(&self, bounds: Rect, top: f64) -> Rect {
        let margin = self.look.margin;
        Rect::new(
            bounds.x0 + margin,
            top,
            bounds.x0 + self.current_pane_w() - margin,
            top + self.look.row,
        )
    }

    fn toggle_rect(&self, bounds: Rect) -> Rect {
        self.row_rect(bounds, bounds.y0 + self.look.margin)
    }

    fn item_rect(&self, bounds: Rect, idx: usize) -> Rect {
        let first = self.toggle_rect(bounds).y1 + self.look.margin;
        self.row_rect(
            bounds,
            first + idx as f64 * (self.look.row + self.look.space),
        )
    }
}

impl NavigationViewWidget {
    fn select(&mut self, cx: &mut Cx<'_>, i: usize) {
        if self.enabled.get(i).copied().unwrap_or(false) && i != self.cached_selected {
            self.selected.set(i);
            cx.request_layout();
        }
    }

    fn toggle(&mut self, cx: &mut Cx<'_>) {
        self.collapsed = !self.collapsed;
        cx.request_layout();
    }

    fn key(&mut self, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> Propagation {
        let count = self.titles.len();
        let enabled = |i: &usize| self.enabled[*i];
        let next = match key {
            Key::Down => match self.active {
                None => (0..count).find(enabled),
                Some(at) => (at + 1..count).find(enabled).or(self.active),
            },
            Key::Up => self.active.and_then(|at| (0..at).rev().find(enabled)),
            Key::Home => (0..count).find(enabled),
            Key::End => (0..count).rev().find(enabled),
            Key::Enter | Key::Space => {
                match self.active {
                    Some(i) => self.select(cx, i),
                    None => {
                        // Keys repeating faster than the pane moves would only
                        // make it stutter.
                        self.jump = self.pane.is_moving();
                        self.toggle(cx);
                    }
                }
                return Propagation::Stop;
            }
            Key::Char(c) if !modifiers.intersects(Modifiers::CTRL | Modifiers::ALT) => {
                let found = self.typed_ahead(c);
                self.forget.call();
                found.or(self.active)
            }
            _ => return Propagation::Continue,
        };
        self.active = next;
        cx.request_paint();
        Propagation::Stop
    }

    /// The destination whose name starts with what has been typed. One letter typed
    /// again and again goes round the names that start with it.
    fn typed_ahead(&self, c: char) -> Option<usize> {
        let mut typed = self.typed.borrow_mut();
        typed.extend(c.to_lowercase());
        let first = typed.chars().next()?;
        let repeated = typed.chars().all(|x| x == first);
        let wanted = if repeated {
            first.to_string()
        } else {
            typed.clone()
        };
        let count = self.titles.len();
        // A longer word may still name where the highlight already is.
        let from = self.active.map_or(0, |at| at + usize::from(repeated));
        (0..count)
            .map(|step| (from + step) % count)
            .find(|&i| self.enabled[i] && self.titles[i].to_lowercase().starts_with(&wanted))
    }
}

impl Widget for NavigationViewWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.toggle_name = localization.message(Message::ToggleNavigation).to_string();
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
            self.titles.resize(self.items.len(), String::new());
            self.badges.resize(self.items.len(), String::new());
            self.enabled.resize(self.items.len(), true);
            for i in 0..self.items.len() {
                let next_title = self.items[i].title.eval();
                if self.titles[i] != next_title {
                    self.titles[i] = next_title;
                    changed = true;
                }
                let next_badge = self.items[i]
                    .badge
                    .as_ref()
                    .map(TextSource::eval)
                    .unwrap_or_default();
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
            // The highlighted destination may be gone.
            self.active = self.active.and_then(|at| {
                let last = self.items.len().checked_sub(1)?;
                Some(at.min(last))
            });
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
                    self.active = Some(clamped);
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
        self.look = NavLook::new(cx.theme());
        let look = self.look;
        let caption = cx.theme().typography.caption;
        self.badge_widths = self
            .badges
            .iter()
            .map(|badge| {
                if badge.is_empty() {
                    0.0
                } else {
                    let text = chrome::measure(cx, badge, caption).width;
                    (text + look.space * 4.0).max(look.icon)
                }
            })
            .collect();
        let pane_w = self.current_pane_w();
        let content_max = Size::new(
            (constraints.max.width - pane_w - look.inset * 2.0).max(0.0),
            (constraints.max.height - look.inset * 2.0).max(0.0),
        );
        let mut content_sz = Size::ZERO;
        if let Some(&child) = children.get(self.cached_selected) {
            content_sz = cx.measure_child(child, BoxConstraints::loose(content_max));
        }
        let rows = self.titles.len() as f64;
        let min_h = look.margin * 3.0 + look.row + rows * (look.row + look.space);
        let w = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            pane_w + content_sz.width + look.inset * 2.0
        };
        let h = if constraints.max.height.is_finite() {
            constraints.max.height
        } else {
            (content_sz.height + look.inset * 2.0).max(min_h)
        };
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let pane_w = self.current_pane_w();
        let folded = u32::from(pane_w == self.look.collapsed);
        if std::mem::take(&mut self.jump) {
            self.pane.jump(folded, pane_w);
        }
        let slide = cx.theme().motion.slide;
        let shown = self.pane.toward(cx, folded, pane_w, slide);
        if shown != self.shown_w {
            self.shown_w = shown;
            cx.request_paint();
        }
        // The page is laid out once, at its final width, and slides with the pane.
        let inset = self.look.inset;
        let width = (bounds.width() - pane_w - inset * 2.0).max(0.0);
        let left = (bounds.x0 + shown + inset).min(bounds.x1);
        let content_rect = Rect::new(
            left,
            bounds.y0 + inset,
            left + width,
            (bounds.y1 - inset).max(bounds.y0 + inset),
        );
        if let Some(&child) = children.get(self.cached_selected) {
            cx.arrange_child(child, content_rect);
        }
    }

    fn child_clip(&self, bounds: Rect, _index: usize) -> Option<sagui_core::tree::ChildClip> {
        (self.shown_w != self.current_pane_w()).then(|| {
            let left = (bounds.x0 + self.shown_w).min(bounds.x1);
            let rect = Rect::new(left, bounds.y0, bounds.x1, bounds.y1);
            sagui_core::tree::ChildClip::rect(rect)
        })
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let look = self.look;
        let pane_w = self.shown_w;
        // Names show while there is any room for them.
        let labels = pane_w > look.collapsed + 0.5;
        let pane = Rect::new(bounds.x0, bounds.y0, bounds.x0 + pane_w, bounds.y1);
        cx.fill_rect(pane, c.surface);
        cx.draw_line(
            Point::new(pane.x1, bounds.y0),
            Point::new(pane.x1, bounds.y1),
            c.hairline,
            1.0,
        );

        let widened = |rect: Rect| Rect::new(rect.x0, rect.y0, pane.x1 - look.margin, rect.y1);
        let toggle = widened(self.toggle_rect(bounds));
        let keyboard = state.contains(NodeFlags::FOCUS_VISIBLE);
        let highlight = |cx: &mut PaintCx<'_>, rect: Rect| {
            cx.fill_rounded_rect(chrome::rounded(rect, theme.row.radius), c.hover);
        };
        if self.hover_toggle {
            highlight(cx, toggle);
        }
        if keyboard && self.active.is_none() {
            chrome::focus_ring(cx, toggle, theme.row.radius);
        }
        crate::icons::draw_hamburger(
            cx,
            toggle.x0 + look.pad_x,
            toggle.center().y,
            look.icon,
            c.text,
        );

        // One icon column for all, so that the names line up.
        let icons = self.items.iter().any(|item| item.icon.is_some());
        for (i, title) in self.titles.iter().enumerate() {
            let rect = widened(self.item_rect(bounds, i));
            let enabled = self.enabled.get(i).copied().unwrap_or(false);
            let selected = i == self.cached_selected;
            let hovered = enabled && self.hovered_item == Some(i);
            // The row under the pointer shows as strongly as a menu row does.
            if hovered && !selected {
                highlight(cx, rect);
            }
            chrome::row(cx, rect, true, selected, false);
            if keyboard && self.active == Some(i) {
                chrome::focus_ring(cx, rect, theme.row.radius);
            }
            let color = if !enabled { c.disabled_text } else { c.text };
            let mid = rect.center().y;
            let mut x = rect.x0 + look.pad_x;
            let square = Rect::new(
                x,
                mid - look.icon * 0.5,
                x + look.icon,
                mid + look.icon * 0.5,
            );
            let tint = if selected && enabled {
                c.accent_ink
            } else {
                color
            };
            if let Some(icon) = &self.items[i].icon {
                icon.paint(cx, square, tint);
            } else if !labels {
                let initial: String = title.chars().take(1).collect();
                chrome::text(cx, initial, x, mid, theme.typography.label, tint);
            }
            if icons {
                x += look.icon + look.gap;
            }
            if !labels {
                continue;
            }
            let badge = self.badge_widths.get(i).copied().unwrap_or(0.0);
            let end = rect.x1 - look.pad_x;
            let text_end = if badge > 0.0 {
                end - badge - look.gap
            } else {
                end
            };
            cx.with_clip(Rect::new(x, rect.y0, text_end.max(x), rect.y1), |cx| {
                chrome::text(cx, title.clone(), x, mid, theme.typography.body, color);
            });
            if badge > 0.0 && end - badge >= x {
                let pill = Rect::new(
                    end - badge,
                    mid - look.icon * 0.5,
                    end,
                    mid + look.icon * 0.5,
                );
                cx.fill_rounded_rect(chrome::rounded(pill, theme.button.radius), c.pill);
                chrome::text(
                    cx,
                    self.badges[i].clone(),
                    pill.x0 + look.space * 2.0,
                    mid,
                    theme.typography.caption,
                    c.on_pill,
                );
            }
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match event {
            // The arrows start from the page that is open.
            Event::FocusGained => {
                self.active = Some(self.cached_selected);
                Propagation::Continue
            }
            // Keys from the page itself bubble through here and are not the pane's.
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                self.key(cx, *key, *modifiers)
            }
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
                    self.active = None;
                    self.toggle(cx);
                    return Propagation::Stop;
                }
                for i in 0..self.titles.len() {
                    if self.item_rect(bounds, i).contains(*pos) {
                        if self.enabled.get(i).copied().unwrap_or(false) {
                            self.active = Some(i);
                            self.select(cx, i);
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
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        let mut pane = Node::new(Role::Button);
        pane.set_label(self.toggle_name.clone());
        pane.set_expanded(!self.collapsed);
        pane.add_action(Action::Click);
        pane.add_action(Action::Focus);
        let rect = self.toggle_rect(bounds);
        let mut pane = sagui_core::tree::SemanticChild::new(TOGGLE_KEY, rect, pane);
        pane.current = self.active.is_none();
        let items = self.titles.iter().enumerate().map(|(i, title)| {
            let mut node = Node::new(Role::Link);
            node.set_label(title.clone());
            if !self.badges[i].is_empty() {
                node.set_description(self.badges[i].clone());
            }
            node.set_selected(i == self.cached_selected);
            if self.enabled[i] {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            } else {
                node.set_disabled();
            }
            let key = self.items[i].key.clone();
            let rect = self.item_rect(bounds, i);
            let mut item = sagui_core::tree::SemanticChild::new(key, rect, node);
            item.current = self.active == Some(i);
            item
        });
        std::iter::once(pane).chain(items).collect()
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        use sagui_core::accesskit::Action;
        let item = self.items.iter().position(|item| item.key == key);
        if action == Action::Focus {
            self.active = item;
            cx.request_paint();
            return;
        }
        if action != Action::Click {
            return;
        }
        if key == TOGGLE_KEY {
            self.toggle(cx);
        } else if let Some(i) = item {
            self.select(cx, i);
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
