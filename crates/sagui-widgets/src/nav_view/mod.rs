//! WinUI-style collapsible `NavigationView` with sidebar items and an active content pane.

mod geometry;
mod paint;
mod parts;
mod routes;
#[cfg(feature = "a11y")]
mod semantics;
#[cfg(all(test, feature = "a11y"))]
mod tests;

use crate::badge::BadgeTone;
use geometry::{NavLook, Spot};
use parts::{Backdrop, Section, Shade, Tip};
pub use routes::{nav_route, nav_routes};

use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use crate::menu::{IntoItemIcon, ItemIcon};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, Memo, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::timer::{Debounced, debounce};
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::cell::{Cell, RefCell};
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
/// Builds the header or the footer, which is told whether the pane is folded.
type PartBuilder = Box<dyn FnOnce(&mut UiTree, Memo<bool>) -> NodeId>;
/// The fill and the ink of a badge with a tone.
type ToneColors = fn(BadgeTone, &Theme) -> (Color, Color);

/// A keyed destination page in a `NavigationView`.
pub struct NavItem {
    key: String,
    title: TextSource,
    icon: Option<ItemIcon>,
    badge: Option<TextSource>,
    tone: Option<(ReactiveProp<BadgeTone>, ToneColors)>,
    section: Option<Rc<Section>>,
    enabled: ReactiveProp<bool>,
    builder: std::rc::Rc<NavBuilder>,
    /// Set by [`nav_route`].
    route: Option<routes::Target>,
}

impl Clone for NavItem {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            title: self.title.clone(),
            icon: self.icon.clone(),
            badge: self.badge.clone(),
            tone: self.tone.clone(),
            section: self.section.clone(),
            enabled: self.enabled.clone(),
            builder: self.builder.clone(),
            route: self.route.clone(),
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
        tone: None,
        section: None,
        enabled: true.into_reactive(),
        builder: std::rc::Rc::new(builder),
        route: None,
    }
}

impl NavItem {
    /// A picture before the title, shown alone when the pane is collapsed: a vector
    /// icon, or a short text. Without one a collapsed pane shows the first letter.
    #[inline(never)]
    pub fn icon(mut self, icon: impl IntoItemIcon) -> Self {
        self.icon = Some(icon.into_item_icon());
        self
    }

    /// A short note at the end of the row, such as a count. Nothing is shown while it is
    /// empty or the pane is collapsed.
    #[inline(never)]
    pub fn badge(mut self, badge: impl IntoTextSource) -> Self {
        self.badge = Some(badge.into_text_source());
        self
    }

    /// The colours of the badge, as a value or a signal, for one that asks for
    /// attention. Without it a badge has the accent colour. The colour says
    /// nothing to some people, so the badge's text has to make sense alone.
    ///
    /// ```
    /// use sagui_widgets::{BadgeTone, label, nav_item};
    /// nav_item("Queue", label("...")).badge("12 late").badge_tone(BadgeTone::Warning);
    /// ```
    #[inline(never)]
    pub fn badge_tone(mut self, tone: impl IntoReactive<BadgeTone>) -> Self {
        self.tone = Some((tone.into_reactive(), BadgeTone::colors));
        self
    }

    /// Controls whether this destination can be selected interactively.
    #[inline(never)]
    pub fn enabled(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.enabled = enabled.into_reactive();
        self
    }
}

/// Puts a title over a group of destinations in a `navigation_view`. Where the
/// pane is folded to icons the title is a gap, and a screen reader reads the
/// group by its name.
///
/// The result is the items themselves, to join with others in one list. Indices
/// count items only, so sections do not move the selection. An item after a
/// section and outside one is set apart by a gap. A section without items shows
/// nothing, and `footer_items` and the bottom bar show no titles.
///
/// ```
/// use sagui_widgets::{label, nav_item, nav_section, navigation_view};
/// use sagui_core::reactive::signal;
/// let mut items = vec![nav_item("Home", label("..."))];
/// items.extend(nav_section("Data", [nav_item("Meters", label("..."))]));
/// navigation_view(signal(0), items);
/// ```
pub fn nav_section(
    title: impl IntoTextSource,
    items: impl IntoIterator<Item = NavItem>,
) -> Vec<NavItem> {
    let section = Rc::new(Section::new(title.into_text_source()));
    let tagged = items.into_iter().map(|mut item| {
        item.section = Some(section.clone());
        item
    });
    tagged.collect()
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
    choice: Choice,
    items: ReactiveProp<Vec<NavItem>>,
    footer_items: Option<ReactiveProp<Vec<NavItem>>>,
    header: Option<PartBuilder>,
    header_beside: bool,
    footer: Option<PartBuilder>,
    /// What the header and the footer are drawn on, set with either of them.
    backdrop: Option<Backdrop>,
    /// One view for all destinations, instead of their pages.
    content: Option<Box<NavBuilder>>,
    pane_width: Option<f64>,
    compact_width: Option<f64>,
    collapsed: bool,
    display_mode: PaneDisplayMode,
    bottom_bar: bool,
}

/// Where the selection comes from, and where a choice goes.
enum Choice {
    /// An index; each destination has a page.
    Pages(Binding<usize>),
    /// Somebody else keeps it, and shows the content.
    Outside {
        selected: Box<Selected>,
        choose: Box<Choose>,
    },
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
    NavigationView::new(Choice::Pages(selected.bind()), items.into_reactive())
}

/// Which destination is marked, of the items and then the footer items.
type Selected = dyn Fn(&[NavItem]) -> Option<usize>;
type Choose = dyn Fn(&NavItem);

/// A pane beside `content`, which stays whatever is chosen. `selected` is read
/// like a memo and may be nothing; an index past the last item is nothing too.
/// `choose` is called for each choice, also of the selected item. Both see the
/// items followed by the footer items; their pages are never built.
pub(crate) fn navigation_shell<V: View + 'static>(
    items: impl IntoReactive<Vec<NavItem>>,
    selected: impl Fn(&[NavItem]) -> Option<usize> + 'static,
    choose: impl Fn(&NavItem) + 'static,
    content: V,
) -> NavigationView {
    let content = Cell::new(Some(content));
    let choice = Choice::Outside {
        selected: Box::new(selected),
        choose: Box::new(choose),
    };
    let mut view = NavigationView::new(choice, items.into_reactive());
    view.content = Some(Box::new(move |tree| {
        content.take().expect("built once").build(tree)
    }));
    view
}

impl NavigationView {
    fn new(choice: Choice, items: ReactiveProp<Vec<NavItem>>) -> Self {
        Self {
            modifiers: Default::default(),
            choice,
            items,
            footer_items: None,
            header: None,
            header_beside: false,
            footer: None,
            backdrop: None,
            content: None,
            pane_width: None,
            compact_width: None,
            collapsed: false,
            display_mode: PaneDisplayMode::Left,
            bottom_bar: false,
        }
    }
}

impl NavigationView {
    /// Width of the pane when it shows names, in DIP. At least 80. Default: 5.5
    /// times the control height of the theme.
    #[inline(never)]
    pub fn pane_width(mut self, width: f64) -> Self {
        self.pane_width = Some(width.max(80.0));
        self
    }

    /// Width of the pane when it is folded to icons, in DIP. At least 32, and
    /// less than the pane with names. Default: the icon and the padding of a row.
    ///
    /// ```
    /// use sagui_widgets::{label, nav_item, navigation_view};
    /// use sagui_core::reactive::signal;
    /// navigation_view(signal(0), vec![nav_item("Home", label("..."))]).compact_width(64.0);
    /// ```
    #[inline(never)]
    pub fn compact_width(mut self, width: f64) -> Self {
        self.compact_width = Some(width.max(32.0));
        self
    }

    /// A view above the items, such as a logo and a name. `view` runs once and
    /// is told whether the pane is folded to icons, so that it can show a short
    /// form; read it inside `either`, `show` or a closure. It stays when the
    /// items scroll. The bottom bar has no room for it: it is in the pane that
    /// opens from the bar.
    ///
    /// ```
    /// use sagui_widgets::{either, label, nav_item, navigation_view};
    /// use sagui_core::reactive::signal;
    /// navigation_view(signal(0), vec![nav_item("Home", label("..."))])
    ///     .header(|folded| either(move || folded.get(), label("M"), label("Meters")));
    /// ```
    #[inline(never)]
    pub fn header<V: View + 'static>(
        mut self,
        view: impl FnOnce(Memo<bool>) -> V + 'static,
    ) -> Self {
        self.header = Some(Box::new(move |tree, folded| view(folded).build(tree)));
        self.backdrop = Some(parts::backdrop);
        self
    }

    /// Puts the [`header`](Self::header) in the row of the pane button, beside it,
    /// instead of under it. While the pane is folded to icons it is under the button.
    ///
    /// ```
    /// use sagui_widgets::{label, nav_item, navigation_view};
    /// use sagui_core::reactive::signal;
    /// navigation_view(signal(0), vec![nav_item("Home", label("..."))])
    ///     .header(|_| label("Meters"))
    ///     .header_beside_button();
    /// ```
    #[inline(never)]
    pub fn header_beside_button(mut self) -> Self {
        self.header_beside = true;
        self
    }

    /// A view at the bottom of the pane, below the footer items, such as the
    /// state of a connection. It is built and behaves like the [`header`](Self::header).
    #[inline(never)]
    pub fn footer<V: View + 'static>(
        mut self,
        view: impl FnOnce(Memo<bool>) -> V + 'static,
    ) -> Self {
        self.footer = Some(Box::new(move |tree, folded| view(folded).build(tree)));
        self.backdrop = Some(parts::backdrop);
        self
    }

    /// Destinations held at the bottom of the pane, such as settings. They come
    /// after the others for the keyboard and for indices: with three items, the
    /// first footer item is index 3.
    ///
    /// ```
    /// use sagui_widgets::{label, nav_item, navigation_view};
    /// use sagui_core::reactive::signal;
    /// navigation_view(signal(0), vec![nav_item("Home", label("..."))])
    ///     .footer_items(vec![nav_item("Settings", label("..."))]);
    /// ```
    #[inline(never)]
    pub fn footer_items(mut self, items: impl IntoReactive<Vec<NavItem>>) -> Self {
        self.footer_items = Some(items.into_reactive());
        self
    }

    /// Starts folded to icons, where the pane is beside the page. The user can
    /// open it with the pane button. Default: false.
    #[inline(never)]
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
    #[inline(never)]
    pub fn bottom_bar(mut self) -> Self {
        self.bottom_bar = true;
        self
    }

    /// Default: `PaneDisplayMode::Left`.
    #[inline(never)]
    pub fn display_mode(mut self, mode: PaneDisplayMode) -> Self {
        self.display_mode = mode;
        if mode == PaneDisplayMode::LeftCompact {
            self.collapsed = true;
        }
        self
    }
}

struct NavigationViewWidget {
    choice: Choice,
    cached_selected: Option<usize>,
    items_source: ReactiveProp<Vec<NavItem>>,
    footer_source: Option<ReactiveProp<Vec<NavItem>>>,
    /// The destinations, those of the footer last.
    items: Vec<NavItem>,
    /// Where the footer items begin.
    footer_from: usize,
    mounted: sagui_core::map::Map<String, NodeId>,
    pending_items: Option<Vec<NavItem>>,
    titles: Vec<String>,
    badges: Vec<String>,
    badge_widths: Vec<f64>,
    tones: Vec<Option<BadgeTone>>,
    enabled: Vec<bool>,
    /// The section of each destination, as an index into `section_titles`.
    sections: Vec<Option<usize>>,
    section_titles: Vec<String>,
    /// Where each scrolling destination is, from the top of them all.
    tops: Vec<f64>,
    content_h: f64,
    offset: f64,
    bar: crate::scroll::VScrollbar,
    /// A destination to scroll into view.
    reveal: Option<usize>,
    pane_width: Option<f64>,
    compact_width: Option<f64>,
    /// Sizes taken from the theme at the last measure.
    look: NavLook,
    collapsed: bool,
    display_mode: PaneDisplayMode,
    bottom_bar: bool,
    title_widths: Vec<f64>,
    /// The Back gesture closes an open pane, through these.
    back_closes: Rc<Cell<bool>>,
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
    own_id: Rc<Cell<NodeId>>,
    /// The name of a folded destination, beside it.
    tip: Tip,
    /// How many of the children are pages; the header and the others follow.
    page_count: usize,
    shade: Option<(NodeId, Rc<Shade>)>,
    header: Option<NodeId>,
    header_beside: bool,
    footer: Option<NodeId>,
    header_h: f64,
    footer_h: f64,
    header_rect: Rect,
    footer_rect: Rect,
    /// What the header and the footer are told.
    folded: Option<RwSignal<bool>>,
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
            let mut initial_items = self.items.eval();
            let footer_from = initial_items.len();
            initial_items.extend(self.footer_items.iter().flat_map(ReactiveProp::eval));
            tree.mount(|tree| {
                let typed = Rc::new(RefCell::new(String::new()));
                let forget = debounce(TYPE_AHEAD_PAUSE, {
                    let typed = typed.clone();
                    move || typed.borrow_mut().clear()
                });
                let back_closes = Rc::new(Cell::new(false));
                let went_back = reactive::signal(0u32);
                let outside = self.content.take().map(|build| tree.mount(build));
                let pages = usize::from(outside.is_some());
                let mut children: SmallVec<[NodeId; 8]> = outside.into_iter().collect();
                let shade = self.backdrop.map(|build| {
                    let shade = Rc::new(Shade::default());
                    let id = build(tree, shade.clone());
                    children.push(id);
                    (id, shade)
                });
                let folded = (self.backdrop.is_some()).then(|| reactive::signal(self.collapsed));
                let mut part = |tree: &mut UiTree, build: Option<PartBuilder>| {
                    let (build, folded) = (build?, folded?);
                    let memo = Memo::new(move || folded.get());
                    let id = tree.mount(|tree| build(tree, memo));
                    children.push(id);
                    Some(id)
                };
                let header = part(tree, self.header.take());
                let footer = part(tree, self.footer.take());
                let own_id = Rc::new(Cell::new(NodeId::default()));
                let cached_selected = match &self.choice {
                    Choice::Pages(selected) => Some(selected.get_untracked()),
                    Choice::Outside { .. } => None,
                };
                let id = tree.insert_widget(
                    NavigationViewWidget {
                        bottom_bar: self.bottom_bar,
                        title_widths: Vec::new(),
                        back_closes: back_closes.clone(),
                        went_back,
                        backs: 0,
                        cached_selected,
                        pending_items: pages.eq(&0).then(|| initial_items.clone()),
                        choice: self.choice,
                        items_source: self.items,
                        footer_source: self.footer_items,
                        items: initial_items,
                        footer_from,
                        mounted: sagui_core::map::Map::default(),
                        titles: Vec::new(),
                        badges: Vec::new(),
                        badge_widths: Vec::new(),
                        tones: Vec::new(),
                        sections: Vec::new(),
                        section_titles: Vec::new(),
                        tops: Vec::new(),
                        content_h: 0.0,
                        offset: 0.0,
                        bar: Default::default(),
                        reveal: cached_selected,
                        look: NavLook::default(),
                        enabled: Vec::new(),
                        pane_width: self.pane_width,
                        compact_width: self.compact_width,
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
                        own_id: own_id.clone(),
                        tip: Tip::new(),
                        page_count: pages,
                        shade,
                        header,
                        header_beside: self.header_beside,
                        footer,
                        header_h: 0.0,
                        footer_h: 0.0,
                        header_rect: Rect::ZERO,
                        footer_rect: Rect::ZERO,
                        folded,
                    },
                    children,
                );
                own_id.set(id);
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

impl NavigationViewWidget {
    fn select(&mut self, cx: &mut Cx<'_>, i: usize) {
        if !self.enabled.get(i).copied().unwrap_or(false) {
            return;
        }
        match &self.choice {
            Choice::Pages(selected) => {
                if self.cached_selected != Some(i) {
                    selected.set(i);
                    cx.request_layout();
                }
            }
            Choice::Outside { choose, .. } => choose(&self.items[i]),
        }
        self.set_open(cx, false);
    }

    fn toggle(&mut self, cx: &mut Cx<'_>) {
        self.tip.hide(cx);
        if self.room == Room::Wide {
            self.collapsed = !self.collapsed;
            cx.request_layout();
        } else {
            self.set_open(cx, !self.open);
        }
    }

    /// Moves the highlight, keeping it in sight.
    fn highlight(&mut self, cx: &mut Cx<'_>, at: Option<usize>) {
        self.active = at;
        self.settle_active();
        self.reveal = self.active;
        cx.request_layout();
    }

    /// Shows the name of `row` beside it where the pane is folded.
    fn name_folded(&mut self, cx: &mut Cx<'_>, row: Option<usize>) {
        let row = row.filter(|_| self.folded() && !self.uses_bar() && self.pane_is_there());
        self.tip.over(cx, row);
    }

    fn key(&mut self, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> Propagation {
        let bar = self.uses_bar();
        let (count, more) = if bar {
            self.bar_places()
        } else {
            (self.titles.len(), false)
        };
        let enabled = |i: &usize| self.enabled[*i];
        self.tip.hide(cx);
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
        self.highlight(cx, next);
        self.name_folded(cx, self.active);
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
        match self.part(index) {
            None => self.is_page(index) && !self.open,
            Some(id) => self.is_backdrop(id) || self.parts_shown(),
        }
    }

    fn paints_hidden_child(&self, index: usize) -> bool {
        match self.part(index) {
            None => self.is_page(index) && self.open,
            // They leave with the pane.
            Some(_) => self.shown_w > 0.5,
        }
    }

    fn hit_test_overlay(&self, _bounds: Rect, position: Point) -> bool {
        // With the pane open, a press on the page only closes it.
        self.open && !self.header_rect.contains(position) && !self.footer_rect.contains(position)
    }

    fn touch_info(&self, bounds: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::scrolls(self.scroll_track(bounds), false, false).at(
            Point::new(0.0, self.offset),
            Point::new(0.0, self.max_offset(bounds)),
        )
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        !self.uses_bar()
            && self
                .bar
                .hit_thumb(self.scroll_track(bounds), pos, self.offset, self.content_h)
    }

    fn has_pending_change(&self) -> bool {
        self.tip.is_due()
    }

    fn focus_left(&mut self, cx: &mut Cx<'_>) {
        self.tip.hide(cx);
        self.set_open(cx, false);
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.tip.watch();
            let mut next_items = self.items_source.eval();
            let footer_from = next_items.len();
            next_items.extend(self.footer_source.iter().flat_map(ReactiveProp::eval));
            let backs = self.went_back.get();
            let closed = backs != self.backs && std::mem::take(&mut self.open);
            self.backs = backs;
            let old_selected_key = self
                .cached_selected
                .and_then(|at| self.items.get(at))
                .map(|item| item.key.clone());
            let same_keys = self.items.len() == next_items.len()
                && self.footer_from == footer_from
                && self
                    .items
                    .iter()
                    .zip(&next_items)
                    .all(|(old, new)| old.key == new.key);
            self.footer_from = footer_from;
            let mut changed = closed;
            if !same_keys {
                if let Choice::Pages(selected) = &self.choice {
                    self.pending_items = Some(next_items.clone());
                    let next_selected = old_selected_key
                        .and_then(|key| next_items.iter().position(|item| item.key == key))
                        .unwrap_or(0)
                        .min(next_items.len().saturating_sub(1));
                    if next_items.is_empty() {
                        self.cached_selected = None;
                    } else {
                        if self.cached_selected != Some(next_selected) {
                            selected.set(next_selected);
                        }
                        self.cached_selected = Some(next_selected);
                    }
                }
                changed = true;
            }
            self.items = next_items;
            self.titles.resize(self.items.len(), String::new());
            self.badges.resize(self.items.len(), String::new());
            self.tones.resize(self.items.len(), None);
            self.enabled.resize(self.items.len(), true);
            let mut sections = Vec::with_capacity(self.items.len());
            let mut section_titles = Vec::new();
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
                let next_tone = self.items[i].tone.as_ref().map(|(tone, _)| tone.eval());
                if self.tones[i] != next_tone {
                    self.tones[i] = next_tone;
                    changed = true;
                }
                let next_enabled = self.items[i].enabled.eval();
                if self.enabled[i] != next_enabled {
                    self.enabled[i] = next_enabled;
                    changed = true;
                }
                // The footer and the bar have no titles.
                let section = self.items[i].section.as_ref().filter(|_| i < footer_from);
                let group = section.map(|section| {
                    let before = i
                        .checked_sub(1)
                        .and_then(|i| self.items[i].section.as_ref());
                    if !before.is_some_and(|before| Rc::ptr_eq(before, section)) {
                        section_titles.push(section.title.eval());
                    }
                    section_titles.len() - 1
                });
                sections.push(group);
            }
            if self.sections != sections || self.section_titles != section_titles {
                self.sections = sections;
                self.section_titles = section_titles;
                changed = true;
            }
            // The highlighted destination may be gone.
            self.active = self.active.and_then(|at| {
                let last = self.items.len().checked_sub(1)?;
                Some(at.min(last))
            });
            let next_selected = match &self.choice {
                Choice::Pages(selected) if !self.items.is_empty() => {
                    let requested = selected.get().min(self.items.len() - 1);
                    let clamped = if self.enabled[requested] {
                        requested
                    } else {
                        self.enabled
                            .iter()
                            .position(|enabled| *enabled)
                            .unwrap_or(0)
                    };
                    if clamped != selected.get() {
                        selected.set(clamped);
                    }
                    Some(clamped)
                }
                Choice::Pages(_) => None,
                Choice::Outside { selected, .. } => {
                    selected(&self.items).filter(|&at| at < self.items.len())
                }
            };
            if next_selected != self.cached_selected {
                self.open = false;
                self.cached_selected = next_selected;
                self.active = next_selected;
                self.reveal = next_selected;
                changed = true;
            }
            changed
        })
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let parts = self.shade.as_ref().map(|(id, _)| *id);
        let parts = parts.into_iter().chain(self.header).chain(self.footer);
        let Some(items) = self.pending_items.take() else {
            return false;
        };
        let keys: sagui_core::map::Set<&str> = items.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(
            keys.len(),
            items.len(),
            "Sagui navigation keys must be unique"
        );
        self.mounted.retain(|key, _| keys.contains(key.as_str()));
        let mut children = SmallVec::with_capacity(items.len());
        for item in items {
            let build = || tree.mount(|tree| (item.builder)(tree));
            children.push(*self.mounted.or_insert_with(item.key.clone(), build));
        }
        self.page_count = children.len();
        children.extend(parts);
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
        self.look = NavLook::new(cx.theme(), self.compact_width, self.pane_width);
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
        self.place_rows();
        let pane_w = self.reserved();
        let inset = self.inset();
        let around = self.above_page() + self.below_page();
        let content_max = Size::new(
            (constraints.max.width - pane_w - inset * 2.0).max(0.0),
            (constraints.max.height - around).max(0.0),
        );
        let mut content_sz = Size::ZERO;
        if let Some(child) = self.page_on_show(children) {
            content_sz = cx.measure_child(child, BoxConstraints::loose(content_max));
        }
        // The header and the footer are as wide as the pane is going to be.
        let mut measure = |id: Option<NodeId>, width: f64| {
            let limits = BoxConstraints {
                min: Size::new(width, 0.0),
                max: Size::new(width, constraints.max.height),
            };
            id.map_or(0.0, |id| cx.measure_child(id, limits).height)
        };
        self.header_h = measure(self.header, self.header_width());
        let width = (self.part_width() - look.margin * 2.0).max(0.0);
        self.footer_h = measure(self.footer, width);
        let min_h = self.least_height();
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
        self.scroll_rows(bounds);
        let bottom = (bounds.y1 - self.below_page()).max(top);
        let content_rect = Rect::new(left, top, left + width, bottom);
        if let Some(child) = self.page_on_show(children) {
            cx.arrange_child(child, content_rect);
        }
        if let Some((id, shade)) = &self.shade {
            shade.open.set(self.open);
            shade.view_width.set(bounds.width());
            let pane = Rect::new(bounds.x0, bounds.y0, bounds.x0 + shown, bounds.y1);
            cx.arrange_child(*id, pane);
        }
        let (header, footer) = self.part_rects(bounds);
        let shown_parts = self.parts_shown();
        self.header_rect = if shown_parts { header } else { Rect::ZERO };
        self.footer_rect = if shown_parts { footer } else { Rect::ZERO };
        if let Some(id) = self.header {
            cx.arrange_child(id, header);
        }
        if let Some(id) = self.footer {
            cx.arrange_child(id, footer);
        }
        if self
            .folded
            .is_some_and(|folded| folded.set_if_changed(self.folded()))
        {
            cx.request_second_pass();
        }
    }

    fn child_clip(&self, bounds: Rect, index: usize) -> Option<sagui_core::tree::ChildClip> {
        match self.part(index) {
            None => (self.room == Room::Wide && self.shown_w != self.current_pane_w()).then(|| {
                let left = (bounds.x0 + self.shown_w).min(bounds.x1);
                let rect = Rect::new(left, bounds.y0, bounds.x1, bounds.y1);
                sagui_core::tree::ChildClip::rect(rect)
            }),
            Some(id) if self.is_backdrop(id) => None,
            Some(_) => {
                let rect = Rect::new(bounds.x0, bounds.y0, bounds.x0 + self.shown_w, bounds.y1);
                Some(sagui_core::tree::ChildClip::rect(rect))
            }
        }
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    // Everything is painted after the page, which an open pane covers.
    fn paint_overlay(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        self.paint_pane(cx, bounds, state);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if matches!(event, Event::PendingChange) {
            if let Some(row) = self.tip.take_due() {
                let anchor = self.full_row(bounds, row);
                let gap = self.look.space * 3.0;
                self.tip.open(cx, self.titles[row].clone(), anchor, gap);
            }
            return Propagation::Continue;
        }
        if !self.uses_bar() && self.scroll_event(cx, event, bounds) {
            return Propagation::Stop;
        }
        match event {
            // The arrows start from the page that is open.
            Event::FocusGained => {
                if state.contains(NodeFlags::FOCUS_VISIBLE) {
                    self.highlight(cx, self.cached_selected);
                } else {
                    // A press leaves the items scrolled where they are.
                    self.active = self.cached_selected;
                    self.settle_active();
                }
                Propagation::Continue
            }
            // Keys from the page itself bubble through here and are not the pane's.
            Event::KeyDown { key, modifiers } if state.contains(NodeFlags::FOCUSED) => {
                self.key(cx, *key, *modifiers)
            }
            // From the header or the footer of an open pane.
            Event::KeyDown {
                key: Key::Escape, ..
            } if self.open => {
                self.set_open(cx, false);
                cx.focus(self.own_id.get());
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } => {
                let over_toggle = self.toggle_rect(bounds).contains(*pos);
                let over_item = self.row_at(bounds, *pos);
                if over_toggle != self.hover_toggle || over_item != self.hovered_item {
                    self.hover_toggle = over_toggle;
                    self.hovered_item = over_item;
                    self.name_folded(cx, over_item);
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                self.tip.hide(cx);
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
                self.tip.hide(cx);
                if self.toggle_rect(bounds).contains(*pos) {
                    self.active = None;
                    self.toggle(cx);
                    return Propagation::Stop;
                }
                if let Some(i) = self.row_at(bounds, *pos) {
                    if self.enabled.get(i).copied().unwrap_or(false) {
                        self.active = Some(i);
                        self.select(cx, i);
                    }
                    return Propagation::Stop;
                }
                if self.open {
                    if pos.x >= bounds.x0 + self.current_pane_w() {
                        self.set_open(cx, false);
                    }
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        self.pane_semantics(bounds)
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
            self.highlight(cx, item);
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
        if let Some(title) = self.cached_selected.and_then(|at| self.titles.get(at)) {
            node.set_value(title.clone());
        }
        Some(node)
    }
}
