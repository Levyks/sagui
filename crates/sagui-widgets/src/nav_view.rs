//! WinUI-style collapsible `NavigationView` with sidebar items and an active content pane.

use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use crate::menu::{IntoItemIcon, ItemIcon};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal};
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
/// How many destinations a bar along the bottom has room for.
const BAR_PLACES: usize = 5;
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
///
/// # Panics
///
/// Each item has its content once: building the same item again after its page was
/// removed panics. Use [`nav_factory_item`] for items that come and go.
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

/// How a `NavigationView` shows its pane. `Left` is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PaneDisplayMode {
    /// Beside the page, with names. The pane button folds it to icons.
    #[default]
    Left,
    /// Beside the page, starting folded to icons.
    LeftCompact,
    /// Hidden behind the pane button, which sits above the page. The pane opens
    /// over the page and closes after a choice, on Escape, on a press beside it
    /// and when focus leaves it.
    LeftMinimal,
    /// Follows the width of the view itself: `Left` from about 1000 DIP,
    /// `LeftMinimal` below about 640 DIP, and in between icons whose button
    /// opens the names over the page. The widths grow with the density of the
    /// theme. Pages keep their state when the width changes.
    Auto,
}

/// How much room the view has, which decides where the pane goes.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Room {
    /// The pane is beside the page.
    #[default]
    Wide,
    /// Icons beside the page; the names open over it.
    Medium,
    /// Only the pane button; the pane opens over the page.
    Narrow,
    /// The destinations are along the bottom.
    Bar,
}

pub struct NavigationView {
    modifiers: sagui_core::tree::Modifiers,
    selected: Binding<usize>,
    items: ReactiveProp<Vec<NavItem>>,
    pane_width: Option<f64>,
    collapsed: bool,
    display_mode: PaneDisplayMode,
    bottom_bar: bool,
}

/// Creates a collapsible `NavigationView` bound to `selected`.
///
/// The pane is one Tab stop: Up, Down, Home and End move through it (Up from the
/// first destination reaches the pane button), typing goes to a destination by
/// name, and Enter or Space opens it.
///
/// # Panics
///
/// When two items have the same key.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn navigation_view(
    selected: impl Bind<usize>,
    items: impl IntoReactive<Vec<NavItem>>,
) -> NavigationView {
    NavigationView {
        modifiers: Default::default(),
        selected: selected.bind(),
        items: items.into_reactive(),
        pane_width: None,
        collapsed: false,
        display_mode: PaneDisplayMode::Left,
        bottom_bar: false,
    }
}

impl NavigationView {
    /// Width of the pane when it shows names, in DIP. At least 80. Default: 5.5
    /// times the control height of the theme.
    pub fn pane_width(mut self, width: f64) -> Self {
        self.pane_width = Some(width.max(80.0));
        self
    }

    /// Starts folded to icons, where the pane is beside the page. The user can
    /// open it with the pane button. Default: false.
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    /// Where the pane would hide behind its button for want of room, put the
    /// destinations in a bar along the bottom instead, as phones do. With more than
    /// five, the last place opens the pane with all of them. Use it with
    /// [`PaneDisplayMode::Auto`], or `LeftMinimal` for a bar at any width.
    ///
    /// Above the bar a page has the whole width and height, so that it scrolls up to
    /// the bar. Give its content padding of its own.
    pub fn bottom_bar(mut self) -> Self {
        self.bottom_bar = true;
        self
    }

    /// Default: `PaneDisplayMode::Left`.
    pub fn display_mode(mut self, mode: PaneDisplayMode) -> Self {
        self.display_mode = mode;
        if mode == PaneDisplayMode::LeftCompact {
            self.collapsed = true;
        }
        self
    }
}

struct NavigationViewWidget {
    selected: Binding<usize>,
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
    bottom_bar: bool,
    title_widths: Vec<f64>,
    /// The Back gesture closes an open pane, through these.
    back_closes: Rc<std::cell::Cell<bool>>,
    went_back: RwSignal<u32>,
    backs: u32,
    room: Room,
    /// The pane is open over the page, for want of room beside it.
    open: bool,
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
                let back_closes = Rc::new(std::cell::Cell::new(false));
                let went_back = reactive::signal(0u32);
                let id = tree.insert_widget(
                    NavigationViewWidget {
                        bottom_bar: self.bottom_bar,
                        title_widths: Vec::new(),
                        back_closes: back_closes.clone(),
                        went_back,
                        backs: 0,
                        cached_selected: self.selected.get_untracked(),
                        selected: self.selected,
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
                        room: Room::default(),
                        open: false,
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
                );
                tree.on_back(
                    id,
                    move || back_closes.get(),
                    move || went_back.update(|n| *n = n.wrapping_add(1)),
                );
                id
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
    /// Height of the bar along the bottom.
    bar: f64,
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
            bar: f64::from(theme.bars.bottom_height),
        }
    }
}

impl NavigationViewWidget {
    fn full_width(&self) -> f64 {
        self.pane_width.unwrap_or(self.look.pane)
    }

    /// Width of the pane where it is going.
    fn current_pane_w(&self) -> f64 {
        match self.room {
            Room::Wide if self.collapsed => self.look.collapsed,
            Room::Wide => self.full_width(),
            _ if self.open => self.full_width(),
            Room::Medium => self.look.collapsed,
            Room::Narrow | Room::Bar => 0.0,
        }
    }

    /// Width the page leaves to the pane.
    fn reserved(&self) -> f64 {
        match self.room {
            Room::Wide => self.current_pane_w(),
            Room::Medium => self.look.collapsed,
            Room::Narrow | Room::Bar => 0.0,
        }
    }

    /// Room beside the page. On a phone the page goes from edge to edge, or what scrolls
    /// would be cut off before it reaches the bar.
    fn inset(&self) -> f64 {
        match self.room {
            Room::Bar => 0.0,
            _ => self.look.inset,
        }
    }

    /// Room above the page, which the pane button takes when there is no pane.
    fn above_page(&self) -> f64 {
        match self.room {
            Room::Narrow => self.look.margin * 2.0 + self.look.row,
            _ => self.inset(),
        }
    }

    /// Room under the page, which the bar takes.
    fn below_page(&self) -> f64 {
        match self.room {
            Room::Bar => self.look.bar,
            _ => self.inset(),
        }
    }

    /// Whether there are destinations to see.
    fn pane_is_there(&self) -> bool {
        self.room != Room::Narrow || self.open
    }

    fn room_for(&self, width: f64, control: f64) -> Room {
        let narrow = if self.bottom_bar {
            Room::Bar
        } else {
            Room::Narrow
        };
        match self.display_mode {
            PaneDisplayMode::LeftMinimal => narrow,
            // About 1000 and 640 DIP with the usual control height.
            PaneDisplayMode::Auto if width < control * 20.0 => narrow,
            PaneDisplayMode::Auto if width < control * 31.5 => Room::Medium,
            _ => Room::Wide,
        }
    }

    fn set_open(&mut self, cx: &mut Cx<'_>, open: bool) {
        if self.open != open {
            self.open = open;
            self.hovered_item = None;
            self.hover_toggle = false;
            cx.request_layout();
        }
    }

    fn row_rect(&self, bounds: Rect, top: f64) -> Rect {
        let margin = self.look.margin;
        // The pane button stays where it is when there is no pane.
        let width = self.current_pane_w().max(self.look.collapsed);
        Rect::new(
            bounds.x0 + margin,
            top,
            bounds.x0 + width - margin,
            top + self.look.row,
        )
    }

    /// Whether the bar is what the user chooses from now.
    fn uses_bar(&self) -> bool {
        self.room == Room::Bar && !self.open
    }

    /// How many destinations the bar has, and whether a place for more follows.
    fn bar_places(&self) -> (usize, bool) {
        match self.titles.len() {
            count if count <= BAR_PLACES => (count, false),
            _ => (BAR_PLACES - 1, true),
        }
    }

    /// Keeps the highlight on a place that the bar has.
    fn settle_active(&mut self) {
        if !self.uses_bar() || self.titles.is_empty() {
            return;
        }
        let (count, more) = self.bar_places();
        if more {
            self.active = self.active.filter(|&at| at < count);
        } else {
            self.active = self.active.or(Some(self.cached_selected));
        }
    }

    /// Where an arrow along the bar leads. The place for more is `None`.
    fn along_bar(&self, forward: bool) -> Option<usize> {
        let (count, more) = self.bar_places();
        let enabled = |i: &usize| self.enabled[*i];
        let at = self.active.unwrap_or(count);
        if forward {
            let next = (at + 1..count).find(enabled);
            next.or(self.active.filter(|_| !more))
        } else {
            (0..at).rev().find(enabled).or(self.active)
        }
    }

    fn bar_rect(&self, bounds: Rect) -> Rect {
        let top = (bounds.y1 - self.look.bar).max(bounds.y0);
        Rect::new(bounds.x0, top, bounds.x1, bounds.y1)
    }

    fn bar_cell(&self, bounds: Rect, place: usize) -> Rect {
        let (count, more) = self.bar_places();
        let bar = self.bar_rect(bounds);
        let width = bar.width() / (count + usize::from(more)).max(1) as f64;
        let x = bar.x0 + width * place as f64;
        Rect::new(x, bar.y0, x + width, bar.y1)
    }

    fn toggle_rect(&self, bounds: Rect) -> Rect {
        if self.uses_bar() {
            let (count, more) = self.bar_places();
            return if more {
                self.bar_cell(bounds, count)
            } else {
                Rect::ZERO
            };
        }
        self.row_rect(bounds, bounds.y0 + self.look.margin)
    }

    fn item_rect(&self, bounds: Rect, idx: usize) -> Rect {
        if self.uses_bar() {
            return if idx < self.bar_places().0 {
                self.bar_cell(bounds, idx)
            } else {
                Rect::ZERO
            };
        }
        let first = self.toggle_rect(bounds).y1 + self.look.margin;
        self.row_rect(
            bounds,
            first + idx as f64 * (self.look.row + self.look.space),
        )
    }
}

impl NavigationViewWidget {
    fn paint_bar(&self, cx: &mut PaintCx<'_>, bounds: Rect, keyboard: bool) {
        let theme = *cx.theme();
        let (c, look, style) = (theme.colors, self.look, theme.typography.caption);
        let bar = self.bar_rect(bounds);
        cx.fill_rect(bar, c.surface);
        let edge = [Point::new(bar.x0, bar.y0), Point::new(bar.x1, bar.y0)];
        cx.draw_line(edge[0], edge[1], c.hairline, 1.0);
        let (count, more) = self.bar_places();
        for place in 0..count + usize::from(more) {
            let cell = self.bar_cell(bounds, place);
            let is_more = place == count;
            let selected = if is_more {
                self.cached_selected >= count
            } else {
                self.cached_selected == place
            };
            let ink = if !is_more && !self.enabled[place] {
                c.disabled_text
            } else if selected {
                c.accent_ink
            } else {
                c.muted
            };
            let text = f64::from(style.line_height);
            let top = cell.center().y - (look.icon + 8.0 + text) * 0.5;
            let middle = Point::new(cell.center().x, top + 3.0 + look.icon * 0.5);
            let square = Rect::from_center_size(middle, (look.icon, look.icon));
            // The chosen one's icon sits on a pill.
            if selected {
                let pill = square.inflate(14.0, 3.0);
                cx.fill_rounded_rect(
                    chrome::rounded(pill, pill.height() as f32 * 0.5),
                    c.selection,
                );
            }
            let title = if is_more {
                crate::icons::draw_hamburger(cx, square.x0, middle.y, look.icon, ink);
                None
            } else {
                match &self.items[place].icon {
                    Some(icon) => icon.paint(cx, square, ink),
                    None => {
                        let initial: String = self.titles[place].chars().take(1).collect();
                        let style = theme.typography.label;
                        chrome::text(cx, initial, middle.x - 4.0, middle.y, style, ink);
                    }
                }
                Some(place)
            };
            let focused = if is_more {
                self.active.is_none()
            } else {
                self.active == Some(place)
            };
            if keyboard && focused && !self.open {
                chrome::focus_ring(cx, cell.inset(-4.0), theme.row.radius);
            }
            let Some(i) = title else { continue };
            let width = self.title_widths[i].min(cell.width() - 4.0);
            let line = Rect::new(cell.x0 + 2.0, cell.y0, cell.x1 - 2.0, cell.y1);
            cx.with_clip(line, |cx| {
                let y = top + look.icon + 8.0 + text * 0.5;
                let x = cell.center().x - width * 0.5;
                chrome::text(cx, self.titles[i].clone(), x, y, style, ink);
            });
            if !self.badges[i].is_empty() {
                let (w, h) = (self.badge_widths[i], look.icon * 0.85);
                let left = middle.x + look.icon * 0.35;
                let pill = Rect::new(left, square.y0 - 4.0, left + w, square.y0 - 4.0 + h);
                cx.fill_rounded_rect(chrome::rounded(pill, pill.height() as f32 * 0.5), c.pill);
                let x = pill.x0 + look.space * 2.0;
                let y = pill.center().y;
                chrome::text(cx, self.badges[i].clone(), x, y, style, c.on_pill);
            }
        }
    }

    fn select(&mut self, cx: &mut Cx<'_>, i: usize) {
        if self.enabled.get(i).copied().unwrap_or(false) && i != self.cached_selected {
            self.selected.set(i);
            cx.request_layout();
        }
        if self.enabled.get(i).copied().unwrap_or(false) {
            self.set_open(cx, false);
        }
    }

    fn toggle(&mut self, cx: &mut Cx<'_>) {
        if self.room == Room::Wide {
            self.collapsed = !self.collapsed;
            cx.request_layout();
        } else {
            self.set_open(cx, !self.open);
        }
    }

    fn key(&mut self, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> Propagation {
        let bar = self.uses_bar();
        let (count, more) = if bar {
            self.bar_places()
        } else {
            (self.titles.len(), false)
        };
        let enabled = |i: &usize| self.enabled[*i];
        if key == Key::Escape && self.open {
            self.set_open(cx, false);
            self.active = None;
            return Propagation::Stop;
        }
        let arrows = matches!(
            key,
            Key::Down | Key::Up | Key::Home | Key::End | Key::Char(_)
        );
        if arrows && !self.pane_is_there() {
            return Propagation::Continue;
        }
        let next = match key {
            // Along the bar, the arrows go sideways.
            Key::Down | Key::Up if bar => return Propagation::Continue,
            Key::Left | Key::Right if bar => self.along_bar(key == Key::Right),
            Key::End if more => None,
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
            Key::Char(c)
                if !modifiers.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::META) =>
            {
                let found = self.typed_ahead(c);
                self.forget.call();
                found.or(self.active)
            }
            _ => return Propagation::Continue,
        };
        self.active = next;
        self.settle_active();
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
        // Under an open pane the page is out of reach.
        index == self.cached_selected && !self.open
    }

    fn paints_hidden_child(&self, index: usize) -> bool {
        index == self.cached_selected && self.open
    }

    fn hit_test_overlay(&self, _bounds: Rect, _position: Point) -> bool {
        // With the pane open, a press on the page only closes it.
        self.open
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_items = self.items_source.eval();
            let backs = self.went_back.get();
            let closed = backs != self.backs && std::mem::take(&mut self.open);
            self.backs = backs;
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
            let mut changed = closed;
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
                    self.open = false;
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
        self.title_widths = self
            .titles
            .iter()
            .map(|title| chrome::measure(cx, title, caption).width)
            .collect();
        let control = f64::from(cx.theme().metrics.control_height);
        let room = self.room_for(constraints.max.width, control);
        if room != self.room {
            self.room = room;
            self.open = false;
            // The window changed size; nothing to animate.
            self.jump = true;
        }
        let pane_w = self.reserved();
        let inset = self.inset();
        let around = self.above_page() + self.below_page();
        let content_max = Size::new(
            (constraints.max.width - pane_w - inset * 2.0).max(0.0),
            (constraints.max.height - around).max(0.0),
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
            pane_w + content_sz.width + inset * 2.0
        };
        let h = if constraints.max.height.is_finite() {
            constraints.max.height
        } else {
            (content_sz.height + around).max(min_h)
        };
        Size::new(w, h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let pane_w = self.current_pane_w();
        // Any value that is different for each width the pane goes to.
        let target = pane_w as u32;
        if std::mem::take(&mut self.jump) {
            self.pane.jump(target, pane_w);
        }
        let slide = cx.theme().motion.slide;
        let shown = self.pane.toward(cx, target, pane_w, slide);
        if shown != self.shown_w {
            self.shown_w = shown;
            cx.request_paint();
        }
        // The page is laid out once, at its final width, and slides with a pane
        // that is beside it.
        let inset = self.inset();
        let reserved = self.reserved();
        let width = (bounds.width() - reserved - inset * 2.0).max(0.0);
        let beside = if self.room == Room::Wide {
            shown
        } else {
            reserved
        };
        let left = (bounds.x0 + beside + inset).min(bounds.x1);
        let top = bounds.y0 + self.above_page();
        self.back_closes.set(self.open);
        self.settle_active();
        let bottom = (bounds.y1 - self.below_page()).max(top);
        let content_rect = Rect::new(left, top, left + width, bottom);
        if let Some(&child) = children.get(self.cached_selected) {
            cx.arrange_child(child, content_rect);
        }
    }

    fn child_clip(&self, bounds: Rect, _index: usize) -> Option<sagui_core::tree::ChildClip> {
        (self.room == Room::Wide && self.shown_w != self.current_pane_w()).then(|| {
            let left = (bounds.x0 + self.shown_w).min(bounds.x1);
            let rect = Rect::new(left, bounds.y0, bounds.x1, bounds.y1);
            sagui_core::tree::ChildClip::rect(rect)
        })
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    // Everything is painted after the page, which an open pane covers.
    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let look = self.look;
        let narrow = matches!(self.room, Room::Narrow | Room::Bar);
        let keyboard = state.contains(NodeFlags::FOCUS_VISIBLE);
        let highlight = |cx: &mut PaintCx<'_>, rect: Rect| {
            cx.fill_rounded_rect(chrome::rounded(rect, theme.row.radius), c.hover);
        };
        let button = |cx: &mut PaintCx<'_>, toggle: Rect| {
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
        };
        if self.room == Room::Bar {
            self.paint_bar(cx, bounds, keyboard);
            if !self.open && self.shown_w <= 0.5 {
                return;
            }
        }
        if narrow && !self.open && self.shown_w <= 0.5 {
            button(cx, self.toggle_rect(bounds));
            return;
        }
        if self.open {
            cx.fill_rect(bounds, c.scrim);
        }
        let pane_w = self.shown_w;
        // A pane coming out of nowhere slides in; one that folds loses its names
        // when there is no room for them.
        let row_w = if narrow { self.full_width() } else { pane_w };
        let labels = row_w > look.collapsed + 0.5;
        let pane = Rect::new(bounds.x0, bounds.y0, bounds.x0 + pane_w, bounds.y1);
        cx.fill_rect(pane, c.surface);
        cx.draw_line(
            Point::new(pane.x1, bounds.y0),
            Point::new(pane.x1, bounds.y1),
            c.hairline,
            1.0,
        );

        let rows_end = bounds.x0 + if narrow { pane_w.max(row_w) } else { pane_w };
        let widened = |rect: Rect| Rect::new(rect.x0, rect.y0, rows_end - look.margin, rect.y1);
        button(cx, widened(self.toggle_rect(bounds)));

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
                self.settle_active();
                Propagation::Continue
            }
            // Keys from the page itself bubble through here and are not the pane's.
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                self.key(cx, *key, *modifiers)
            }
            Event::PointerMove { pos, .. } => {
                let over_toggle = self.toggle_rect(bounds).contains(*pos);
                let mut over_item = None;
                let rows = if self.pane_is_there() {
                    self.titles.len()
                } else {
                    0
                };
                for i in 0..rows {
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
                let rows = if self.pane_is_there() {
                    self.titles.len()
                } else {
                    0
                };
                for i in 0..rows {
                    if self.item_rect(bounds, i).contains(*pos) {
                        if self.enabled.get(i).copied().unwrap_or(false) {
                            self.active = Some(i);
                            self.select(cx, i);
                        }
                        return Propagation::Stop;
                    }
                }
                if self.open {
                    if pos.x >= bounds.x0 + self.current_pane_w() {
                        self.set_open(cx, false);
                    }
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::FocusLost => {
                self.set_open(cx, false);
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
        pane.set_expanded(self.current_pane_w() > self.look.collapsed);
        pane.add_action(Action::Click);
        pane.add_action(Action::Focus);
        let rect = self.toggle_rect(bounds);
        let mut pane = sagui_core::tree::SemanticChild::new(TOGGLE_KEY, rect, pane);
        pane.current = self.active.is_none();
        let rows = if self.pane_is_there() {
            self.titles.len()
        } else {
            0
        };
        let rows = if self.uses_bar() {
            self.bar_places().0
        } else {
            rows
        };
        let toggles = rect != Rect::ZERO;
        let items = self.titles.iter().take(rows).enumerate().map(|(i, title)| {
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
        // In the bar, the place for more comes last.
        let last = self.uses_bar();
        let pane = toggles.then_some(pane);
        let (first, last) = if last { (None, pane) } else { (pane, None) };
        first.into_iter().chain(items).chain(last).collect()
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
