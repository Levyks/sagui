use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::RcFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{
    self, Bind, Binding, IntoReactive, Memo, ReactiveProp, ReadSignal, RwSignal,
};
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::Theme;
use sagui_core::timer::{Debounced, debounce};
use sagui_core::tree::{Cx, NodeFlags, PopupHandle, Side, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// Cloneable boolean input used by menu entries. Dynamic closures are shared with cloned
/// submenu popups, so an already-open menu continues observing the original source.
#[derive(Clone)]
pub enum BoolSource {
    Static(bool),
    Dynamic(RcFn<dyn Fn() -> bool + 'static>),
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
        BoolSource::Dynamic(RcFn::new(Rc::new(move || self.get())))
    }
}

impl IntoBoolSource for ReadSignal<bool> {
    fn into_bool_source(self) -> BoolSource {
        BoolSource::Dynamic(RcFn::new(Rc::new(move || self.get())))
    }
}

impl IntoBoolSource for Memo<bool> {
    fn into_bool_source(self) -> BoolSource {
        BoolSource::Dynamic(RcFn::new(Rc::new(move || self.get())))
    }
}

impl<F: Fn() -> bool + 'static> IntoBoolSource for F {
    fn into_bool_source(self) -> BoolSource {
        BoolSource::Dynamic(RcFn::new(Rc::new(self)))
    }
}

/// The picture beside a menu item, tab or navigation entry: a vector [`Icon`], or
/// a short text such as an emoji or a letter.
#[derive(Clone)]
#[non_exhaustive]
pub enum ItemIcon {
    /// A vector icon, drawn in the colour of the text.
    Vector(Icon),
    /// A short text, such as an emoji or a letter.
    Text(TextSource),
}

/// What `icon(..)` accepts on menu items, tabs and navigation entries.
pub trait IntoItemIcon {
    /// Turns the value into the icon of an item.
    fn into_item_icon(self) -> ItemIcon;
}

impl IntoItemIcon for ItemIcon {
    fn into_item_icon(self) -> ItemIcon {
        self
    }
}

impl IntoItemIcon for Icon {
    fn into_item_icon(self) -> ItemIcon {
        ItemIcon::Vector(self)
    }
}

impl<T: IntoTextSource> IntoItemIcon for T {
    fn into_item_icon(self) -> ItemIcon {
        ItemIcon::Text(self.into_text_source())
    }
}

impl ItemIcon {
    /// Draws the icon centred in the square `rect`.
    pub(crate) fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect, color: Color) {
        match self {
            Self::Vector(icon) => cx.draw_icon(*icon, rect, color),
            Self::Text(text) => {
                let style = cx.theme().typography.body;
                let text = text.eval();
                // No measurer while painting: a letter is about half a size wide.
                let half = f64::from(style.size) * 0.3 * text.chars().count() as f64;
                chrome::text(
                    cx,
                    text,
                    rect.center().x - half,
                    rect.center().y,
                    style,
                    color,
                );
            }
        }
    }

    fn signature(&self) -> String {
        match self {
            Self::Vector(icon) => format!("{icon:?}"),
            Self::Text(text) => text.eval(),
        }
    }
}

/// The locale's names of the keys that shortcuts write in English.
pub(crate) fn key_names(localization: &Localization) -> Vec<(&'static str, String)> {
    [
        ("Ctrl", Message::KeyCtrl),
        ("Shift", Message::KeyShift),
        ("Del", Message::KeyDelete),
        ("Ins", Message::KeyInsert),
        ("Esc", Message::KeyEscape),
        ("PgUp", Message::KeyPageUp),
        ("PgDn", Message::KeyPageDown),
    ]
    .map(|(name, key)| (name, localization.message(key).to_string()))
    .into()
}

/// `shortcut` with the key names of the locale, such as `Strg+Umschalt+S`.
pub(crate) fn localized_keys(shortcut: &str, names: &[(&'static str, String)]) -> String {
    shortcut
        .split('+')
        .map(|key| {
            let local = names.iter().find(|(name, _)| *name == key);
            local.map_or(key, |(_, local)| local.as_str())
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// A key chord as it is written beside a menu item, for example `Ctrl+Shift+S`.
pub(crate) fn chord_text(chord: sagui_core::command::KeyChord) -> String {
    let mut out = String::new();
    for (flag, name) in [
        (Modifiers::CTRL, "Ctrl+"),
        (Modifiers::ALT, "Alt+"),
        (Modifiers::SHIFT, "Shift+"),
        (Modifiers::META, "Win+"),
    ] {
        if chord.modifiers.contains(flag) {
            out.push_str(name);
        }
    }
    match chord.key {
        Key::Char(c) => out.extend(c.to_uppercase()),
        Key::F(n) => out.push_str(&format!("F{n}")),
        Key::Delete => out.push_str("Del"),
        Key::Escape => out.push_str("Esc"),
        Key::Insert => out.push_str("Ins"),
        Key::PageUp => out.push_str("PgUp"),
        Key::PageDown => out.push_str("PgDn"),
        other => out.push_str(&format!("{other:?}")),
    }
    out
}

/// Recursive menu entry model used by `MenuBar`, `ContextMenu`, `PopupMenu`, and `TrayIcon`.
#[derive(Clone)]
#[non_exhaustive]
pub enum MenuItem {
    #[non_exhaustive]
    Action {
        label: TextSource,
        shortcut: Option<TextSource>,
        /// Drawn before the label, if any.
        icon: Option<ItemIcon>,
        checked: Option<Binding<bool>>,
        enabled: BoolSource,
        /// Drawn in the danger colour: the item destroys something.
        danger: bool,
        on_click: RcFn<dyn Fn(&mut Cx<'_>)>,
    },
    #[non_exhaustive]
    Submenu {
        label: TextSource,
        /// Drawn before the label, if any.
        icon: Option<ItemIcon>,
        enabled: BoolSource,
        items: Vec<MenuItem>,
    },
    Separator,
}

/// The kind of item and its label. A label that is a closure is not run.
impl std::fmt::Debug for MenuItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Action { label, .. } => f
                .debug_struct("Action")
                .field("label", label)
                .finish_non_exhaustive(),
            Self::Submenu { label, items, .. } => f
                .debug_struct("Submenu")
                .field("label", label)
                .field("items", items)
                .finish_non_exhaustive(),
            Self::Separator => f.write_str("Separator"),
        }
    }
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
    if let Some(icon) = action.vector_icon() {
        item = item.icon(icon);
    } else if let Some(text) = action.icon_text() {
        item = item.icon(text);
    }
    if let Some(chord) = action.key() {
        item = item.shortcut(chord_text(chord));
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
            danger: false,
            on_click: RcFn::new(Rc::new(on_click)),
        }
    }

    /// An item with a check mark, which a click turns on and off.
    pub fn checkable(label: impl IntoTextSource, checked: impl Bind<bool>) -> Self {
        let checked = checked.bind();
        let toggled = checked.clone();
        Self::Action {
            label: label.into_text_source(),
            shortcut: None,
            icon: None,
            checked: Some(checked),
            enabled: BoolSource::Static(true),
            danger: false,
            on_click: RcFn::new(Rc::new(move |_| toggled.update(|v| *v = !*v))),
        }
    }

    /// Shows a check mark on an action while `checked` is true. A click runs the
    /// item's own action, which may change it. See also
    /// [`checkable`](Self::checkable). A submenu and a separator have no mark.
    #[inline(never)]
    pub fn checked(mut self, checked: impl Bind<bool>) -> Self {
        if let Self::Action { checked: c, .. } = &mut self {
            *c = Some(checked.bind());
        }
        self
    }

    #[inline(never)]
    pub fn shortcut(mut self, shortcut: impl IntoTextSource) -> Self {
        if let Self::Action { shortcut: s, .. } = &mut self {
            *s = Some(shortcut.into_text_source());
        }
        self
    }

    /// The icon column appears only when some item of the menu has one.
    #[inline(never)]
    pub fn icon(mut self, icon: impl IntoItemIcon) -> Self {
        if let Self::Action { icon: i, .. } | Self::Submenu { icon: i, .. } = &mut self {
            *i = Some(icon.into_item_icon());
        }
        self
    }

    /// Marks an item that destroys something, such as "Delete".
    #[inline(never)]
    pub fn danger(mut self) -> Self {
        if let Self::Action { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }

    #[inline(never)]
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
            icon: None,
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
            danger: false,
            on_click: RcFn::new(Rc::new(|_| {})),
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
                    icon.as_ref().map(ItemIcon::signature).unwrap_or_default(),
                    enabled.eval()
                ));
            }
            MenuItem::Submenu {
                label,
                icon,
                enabled,
                items,
            } => {
                out.push(format!(
                    "s\u{1f}{}\u{1f}{}\u{1f}{}",
                    label.eval(),
                    icon.as_ref().map(ItemIcon::signature).unwrap_or_default(),
                    enabled.eval()
                ));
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
    min_width: Option<f64>,
    depth: usize,
    /// Opened from a menu bar, or a submenu of such a menu.
    in_bar: bool,
    /// The popup holding the first menu of the chain, for a submenu.
    chain: Option<PopupHandle>,
    /// Lets the parent menu see that this submenu is gone.
    alive: Rc<()>,
    entries: Option<Box<Entries>>,
}

/// What the menu of a tab strip says about its tabs beyond a [`MenuItem`].
pub(crate) struct Entries {
    /// The item of the selected tab, if it is in the menu.
    pub current: Option<usize>,
    /// Set where tabs can be closed from the menu.
    pub closing: Option<Closing>,
}

/// Closing what the entries stand for. Only [`Closing::new`] refers to the code which
/// does it, so that menus of applications without closable tabs link none of it.
pub(crate) struct Closing {
    /// By item: what closes the tab, for one that can be closed.
    by_item: Vec<Option<RcFn<dyn Fn()>>>,
    /// What screen readers call closing.
    #[cfg(feature = "a11y")]
    name: String,
    /// Handles what the crosses, Delete and the middle button do.
    event: fn(&mut PopupMenuWidget, &mut Cx<'_>, &Event, Rect) -> Option<Propagation>,
    #[cfg(feature = "a11y")]
    act: fn(&mut PopupMenuWidget, &mut Cx<'_>, usize),
}

impl Closing {
    pub fn new(by_item: Vec<Option<RcFn<dyn Fn()>>>, name: &str) -> Self {
        #[cfg(not(feature = "a11y"))]
        let _ = name;
        Self {
            by_item,
            #[cfg(feature = "a11y")]
            name: name.to_owned(),
            event: PopupMenuWidget::closing_event,
            #[cfg(feature = "a11y")]
            act: |menu, cx, idx| {
                menu.close_entry(cx, idx);
            },
        }
    }
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn popup_menu(items: impl IntoReactive<Vec<MenuItem>>) -> PopupMenu {
    PopupMenu {
        modifiers: Default::default(),
        items: items.into_reactive(),
        localized_labels: Vec::new(),
        min_width: None,
        depth: 1,
        in_bar: false,
        chain: None,
        alive: Rc::default(),
        entries: None,
    }
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub(crate) fn localized_popup_menu(items: Vec<(Option<Message>, MenuItem)>) -> PopupMenu {
    let (localized_labels, items): (Vec<_>, Vec<_>) = items.into_iter().unzip();
    let mut menu = popup_menu(items);
    menu.localized_labels = localized_labels;
    menu
}

impl PopupMenu {
    pub(crate) fn entries(mut self, entries: Entries) -> Self {
        self.entries = Some(Box::new(entries));
        self
    }

    /// The narrowest the menu gets. Default: five control heights.
    #[inline(never)]
    pub fn min_width(mut self, w: f64) -> Self {
        self.min_width = Some(w);
        self
    }

    /// Sets the overlay stack depth (`0` when hosted as the root of its own popup window,
    /// `1` when hosted as the first overlay inside a main window).
    #[inline(never)]
    pub fn overlay_depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }
}

struct PopupMenuWidget {
    source_items: ReactiveProp<Vec<MenuItem>>,
    items: Vec<MenuItem>,
    localized_labels: Vec<Option<Message>>,
    min_width: Option<f64>,
    depth: usize,
    in_bar: bool,
    item_rects: Vec<Rect>,
    /// Sizes taken from the theme at the last measure.
    look: MenuLook,
    /// Measured so that shortcuts can be drawn against the right edge.
    shortcut_widths: sagui_core::map::Map<String, f64>,
    /// The locale's names of the keys that shortcuts write in English.
    key_names: Vec<(&'static str, String)>,
    /// Letters typed for type-ahead, forgotten after a pause.
    typed: Rc<RefCell<String>>,
    forget: Debounced,
    signature: Vec<String>,
    hovered: Option<usize>,
    keyboard_highlight: Option<usize>,
    chain: Option<PopupHandle>,
    entries: Option<Box<Entries>>,
    /// The row the middle button went down on.
    middle_pressed: Option<usize>,
    /// The row whose cross is under the pointer.
    over_cross: Option<usize>,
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
    common_modifiers!(without min_width);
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
            tree.mount(|tree| {
                let typed = Rc::new(RefCell::new(String::new()));
                let forget = debounce(TYPE_AHEAD_PAUSE, {
                    let typed = typed.clone();
                    move || typed.borrow_mut().clear()
                });
                tree.insert_widget(
                    PopupMenuWidget {
                        source_items: self.items,
                        items: initial_items,
                        localized_labels: self.localized_labels,
                        min_width: self.min_width,
                        depth: self.depth,
                        in_bar: self.in_bar,
                        item_rects: Vec::new(),
                        look: MenuLook::default(),
                        shortcut_widths: Default::default(),
                        key_names: Vec::new(),
                        typed,
                        forget,
                        signature: Vec::new(),
                        hovered: None,
                        keyboard_highlight: None,
                        chain: self.chain,
                        entries: self.entries,
                        middle_pressed: None,
                        over_cross: None,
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
            })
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

/// How long after a letter the next one still extends the same word.
const TYPE_AHEAD_PAUSE: Duration = Duration::from_millis(1000);

/// Sizes of one menu, from the theme and from what its items have.
#[derive(Clone, Copy, Default)]
struct MenuLook {
    pad: f64,
    row: f64,
    separator: f64,
    pad_x: f64,
    gap: f64,
    mark: f64,
    checks: bool,
    icons: bool,
    /// Ticks and icons take one column, as no item has both.
    shared: bool,
}

impl MenuLook {
    fn new(theme: &Theme, items: &[MenuItem]) -> Self {
        let pad = f64::from(theme.floating.padding);
        Self {
            pad,
            row: f64::from(theme.floating.row_height),
            separator: pad * 2.0 + 1.0,
            pad_x: f64::from(theme.row.padding_x),
            gap: f64::from(theme.check.gap),
            mark: f64::from(theme.metrics.icon_size),
            checks: items.iter().any(|item| {
                matches!(
                    item,
                    MenuItem::Action {
                        checked: Some(_),
                        ..
                    }
                )
            }),
            icons: items.iter().any(|item| {
                matches!(
                    item,
                    MenuItem::Action { icon: Some(_), .. }
                        | MenuItem::Submenu { icon: Some(_), .. }
                )
            }),
            shared: !items.iter().any(|item| {
                matches!(
                    item,
                    MenuItem::Action {
                        checked: Some(_),
                        icon: Some(_),
                        ..
                    }
                )
            }),
        }
    }

    fn height(&self, item: &MenuItem) -> f64 {
        match item {
            MenuItem::Separator => self.separator,
            MenuItem::Action { .. } | MenuItem::Submenu { .. } => self.row,
        }
    }

    /// Width of the check and icon columns, gaps included.
    fn leading(&self) -> f64 {
        let mut columns = u8::from(self.checks) + u8::from(self.icons);
        if self.shared {
            columns = columns.min(1);
        }
        f64::from(columns) * (self.mark + self.gap)
    }

    fn total_height(&self, items: &[MenuItem]) -> f64 {
        items.iter().map(|item| self.height(item)).sum::<f64>() + self.pad * 2.0
    }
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
    fn shortcut_text(&self, shortcut: &TextSource) -> String {
        localized_keys(&shortcut.eval(), &self.key_names)
    }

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
        let pad = self.look.pad;
        let mut y = bounds.y0 + pad - self.scroll;
        for item in &self.items {
            let h = self.look.height(item);
            self.item_rects.push(Rect::from_origin_size(
                Point::new(bounds.x0 + pad, y),
                Size::new((bounds.width() - pad * 2.0).max(0.0), h),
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
            let above = (bounds.y0 + self.look.pad - r.y0).max(0.0);
            let below = (r.y1 - bounds.y1 + self.look.pad).max(0.0);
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
        menu.in_bar = self.in_bar;
        self.open_submenu = Some(idx);
        self.submenu_alive = Rc::downgrade(&menu.alive);
        self.submenu_popup = Some(
            cx.popup(menu)
                .anchor(row)
                .side(Side::Right)
                .gap(self.look.pad * 0.5)
                .shift(-self.look.pad)
                .open(),
        );
    }

    /// The item whose label starts with what has been typed. Typing one letter
    /// again and again walks through the items that start with it.
    fn type_ahead(&mut self, c: char) -> Option<usize> {
        let mut typed = self.typed.borrow_mut();
        typed.extend(c.to_lowercase());
        self.forget.call();
        let first = typed.chars().next();
        let repeated = typed.chars().all(|x| Some(x) == first);
        let wanted = if repeated {
            typed.chars().take(1).collect()
        } else {
            typed.clone()
        };
        let len = self.items.len();
        // A longer word may stay on the current item; a letter moves past it.
        let from = match self.keyboard_highlight {
            Some(i) if wanted.chars().count() > 1 => i,
            Some(i) => i + 1,
            None => 0,
        };
        (0..len)
            .map(|step| (from + step) % len)
            .find(|&i| match &self.items[i] {
                MenuItem::Action { label, enabled, .. }
                | MenuItem::Submenu { label, enabled, .. } => {
                    enabled.eval() && label.eval().to_lowercase().starts_with(&wanted)
                }
                MenuItem::Separator => false,
            })
    }

    fn activate_item(&mut self, cx: &mut Cx<'_>, idx: usize, bounds: Rect) -> bool {
        match self.items.get(idx) {
            Some(MenuItem::Action {
                enabled, on_click, ..
            }) if enabled.eval() => {
                on_click.clone()(cx);
                self.dismiss(cx);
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

impl PopupMenuWidget {
    /// Closes the whole menu chain, but not a popup it was opened from.
    fn dismiss(&self, cx: &mut Cx<'_>) {
        match self.chain {
            Some(chain) => cx.choose_popup_of(chain),
            None if cx.current_popup().is_some() => cx.choose_popup(),
            None => cx.close_popups(),
        }
    }

    fn closing(&self) -> Option<&Closing> {
        self.entries.as_ref()?.closing.as_ref()
    }

    fn closer(&self, idx: usize) -> Option<&RcFn<dyn Fn()>> {
        self.closing()?.by_item.get(idx)?.as_ref()
    }

    fn is_current(&self, idx: usize) -> bool {
        self.entries
            .as_ref()
            .is_some_and(|e| e.current == Some(idx))
    }

    /// Closes what the entry at `idx` stands for, if it can be, and the menu.
    fn close_entry(&mut self, cx: &mut Cx<'_>, idx: usize) -> bool {
        let Some(close) = self.closer(idx).cloned() else {
            return false;
        };
        close();
        cx.request_layout();
        self.dismiss(cx);
        true
    }

    /// The row whose cross is at `pos`: the end of a row that can be closed.
    fn cross_at(&self, pos: Point, bounds: Rect) -> Option<usize> {
        let idx = self.item_at(pos, bounds)?;
        let width = self.look.mark + self.look.pad_x * 2.0;
        (self.closer(idx).is_some() && pos.x >= self.item_rects[idx].x1 - width).then_some(idx)
    }

    /// What a menu which closes its entries does with `event` before its entries;
    /// `None` leaves it to the menu.
    fn closing_event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
    ) -> Option<Propagation> {
        match *event {
            // The strip below would close its selected tab instead.
            Event::KeyDown {
                key: Key::Delete, ..
            } => {
                if let Some(idx) = self.keyboard_highlight.or(self.hovered) {
                    self.close_entry(cx, idx);
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Middle,
                ..
            } => self.middle_pressed = self.item_at(pos, bounds),
            Event::PointerUp {
                pos,
                button: MouseButton::Middle,
                ..
            } => {
                // Only on the row it went down on.
                if let Some(idx) = self.middle_pressed.take()
                    && self.item_at(pos, bounds) == Some(idx)
                {
                    self.close_entry(cx, idx);
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let idx = self.cross_at(pos, bounds)?;
                self.close_entry(cx, idx);
            }
            Event::PointerMove { pos, .. } => {
                let cross = self.cross_at(pos, bounds);
                if cross != self.over_cross {
                    self.over_cross = cross;
                    cx.request_paint();
                }
                return None;
            }
            _ => return None,
        }
        Some(Propagation::Stop)
    }
}

/// What one row of a menu shows.
struct Row<'a> {
    label: &'a TextSource,
    icon: Option<&'a ItemIcon>,
    shortcut: Option<&'a TextSource>,
    checked: bool,
    enabled: bool,
    danger: bool,
    active: bool,
    submenu: bool,
    /// A cross at the end, and whether the pointer is on it.
    cross: Option<bool>,
}

impl PopupMenuWidget {
    fn paint_row(&self, cx: &mut PaintCx<'_>, rect: Rect, row: Row<'_>) {
        let theme = cx.theme();
        let (c, look) = (theme.colors, self.look);
        if row.active && row.enabled {
            cx.fill_rounded_rect(chrome::rounded(rect, theme.floating.row_radius), c.hover);
        }
        let (ink, quiet) = match () {
            () if !row.enabled => (c.disabled_text, c.disabled_text),
            () if row.danger => (c.danger, c.danger),
            () => (c.text, c.muted),
        };
        let mid = rect.center().y;
        let square = |x: f64| {
            Rect::new(
                x,
                mid - look.mark * 0.5,
                x + look.mark,
                mid + look.mark * 0.5,
            )
        };
        let mut x = rect.x0 + look.pad_x;
        if look.checks {
            if row.checked {
                check_mark(cx, square(x), ink);
            }
            if !(look.shared && look.icons) {
                x += look.mark + look.gap;
            }
        }
        if look.icons {
            if let Some(icon) = row.icon {
                icon.paint(cx, square(x), quiet);
            }
            x += look.mark + look.gap;
        }
        chrome::text(cx, row.label.eval(), x, mid, theme.typography.body, ink);
        let end = rect.x1 - look.pad_x;
        if let Some(pointed) = row.cross {
            let square = square(end - look.mark);
            if pointed {
                cx.fill_rounded_rect(chrome::rounded(square, theme.row.radius), c.pressed);
            }
            crate::icons::draw_close_x(cx, square.center(), look.mark * 0.22, c.muted);
        } else if row.submenu {
            let center = Point::new(end - look.mark * 0.5, mid);
            crate::icons::disclosure(cx, center, false, quiet);
        } else if let Some(shortcut) = row.shortcut {
            let style = theme.typography.caption;
            let text = self.shortcut_text(shortcut);
            let width = self.shortcut_widths.get(&text).copied().unwrap_or(0.0);
            chrome::text(cx, text, end - width, mid, style, quiet);
        }
    }
}

/// A tick inside the square `rect`.
fn check_mark(cx: &mut PaintCx<'_>, rect: Rect, color: Color) {
    let (c, unit) = (rect.center(), rect.width() / 16.0);
    let at = |x: f64, y: f64| Point::new(c.x + x * unit, c.y + y * unit);
    cx.draw_line(at(-4.0, 0.2), at(-1.3, 2.9), color, 1.6 * unit);
    cx.draw_line(at(-1.3, 2.9), at(4.0, -2.7), color, 1.6 * unit);
}

impl Widget for PopupMenuWidget {
    fn touch_info(&self, bounds: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::default().at(
            Point::new(0.0, self.scroll),
            Point::new(0.0, self.content_height - bounds.height()),
        )
    }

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
        self.key_names = key_names(localization);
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
                        shortcut,
                        ..
                    } => {
                        if let Some(shortcut) = shortcut {
                            node.set_keyboard_shortcut(self.shortcut_text(shortcut));
                        }
                        if let Some(value) = checked {
                            node.set_role(Role::MenuItemCheckBox);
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
                if self.is_current(i) {
                    node.set_role(Role::MenuItemRadio);
                    node.set_toggled(Toggled::True);
                }
                if enabled.eval() {
                    node.add_action(Action::Click);
                } else {
                    node.set_disabled();
                }
                if self.closer(i).is_some()
                    && let Some(closing) = self.closing()
                {
                    use crate::reorder::actions::{CLOSE, offer};
                    offer(&mut node, CLOSE, &closing.name);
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
    fn on_child_custom_action(&mut self, cx: &mut Cx<'_>, key: &str, id: i32) {
        if id == crate::reorder::actions::CLOSE
            && let Ok(index) = key.parse::<usize>()
            && let Some(closing) = self.closing()
        {
            (closing.act)(self, cx, index);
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
        let theme = cx.theme();
        let (body, caption) = (theme.typography.body, theme.typography.caption);
        let shortcut_gap = f64::from(theme.metrics.gap_field);
        let minimum = self
            .min_width
            .unwrap_or_else(|| f64::from(theme.metrics.control_height) * 5.0);
        let mut look = MenuLook::new(theme, &self.items);
        // The selected tab is ticked, in a column of its own beside the icons.
        if self.entries.as_ref().is_some_and(|e| e.current.is_some()) {
            look.checks = true;
            look.shared = !look.icons;
        }
        self.look = look;
        let mut w = minimum;
        self.shortcut_widths.clear();
        for (i, item) in self.items.iter().enumerate() {
            let trailing = match item {
                _ if self.closer(i).is_some() => shortcut_gap + look.mark,
                MenuItem::Action {
                    shortcut: Some(shortcut),
                    ..
                } => {
                    let text = self.shortcut_text(shortcut);
                    let width = chrome::measure(cx, &text, caption).width;
                    self.shortcut_widths.insert(text, width);
                    shortcut_gap + width
                }
                MenuItem::Submenu { .. } => shortcut_gap + look.mark,
                _ => 0.0,
            };
            if let MenuItem::Action { label, .. } | MenuItem::Submenu { label, .. } = item {
                let text = chrome::measure(cx, &label.eval(), body).width;
                w = w.max(look.leading() + text + trailing + (look.pad + look.pad_x) * 2.0);
            }
        }
        self.content_height = look.total_height(&self.items);
        constraints.constrain(Size::new(w.ceil(), self.content_height))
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

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(chrome::SHADOW, chrome::SHADOW)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = cx.theme();
        chrome::floating(cx, bounds);
        // Rows scrolled out of view must not draw past the menu.
        cx.with_clip(bounds.inflate(-1.0, -1.0), |cx| {
            for (i, (item, &rect)) in self.items.iter().zip(&self.item_rects).enumerate() {
                let active = self.hovered == Some(i) || self.keyboard_highlight == Some(i);
                match item {
                    MenuItem::Separator => {
                        let y = (rect.y0 + rect.height() * 0.5).floor();
                        cx.fill_rect(
                            Rect::new(rect.x0, y, rect.x1, y + 1.0),
                            theme.colors.hairline,
                        );
                    }
                    MenuItem::Action {
                        label,
                        shortcut,
                        icon,
                        checked,
                        enabled,
                        danger,
                        ..
                    } => self.paint_row(
                        cx,
                        rect,
                        Row {
                            label,
                            icon: icon.as_ref(),
                            shortcut: shortcut.as_ref(),
                            checked: checked.as_ref().is_some_and(Binding::get)
                                || self.is_current(i),
                            enabled: enabled.eval(),
                            danger: *danger,
                            active,
                            submenu: false,
                            cross: self.closer(i).map(|_| self.over_cross == Some(i)),
                        },
                    ),
                    MenuItem::Submenu {
                        label,
                        icon,
                        enabled,
                        ..
                    } => self.paint_row(
                        cx,
                        rect,
                        Row {
                            label,
                            icon: icon.as_ref(),
                            shortcut: None,
                            checked: false,
                            enabled: enabled.eval(),
                            danger: false,
                            active: active || self.open_submenu == Some(i),
                            submenu: true,
                            cross: None,
                        },
                    ),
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
        // After the scrollbar, which lies over the crosses.
        if let Some(closing) = self.closing()
            && let Some(done) = (closing.event)(self, cx, event, bounds)
        {
            return done;
        }
        match *event {
            Event::KeyDown { key, modifiers } => {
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
                    // Right only opens a submenu: it never runs an item.
                    Key::Right => {
                        if let Some(idx) = self.keyboard_highlight.or(self.hovered)
                            && matches!(self.items.get(idx), Some(MenuItem::Submenu { .. }))
                            && self.activate_item(cx, idx, bounds)
                        {
                            cx.request_paint();
                            return Propagation::Stop;
                        }
                        // In a menu bar it is the bar's, to open the next menu.
                        return if self.in_bar {
                            Propagation::Continue
                        } else {
                            Propagation::Stop
                        };
                    }
                    Key::Enter | Key::Space => {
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
                if let Key::Char(c) = key
                    && !modifiers.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::META)
                    && !c.is_control()
                {
                    if let Some(found) = self.type_ahead(c) {
                        self.highlight(cx, Some(found), bounds);
                    }
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                self.middle_pressed = None;
                self.over_cross = None;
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
                                let sub_h = self.look.total_height(&items);
                                let top_y = rect.y0 - self.look.pad;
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

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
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
    /// The menu the keyboard is on.
    active: usize,
    /// The menu last opened.
    shown: Option<PopupHandle>,
    /// The title whose menu is open, and which opening it was: the menu before it
    /// may report that it closed after this one opened.
    open: sagui_core::reactive::RwSignal<Option<(usize, u32)>>,
    openings: u32,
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
                    active: 0,
                    shown: None,
                    open: sagui_core::reactive::signal(None),
                    openings: 0,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl MenuBarWidget {
    fn open(&mut self, cx: &mut Cx<'_>, index: usize) {
        if let Some(menu) = self.shown.take() {
            cx.close_popup_of(menu);
        }
        if let Some(&rect) = self.item_rects.get(index) {
            self.openings = self.openings.wrapping_add(1);
            let this = Some((index, self.openings));
            let open = self.open;
            open.set(this);
            // Depth 0: Left is the bar's, it has no menu to go back to.
            let mut view = popup_menu(self.menus[index].1.clone()).overlay_depth(0);
            view.in_bar = true;
            let menu = cx
                .popup(view)
                .anchor(rect)
                .on_close(move |_| {
                    if open.get_untracked() == this {
                        open.set(None);
                    }
                })
                .open();
            self.shown = Some(menu);
        }
    }
}

impl Widget for MenuBarWidget {
    fn keeps_focus_on_press(&self, _pos: Point, _bounds: Rect) -> bool {
        true
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            // The open title is painted as such, also after its menu closed by itself.
            let open = self.open.get().map_or(0, |(index, _)| index + 1);
            let mut next = vec![open.to_string()];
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
                node.set_has_popup(sagui_core::accesskit::HasPopup::Menu);
                let mut child = sagui_core::tree::SemanticChild::new(i.to_string(), rect, node);
                child.current = i == self.active;
                child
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
        {
            self.open(cx, index);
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
        let theme = cx.theme();
        let (style, pad) = (theme.typography.body, f64::from(theme.row.padding_x));
        let edge = f64::from(theme.floating.padding);
        let height = f64::from(theme.metrics.control_height);
        let mut w = edge * 2.0;
        for (title, _) in &self.menus {
            w += chrome::measure(cx, &title.eval(), style).width + pad * 2.0;
        }
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            w
        };
        Size::new(width, height)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        let theme = cx.theme();
        let (style, pad) = (theme.typography.body, f64::from(theme.row.padding_x));
        let edge = f64::from(theme.floating.padding);
        self.item_rects.clear();
        let mut x = bounds.x0 + edge;
        for (title, _) in &self.menus {
            let width = chrome::measure(cx, &title.eval(), style).width + pad * 2.0;
            self.item_rects.push(Rect::new(
                x,
                bounds.y0 + edge * 0.5,
                x + width,
                bounds.y1 - edge * 0.5,
            ));
            x += width;
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        cx.fill_rect(bounds, theme.colors.surface);
        cx.fill_rect(
            Rect::new(bounds.x0, bounds.y1 - 1.0, bounds.x1, bounds.y1),
            theme.colors.hairline,
        );

        let open = self.open.get_untracked().map(|(index, _)| index);
        for (i, ((title, _), &rect)) in self.menus.iter().zip(&self.item_rects).enumerate() {
            if open.or(self.hovered) == Some(i) {
                cx.fill_rounded_rect(
                    chrome::rounded(rect, theme.floating.row_radius),
                    theme.colors.hover,
                );
            }
            chrome::text(
                cx,
                title.eval(),
                rect.x0 + f64::from(theme.row.padding_x),
                rect.center().y,
                theme.typography.body,
                theme.colors.text,
            );
            if i == self.active && state.contains(NodeFlags::FOCUS_VISIBLE) {
                chrome::focus_ring(cx, rect, theme.floating.row_radius);
            }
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
            // Also without the focus, while a menu opened by the pointer is up.
            Event::KeyDown { key, .. } => {
                let count = self.menus.len();
                if count == 0 {
                    return Propagation::Continue;
                }
                // With a menu open, moving along the bar opens the next one.
                let open = self.open.get_untracked().is_some();
                match key {
                    Key::Left | Key::Right => {
                        let step = if key == Key::Left { count - 1 } else { 1 };
                        self.active = (self.active + step) % count;
                        if open {
                            self.open(cx, self.active);
                        }
                    }
                    Key::Home => self.active = 0,
                    Key::End => self.active = count - 1,
                    Key::Enter | Key::Space | Key::Down => self.open(cx, self.active),
                    _ => return Propagation::Continue,
                }
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } => {
                let next = self.item_rects.iter().position(|r| r.contains(pos));
                if next != self.hovered {
                    self.hovered = next;
                    cx.request_paint();
                    // With a menu open, pointing at another title opens that one.
                    if let (Some(next), Some((open, _))) = (next, self.open.get_untracked())
                        && next != open
                    {
                        self.active = next;
                        self.open(cx, next);
                    }
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                if self.hovered.take().is_some() {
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
                    self.active = idx;
                    self.open(cx, idx);
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            _ => Propagation::Continue,
        }
    }
}

/// Wrapper view that opens a `PopupMenu` when right-clicked.
pub struct ContextMenu {
    modifiers: sagui_core::tree::Modifiers,
    child: sagui_core::tree::AnyView,
    items: Vec<MenuItem>,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn context_menu<C: View>(child: C, items: Vec<MenuItem>) -> ContextMenu {
    ContextMenu {
        modifiers: Default::default(),
        child: child.into_child(),
        items,
    }
}

struct ContextMenuWidget {
    items: Vec<MenuItem>,
}

impl ContextMenu {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for ContextMenu {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let child_id = self.child.build(tree);
            tree.insert_widget(ContextMenuWidget { items: self.items }, smallvec![child_id])
        };
        self.modifiers.apply(tree, id)
    }
}

impl Widget for ContextMenuWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        cx.measure_wrapped(children, constraints)
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}

    #[cfg(feature = "a11y")]
    fn decorates_content(&self) -> bool {
        true
    }

    #[cfg(feature = "a11y")]
    fn decorate_content(&self, node: &mut sagui_core::accesskit::Node, _first: bool) {
        node.add_action(sagui_core::accesskit::Action::ShowContextMenu);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                cx.open_popup(pos, popup_menu(self.items.clone()));
                Propagation::Stop
            }
            // From whatever has the focus inside: the menu key, or Shift+F10.
            Event::KeyDown { key, modifiers }
                if key == Key::ContextMenu
                    || key == Key::F(10) && modifiers.contains(Modifiers::SHIFT) =>
            {
                cx.popup(popup_menu(self.items.clone()))
                    .anchor(bounds)
                    .open();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
