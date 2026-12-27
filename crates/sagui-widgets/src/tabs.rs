use crate::chrome::{self, Restyle};
use crate::drag::{DropEdge, drop_edge, paint_drop_mark};
use crate::label::{IntoTextSource, TextSource};
use crate::menu::{Closing, Entries, IntoItemIcon, ItemIcon, MenuItem, popup_menu};
use crate::reorder::{MoveWords, Reorder, landed, order, step};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::color::Color;
use sagui_core::event::{
    DragDropEffects, DragEvent, Event, Key, Modifiers, MouseButton, Propagation,
};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{Cx, DragSource, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::{cell::RefCell, rc::Rc};

mod link;
pub use link::{TabDrag, TabLink, TabMove, tab_link};

/// Names the overflow button among the semantic children; no tab has this key.
#[cfg(feature = "a11y")]
const MORE_KEY: &str = "\u{0}more";

type TabBuilder = dyn Fn(&mut UiTree) -> NodeId;
type ToKey<K> = dyn Fn(&str) -> Option<K>;
type Mode = dyn FnOnce(Option<Report>) -> Box<dyn Reordering>;

/// Cloneable tab descriptor. Keys are stable identity used when a reactive tab list is reordered.
pub struct TabItem {
    key: String,
    header: TextSource,
    icon: Option<ItemIcon>,
    badge: Option<TextSource>,
    enabled: ReactiveProp<bool>,
    builder: std::rc::Rc<TabBuilder>,
}

impl Clone for TabItem {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            header: self.header.clone(),
            icon: self.icon.clone(),
            badge: self.badge.clone(),
            enabled: self.enabled.clone(),
            builder: self.builder.clone(),
        }
    }
}

/// Creates a tab entry with a reactive header label and content view.
///
/// # Panics
///
/// Each tab has its content once: building it again after the tab was removed
/// panics. Use [`tab_factory_item`] for tabs that come and go.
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
        icon: None,
        badge: None,
        enabled: true.into_reactive(),
        builder: std::rc::Rc::new(builder),
    }
}

impl TabItem {
    /// A picture before the title: a vector icon, or a short text.
    #[inline(never)]
    pub fn icon(mut self, icon: impl IntoItemIcon) -> Self {
        self.icon = Some(icon.into_item_icon());
        self
    }

    /// A short note after the title, such as a count. Nothing is shown while it is empty.
    #[inline(never)]
    pub fn badge(mut self, badge: impl IntoTextSource) -> Self {
        self.badge = Some(badge.into_text_source());
        self
    }

    /// Controls whether this tab can be selected interactively or through keyboard navigation.
    #[inline(never)]
    pub fn enabled(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.enabled = enabled.into_reactive();
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TabPlacement {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TabStyle {
    #[default]
    Underline,
    Card,
    Pill,
}

/// What the strip of a tab control paints, for
/// [`strip_style`](TabControl::strip_style).
///
/// Each call gets the style that the theme gives and returns the one to paint.
/// Later releases may add fields, so write a style from the given one, with
/// `..s`: `TabsStyle { radius: 0.0, ..s }`.
#[derive(Clone, Copy, Debug)]
pub struct TabsStyle {
    /// The line under the chosen tab of an underline strip.
    pub indicator: Color,
    /// Titles of the tabs that are not chosen.
    pub text: Color,
    /// Title of the chosen tab, and of the one under the pointer. The icon of the
    /// chosen tab keeps the accent unless this is changed.
    pub selected_text: Color,
    /// Behind the chosen tab: the pill or the card. Transparent for an underline
    /// strip, unless a colour is set.
    pub selected_fill: Color,
    /// Behind the tab under the pointer.
    pub hover: Color,
    /// Corner of a card or pill and of the fill under the pointer.
    pub radius: f64,
}

type Custom = dyn Fn(TabsStyle, &Theme, NodeFlags) -> TabsStyle;

/// A strip of tabs over their pages. `K` is what a tab is known by in
/// [`on_reorder`](Self::on_reorder): the `String` key of its [`TabItem`], or the
/// application's own key with [`keyed_tabs`].
pub struct TabControl<K = String> {
    /// From the key of a [`TabItem`] back to the application's.
    to_key: std::rc::Rc<ToKey<K>>,
    /// What `on_reorder` asked to be told.
    report: Option<Report>,
    /// Makes what `on_reorder` or `linked` adds to the strip, set only by them, so
    /// that other applications link neither.
    mode: Option<Box<Mode>>,
    modifiers: sagui_core::tree::Modifiers,
    selected: Binding<usize>,
    keyed: bool,
    tabs: ReactiveProp<Vec<TabItem>>,
    style: TabStyle,
    /// Set by `strip_style`.
    restyle: Restyle<Custom>,
    placement: TabPlacement,
    closable: bool,
    on_close: Option<Box<dyn FnMut(usize)>>,
    /// Set with [`closable`](TabControl::closable), for the menu of the tabs that do
    /// not fit.
    from_menu: Option<FromMenu>,
    padding: Option<ReactiveProp<Insets>>,
}

/// Creates a `TabControl` bound to a reactive `selected` tab index.
///
/// # Panics
///
/// When two tabs have the same key.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn tab_control(
    selected: impl Bind<usize>,
    tabs: impl IntoReactive<Vec<TabItem>>,
) -> TabControl {
    TabControl {
        to_key: std::rc::Rc::new(|key| Some(key.to_owned())),
        report: None,
        mode: None,
        modifiers: Default::default(),
        selected: selected.bind(),
        keyed: false,
        tabs: tabs.into_reactive(),
        style: TabStyle::Underline,
        restyle: None,
        placement: TabPlacement::Top,
        closable: false,
        on_close: None,
        from_menu: None,
        padding: None,
    }
}

/// Dynamic pages selected by application key. Page builders are called once per
/// live key. The selected key is preserved through reorder. When the selected tab is
/// removed, the one that took its place is selected, or the last if it was at the
/// end. A page may read the source by key for live details.
///
/// # Panics
///
/// When two items have the same key.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn keyed_tabs<T: 'static, K: Clone + Eq + std::hash::Hash + 'static, V: View + 'static>(
    items: RwSignal<Vec<T>>,
    selected: impl Bind<Option<K>>,
    key: impl Fn(&T) -> K + 'static,
    title: impl Fn(&T) -> String + 'static,
    page: impl Fn(K) -> V + 'static,
) -> TabControl<K> {
    use std::rc::Rc;
    let key = Rc::new(key);
    let read = key.clone();
    let write = key.clone();
    let write_key = key.clone();
    let page = Rc::new(page);
    let selected = selected.bind();
    let chosen = selected.clone();
    let selected = Binding::new(
        move || {
            chosen.with(|sel| {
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
                    let hashed = hashed(&k);
                    let page = page.clone();
                    tab_factory_item(hashed, title(item), move |tree| page(k.clone()).build(tree))
                })
                .collect()
        })
    }));
    let to_key = Rc::new(move |wanted: &str| {
        items.with(|rows| rows.iter().map(&*write_key).find(|k| hashed(k) == wanted))
    });
    TabControl {
        to_key,
        report: None,
        mode: None,
        modifiers: Default::default(),
        selected,
        keyed: true,
        tabs,
        style: TabStyle::Underline,
        restyle: None,
        placement: TabPlacement::Top,
        closable: false,
        on_close: None,
        from_menu: None,
        padding: None,
    }
}

/// The tab key of an application key.
fn hashed<K: std::hash::Hash>(key: &K) -> String {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish().to_string()
}

impl<K: 'static> TabControl<K> {
    /// Lets the user move tabs, by dragging a header (with a finger, after a long
    /// press) or with Ctrl+Shift+PageUp and PageDown on the selected one.
    ///
    /// `f` is told what to move and nothing changes until it does: reorder your own
    /// list, for example with [`Reorder::apply`], and the strip follows. So the tabs
    /// must come from a reactive list, through [`keyed_tabs`] or
    /// [`tab_factory_item`]. A tab moves alone, never [`DropEdge::Into`] another.
    #[inline(never)]
    pub fn on_reorder(mut self, mut f: impl FnMut(Reorder<K>) + 'static) -> Self {
        let to_key = self.to_key.clone();
        self.report = Some(Box::new(move |moved, target, edge| {
            if let (Some(moved), Some(target)) = (to_key(moved), to_key(target)) {
                f(Reorder {
                    moved: vec![moved],
                    target,
                    edge,
                });
            }
        }));
        // `linked` has a mode of its own, which takes the report too.
        self.mode.get_or_insert_with(|| {
            Box::new(|report| Box::new(TabReorder::new(report)) as Box<dyn Reordering>)
        });
        self
    }

    #[inline(never)]
    pub fn style(mut self, style: TabStyle) -> Self {
        self.style = style;
        self
    }

    /// Adjusts the colours and corner of the strip. `f` receives the style the
    /// theme gives and the state of the widget, and returns the style to paint.
    /// The focus ring stays, and disabled tabs keep the disabled colour.
    #[inline(never)]
    pub fn strip_style(
        mut self,
        f: impl Fn(TabsStyle, &Theme, NodeFlags) -> TabsStyle + 'static,
    ) -> Self {
        self.restyle = Some(Rc::new(Box::new(
            move |style: TabsStyle, theme: &Theme, state: NodeFlags| {
                let mut own = f(style, theme, state);
                own.radius = own.radius.max(0.0);
                own
            },
        )));
        self
    }

    #[inline(never)]
    pub fn placement(mut self, placement: TabPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// Shows a cross on each tab. The cross, Delete on the selected tab and a click
    /// with the middle button anywhere on a header ask [`on_close`](Self::on_close)
    /// to close it. In the menu of the tabs that do not fit, the cross, Delete on the
    /// highlighted entry and a middle click do the same.
    #[inline(never)]
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self.from_menu = closable.then(FromMenu::new);
        self
    }

    #[inline(never)]
    pub fn on_close(mut self, f: impl FnMut(usize) + 'static) -> Self {
        self.closable = true;
        self.from_menu = Some(FromMenu::new());
        self.on_close = Some(Box::new(f));
        self
    }
}

/// The tab that takes the place of the one at `was` in `old`, which `next` no longer
/// has: the nearest after it that is left and enabled, else the nearest before it.
/// With nothing left of `old`, the same place.
fn successor(old: &[TabItem], was: usize, next: &[TabItem]) -> usize {
    let after = old.iter().skip(was + 1);
    let before = old.iter().take(was).rev();
    after
        .chain(before)
        .find_map(|left| {
            let at = next.iter().position(|item| item.key == left.key)?;
            next[at].enabled.eval().then_some(at)
        })
        .unwrap_or(was.min(next.len().saturating_sub(1)))
}

struct TabControlWidget {
    /// Only there with `on_reorder` or `linked`, so that other applications do not
    /// carry it.
    reorder: Option<Box<dyn Reordering>>,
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
    badges: Vec<String>,
    badge_widths: Vec<f64>,
    /// Where each header is, scrolled but not cut, for painting.
    full_rects: Vec<Rect>,
    /// The part of the strip that shows headers.
    viewport: Rect,
    /// The button that lists the headers that do not fit, when some do not.
    more: Option<Rect>,
    more_name: String,
    close_name: String,
    hovered_more: bool,
    /// Both ends of the underline, along the strip.
    marker: [sagui_core::animation::Transition; 2],
    hovered_close: bool,
    /// The key of the tab the middle button went down on.
    middle_pressed: Option<String>,
    /// Sizes taken from the theme at the last measure.
    look: TabLook,
    strip: Rect,
    hovered_tab: Option<usize>,
    style: TabStyle,
    restyle: Restyle<Custom>,
    placement: TabPlacement,
    closable: bool,
    /// Shared with the menu of the tabs that do not fit.
    on_close: Option<Close>,
    from_menu: Option<FromMenu>,
    /// The keys of the tabs as they are now, for an open menu to find its own.
    menu_keys: Rc<RefCell<Vec<String>>>,
}

type Close = Rc<RefCell<Box<dyn FnMut(usize)>>>;

/// What closing from the menu of the tabs that do not fit needs, so that strips whose
/// tabs cannot be closed link none of it.
#[derive(Clone, Copy)]
struct FromMenu {
    closing: fn(&TabControlWidget, &[usize]) -> Closing,
}

impl FromMenu {
    fn new() -> Self {
        Self {
            closing: TabControlWidget::closing,
        }
    }
}

impl<K> TabControl<K> {
    /// Space around the strip and the page, as on a stack. Default: none.
    #[inline(never)]
    pub fn padding(mut self, padding: impl sagui_core::reactive::IntoReactive<Insets>) -> Self {
        self.padding = Some(padding.into_reactive());
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<K: 'static> View for TabControl<K> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let report = self.report.take();
        let reorder = self.mode.take().map(|make| make(report));
        // Through the trait, so that only `on_reorder` and `linked` link drag and drop.
        if let Some(reorder) = &reorder {
            reorder.install(tree);
        }
        let id = {
            let initial_items = self.tabs.eval();
            tree.insert_widget(
                TabControlWidget {
                    reorder,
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
                    badges: Vec::new(),
                    badge_widths: Vec::new(),
                    full_rects: Vec::new(),
                    viewport: Rect::ZERO,
                    more: None,
                    more_name: String::new(),
                    close_name: String::new(),
                    hovered_more: false,
                    marker: Default::default(),
                    hovered_close: false,
                    middle_pressed: None,
                    look: TabLook::default(),
                    strip: Rect::ZERO,
                    hovered_tab: None,
                    style: self.style,
                    restyle: self.restyle,
                    placement: self.placement,
                    closable: self.closable,
                    from_menu: self.from_menu,
                    on_close: self.on_close.map(|f| Rc::new(RefCell::new(f))),
                    menu_keys: Rc::default(),
                },
                SmallVec::new(),
            )
        };
        let id = crate::stack::padded(tree, id, self.padding, false);
        modifiers.apply(tree, id)
    }
}

/// Sizes of the strip, from the theme.
#[derive(Clone, Copy, Default)]
struct TabLook {
    /// Height of a horizontal strip.
    strip: f64,
    /// Height of one header in a vertical strip.
    row: f64,
    pad: f64,
    gap: f64,
    space: f64,
    icon: f64,
    /// The narrowest vertical strip.
    side: f64,
    /// Width of the overflow button.
    button: f64,
}

impl TabLook {
    fn new(theme: &Theme) -> Self {
        let m = theme.metrics;
        let control = f64::from(m.control_height);
        Self {
            strip: f64::from(theme.tabs.height),
            row: f64::from(m.row_height),
            pad: f64::from(theme.tabs.padding_x),
            gap: f64::from(theme.check.gap),
            space: f64::from(m.gap_label),
            icon: f64::from(m.icon_size),
            side: control * 4.0,
            button: control,
        }
    }
}

impl TabControlWidget {
    /// Asks the application to close a tab. `false` if closing is not set up.
    fn close(&mut self, cx: &mut Cx<'_>, index: usize) -> bool {
        if !self.closable || !self.enabled.get(index).copied().unwrap_or(false) {
            return false;
        }
        let Some(close) = &self.on_close else {
            return false;
        };
        (close.borrow_mut())(index);
        cx.request_layout();
        true
    }

    fn vertical(&self) -> bool {
        matches!(self.placement, TabPlacement::Left | TabPlacement::Right)
    }

    fn badge_width(&self, cx: &TreeLayoutCx<'_>, index: usize) -> f64 {
        if self.badges[index].is_empty() {
            return 0.0;
        }
        let text = chrome::measure(cx, &self.badges[index], cx.theme().typography.caption);
        (text.width + self.look.space * 2.0).max(self.look.icon)
    }

    fn header_width(&self, cx: &TreeLayoutCx<'_>, index: usize) -> f64 {
        let look = self.look;
        let mut width = look.pad * 2.0
            + chrome::measure(cx, &self.headers[index], cx.theme().typography.label).width;
        if self.items[index].icon.is_some() {
            width += look.icon + look.gap;
        }
        let badge = self.badge_width(cx, index);
        if badge > 0.0 {
            width += look.gap + badge;
        }
        if self.closable {
            width += look.gap + look.icon;
        }
        width
    }

    /// The square that closes the tab at `rect`.
    fn close_rect(&self, rect: Rect) -> Rect {
        let look = self.look;
        let x1 = rect.x1 - look.space * 1.5;
        let half = look.icon * 0.5;
        Rect::new(
            x1 - look.icon,
            rect.center().y - half,
            x1,
            rect.center().y + half,
        )
    }

    fn header_at(&self, pos: Point) -> Option<usize> {
        self.header_rects
            .iter()
            .position(|r| r.width() >= 16. && r.height() >= 16. && r.contains(pos))
    }

    /// Opens a menu of the tabs that are not wholly on screen.
    fn open_hidden(&mut self, cx: &mut Cx<'_>) {
        let Some(anchor) = self.more else { return };
        let inside = self.viewport.inflate(0.5, 0.5);
        let hidden: Vec<usize> = (0..self.headers.len())
            .filter(|&i| {
                let full = self.full_rects[i];
                !(inside.contains(full.origin()) && inside.contains(Point::new(full.x1, full.y1)))
            })
            .collect();
        let entries = Entries {
            current: hidden.iter().position(|&i| i == self.cached_selected),
            closing: self.from_menu.map(|from| (from.closing)(self, &hidden)),
        };
        self.note_keys();
        let items: Vec<MenuItem> = hidden
            .into_iter()
            .map(|i| {
                let selected = self.selected.clone();
                // By key: the application may move the tabs while the menu is open.
                let keys = self.menu_keys.clone();
                let key = self.items[i].key.clone();
                let item = MenuItem::action(self.headers[i].clone(), move |_| {
                    let keys = keys.borrow();
                    let at = match keys.get(i) {
                        Some(k) if *k == key => Some(i),
                        _ => keys.iter().position(|k| *k == key),
                    };
                    if let Some(at) = at {
                        selected.set(at);
                    }
                })
                .enabled(self.enabled[i]);
                match &self.items[i].icon {
                    Some(icon) => item.icon(icon.clone()),
                    None => item,
                }
            })
            .collect();
        cx.popup(popup_menu(items).entries(entries))
            .anchor(anchor)
            .open();
    }

    fn closing(&self, hidden: &[usize]) -> Closing {
        let by_item = hidden.iter().map(|&i| self.closer(i)).collect();
        Closing::new(by_item, &self.close_name)
    }

    fn note_keys(&self) {
        *self.menu_keys.borrow_mut() = self.items.iter().map(|item| item.key.clone()).collect();
    }

    /// What closes the tab at `index` from the menu. It finds the tab by its key
    /// then, as the application may have moved it while the menu was open.
    fn closer(&self, index: usize) -> Option<Rc<dyn Fn()>> {
        let close = self.on_close.clone()?;
        if !self.closable || !self.enabled[index] {
            return None;
        }
        let key = self.items[index].key.clone();
        let keys = self.menu_keys.clone();
        Some(Rc::new(move || {
            let at = keys.borrow().iter().position(|k| *k == key);
            if let Some(at) = at {
                (close.borrow_mut())(at);
            }
        }))
    }

    /// The style of the theme, then what `strip_style` makes of it.
    fn colors(&self, theme: &Theme, state: NodeFlags) -> TabsStyle {
        let c = theme.colors;
        let selected_fill = match self.style {
            TabStyle::Underline => Color::TRANSPARENT,
            TabStyle::Card => c.surface,
            TabStyle::Pill => c.selection,
        };
        let style = TabsStyle {
            indicator: c.accent,
            text: c.muted,
            selected_text: c.text,
            selected_fill,
            hover: c.hover,
            radius: theme.tabs.radius.into(),
        };
        match &self.restyle {
            Some(restyle) => restyle(style, theme, state),
            None => style,
        }
    }

    fn paint_header(&self, cx: &mut PaintCx<'_>, i: usize, rect: Rect, style: &TabsStyle) {
        let theme = *cx.theme();
        let c = theme.colors;
        let look = self.look;
        let active = i == self.cached_selected;
        let color = if !self.enabled[i] {
            c.disabled_text
        } else if active || self.hovered_tab == Some(i) {
            style.selected_text
        } else {
            style.text
        };
        let mid = rect.center().y;
        let mut x = rect.x0 + look.pad;
        if let Some(icon) = &self.items[i].icon {
            let square = Rect::new(
                x,
                mid - look.icon * 0.5,
                x + look.icon,
                mid + look.icon * 0.5,
            );
            let tint = if active && self.enabled[i] && style.selected_text == c.text {
                c.accent_ink
            } else {
                color
            };
            icon.paint(cx, square, tint);
            x += look.icon + look.gap;
        }
        // The title stops short of what follows it.
        let mut end = rect.x1 - look.pad;
        if self.closable {
            end -= look.icon + look.gap;
        }
        let badge = self.badge_widths[i];
        let title_end = if badge > 0.0 {
            end - badge - look.gap
        } else {
            end
        };
        cx.with_clip(Rect::new(x, rect.y0, title_end.max(x), rect.y1), |cx| {
            chrome::text(
                cx,
                self.headers[i].clone(),
                x,
                mid,
                theme.typography.label,
                color,
            );
        });
        if !self.badges[i].is_empty() {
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
                pill.x0 + look.space,
                mid,
                theme.typography.caption,
                c.on_pill,
            );
        }
        if self.closable {
            let square = self.close_rect(rect);
            if self.hovered_close && self.hovered_tab == Some(i) {
                cx.fill_rounded_rect(chrome::rounded(square, theme.row.radius), c.pressed);
            }
            crate::icons::draw_close_x(cx, square.center(), look.icon * 0.22, c.muted);
        }
    }
}

impl Widget for TabControlWidget {
    // Where every tab fits, a finger that goes along the strip can only mean to move
    // one. Tabs that run on, or down the side of a page that scrolls, are held first.
    fn claims_touch_drag(&self, pos: Point, dx: f64, dy: f64, _bounds: Rect) -> bool {
        self.reorder.is_some()
            && !self.vertical()
            && self.more.is_none()
            && dx.abs() > dy.abs()
            && TabReorder::draggable_at(self, pos).is_some()
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.more_name = localization.message(Message::MoreItems).to_string();
        self.close_name = localization.message(Message::Close).to_string();
        if let Some(reorder) = &mut self.reorder {
            reorder.localize(localization);
        }
    }

    fn is_child_visible(&self, index: usize) -> bool {
        index == self.cached_selected
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next_items = self.items_source.eval();
            let same_keys = self.items.len() == next_items.len()
                && self
                    .items
                    .iter()
                    .zip(&next_items)
                    .all(|(old, new)| old.key == new.key);
            let mut changed = false;
            // A tab moved here from another strip, which is to be selected.
            let arrived = self.reorder.as_mut().and_then(|r| r.refreshed(&next_items));
            // Where the selection goes if the selected tab is no longer there.
            let mut successor_of_gone = None;
            if !same_keys {
                self.pending_items = Some(next_items.clone());
                let was = self.cached_selected;
                let kept = self
                    .items
                    .get(was)
                    .and_then(|old| next_items.iter().position(|item| item.key == old.key));
                let next_selected = kept.unwrap_or_else(|| {
                    let next = successor(&self.items, was, &next_items);
                    successor_of_gone = (!self.items.is_empty()).then_some(next);
                    next
                });
                if next_items.is_empty() {
                    self.cached_selected = 0;
                } else {
                    // An application that chose a tab itself keeps its choice.
                    let chosen = !self.items.is_empty() && self.selected.get() != was;
                    if !self.keyed && !chosen && arrived.is_none() && next_selected != was {
                        self.selected.set(next_selected);
                    }
                    self.cached_selected = next_selected;
                }
                changed = true;
            }
            if let Some(at) = arrived {
                // One write, before anything else looks at the selection.
                if self.selected.get() != at {
                    self.selected.set(at);
                }
                self.cached_selected = at;
                changed = true;
            }
            self.items = next_items;
            if Rc::strong_count(&self.menu_keys) > 1 {
                self.note_keys();
            }
            self.headers.resize(self.items.len(), String::new());
            self.badges.resize(self.items.len(), String::new());
            self.enabled.resize(self.items.len(), true);
            for (index, item) in self.items.iter().enumerate() {
                let next_header = item.header.eval();
                if self.headers[index] != next_header {
                    self.headers[index] = next_header;
                    changed = true;
                }
                let next_badge = item
                    .badge
                    .as_ref()
                    .map(TextSource::eval)
                    .unwrap_or_default();
                if self.badges[index] != next_badge {
                    self.badges[index] = next_badge;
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
                    successor_of_gone.unwrap_or(0)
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
        if let Some(reorder) = &mut self.reorder {
            reorder.settle(tree, self_id, self.items.len());
        }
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
        self.look = TabLook::new(cx.theme());
        let look = self.look;
        let widths = (0..self.headers.len()).map(|i| self.header_width(cx, i));
        let side = widths
            .clone()
            .fold(look.side, f64::max)
            .min(constraints.max.width * 0.4);
        let mut total = widths.sum::<f64>() + look.space * self.headers.len() as f64;
        // A strip that takes tabs stays a place to drop one when it has none.
        let mut rows = self.headers.len();
        if rows == 0 && self.reorder.as_ref().is_some_and(|r| r.keeps_room()) {
            total = look.side;
            rows = 1;
        }
        let horizontal = !self.vertical();
        let space = if horizontal {
            Size::new(
                constraints.max.width,
                (constraints.max.height - look.strip).max(0.),
            )
        } else {
            Size::new(
                (constraints.max.width - side).max(0.),
                constraints.max.height,
            )
        };
        let page = children
            .get(self.cached_selected)
            .map(|&child| cx.measure_child(child, BoxConstraints::loose(space)))
            .unwrap_or(Size::ZERO);
        constraints.constrain(if horizontal {
            Size::new(
                page.width.max(total + look.space * 2.0),
                page.height + look.strip,
            )
        } else {
            let tall = rows as f64 * (look.row + look.space) + look.space * 2.0;
            Size::new(page.width + side, page.height.max(tall))
        })
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let look = self.look;
        let widths: Vec<f64> = (0..self.headers.len())
            .map(|i| self.header_width(cx, i))
            .collect();
        self.badge_widths = (0..self.headers.len())
            .map(|i| self.badge_width(cx, i))
            .collect();
        let h = look.strip.min(bounds.height());
        let w = widths
            .iter()
            .copied()
            .fold(look.side, f64::max)
            .min(bounds.width() * 0.4);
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
        let horizontal = !self.vertical();
        // A header longer than what is left beside the overflow button is shortened,
        // so that its close square stays in view.
        let length = widths.iter().map(|w| w + look.space).sum::<f64>() + look.space;
        let mut widths = widths;
        if horizontal && length > strip.width() {
            let longest = (strip.width() - look.button - look.space * 2.0).max(0.0);
            for width in &mut widths {
                *width = width.min(longest);
            }
        }
        let half = look.space * 0.5;
        self.full_rects.clear();
        let mut cursor = if horizontal {
            strip.x0 + look.space
        } else {
            strip.y0 + look.space
        };
        for width in widths {
            let rect = if horizontal {
                let rect = Rect::new(cursor, strip.y0 + half, cursor + width, strip.y1 - half);
                cursor += width + look.space;
                rect
            } else {
                let rect = Rect::new(
                    strip.x0 + look.space,
                    cursor,
                    strip.x1 - look.space,
                    cursor + look.row,
                );
                cursor += look.row + look.space;
                rect
            };
            self.full_rects.push(rect);
        }

        let end = if horizontal { strip.x1 } else { strip.y1 };
        let overflows = cursor > end + 0.5;
        let mut viewport = strip;
        self.more = overflows.then(|| {
            let size = look.button;
            if horizontal {
                viewport.x1 = (strip.x1 - size).max(strip.x0);
                let y = strip.center().y - size * 0.5;
                Rect::new(viewport.x1, y, strip.x1, y + size)
            } else {
                viewport.y1 = (strip.y1 - size).max(strip.y0);
                Rect::new(
                    strip.x0 + look.space,
                    viewport.y1,
                    strip.x1 - look.space,
                    strip.y1,
                )
            }
        });
        self.viewport = viewport;

        let dragged = self.reorder.as_mut().and_then(|r| r.arranged(bounds));
        if let Some(active) = self.full_rects.get(self.cached_selected).copied() {
            // Keep keyboard selection reachable even in a very narrow strip.
            let offset = match dragged {
                // A drag held near an end has scrolled the strip itself.
                Some(shift) => shift,
                None if horizontal => (active.x1 - viewport.x1 + look.space)
                    .max(0.)
                    .min(active.x0 - viewport.x0),
                None => (active.y1 - viewport.y1 + look.space)
                    .max(0.)
                    .min(active.y0 - viewport.y0),
            };
            for rect in &mut self.full_rects {
                if horizontal {
                    rect.x0 -= offset;
                    rect.x1 -= offset;
                } else {
                    rect.y0 -= offset;
                    rect.y1 -= offset;
                }
            }
        }
        self.header_rects = self
            .full_rects
            .iter()
            .map(|r| r.intersect(viewport))
            .collect();
        if let Some(&child) = children.get(self.cached_selected) {
            cx.arrange_child(child, page);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, _bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let look = self.look;
        let strip = self.strip;
        let edge = |r: Rect, t: f64| match self.placement {
            TabPlacement::Top => Rect::new(r.x0, r.y1 - t, r.x1, r.y1),
            TabPlacement::Bottom => Rect::new(r.x0, r.y0, r.x1, r.y0 + t),
            TabPlacement::Left => Rect::new(r.x1 - t, r.y0, r.x1, r.y1),
            TabPlacement::Right => Rect::new(r.x0, r.y0, r.x0 + t, r.y1),
        };
        if self.style != TabStyle::Pill {
            cx.fill_rect(edge(strip, 1.), c.hairline);
        }
        let style = self.colors(&theme, state);
        let radius = style.radius as f32;
        cx.with_clip(self.viewport, |cx| {
            for (i, (&shown, &rect)) in self.header_rects.iter().zip(&self.full_rects).enumerate() {
                if shown.width() < 16. || shown.height() < 16. {
                    continue;
                }
                let active = i == self.cached_selected;
                let hovered = self.hovered_tab == Some(i) && self.enabled[i];
                let pill = chrome::rounded(rect, radius);
                if hovered && !active {
                    cx.fill_rounded_rect(pill, style.hover);
                }
                if active && self.enabled[i] {
                    match self.style {
                        // Drawn once, after the headers: it slides between them.
                        TabStyle::Underline => {
                            if style.selected_fill != Color::TRANSPARENT {
                                cx.fill_rounded_rect(pill, style.selected_fill);
                            }
                        }
                        TabStyle::Pill => cx.fill_rounded_rect(pill, style.selected_fill),
                        TabStyle::Card => {
                            // A card open towards the page it belongs to.
                            let mut card = rect;
                            match self.placement {
                                TabPlacement::Top => card.y1 = strip.y1,
                                TabPlacement::Bottom => card.y0 = strip.y0,
                                TabPlacement::Left => card.x1 = strip.x1,
                                TabPlacement::Right => card.x0 = strip.x0,
                            }
                            let shape = chrome::rounded(card, radius);
                            cx.fill_rounded_rect(shape, style.selected_fill);
                            cx.stroke_rounded_rect(shape, c.hairline, 1.);
                            let mut join = edge(card, f64::from(radius).max(1.5));
                            if self.vertical() {
                                join = join.inset(Insets::new(0., -1., 0., -1.));
                            } else {
                                join = join.inset(Insets::new(-1., 0., -1., 0.));
                            }
                            cx.fill_rect(join, style.selected_fill);
                        }
                    }
                }
                if active && state.contains(NodeFlags::FOCUS_VISIBLE) {
                    chrome::focus_ring(cx, rect.inset(-1.0), radius);
                }
                // A squeezed header must not ink over its neighbours.
                cx.with_clip(rect, |cx| self.paint_header(cx, i, rect, &style));
            }
            let chosen = self.cached_selected;
            if self.style == TabStyle::Underline
                && let Some(&rect) = self.full_rects.get(chosen)
                && self.enabled[chosen]
            {
                let mut marker = edge(strip, theme.tabs.indicator.into());
                let origin = if self.vertical() { strip.y0 } else { strip.x0 };
                let (near, far) = if self.vertical() {
                    (rect.y0 + look.space, rect.y1 - look.space)
                } else {
                    let near = rect.x0 + look.pad;
                    (near, (rect.x1 - look.pad).max(near))
                };
                let [near, far] = [(0, near), (1, far)].map(|(end, at)| {
                    let slide = theme.motion.slide;
                    origin + self.marker[end].toward(cx, chosen as u32, at - origin, slide)
                });
                if self.vertical() {
                    (marker.y0, marker.y1) = (near, far);
                } else {
                    (marker.x0, marker.x1) = (near, far);
                }
                cx.fill_rect(marker, style.indicator);
            }
        });
        if let Some(reorder) = &self.reorder {
            cx.with_clip(self.viewport, |cx| reorder.paint(self, cx, state));
        }
        if let Some(more) = self.more {
            if self.hovered_more {
                cx.fill_rounded_rect(chrome::rounded(more, radius), style.hover);
            }
            crate::icons::draw_chevron_down(cx, more.center(), c.muted);
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if let Some(mut reorder) = self.reorder.take() {
            let used = reorder.event(self, cx, event, state);
            self.reorder = Some(reorder);
            if let Some(propagation) = used {
                return propagation;
            }
        }
        match *event {
            Event::PointerWheel { pos, delta_y, .. }
                if self.strip.contains(pos)
                    && delta_y != 0.
                    && event.scroll_delta(1.0).is_some() =>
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
                let next = self.header_at(pos);
                let more = self.more.is_some_and(|r| r.contains(pos));
                let close = self.closable
                    && next.is_some_and(|i| self.close_rect(self.full_rects[i]).contains(pos));
                if next != self.hovered_tab
                    || more != self.hovered_more
                    || close != self.hovered_close
                {
                    self.hovered_tab = next;
                    self.hovered_more = more;
                    self.hovered_close = close;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            // A middle click closes. The press does nothing else: it does not select,
            // and the tree gives no focus and starts no drag for this button.
            Event::PointerDown {
                pos,
                button: MouseButton::Middle,
                ..
            } => {
                self.middle_pressed = self
                    .header_at(pos)
                    .filter(|&i| self.closable && self.on_close.is_some() && self.enabled[i])
                    .map(|i| self.items[i].key.clone());
                if self.middle_pressed.is_some() {
                    Propagation::Stop
                } else {
                    Propagation::Continue
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Middle,
                ..
            } => {
                let Some(key) = self.middle_pressed.take() else {
                    return Propagation::Continue;
                };
                // Only where it went down, if that is still the same tab.
                if let Some(i) = self.header_at(pos).filter(|&i| self.items[i].key == key) {
                    self.close(cx, i);
                }
                Propagation::Stop
            }
            Event::PointerLeave => {
                // The release may never come here.
                self.middle_pressed = None;
                self.hovered_tab = None;
                self.hovered_more = false;
                self.hovered_close = false;
                cx.request_paint();
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.more.is_some_and(|r| r.contains(pos)) {
                    self.open_hidden(cx);
                    return Propagation::Stop;
                }
                if let Some(idx) = self.header_at(pos) {
                    if !self.enabled[idx] {
                        return Propagation::Stop;
                    }
                    if self.closable
                        && self.close_rect(self.full_rects[idx]).contains(pos)
                        && self.close(cx, idx)
                    {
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
                if key == Key::Delete && self.close(cx, self.cached_selected) {
                    return Propagation::Stop;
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
        let more = self.more.map(|rect| {
            let mut node = Node::new(Role::Button);
            node.set_label(self.more_name.clone());
            node.add_action(Action::Click);
            sagui_core::tree::SemanticChild::new(MORE_KEY.to_string(), rect, node)
        });
        self.headers
            .iter()
            .zip(&self.header_rects)
            .enumerate()
            .map(|(i, (title, &rect))| {
                let mut node = Node::new(Role::Tab);
                node.set_label(title.clone());
                if !self.badges[i].is_empty() {
                    node.set_description(self.badges[i].clone());
                }
                node.set_selected(i == self.cached_selected);
                if self.enabled[i] {
                    node.add_action(Action::Click);
                    if self.closable && self.on_close.is_some() {
                        use crate::reorder::actions::{CLOSE, offer};
                        offer(&mut node, CLOSE, &self.close_name);
                    }
                    if let Some(reorder) = &self.reorder {
                        reorder.offer(&mut node, self.vertical());
                    }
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
            .chain(more)
            .collect()
    }
    #[cfg(feature = "a11y")]
    fn on_child_custom_action(&mut self, cx: &mut Cx<'_>, key: &str, id: i32) {
        use crate::reorder::actions;
        let Some(i) = self.items.iter().position(|item| item.key == key) else {
            return;
        };
        if !self.enabled[i] {
            return;
        }
        if id == actions::CLOSE {
            self.close(cx, i);
        } else if let Some(mut reorder) = self.reorder.take() {
            reorder.act(self, cx, i, id);
            self.reorder = Some(reorder);
        }
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        if action == sagui_core::accesskit::Action::Click && key == MORE_KEY {
            self.open_hidden(cx);
        } else if action == sagui_core::accesskit::Action::Click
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

/// What `on_reorder` and `linked` add to the strip.
trait Reordering {
    fn install(&self, tree: &mut UiTree);
    fn localize(&mut self, localization: &Localization);
    /// `Some` when the event was for reordering and goes no further.
    fn event(
        &mut self,
        tabs: &TabControlWidget,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation>;
    fn paint(&self, tabs: &TabControlWidget, cx: &mut PaintCx<'_>, state: NodeFlags);
    /// The source was read again: note whether a reported move is in it. The place
    /// of a tab that came from another strip, for it to be selected.
    fn refreshed(&mut self, items: &[TabItem]) -> Option<usize>;
    /// After the pages follow the tabs: what is said to screen readers, and where
    /// focus goes.
    fn settle(&mut self, tree: &mut UiTree, id: NodeId, tabs: usize);
    /// Told where the control is. How far a drag has scrolled an overflowing strip.
    fn arranged(&mut self, bounds: Rect) -> Option<f64>;
    /// Whether the strip needs room while it has no tabs.
    fn keeps_room(&self) -> bool {
        false
    }
    /// The moves of the keys, as custom actions.
    #[cfg(feature = "a11y")]
    fn offer(&self, node: &mut sagui_core::accesskit::Node, vertical: bool);
    #[cfg(feature = "a11y")]
    fn act(&mut self, tabs: &TabControlWidget, cx: &mut Cx<'_>, from: usize, action: i32);
}

/// A move handed to the application and not yet seen in the tabs.
struct Awaiting {
    moved: String,
    target: String,
    edge: DropEdge,
    name: String,
}

/// A header being dragged. `owner` keeps one strip from taking another's.
struct HeaderDrag {
    owner: std::rc::Rc<()>,
    key: String,
}

/// Tells the application: the moved tab's key, the target's and the side.
type Report = Box<dyn FnMut(&str, &str, DropEdge)>;

struct TabReorder {
    owner: std::rc::Rc<()>,
    words: MoveWords,
    /// Where the dragged header would land.
    mark: Option<(usize, DropEdge)>,
    /// What `on_reorder` is told; a linked strip may have none.
    report: Option<Report>,
    awaiting: Option<Awaiting>,
    say: Option<String>,
    /// One of these headers is being dragged.
    dragging: bool,
    shift: Option<f64>,
}

impl TabReorder {
    fn new(report: Option<Report>) -> Self {
        Self {
            owner: Default::default(),
            words: MoveWords::default(),
            mark: None,
            awaiting: None,
            say: None,
            dragging: false,
            shift: None,
            report,
        }
    }

    /// Where the dragged tab is and where a drop at `drag` would put it. `None` for
    /// someone else's drag, or outside the strip.
    fn aim(&self, tabs: &TabControlWidget, drag: &DragEvent) -> Option<(usize, usize, DropEdge)> {
        let dragged = drag.data.get::<HeaderDrag>()?;
        if !std::rc::Rc::ptr_eq(&dragged.owner, &self.owner) || !tabs.strip.contains(drag.pos) {
            return None;
        }
        let from = tabs.items.iter().position(|item| item.key == dragged.key)?;
        let (target, edge) = Self::aim_at(tabs, drag.pos)?;
        Some((from, target, edge))
    }

    /// The header a drop at `pos` goes next to, and the side. `None` with no tabs.
    fn aim_at(tabs: &TabControlWidget, pos: Point) -> Option<(usize, DropEdge)> {
        let vertical = tabs.vertical();
        let under = tabs
            .full_rects
            .iter()
            .position(|r| if vertical { pos.y < r.y1 } else { pos.x < r.x1 });
        let (target, edge) = match under {
            Some(i) if vertical => (i, drop_edge(pos.y, tabs.full_rects[i], false)),
            Some(i) if pos.x < tabs.full_rects[i].center().x => (i, DropEdge::Before),
            Some(i) => (i, DropEdge::After),
            None => (tabs.full_rects.len().checked_sub(1)?, DropEdge::After),
        };
        Some((target, edge))
    }

    /// Scrolls an overflowing strip under a drag held near one of its ends.
    fn scroll(&mut self, tabs: &TabControlWidget, event: &Event) -> bool {
        let Event::DragScroll { pos, .. } = *event else {
            return false;
        };
        let (Some(first), Some(last)) = (tabs.full_rects.first(), tabs.full_rects.last()) else {
            return false;
        };
        if !self.dragging || tabs.more.is_none() || !tabs.strip.contains(pos) {
            return false;
        }
        let space = tabs.look.space;
        let view = tabs.viewport;
        let (offset, max) = if tabs.vertical() {
            let at = tabs.strip.y0 + space - first.y0;
            let max = last.y1 + at + space - view.y1;
            (Point::new(0.0, at), Point::new(0.0, max.max(0.0)))
        } else {
            let at = tabs.strip.x0 + space - first.x0;
            let max = last.x1 + at + space - view.x1;
            (Point::new(at, 0.0), Point::new(max.max(0.0), 0.0))
        };
        let Some(next) = event.drag_scroll(view, offset, max) else {
            return false;
        };
        self.shift = Some(if tabs.vertical() { next.y } else { next.x });
        true
    }

    /// Reports the move, unless it would change nothing.
    fn move_tab(
        &mut self,
        tabs: &TabControlWidget,
        cx: &mut Cx<'_>,
        (from, target, edge): (usize, usize, DropEdge),
    ) {
        let count = tabs.items.len();
        if self.report.is_none() || order(count, &[from], target, edge).is_none() {
            return;
        }
        let (moved, target) = (&tabs.items[from].key, &tabs.items[target].key);
        self.awaiting = Some(Awaiting {
            moved: moved.clone(),
            target: target.clone(),
            edge,
            name: tabs.headers[from].clone(),
        });
        if let Some(report) = &mut self.report {
            report(moved, target, edge);
        }
        cx.request_layout();
    }

    /// The header at `pos` that can be dragged: not by its close button.
    fn draggable_at(tabs: &TabControlWidget, pos: Point) -> Option<usize> {
        let i = tabs.header_at(pos).filter(|&i| tabs.enabled[i])?;
        let closes = tabs.closable && tabs.close_rect(tabs.full_rects[i]).contains(pos);
        (!closes).then_some(i)
    }

    /// Starts a drag of the header at `pos`.
    fn pick_up(&self, tabs: &TabControlWidget, cx: &mut Cx<'_>, pos: Point) -> bool {
        let Some(i) = Self::draggable_at(tabs, pos) else {
            return false;
        };
        let dragged = HeaderDrag {
            owner: self.owner.clone(),
            key: tabs.items[i].key.clone(),
        };
        cx.start_drag(
            DragSource::new(dragged)
                .label(tabs.headers[i].clone())
                .effects(DragDropEffects::MOVE),
        );
        true
    }
}

impl Reordering for TabReorder {
    fn install(&self, tree: &mut UiTree) {
        tree.use_drag_and_drop();
    }

    #[cfg(feature = "a11y")]
    fn offer(&self, node: &mut sagui_core::accesskit::Node, vertical: bool) {
        if self.report.is_some() {
            self.words.offer_tab(node, vertical);
        }
    }

    #[cfg(feature = "a11y")]
    fn act(&mut self, tabs: &TabControlWidget, cx: &mut Cx<'_>, from: usize, action: i32) {
        use crate::reorder::actions::{DOWN, RIGHT};
        let forward = matches!(action, RIGHT | DOWN);
        if let Some((target, edge)) = step(tabs.items.len(), &[from], forward) {
            self.move_tab(tabs, cx, (from, target, edge));
        }
    }

    fn localize(&mut self, localization: &Localization) {
        self.words.localize(localization);
    }

    fn event(
        &mut self,
        tabs: &TabControlWidget,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation> {
        match event {
            // The press goes on to select the tab.
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pick_up(tabs, cx, *pos);
                None
            }
            Event::LongPress { pos } => self.pick_up(tabs, cx, *pos).then_some(Propagation::Stop),
            Event::DragOver(drag) => {
                let aim = self.aim(tabs, drag);
                let mark = aim.and_then(|(from, target, edge)| {
                    order(tabs.items.len(), &[from], target, edge).map(|_| (target, edge))
                });
                if mark != self.mark {
                    self.mark = mark;
                    cx.request_paint();
                }
                aim?;
                cx.allow_drop(drag.effect);
                Some(Propagation::Stop)
            }
            Event::Drop(drag) => {
                self.mark = None;
                cx.request_paint();
                let aim = self.aim(tabs, drag)?;
                self.move_tab(tabs, cx, aim);
                Some(Propagation::Stop)
            }
            Event::DragStart => {
                self.dragging = true;
                None
            }
            Event::DragLeave => {
                self.mark = None;
                cx.request_paint();
                None
            }
            Event::DragEnd { .. } => {
                self.dragging = false;
                self.mark = None;
                self.shift = None;
                cx.request_layout();
                None
            }
            Event::DragScroll { .. } => self.scroll(tabs, event).then(|| {
                cx.request_layout();
                Propagation::Stop
            }),
            Event::KeyDown {
                key: key @ (Key::PageUp | Key::PageDown),
                modifiers,
            } if state.contains(NodeFlags::FOCUSED)
                && self.report.is_some()
                && modifiers.contains(Modifiers::CTRL | Modifiers::SHIFT) =>
            {
                let from = tabs.cached_selected;
                let forward = *key == Key::PageDown;
                if let Some((target, edge)) = step(tabs.items.len(), &[from], forward) {
                    self.move_tab(tabs, cx, (from, target, edge));
                }
                Some(Propagation::Stop)
            }
            _ => None,
        }
    }

    fn refreshed(&mut self, items: &[TabItem]) -> Option<usize> {
        let wait = self.awaiting.take()?;
        let at = |key: &str| items.iter().position(|item| item.key == key);
        if let Some(first) = landed(&[at(&wait.moved)], at(&wait.target), wait.edge) {
            self.say = Some(self.words.moved(&wait.name, 1, first + 1, items.len()));
        }
        None
    }

    fn settle(&mut self, tree: &mut UiTree, _: NodeId, _: usize) {
        if let Some(text) = self.say.take() {
            tree.announce(text);
        }
    }

    fn arranged(&mut self, _: Rect) -> Option<f64> {
        self.shift
    }

    fn paint(&self, tabs: &TabControlWidget, cx: &mut PaintCx<'_>, _: NodeFlags) {
        let Some((target, edge)) = self.mark else {
            return;
        };
        let Some(&rect) = tabs.full_rects.get(target) else {
            return;
        };
        // In the space between two headers.
        let half = tabs.look.space * 0.5;
        if tabs.vertical() {
            let row = rect.inflate(0.0, half);
            paint_drop_mark(cx, row, edge);
            return;
        }
        let theme = cx.theme();
        let (color, width) = (theme.colors.accent, f64::from(theme.button.focus_width));
        let x = if edge == DropEdge::Before {
            rect.x0 - half
        } else {
            rect.x1 + half
        };
        cx.fill_rect(
            Rect::new(x - width * 0.5, rect.y0, x + width * 0.5, rect.y1),
            color,
        );
    }
}
