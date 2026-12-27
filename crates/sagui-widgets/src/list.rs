//! `list`: keyed, virtualized rows over the shared data engine.
//!
//! `List<T, K>` is a thin builder. Everything that draws and reacts to input is
//! [`ListPane`], which sees the items only through [`ListModel`], so dropdowns
//! can show the same pane.

use crate::engine::Grouping;
use crate::list_fold;
use crate::list_reorder::{self, PaneReorder};
use crate::{
    CheckState,
    click_open::ClickOpen,
    engine::{
        Engine, IntoSource, Keyed, Matcher, Move, Predicate, Row, Rules, SelectedKeys, Selection,
        Selector, Status, TypeAhead, step,
    },
    menu::{MenuItem, popup_menu},
    rich_text::{TextTrimming, trim_line},
    scroll::{RowKey, ScrollHandle},
    status::{Retry, StatusArea, StatusViews},
    virtual_rows::{Built, RowViews, VirtualRows},
};
use rustc_hash::FxHashSet;
use sagui_core::{
    color::Color,
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, RoundedRect, Size},
    id::{NodeId, SignalId},
    localization::Localization,
    reactive::{self, Bind, Binding, Effect, IntoReactive, ReactiveProp, RwSignal, signal},
    render::PaintCx,
    style::{FontSpec, Theme},
    tree::{
        AnyView, ChildClip, CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget,
    },
};
use std::{cell::Cell, hash::Hash, ops::Range, rc::Rc};

type Label<T> = Rc<dyn Fn(&T) -> String>;
/// Builds a row's own view. The key is for state that follows it.
pub(crate) type ItemView<T, K> = Rc<dyn Fn(Row<T>, &K) -> AnyView>;
type Menu<T> = Rc<dyn Fn(&T) -> Vec<MenuItem>>;
/// The second line of a row.
pub(crate) type Description<T> = Rc<dyn Fn(&T) -> Option<String>>;
/// Finds search text in a label.
pub(crate) type Mark = fn(&str, &str) -> Option<Range<usize>>;
type Height<T> = Rc<dyn Fn(&T) -> f64>;
type Activate<K> = Rc<dyn Fn(&K)>;
/// Also gets the search text, if the list has one.
type MakeFold<K> = fn(Keyed<K>, Option<RwSignal<String>>) -> Box<dyn PaneFold>;
/// How `.filter_text(..)` finds text in a label, and the rest of it. Two
/// functions, as only the first reads an item.
type MakeMatcher<T> = fn(Option<Label<T>>) -> Matcher<T>;
type Search<K> = fn(&mut ListData<K>, ReactiveProp<String>);
/// Shows the menu of a row. Only `.row_menu(..)` links it.
type OpenMenu = fn(&mut Cx<'_>, Vec<MenuItem>, Point);

/// Identity of a key for the parts of the list that are not generic over it.
pub(crate) fn key_id(key: &impl Hash) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// What [`ListModel::sync`] found.
#[derive(Default)]
pub(crate) struct Synced {
    /// The rows, their content or the loading state changed.
    pub data: bool,
    pub removed: sagui_core::map::Set<u64>,
    /// The search text changed.
    pub requery: bool,
}

/// The items of a [`ListPane`], by their position on screen.
pub(crate) trait ListModel: RowViews {
    /// Picks up changes. Runs tracked: whatever it reads wakes the pane.
    fn sync(&mut self) -> Synced;
    fn len(&self) -> usize;
    /// Rows the query matches, when that is more than what is loaded.
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    fn total(&self) -> usize {
        self.len()
    }
    fn status(&self) -> Status;
    fn groups(&self) -> Vec<(usize, Rc<str>)>;
    /// `None` while the row is not loaded.
    fn label(&self, row: usize) -> Option<String>;
    fn enabled(&self, row: usize) -> bool;
    fn selected(&self, row: usize) -> bool;
    fn multiple(&self) -> bool;
    /// The row the keyboard is on.
    fn cursor(&self) -> Option<usize>;
    fn set_cursor(&mut self, row: usize);
    /// A click or key on a row, with Ctrl (`toggle`) and Shift (`range`).
    fn choose(&mut self, row: usize, toggle: bool, range: bool);
    fn select_all(&mut self) {}
    /// Enter or a double click.
    fn activate(&mut self, _row: usize) {}
    /// Whether activating this row of a dropdown leaves it open.
    fn stays_open(&self, _row: usize) -> bool {
        false
    }
    /// Opens the row's menu at `at`. Returns false without one.
    fn menu(&mut self, _cx: &mut Cx<'_>, _row: usize, _at: Point) -> bool {
        false
    }
    /// Rows have a view of their own instead of a line of text.
    fn has_views(&self) -> bool;
    /// The height the application asked for, if it did.
    fn height(&self, _row: usize) -> Option<f64> {
        None
    }
    fn has_heights(&self) -> bool {
        false
    }
    /// The rows in and near sight: ask for what is missing.
    fn near(&mut self, _rows: Range<usize>) {}
    fn retry(&self) -> Retry;
    /// Collapsible groups, handed to the pane once.
    /// What `.activate_on_click()` installs.
    fn take_open(&mut self) -> Option<Box<dyn PaneOpen>> {
        None
    }
    fn take_fold(&mut self) -> Option<Box<dyn PaneFold>> {
        None
    }
    /// What moves rows, handed to the pane once.
    fn take_reorder(&mut self) -> Option<Box<dyn PaneReorder>> {
        None
    }
    /// Whether some rows have a second line.
    fn has_descriptions(&self) -> bool {
        false
    }
    /// The second, muted line of a text row.
    fn description(&self, _row: usize) -> Option<String> {
        None
    }
    /// The part of a row's text that the search matched.
    fn mark(&self, _text: &str) -> Option<Range<usize>> {
        None
    }
    /// Whether this row is a line of text the pane paints.
    fn is_text(&self, _row: usize) -> bool {
        !self.has_views()
    }
    /// Whether rows leave room for a check box.
    fn checks(&self) -> bool {
        false
    }
    /// The check box of a row, if it has one.
    fn check(&self, _row: usize) -> Option<CheckState> {
        None
    }
    /// Room before the text of every row, for what [`adorn`](Self::adorn) paints.
    fn lead(&self, _theme: &Theme) -> f64 {
        0.
    }
    /// Room after the text of a row, likewise.
    fn trail(&self, _cx: &TreeLayoutCx<'_>, _row: usize) -> f64 {
        0.
    }
    /// Paints what a text row has besides its text.
    fn adorn(&self, _cx: &mut PaintCx<'_>, _row: usize, _rect: Rect, _enabled: bool) {}
    /// The keyboard shortcut of a row.
    #[cfg(feature = "a11y")]
    fn keys(&self, _row: usize) -> Option<String> {
        None
    }
    /// What assistive technology says of a row besides its label.
    #[cfg(feature = "a11y")]
    fn detail(&self, _row: usize) -> Option<String> {
        None
    }
    /// The row a dropdown highlights first, when it is not the first one.
    fn home(&self) -> Option<usize> {
        None
    }
}

/// A pane inside a dropdown: the keyboard stays with the opener, whose popup
/// hands it the arrows, and the highlight is not the selection.
pub(crate) struct Picker {
    /// Rows shown before it scrolls.
    pub max_rows: usize,
    /// Set while there is search text, when Home and End belong to its caret.
    pub editing: Rc<Cell<bool>>,
    /// Space chooses, as no text field wants it.
    pub space: bool,
    /// Highlight a row for Enter to take without being asked.
    pub highlight_first: bool,
    /// Characters typed on the opener, to jump to an item: a counter and the
    /// character. Zero means none yet.
    pub typed: Option<RwSignal<(u32, char)>>,
}

impl Picker {
    pub fn new(max_rows: usize) -> Self {
        Self {
            max_rows,
            editing: Rc::default(),
            space: false,
            highlight_first: true,
            typed: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct PaneStyle {
    pub picker: Option<Picker>,
    /// Hairlines between rows.
    pub separators: bool,
    /// A dropdown that is part of a larger surface and draws none of its own.
    pub bare: bool,
    /// As tall as its rows, up to this many.
    pub max_rows: Option<usize>,
    /// No border, background or corners.
    pub frameless: bool,
    /// Stays at the end while rows arrive.
    pub follow_end: bool,
}

#[derive(Clone)]
struct Fitted {
    full: String,
    width: f64,
    shown: String,
    /// The matched part of `shown`, where it starts and how wide it is.
    mark: Option<(Range<usize>, f64, f64)>,
    description: Option<String>,
}

/// What a row looks like, apart from a view of its own.
/// What one row shows. Borrowed, so that painting a row copies nothing.
struct Look<'a> {
    rect: Rect,
    selected: bool,
    highlighted: bool,
    enabled: bool,
    check: Option<CheckState>,
    ring: bool,
    separator: bool,
    /// `None` for a row with its own view, `Some(None)` for one still to come.
    text: Option<Option<(&'a str, Option<&'a Fitted>)>>,
}

/// A row that has left the list and is still painted. Only collapsible groups
/// make one.
pub(crate) struct Ghost {
    pub(crate) id: u64,
    pub(crate) rect: Rect,
    selected: bool,
    enabled: bool,
    check: Option<CheckState>,
    separator: bool,
    text: Option<Option<(String, Option<Fitted>)>>,
}

/// Collapsible groups, installed by `.collapsible_groups()`. A pane without
/// them only finds that there is none. See [`crate::list_fold`].
pub(crate) trait PaneFold {
    /// Runs before the pane's own handling. `Some` takes the event.
    fn event(
        &mut self,
        pane: &mut ListPane,
        cx: &mut Cx<'_>,
        event: &Event,
        state: NodeFlags,
    ) -> Option<Propagation>;
    /// The rows changed. Returns whether a heading was toggled, which keeps the
    /// view where it is rather than at an item.
    fn changed(&mut self) -> bool;
    /// The rows were laid out. Adds the views that are still painted.
    fn arranged(&mut self, pane: &mut ListPane, ids: &mut Vec<NodeId>);
    /// Whether a heading has the keyboard rather than a row.
    fn holds_cursor(&self, pane: &ListPane) -> bool;
    /// Paints the rows while a group slides. False when none does.
    fn paint_rows(
        &self,
        pane: &ListPane,
        cx: &mut PaintCx<'_>,
        state: NodeFlags,
        ring: bool,
        cursor: Option<usize>,
    ) -> bool;
    fn paint_headings(
        &self,
        pane: &ListPane,
        cx: &mut PaintCx<'_>,
        state: NodeFlags,
        surface: Color,
    );
    fn child_clip(&self, pane: &ListPane, child: usize, clip: Rect) -> Rect;
    fn child_offset(&self, pane: &ListPane, child: usize) -> f64;
    /// A view of a row that is leaving.
    fn leaving(&self, child: usize) -> bool;
    fn sliding(&self) -> bool;
    #[cfg(feature = "a11y")]
    fn semantics(&self, pane: &ListPane, nodes: &mut Vec<sagui_core::tree::SemanticChild>);
    /// An assistive technology's action on a child. Returns whether it was
    /// about a heading.
    #[cfg(feature = "a11y")]
    fn action(&mut self, pane: &mut ListPane, cx: &mut Cx<'_>, key: &str) -> bool;
}

/// A click that activates a row, installed by `.activate_on_click()`.
pub(crate) trait PaneOpen {
    fn event(&mut self, pane: &mut ListPane, cx: &mut Cx<'_>, event: &Event)
    -> Option<Propagation>;
    fn cursor(&self) -> Option<CursorType>;
}

impl PaneOpen for ClickOpen {
    fn event(
        &mut self,
        pane: &mut ListPane,
        cx: &mut Cx<'_>,
        event: &Event,
    ) -> Option<Propagation> {
        // A button or the like in a row has the press to itself.
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = *event
            && pane.rows.item_at(pos).is_some()
            && cx.pressed_control_inside()
        {
            self.forget();
            return Some(Propagation::Stop);
        }
        let target = |pos: Point| {
            let row = pane.rows.item_at(pos)?;
            // The check box only ticks.
            let ticked = pane.ticks() && pos.x < pane.rows.item_rect(row).x0 + pane.rows.lead * 1.5;
            (!ticked && pane.model.enabled(row)).then(|| (row, pane.model.id(row)))
        };
        if let Some(row) = ClickOpen::event(self, event, target) {
            cx.request_layout();
            pane.model.activate(row);
        }
        None
    }

    fn cursor(&self) -> Option<CursorType> {
        self.over.then_some(CursorType::Pointer)
    }
}

/// Only `.activate_on_click()` links this.
fn click_open() -> Box<dyn PaneOpen> {
    Box::<ClickOpen>::default()
}

/// The non-generic list widget.
pub(crate) struct ListPane {
    clicks: crate::clicks::Clicks,
    pub(crate) model: Box<dyn ListModel>,
    pub(crate) rows: VirtualRows,
    style: PaneStyle,
    pub(crate) groups: Vec<(usize, Rc<str>)>,
    /// What the row sizes were computed for, to redo them only on change.
    sized: Option<(u64, f64)>,
    version: u64,
    hover: Option<usize>,
    /// The highlight was last moved by keyboard.
    pub(crate) keyboard: bool,
    type_ahead: TypeAhead,
    /// Shared so that painting a row copies no text.
    fitted: sagui_core::map::Map<u64, Fitted>,
    /// Size of a sample string. It changes with the text service and scale.
    probe: Size,
    status: StatusArea,
    row_height: f64,
    /// Height the rows of a dropdown ask for, as of the last layout.
    wanted: Option<f64>,
    /// Written when `wanted` changes, so that there is something to lay out
    /// again. Only a dropdown has one.
    resized: Option<RwSignal<u32>>,
    reorder: Option<Box<dyn PaneReorder>>,
    /// Sequence number of the last typed character handled.
    typed_seen: u32,
    opened: bool,
    /// Set for collapsible groups.
    fold: Option<Box<dyn PaneFold>>,
    open: Option<Box<dyn PaneOpen>>,
}

impl ListPane {
    /// Inserts the pane. Call inside a mounted view, which owns the type-ahead.
    pub fn insert(
        tree: &mut UiTree,
        model: Box<dyn ListModel>,
        style: PaneStyle,
        views: StatusViews,
        handle: Option<ScrollHandle>,
    ) -> NodeId {
        let mut model = model;
        let resized = style.picker.is_some().then(|| reactive::signal(0));
        let mut pane = ListPane {
            resized,
            fold: model.take_fold(),
            reorder: model.take_reorder(),
            open: model.take_open(),
            model,
            rows: VirtualRows::new(false, handle),
            style,
            status: StatusArea::new(views, tree),
            groups: Vec::new(),
            sized: None,
            version: 1,
            hover: None,
            clicks: Default::default(),
            keyboard: false,
            type_ahead: TypeAhead::new(),
            fitted: sagui_core::map::Map::default(),
            probe: Size::ZERO,
            row_height: 1.,
            wanted: None,
            typed_seen: 0,
            opened: false,
        };
        // Not where the user moves rows: the view would go along with a row
        // taken from the top.
        pane.rows.holds = pane.style.picker.is_none() && pane.reorder.is_none();
        if pane.style.follow_end {
            pane.rows.follow_end();
        }
        tree.insert_widget(pane, Default::default())
    }

    /// Width taken by a check box and the space after it.
    fn check_room(theme: &Theme) -> f64 {
        f64::from(theme.check.size + theme.check.gap)
    }

    fn frame_padding(&self, theme: &Theme) -> f64 {
        if self.style.frameless {
            0.
        } else {
            f64::from(theme.floating.padding)
        }
    }

    /// The height of a list that is as tall as its rows, inside its frame.
    fn fitting(&self) -> f64 {
        let picker = self.style.picker.as_ref().map(|picker| picker.max_rows);
        let most = picker.or(self.style.max_rows).unwrap_or(usize::MAX);
        if picker.is_some() && self.model.len() == 0 {
            self.status.height().max(self.row_height)
        } else if self.model.len() == 0 && self.groups.is_empty() {
            // Tall enough for what an empty list says.
            self.status.height().max(2. * self.row_height)
        } else if picker.is_some() {
            self.rows.content().min(most as f64 * self.row_height)
        } else {
            self.rows.span(most)
        }
    }

    /// Sizes from the theme and the items.
    fn configure(&mut self, theme: &Theme) {
        let row_height = f64::from(if self.style.picker.is_some() {
            theme.floating.row_height
        } else {
            theme.row.height
        });
        self.row_height = row_height;
        self.rows.header =
            f64::from(theme.typography.label.line_height + 2. * theme.metrics.gap_label);
        if self.fold.is_some() {
            // A heading that is clicked is a target like any row of a menu.
            let target = f64::from(theme.floating.row_height);
            self.rows.header = self.rows.header.max(target);
        }
        self.rows.padding = f64::from(theme.row.padding_x);
        // A dropdown that is part of a larger surface has a viewport reaching
        // half a unit past that surface's content, so that the thumb ends where
        // the content does; rows that all fit end there too.
        let fitting = if self.style.bare {
            f64::from(theme.metrics.gap_label) * 0.5
        } else {
            0.
        };
        self.rows.gutter = (crate::chrome::scrollbar_gutter(theme), fitting);
        self.rows.lead = if self.model.checks() {
            Self::check_room(theme)
        } else {
            self.model.lead(theme)
        };
        self.rows.min_extent = row_height;
        self.rows.margin = f64::from(theme.metrics.gap_label);
        let len = self.model.len();
        let described = self.model.has_descriptions();
        let heights = described || self.model.has_heights();
        self.rows.measured = self.model.has_views() && !heights;
        if !heights && !self.rows.measured {
            self.rows.set_uniform(len, row_height);
        } else if self.sized != Some((self.version, row_height)) {
            let model = &self.model;
            let second = f64::from(theme.typography.caption.line_height);
            self.rows.set_sizes(len, row_height, |row| {
                if described {
                    let extra = model.description(row).map_or(0., |_| second);
                    Some(row_height + extra)
                } else if heights {
                    model.height(row)
                } else {
                    None
                }
            });
            self.sized = Some((self.version, row_height));
        }
    }

    fn fit_text(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let theme = *cx.theme();
        let size = f64::from(theme.typography.body.size);
        let padding = f64::from(theme.row.padding_x);
        let probe = cx.measure_text("Ag...", size);
        if probe != self.probe {
            self.probe = probe;
            self.fitted.clear();
        }
        let mut previous = std::mem::take(&mut self.fitted);
        let lead = self.rows.lead;
        let weight = theme.typography.label.weight;
        for row in self.rows.realized.clone() {
            let Some(full) = self.model.label(row).filter(|_| self.model.is_text(row)) else {
                continue;
            };
            let trail = self.model.trail(cx, row);
            let width = (self.rows.item_rect(row).width() - 2. * padding - lead - trail).max(0.);
            let id = self.model.id(row);
            let mut fitted = match previous.remove(&id) {
                Some(fitted) if fitted.width == width && fitted.full == full => fitted,
                _ => {
                    let measure = |s: &str| cx.measure_text(s, size).width;
                    let shown = trim_line(&full, width, TextTrimming::CharacterEllipsis, &measure);
                    Fitted {
                        full,
                        width,
                        shown,
                        mark: None,
                        description: None,
                    }
                }
            };
            fitted.description = self.model.description(row);
            fitted.mark = self.model.mark(&fitted.shown).map(|range| {
                let before = cx.measure_text(&fitted.shown[..range.start], size).width;
                let strong = FontSpec::new(Default::default(), weight);
                let marked = cx
                    .measure_text_styled(&fitted.shown[range.clone()], size, &strong)
                    .width;
                (range, before, marked)
            });
            self.fitted.insert(id, fitted);
        }
    }

    fn reveal_cursor(&mut self) {
        if let Some(row) = self.model.cursor() {
            self.rows.reveal(row);
        }
    }

    /// Moves the highlight. In a list, the selection goes with it.
    pub(crate) fn go(&mut self, row: usize, modifiers: Modifiers) {
        let range = modifiers.contains(Modifiers::SHIFT);
        let keep = modifiers.intersects(Modifiers::CTRL | Modifiers::META);
        // With check boxes the keys only move; Shift still takes a range.
        let ticks = self.ticks();
        if self.style.picker.is_none() && !((ticks || self.model.multiple() && keep) && !range) {
            self.model.choose(row, keep || ticks, range);
        }
        self.model.set_cursor(row);
        self.keyboard = true;
        self.rows.reveal(row);
    }

    pub(crate) fn paint_heading(
        &self,
        cx: &mut PaintCx<'_>,
        rect: Rect,
        name: &str,
        x: f64,
        line: bool,
    ) {
        let theme = *cx.theme();
        let (colors, label) = (theme.colors, theme.typography.label);
        if line {
            cx.fill_rect(
                Rect::new(rect.x0, rect.y0, rect.x1, rect.y0 + 1.),
                colors.hairline,
            );
        }
        cx.draw_text_styled(
            name.to_owned(),
            Point::new(x, rect.center().y - f64::from(label.line_height) * 0.5),
            f64::from(label.size),
            FontSpec::new(Default::default(), label.weight),
            colors.muted,
        );
    }

    /// The label of a text row, and how it was fitted to it.
    fn text_of(&self, row: usize) -> Option<Option<(String, Option<&Fitted>)>> {
        self.model.is_text(row).then(|| {
            self.model.label(row).map(|full| {
                let fitted = self.fitted.get(&self.model.id(row));
                let fitted = fitted.filter(|fitted| fitted.full == full);
                (full, fitted)
            })
        })
    }

    /// Paints a row of the list at `rect`.
    pub(crate) fn paint_row(
        &self,
        cx: &mut PaintCx<'_>,
        row: usize,
        rect: Rect,
        ring: bool,
        cursor: Option<usize>,
        state: NodeFlags,
    ) {
        let picker = self.style.picker.is_some();
        let check = self.model.check(row);
        let enabled = self.model.enabled(row);
        // A dropdown has one highlight, which the pointer also moves.
        let highlighted = if picker {
            cursor == Some(row)
        } else {
            self.hover == Some(row)
        };
        let grouped = self.groups.binary_search_by_key(&row, |g| g.0).is_ok();
        let text = self.text_of(row);
        let look = Look {
            rect,
            selected: self.model.selected(row) && check.is_none(),
            highlighted: highlighted && enabled,
            enabled,
            check,
            ring: ring && cursor == Some(row),
            separator: self.style.separators && row > 0 && !grouped,
            text: text
                .as_ref()
                .map(|text| text.as_ref().map(|(full, fitted)| (full.as_str(), *fitted))),
        };
        self.paint_look(cx, &look, Some(row), state);
    }

    /// What a row looks like now, to keep painting it once it has left.
    pub(crate) fn ghost(&self, row: usize) -> Ghost {
        let check = self.model.check(row);
        let grouped = self.groups.binary_search_by_key(&row, |g| g.0).is_ok();
        Ghost {
            id: self.model.id(row),
            rect: self.rows.item_rect(row),
            selected: self.model.selected(row) && check.is_none(),
            enabled: self.model.enabled(row),
            check,
            separator: self.style.separators && row > 0 && !grouped,
            text: self
                .text_of(row)
                .map(|text| text.map(|(full, fitted)| (full, fitted.cloned()))),
        }
    }

    pub(crate) fn paint_ghost(
        &self,
        cx: &mut PaintCx<'_>,
        ghost: &Ghost,
        rect: Rect,
        state: NodeFlags,
    ) {
        let look = Look {
            rect,
            selected: ghost.selected,
            highlighted: false,
            enabled: ghost.enabled,
            check: ghost.check,
            ring: false,
            separator: ghost.separator,
            text: ghost.text.as_ref().map(|text| {
                text.as_ref()
                    .map(|(full, fitted)| (full.as_str(), fitted.as_ref()))
            }),
        };
        self.paint_look(cx, &look, None, state);
    }

    fn paint_look(
        &self,
        cx: &mut PaintCx<'_>,
        look: &Look<'_>,
        // `None` for a row that has left the list.
        row: Option<usize>,
        state: NodeFlags,
    ) {
        let theme = *cx.theme();
        let (colors, typography) = (theme.colors, theme.typography);
        let focused = self.style.picker.is_some() || state.contains(NodeFlags::FOCUSED);
        let size = f64::from(typography.body.size);
        let padding = f64::from(theme.row.padding_x);
        let rect = look.rect;
        crate::chrome::row(cx, rect, focused, look.selected, look.highlighted);
        if let Some(check) = look.check {
            let center = Point::new(
                rect.x0 + padding + f64::from(theme.check.size) * 0.5,
                rect.center().y,
            );
            crate::chrome::check_box(cx, center, check, !look.enabled, false);
        }
        if look.ring {
            let width = f64::from(theme.button.focus_width);
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(rect.inset(-width * 0.5), f64::from(theme.row.radius)),
                colors.focus_ring,
                width,
            );
        }
        if look.separator {
            cx.fill_rect(
                Rect::new(rect.x0 + padding, rect.y0, rect.x1 - padding, rect.y0 + 1.),
                colors.hairline,
            );
        }
        if let Some(row) = row
            && look.text.is_some()
        {
            let enabled = look.enabled && !state.contains(NodeFlags::DISABLED);
            self.model.adorn(cx, row, rect, enabled);
        }
        let x = rect.x0 + padding + self.rows.lead;
        let Some(text) = look.text else {
            return;
        };
        let Some((label, fitted)) = text else {
            // A row still on its way.
            let bar = Rect::new(
                x,
                rect.center().y - size * 0.25,
                x + rect.width() * 0.4,
                rect.center().y + size * 0.25,
            );
            cx.fill_rounded_rect(RoundedRect::from_rect(bar, size * 0.25), colors.hover);
            return;
        };
        let color = if look.enabled && !state.contains(NodeFlags::DISABLED) {
            colors.text
        } else {
            colors.disabled_text
        };
        let second = fitted.and_then(|f| f.description.as_ref());
        let extra = second.map_or(0., |_| f64::from(typography.caption.line_height));
        let y = rect.center().y - (self.probe.height + extra) * 0.5;
        match fitted {
            Some(Fitted {
                shown,
                mark: Some((range, before, marked)),
                ..
            }) => {
                let strong = FontSpec::new(Default::default(), typography.label.weight);
                cx.draw_text(
                    shown[..range.start].to_owned(),
                    Point::new(x, y),
                    size,
                    color,
                );
                cx.draw_text_styled(
                    shown[range.clone()].to_owned(),
                    Point::new(x + before, y),
                    size,
                    strong,
                    color,
                );
                cx.draw_text(
                    shown[range.end..].to_owned(),
                    Point::new(x + before + marked, y),
                    size,
                    color,
                );
            }
            _ => {
                let text = fitted.map_or(label, |fitted| &fitted.shown);
                cx.draw_text(text.to_owned(), Point::new(x, y), size, color);
            }
        }
        if let Some(second) = second {
            cx.draw_text(
                second.clone(),
                Point::new(x, y + self.probe.height),
                f64::from(typography.caption.size),
                colors.muted,
            );
        }
    }

    /// Whether a plain click ticks a row, and keys leave the selection alone.
    fn ticks(&self) -> bool {
        self.style.picker.is_none() && self.model.checks()
    }

    /// The row a dropdown highlights when nothing else does.
    fn first_row(&mut self) -> Option<usize> {
        self.model.home().or_else(|| self.step_to(Move::Home))
    }

    fn jump(&mut self, typed: char) {
        let model = &self.model;
        let found = self
            .type_ahead
            .push(typed, model.cursor(), model.len(), |row| {
                model.label(row).filter(|_| model.enabled(row))
            });
        if let Some(row) = found {
            self.go(row, Modifiers::empty());
        }
    }

    pub(crate) fn step_to(&mut self, by: Move) -> Option<usize> {
        let model = &self.model;
        step(model.cursor(), by, self.rows.page(), model.len(), |row| {
            model.enabled(row)
        })
    }

    /// Returns whether the key was taken.
    fn key(&mut self, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> bool {
        let picker = self.style.picker.is_some();
        // Alt chords open and close the dropdown.
        if picker && modifiers.contains(Modifiers::ALT) {
            return false;
        }
        let by = match key {
            Key::Up => Some(Move::Up),
            Key::Down => Some(Move::Down),
            Key::PageUp => Some(Move::PageUp),
            Key::PageDown => Some(Move::PageDown),
            Key::Home => Some(Move::Home),
            Key::End => Some(Move::End),
            _ => None,
        };
        // With search text, Home and End move its caret.
        if let Some(Picker { editing, .. }) = &self.style.picker
            && editing.get()
            && matches!(key, Key::Home | Key::End)
        {
            return false;
        }
        if let Some(by) = by {
            if let Some(row) = self.step_to(by) {
                self.go(row, modifiers);
            }
            return true;
        }
        let cursor = self.model.cursor().filter(|&row| self.model.enabled(row));
        match key {
            // Under a free text field, Enter is the field's until a row is
            // highlighted.
            Key::Enter
                if cursor.is_none()
                    && self
                        .style
                        .picker
                        .as_ref()
                        .is_some_and(|p| !p.highlight_first) =>
            {
                false
            }
            Key::Enter => {
                // A dropdown cannot Tab to its retry button: Enter is it.
                if picker
                    && self.model.len() == 0
                    && matches!(self.model.status(), Status::Failed(_))
                {
                    (self.model.retry())();
                } else if let Some(row) = cursor {
                    if picker || !self.model.selected(row) {
                        let toggle = picker && self.model.multiple();
                        self.model.choose(row, toggle, false);
                    }
                    self.activate(cx, row);
                }
                true
            }
            // A dropdown with a search field leaves Space and letters to it.
            Key::Space if self.style.picker.as_ref().is_none_or(|p| p.space) => {
                if let Some(row) = cursor {
                    self.model.choose(row, self.model.multiple(), false);
                    if picker {
                        self.activate(cx, row);
                    }
                }
                true
            }
            Key::Char('a' | 'A')
                if !picker
                    && self.model.multiple()
                    && modifiers.intersects(Modifiers::CTRL | Modifiers::META) =>
            {
                self.model.select_all();
                true
            }
            Key::ContextMenu | Key::F(10)
                if key == Key::ContextMenu || modifiers.contains(Modifiers::SHIFT) =>
            {
                cursor.is_some_and(|row| {
                    let rect = self.rows.item_rect(row).intersect(self.rows.viewport);
                    let at = Point::new(rect.x0, rect.y1);
                    self.model.menu(cx, row, at)
                })
            }
            _ => false,
        }
    }

    fn activate(&mut self, cx: &mut Cx<'_>, row: usize) {
        let stays = self.model.stays_open(row);
        self.model.activate(row);
        if self.style.picker.is_some() && !self.model.multiple() && !stays {
            cx.choose_popup();
        }
    }
}

impl Widget for ListPane {
    fn initial_flags(&self) -> NodeFlags {
        // A dropdown must not take the focus from the field that opened it.
        if self.style.picker.is_some() {
            NodeFlags::empty()
        } else {
            NodeFlags::FOCUSABLE
        }
    }

    fn scrolls_when_short(&self) -> bool {
        true
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.status.localize(localization);
        if let Some(reorder) = &mut self.reorder {
            reorder.localize(localization);
        }
    }

    fn cursor(&self) -> Option<CursorType> {
        self.open.as_ref().and_then(|open| open.cursor())
    }

    fn has_pending_change(&self) -> bool {
        self.reorder.as_ref().is_some_and(|r| r.unsettled())
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (_, mut dependencies) = self.rows.poll();
        let (_, more) = reactive::track_reads(|| {
            if let Some(resized) = self.resized {
                resized.get();
            }
            let synced = self.model.sync();
            if let Some(reorder) = &mut self.reorder {
                reorder.sync(&mut *self.model, &mut self.rows);
            }
            if synced.data {
                let toggled = self.fold.as_mut().is_some_and(|fold| fold.changed());
                self.version += 1;
                self.rows.touch(&synced.removed);
                self.groups = self.model.groups();
                self.rows.groups = self.groups.iter().map(|(row, _)| *row).collect();
                self.hover = self.hover.filter(|&row| row < self.model.len());
                // A new search and a heading that was toggled keep the view
                // where it is rather than at an item.
                self.rows.changed = !synced.requery && !toggled;
                self.wanted = None;
            }
            // A new search text starts from the top.
            if synced.requery && self.style.picker.is_none() && !self.rows.following() {
                self.rows.reveal(0);
            }
            // A dropdown highlights a row for Enter to take, and opens at it.
            // Rows arriving later do not move the view.
            if synced.data
                && let Some(picker) = &self.style.picker
            {
                if picker.highlight_first
                    && self.model.cursor().is_none()
                    && let Some(row) = self.first_row()
                {
                    self.model.set_cursor(row);
                    if synced.requery {
                        self.rows.reveal(row);
                    }
                }
                if !self.opened && self.model.len() > 0 {
                    self.opened = true;
                    self.reveal_cursor();
                }
            }
            if let Some(typed) = self.style.picker.as_ref().and_then(|p| p.typed) {
                let (count, typed) = typed.get();
                if count != self.typed_seen {
                    self.typed_seen = count;
                    reactive::untracked(|| self.jump(typed));
                }
            }
            // A formatter may read other signals. Reading one row makes a change
            // to them lay out again, so the text is shortened again.
            if self.model.len() > 0 && !self.model.has_views() {
                let _ = self.model.label(0);
            }
        });
        dependencies.extend(more);
        (true, dependencies)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let height = if self.style.picker.is_some() || self.style.max_rows.is_some() {
            self.configure(&theme);
            let rows = self.wanted.unwrap_or_else(|| self.fitting());
            rows + 2. * self.frame_padding(&theme)
        } else {
            200.
        };
        constraints.constrain(Size::new(220., height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let padding = self.frame_padding(&theme);
        let viewport = bounds.inset(-padding);
        self.configure(&theme);
        let model = &self.model;
        // Closed groups are not "no items".
        let listed = model.len() + self.fold.as_ref().map_or(0, |_| self.groups.len());
        self.status
            .prepare(cx, &mut self.rows, viewport, model.status(), listed, || {
                model.retry()
            });
        let model: &mut dyn ListModel = &mut *self.model;
        let mut ids = self.rows.layout(cx, viewport, model);
        self.status.place(cx, &self.rows, &mut ids);
        if let Some(mut fold) = self.fold.take() {
            fold.arranged(self, &mut ids);
            self.fold = Some(fold);
        }
        cx.realize(ids);
        if self.style.picker.is_some() || self.style.max_rows.is_some() {
            // Views, a footer or a failure are only measured here: ask for the
            // height they turned out to need.
            let wanted = self.fitting();
            if (wanted - viewport.height()).abs() > 0.5 && self.wanted != Some(wanted) {
                self.wanted = Some(wanted);
                if let Some(resized) = self.resized {
                    resized.update(|n| *n += 1);
                }
                cx.request_second_pass();
            }
        }
        self.fit_text(cx);
        // Painted text follows the items even when nothing moved.
        cx.request_paint();
        self.model.near(self.rows.realized.clone());
    }

    fn child_clip(&self, _: Rect, child: usize) -> Option<ChildClip> {
        if child == self.status.child {
            return Some(ChildClip::rect(self.rows.viewport));
        }
        let clip = self.rows.clip();
        let clip = self
            .fold
            .as_ref()
            .map_or(clip, |fold| fold.child_clip(self, child, clip));
        Some(ChildClip::rect(clip))
    }

    fn child_paint_offset(&self, child: usize) -> f64 {
        self.fold
            .as_ref()
            .map_or(0., |fold| fold.child_offset(self, child))
    }

    fn is_child_visible(&self, child: usize) -> bool {
        !self.fold.as_ref().is_some_and(|fold| fold.leaving(child))
    }

    fn paints_hidden_child(&self, child: usize) -> bool {
        self.fold
            .as_ref()
            .is_some_and(|fold| fold.leaving(child) && fold.sliding())
    }

    fn keeps_focus_on_press(&self, pos: Point, _bounds: Rect) -> bool {
        // Part of a surface whose text field has the keyboard, also for the
        // retry button of a failed search.
        self.style.bare || self.rows.on_scrollbar(pos)
    }

    fn hit_test_overlay(&self, _: Rect, position: Point) -> bool {
        // The scrollbar, and a stuck header that covers the rows under it.
        self.rows.on_scrollbar(position)
            || (self.rows.viewport.contains(position) && !self.rows.clip().contains(position))
    }

    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        self.rows.touch_info()
    }

    fn claims_touch_drag(&self, position: Point, _: f64, _: f64, _: Rect) -> bool {
        self.rows.on_thumb(position)
    }

    fn scroll_to_rect(&mut self, viewport: Rect, target: Rect) -> bool {
        self.rows.scroll_to_rect(viewport, target)
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        if self.style.picker.is_some() {
            bounds.inflate(crate::chrome::SHADOW, crate::chrome::SHADOW)
        } else {
            bounds
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let colors = theme.colors;
        let picker = self.style.picker.is_some();
        if picker {
            if !self.style.bare {
                crate::chrome::floating(cx, bounds);
            }
        } else if self.style.frameless {
            if state.contains(NodeFlags::FOCUS_VISIBLE) {
                cx.stroke_rounded_rect(
                    RoundedRect::from_rect(bounds.inset(-0.5), 0.),
                    colors.focus_ring,
                    1.,
                );
            }
        } else {
            let frame = RoundedRect::from_rect(bounds, f64::from(theme.container.radius));
            cx.fill_rounded_rect(frame, colors.surface);
            let edge = if state.contains(NodeFlags::FOCUS_VISIBLE) {
                colors.focus_ring
            } else {
                colors.hairline
            };
            cx.stroke_rounded_rect(frame, edge, 1.);
        }
        let ring = !picker && state.contains(NodeFlags::FOCUS_VISIBLE) || picker && self.keyboard;
        let fold = self.fold.as_deref();
        let cursor = self
            .model
            .cursor()
            .filter(|_| !fold.is_some_and(|fold| fold.holds_cursor(self)));
        if !fold.is_some_and(|fold| fold.paint_rows(self, cx, state, ring, cursor)) {
            cx.with_clip(self.rows.clip(), |cx| {
                for row in self.rows.realized.clone() {
                    let rect = self.rows.item_rect(row);
                    self.paint_row(cx, row, rect, ring, cursor, state);
                }
            });
        }
        self.status.paint(cx, &self.rows);
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, _: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let colors = theme.colors;
        let surface = if self.style.picker.is_some() {
            colors.surface_raised
        } else {
            colors.surface
        };
        match &self.fold {
            Some(fold) => fold.paint_headings(self, cx, state, surface),
            None => cx.with_clip(self.rows.viewport, |cx| {
                let padding = f64::from(theme.row.padding_x);
                for (group, rect) in self.rows.headers() {
                    cx.fill_rect(rect, surface);
                    let name = &self.groups[group].1;
                    self.paint_heading(cx, rect, name, rect.x0 + padding, group > 0);
                }
            }),
        }
        self.rows.paint_scrollbar(cx);
        if let Some(reorder) = &self.reorder {
            reorder.paint(&self.rows, cx);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, state: NodeFlags) -> Propagation {
        if let Some(taken) = self.rows.event(cx, event) {
            self.hover = None;
            return taken;
        }
        if let Some(mut open) = self.open.take() {
            let taken = open.event(self, cx, event);
            self.open = Some(open);
            if let Some(taken) = taken {
                return taken;
            }
        }
        if let Some(reorder) = &mut self.reorder {
            if matches!(event, Event::PendingChange) {
                reorder.settle(&mut *self.model, &mut self.rows, cx);
                return Propagation::Stop;
            }
            let model = &mut *self.model;
            if let Some(taken) = reorder.event(model, &mut self.rows, cx, event, state) {
                return taken;
            }
            if let Some(press) = reorder.replay() {
                // Without the plugin, which would hold it back again.
                let reorder = self.reorder.take();
                self.event(cx, &press, Rect::ZERO, state);
                self.reorder = reorder;
            }
        }
        if let Some(mut fold) = self.fold.take() {
            let taken = fold.event(self, cx, event, state);
            self.fold = Some(fold);
            if let Some(taken) = taken {
                return taken;
            }
        }
        let picker = self.style.picker.is_some();
        match *event {
            Event::PointerMove { pos, .. } => {
                let hover = self.rows.item_at(pos);
                if hover != self.hover {
                    for row in self.hover.into_iter().chain(hover) {
                        cx.request_paint_in(self.rows.item_rect(row));
                    }
                    self.hover = hover;
                }
                // In a dropdown the pointer moves the highlight, but only by moving.
                let row = hover.filter(|&row| picker && self.model.enabled(row));
                if let Some(row) = row.filter(|_| !cx.pointer_rested())
                    && self.model.cursor() != Some(row)
                {
                    self.model.set_cursor(row);
                    self.keyboard = false;
                    cx.request_paint();
                }
                return Propagation::Continue;
            }
            Event::PointerLeave => {
                self.hover = None;
                cx.request_paint();
                return Propagation::Continue;
            }
            Event::PointerDown {
                pos,
                button: button @ (MouseButton::Left | MouseButton::Right),
                click_count,
                modifiers,
            } => {
                let Some(row) = self.rows.item_at(pos) else {
                    self.clicks.clear();
                    return Propagation::Continue;
                };
                if !self.model.enabled(row) {
                    self.clicks.clear();
                    return Propagation::Stop;
                }
                let Some(click_count) = self.clicks.press(self.model.id(row), pos, click_count)
                else {
                    return Propagation::Stop;
                };
                self.keyboard = false;
                self.model.set_cursor(row);
                if button == MouseButton::Right {
                    // The menu of a ticked list leaves the ticks alone.
                    if !self.ticks() && !self.model.selected(row) {
                        self.model.choose(row, false, false);
                    }
                    self.model.menu(cx, row, pos);
                } else {
                    let multiple = self.model.multiple();
                    let toggle = modifiers.intersects(Modifiers::CTRL | Modifiers::META)
                        // Ticking several needs no Ctrl.
                        || picker && multiple
                        || self.ticks();
                    self.model
                        .choose(row, toggle, modifiers.contains(Modifiers::SHIFT));
                    // With `.activate_on_click()` the release does it.
                    if picker || click_count == 2 && self.open.is_none() {
                        self.activate(cx, row);
                    }
                }
            }
            Event::KeyDown { key, modifiers } if picker || state.contains(NodeFlags::FOCUSED) => {
                if !self.key(cx, key, modifiers) {
                    return Propagation::Continue;
                }
                cx.request_layout();
            }
            Event::TextInput(ref text) if !picker && state.contains(NodeFlags::FOCUSED) => {
                let Some(typed) = text.chars().next().filter(|c| !c.is_whitespace()) else {
                    return Propagation::Continue;
                };
                self.jump(typed);
                cx.request_layout();
            }
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Node, Role};
        let mut node = Node::new(Role::ListBox);
        if self.model.multiple() {
            node.set_multiselectable();
        }
        if matches!(self.model.status(), Status::Loading | Status::LoadingMore) {
            node.set_busy();
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn find_virtual_items(&self, role: sagui_core::accesskit::Role, name: &str) -> Vec<usize> {
        if role != sagui_core::accesskit::Role::ListBoxOption {
            return Vec::new();
        }
        (0..self.model.len())
            .filter(|&row| self.model.label(row).is_some_and(|label| label == name))
            .collect()
    }

    #[cfg(feature = "a11y")]
    fn reveal_virtual_item(&mut self, row: usize) {
        self.rows.reveal(row);
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        use sagui_core::tree::SemanticChild;
        let mut nodes = Vec::new();
        nodes.extend(self.status.semantics(&self.rows));
        let cursor = self.model.cursor();
        let total = self.model.total();
        let clip = self.rows.clip();
        let headers = self.rows.headers();
        // The group of the last option listed, and where its node is.
        let mut open: Option<(usize, usize)> = None;
        for row in self.rows.realized.clone() {
            let rect = self.rows.item_rect(row).intersect(clip);
            if rect.width() <= 0. || rect.height() <= 0. {
                continue;
            }
            let group = self.groups.partition_point(|g| g.0 <= row).checked_sub(1);
            if let Some(group) = group {
                if open.is_none_or(|(last, _)| last != group) {
                    let mut node = Node::new(Role::Group);
                    node.set_label(self.groups[group].1.to_string());
                    let header = headers
                        .iter()
                        .find(|(g, _)| *g == group)
                        .map_or(rect, |(_, header)| *header);
                    open = Some((group, nodes.len()));
                    nodes.push(SemanticChild::new(format!("group:{group}"), header, node));
                }
                if let Some((_, at)) = open {
                    nodes[at].bounds = nodes[at].bounds.union(rect);
                }
            }
            let mut node = Node::new(Role::ListBoxOption);
            node.set_label(self.model.label(row).unwrap_or_default());
            node.set_selected(self.model.selected(row));
            if let Some(check) = self.model.check(row) {
                node.set_toggled(match check {
                    CheckState::Checked => sagui_core::accesskit::Toggled::True,
                    CheckState::Unchecked => sagui_core::accesskit::Toggled::False,
                    CheckState::Mixed => sagui_core::accesskit::Toggled::Mixed,
                });
            }
            node.set_position_in_set(row + 1);
            node.set_size_of_set(total);
            if let Some(keys) = self.model.keys(row) {
                node.set_keyboard_shortcut(keys);
            }
            if let Some(detail) = self.model.detail(row) {
                node.set_description(detail);
            }
            if self.model.enabled(row) {
                node.add_action(Action::Click);
            } else {
                node.set_disabled();
            }
            if let Some(reorder) = &self.reorder {
                reorder.offer(&mut node);
            }
            let mut child = SemanticChild::new(format!("row:{}", self.model.id(row)), rect, node);
            child.current = cursor == Some(row);
            child.parent = group.map(|group| format!("group:{group}"));
            nodes.push(child);
        }
        if let Some(fold) = &self.fold {
            fold.semantics(self, &mut nodes);
        }
        nodes
    }

    #[cfg(feature = "a11y")]
    fn on_child_custom_action(&mut self, cx: &mut Cx<'_>, key: &str, id: i32) {
        let row =
            (self.rows.realized.clone()).find(|&row| key == format!("row:{}", self.model.id(row)));
        if let (Some(row), Some(chord)) = (row, crate::reorder::actions::key(id)) {
            self.model.set_cursor(row);
            self.event(cx, &chord, Rect::ZERO, NodeFlags::FOCUSED);
        }
    }

    #[cfg(feature = "a11y")]
    fn semantic_parent(&self, child: NodeId) -> Option<String> {
        self.rows.id_of(child).map(|id| format!("row:{id}"))
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        if action != sagui_core::accesskit::Action::Click {
            return;
        }
        if let Some(mut fold) = self.fold.take() {
            let taken = fold.action(self, cx, key);
            self.fold = Some(fold);
            if taken {
                return;
            }
        }
        let Some(id) = key
            .strip_prefix("row:")
            .and_then(|id| id.parse::<u64>().ok())
        else {
            return;
        };
        if let Some(row) = self
            .rows
            .realized
            .clone()
            .find(|&row| self.model.id(row) == id)
        {
            self.model.set_cursor(row);
            // Without modifiers, a multiple selection is ticked one by one.
            self.model.choose(row, self.model.multiple(), false);
            if self.style.picker.is_some() {
                self.activate(cx, row);
            }
            self.reveal_cursor();
            cx.request_layout();
        }
    }
}

/// A question about the item of a row.
#[derive(Clone, Copy)]
pub(crate) enum Ask {
    Label,
    Description,
    Height,
    Menu,
}

pub(crate) enum Answer {
    Text(String),
    Height(f64),
    Menu(Vec<MenuItem>),
}

/// What reads the items of a list. One method for the small questions, as each
/// method is compiled again for every item type.
pub(crate) trait RowItems<K> {
    fn engine(&self) -> &Keyed<K>;
    /// `None` when the row is not loaded or has no such thing.
    fn ask(&self, row: usize, ask: Ask) -> Option<Answer>;
    fn mount(&self, cx: &mut TreeLayoutCx<'_>, key: K) -> Option<Built>;
    fn has_descriptions(&self) -> bool;
    fn has_heights(&self) -> bool;
    fn has_views(&self) -> bool;
}

type MountRow<T, K> = fn(&ListItems<T, K>, &mut TreeLayoutCx<'_>, K, &ItemView<T, K>) -> Built;

/// The views of rows and what mounts them. Only [`RowView::new`] names that, so
/// that a list of texts links none of it.
pub(crate) struct RowView<T: 'static, K: 'static> {
    make: ItemView<T, K>,
    mount: MountRow<T, K>,
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> RowView<T, K> {
    pub fn new(make: ItemView<T, K>) -> Self {
        Self {
            make,
            mount: |items, cx, key, make| {
                let (node, touch) = items.engine.mount(cx, key.clone(), &|item| {
                    let view = make(item, &key);
                    match items.rows.disabled.clone() {
                        Some(off) => disabled_when(
                            view,
                            Rc::new(move || item.try_with(|item| off(item)).unwrap_or(false)),
                        ),
                        None => view,
                    }
                });
                Built {
                    node,
                    touch: Some(touch),
                }
            },
        }
    }
}

#[inline(never)]
fn disabled_when(view: AnyView, off: Rc<dyn Fn() -> bool>) -> AnyView {
    view.disabled_when(move || off()).boxed()
}

/// What was said about the rows of a list.
pub(crate) struct Rows<T: 'static, K: 'static> {
    pub label: Option<Label<T>>,
    pub description: Option<Description<T>>,
    pub height: Option<Height<T>>,
    pub menu: Option<Menu<T>>,
    pub view: Option<RowView<T, K>>,
    /// Disables the views of these rows.
    pub disabled: Option<Predicate<T>>,
}

impl<T, K> Default for Rows<T, K> {
    fn default() -> Self {
        Self {
            label: None,
            description: None,
            height: None,
            menu: None,
            view: None,
            disabled: None,
        }
    }
}

/// The items of a [`ListData`]: once for each item type.
pub(crate) struct ListItems<T: 'static, K: 'static> {
    pub engine: Engine<T, K>,
    pub rows: Rows<T, K>,
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> RowItems<K> for ListItems<T, K> {
    fn engine(&self) -> &Keyed<K> {
        &self.engine
    }

    fn ask(&self, row: usize, ask: Ask) -> Option<Answer> {
        let mut answer = None;
        self.engine.item(row, &mut |item| {
            answer = match ask {
                Ask::Label => Some(Answer::Text(
                    self.rows
                        .label
                        .as_ref()
                        .map_or_else(String::new, |f| f(item)),
                )),
                Ask::Description => self
                    .rows
                    .description
                    .as_ref()
                    .and_then(|f| f(item))
                    .map(Answer::Text),
                Ask::Height => self.rows.height.as_ref().map(|f| Answer::Height(f(item))),
                Ask::Menu => self.rows.menu.as_ref().map(|f| Answer::Menu(f(item))),
            };
        });
        answer
    }

    fn mount(&self, cx: &mut TreeLayoutCx<'_>, key: K) -> Option<Built> {
        let view = self.rows.view.as_ref()?;
        Some((view.mount)(self, cx, key, &view.make))
    }

    fn has_descriptions(&self) -> bool {
        self.rows.description.is_some()
    }

    fn has_heights(&self) -> bool {
        self.rows.height.is_some()
    }

    fn has_views(&self) -> bool {
        self.rows.view.is_some()
    }
}

/// The items of a [`List`]: the engine, the selection and the row callbacks.
///
/// It knows no item type: what reads an item is in [`ListItems`], so that the
/// rest is compiled once for each key type.
pub(crate) struct ListData<K: 'static> {
    pub(crate) engine: Keyed<K>,
    pub(crate) selector: Selector<K>,
    /// Follows the last chosen row next to a multiple selection.
    pub(crate) last: Option<Binding<Option<K>>>,
    items: Box<dyn RowItems<K>>,
    pub(crate) on_activate: Option<Activate<K>>,
    menu: Option<OpenMenu>,
    pub(crate) cursor: Option<K>,
    /// The single selection the cursor last followed.
    pub(crate) followed: Option<K>,
    pub(crate) revision: u64,
    /// One key, though the selection holds a list.
    pub(crate) single: bool,
    /// Keys without an item stay selected.
    pub(crate) keep_missing: bool,
    /// Rows show a check box.
    pub(crate) checks: bool,
    /// The search text, tracked.
    pub(crate) query: Option<RwSignal<String>>,
    pub(crate) asked: String,
    pub(crate) mark: Option<Mark>,
    pub(crate) reorder: Option<Box<dyn PaneReorder>>,
    pub(crate) fold: Option<Box<dyn PaneFold>>,
    /// The items the view is held by, and those new rows are counted from.
    held: [Vec<Option<K>>; 2],
    open: Option<Box<dyn PaneOpen>>,
}

impl<K: Clone + Eq + Hash + 'static> ListData<K> {
    pub fn new(items: Box<dyn RowItems<K>>, selection: Option<Selection<K>>) -> Self {
        let engine = items.engine().clone();
        let selection = selection.unwrap_or_else(|| Selection::Single(signal(None::<K>).bind()));
        Self {
            engine,
            selector: Selector::new(selection),
            last: None,
            items,
            on_activate: None,
            menu: None,
            cursor: None,
            followed: None,
            revision: 0,
            single: false,
            keep_missing: false,
            checks: false,
            query: None,
            asked: String::new(),
            mark: None,
            reorder: None,
            fold: None,
            open: None,
            held: Default::default(),
        }
    }

    fn text(&self, row: usize, ask: Ask) -> Option<String> {
        match self.items.ask(row, ask)? {
            Answer::Text(text) => Some(text),
            _ => None,
        }
    }
}

impl<K: Clone + Eq + Hash + 'static> RowViews for ListData<K> {
    fn id(&self, row: usize) -> u64 {
        // A row that is not loaded has no key: its position stands in.
        self.engine
            .with_key(row, key_id)
            .unwrap_or_else(|| key_id(&(row, "not loaded")))
    }

    fn mount(&mut self, row: usize, cx: &mut TreeLayoutCx<'_>) -> Option<Built> {
        self.items.mount(cx, self.engine.key(row)?)
    }

    fn find(&self, key: RowKey<'_>) -> Option<usize> {
        let key = key.get::<K>()?;
        self.engine.position(key)
    }

    fn hold(&mut self, newest: bool, rows: &[usize]) {
        let keys = rows.iter().map(|&row| self.engine.key(row));
        self.held[usize::from(newest)] = keys.collect();
    }

    fn held(&self, newest: bool) -> Option<(usize, usize)> {
        self.engine.held(&self.held[usize::from(newest)], newest)
    }
}

impl<K: Clone + Eq + Hash + 'static> ListModel for ListData<K> {
    fn take_open(&mut self) -> Option<Box<dyn PaneOpen>> {
        self.open.take()
    }

    fn sync(&mut self) -> Synced {
        let mut synced = Synced::default();
        let revision = self.engine.revision();
        if revision != self.revision {
            self.revision = revision;
            let changed = self.engine.take_changes();
            synced.data = true;
            synced.removed = changed.removed.iter().map(key_id).collect();
            if !self.keep_missing {
                self.engine.prune(&self.selector);
            }
            if let Some(cursor) = &self.cursor
                && !self.engine.contains(cursor)
            {
                self.cursor = None;
            }
        }
        if let Some(query) = self.query {
            let query = query.get();
            if query != self.asked {
                self.asked = query;
                self.cursor = None;
                synced.requery = true;
                synced.data = true;
            }
        }
        let single = match &self.selector.selection {
            Selection::Single(value) => Some(value.with(Clone::clone)),
            Selection::Several(keys) if self.single => keys.first(),
            _ => None,
        };
        if let Some(now) = single {
            if now != self.followed {
                self.cursor = now.clone().or(self.cursor.take());
                self.followed = now;
            }
        } else {
            // Subscribes, so that a change from outside repaints.
            let _ = self.selector.len();
        }
        synced
    }

    fn len(&self) -> usize {
        self.engine.len()
    }

    fn total(&self) -> usize {
        self.engine.total().unwrap_or_else(|| self.len())
    }

    fn status(&self) -> Status {
        self.engine.status()
    }

    fn groups(&self) -> Vec<(usize, Rc<str>)> {
        self.engine.with_groups(|groups| {
            let named = groups.iter().filter(|(_, name)| !name.is_empty());
            named.cloned().collect()
        })
    }

    fn label(&self, row: usize) -> Option<String> {
        self.text(row, Ask::Label)
    }

    fn enabled(&self, row: usize) -> bool {
        // A full selection takes nothing more.
        let full = !self.single && self.selector.max != usize::MAX;
        let mut enabled = false;
        self.engine
            .with_keys(&mut |rows| enabled = rows.is_enabled(row));
        enabled && !(full && !self.selected(row) && self.selector.len() >= self.selector.max)
    }

    fn selected(&self, row: usize) -> bool {
        self.engine
            .with_key(row, |key| self.selector.contains(key))
            .unwrap_or(false)
    }

    fn multiple(&self) -> bool {
        !self.single && self.selector.is_multiple()
    }

    fn checks(&self) -> bool {
        self.checks
    }

    fn check(&self, row: usize) -> Option<CheckState> {
        self.checks.then(|| {
            if self.selected(row) {
                CheckState::Checked
            } else {
                CheckState::Unchecked
            }
        })
    }

    fn has_descriptions(&self) -> bool {
        self.items.has_descriptions()
    }

    fn description(&self, row: usize) -> Option<String> {
        self.text(row, Ask::Description)
    }

    fn mark(&self, text: &str) -> Option<Range<usize>> {
        self.mark.and_then(|mark| mark(text, &self.asked))
    }

    fn cursor(&self) -> Option<usize> {
        let key = self.cursor.as_ref()?;
        self.engine.position(key)
    }

    fn set_cursor(&mut self, row: usize) {
        if let Some(key) = self.engine.key(row) {
            self.cursor = Some(key);
        }
    }

    fn choose(&mut self, row: usize, toggle: bool, range: bool) {
        let single = self.single;
        let selector = &mut self.selector;
        self.engine.with_keys(&mut |rows| {
            selector.choose_key(rows, row, toggle && !single, range && !single);
        });
        if let Some(last) = &self.last
            && let Some(key) = self.engine.key(row).filter(|_| self.enabled(row))
        {
            last.set(Some(key));
        }
    }

    fn select_all(&mut self) {
        let selector = &mut self.selector;
        self.engine
            .with_keys(&mut |rows| selector.select_all_keys(rows));
    }

    fn activate(&mut self, row: usize) {
        if let (Some(f), Some(key)) = (self.on_activate.clone(), self.engine.key(row)) {
            f(&key);
        }
    }

    fn menu(&mut self, cx: &mut Cx<'_>, row: usize, at: Point) -> bool {
        let Some(open) = self.menu else {
            return false;
        };
        let Some(Answer::Menu(items)) = self.items.ask(row, Ask::Menu) else {
            return false;
        };
        open(cx, items, at);
        true
    }

    fn has_views(&self) -> bool {
        self.items.has_views()
    }

    fn height(&self, row: usize) -> Option<f64> {
        match self.items.ask(row, Ask::Height)? {
            Answer::Height(height) => Some(height),
            _ => None,
        }
    }

    fn has_heights(&self) -> bool {
        self.items.has_heights()
    }

    fn near(&mut self, rows: Range<usize>) {
        self.engine.ensure_range(rows);
    }

    fn take_fold(&mut self) -> Option<Box<dyn PaneFold>> {
        self.fold.take()
    }

    fn take_reorder(&mut self) -> Option<Box<dyn PaneReorder>> {
        self.reorder.take()
    }

    fn retry(&self) -> Retry {
        let engine = self.engine.clone();
        Rc::new(move || engine.retry())
    }
}

/// A keyed list of one column. Create with [`list`].
///
/// In boxes, so that a chain of modifiers moves two pointers.
pub struct List<T: 'static, K: 'static> {
    items: Box<Items<T, K>>,
    plain: Box<Plain<K>>,
}

type MakeEngine<T, K> = Box<dyn FnOnce(Rules<T>) -> Engine<T, K>>;

/// What was said about a list that names its item type.
struct Items<T: 'static, K: 'static> {
    engine: MakeEngine<T, K>,
    rules: Rules<T>,
    /// Only `.filter_text(..)` links the search.
    matcher: Option<MakeMatcher<T>>,
    rows: Rows<T, K>,
}

// For the modifiers every view has.
impl<T, K> std::ops::Deref for List<T, K> {
    type Target = Plain<K>;

    fn deref(&self) -> &Plain<K> {
        &self.plain
    }
}

impl<T, K> std::ops::DerefMut for List<T, K> {
    fn deref_mut(&mut self) -> &mut Plain<K> {
        &mut self.plain
    }
}

/// What was said about a list without naming its item type, so that the code
/// which reads it is compiled once for each key type.
#[doc(hidden)]
pub struct Plain<K: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    selected: Option<Binding<Option<K>>>,
    many: Option<Selection<K>>,
    collapsible: Option<MakeFold<K>>,
    search: Option<(Search<K>, ReactiveProp<String>)>,
    /// Only `.immutable_rows()` links the memory of matches.
    immutable: Option<fn(&Keyed<K>)>,
    /// Only `.shown_into(..)` links the count.
    shown: Option<crate::engine::ShownInto<K>>,
    checkboxes: bool,
    on_activate: Option<Activate<K>>,
    menu: Option<OpenMenu>,
    status: StatusViews,
    handle: Option<ScrollHandle>,
    reorder: Option<list_reorder::Make<K>>,
    reorder_any_view: bool,
    open: Option<fn() -> Box<dyn PaneOpen>>,
    style: PaneStyle,
}

impl<K> Plain<K> {
    #[inline(never)]
    fn new() -> Box<Self> {
        Box::new(Self {
            modifiers: Default::default(),
            selected: None,
            many: None,
            collapsible: None,
            search: None,
            immutable: None,
            shown: None,
            checkboxes: false,
            on_activate: None,
            menu: None,
            status: StatusViews::default(),
            handle: None,
            reorder: None,
            reorder_any_view: false,
            open: None,
            style: PaneStyle::default(),
        })
    }
}

/// A keyed list over `source`: a `Vec` signal or memo, or a
/// [`remote`](crate::remote) loader. Only the rows in sight are built, so it
/// takes hundreds of thousands of items.
///
/// Rows show the text of [`label`](List::label), or a view of their own with
/// [`item`](List::item). Keys must be unique: a duplicate panics.
///
/// Up, Down, Page Up, Page Down, Home and End move the selection, typing jumps
/// to the label that starts with it, Enter or a double click activates. With
/// several allowed, Ctrl toggles, Shift selects a range, Space toggles the row
/// and Ctrl+A selects everything.
///
/// ```
/// use sagui_core::reactive::signal;
/// use sagui_widgets::list;
/// let people = signal(vec![(1u32, "Ada".to_owned())]);
/// let picked = signal(None::<u32>);
/// let view = list(people, |person| person.0)
///     .label(|person| &person.1)
///     .selected(picked);
/// ```
///
/// # Panics
///
/// When two items of a local source have the same key.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn list<T: 'static, K: Clone + Eq + Hash + 'static>(
    source: impl IntoSource<T> + 'static,
    key: impl Fn(&T) -> K + 'static,
) -> List<T, K> {
    List::new(Box::new(move |rules| Engine::new(source, key, rules)))
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> List<T, K> {
    #[inline(never)]
    fn new(engine: MakeEngine<T, K>) -> Self {
        Self {
            items: Box::new(Items {
                engine,
                rules: Rules::default(),
                matcher: None,
                rows: Rows::default(),
            }),
            plain: Plain::new(),
        }
    }

    common_modifiers!();
    common_size!();
    common_width!();
    common_height!();

    /// The text of a row, borrowed from the item. It is also the row's
    /// accessible name and what typing searches, so set it with
    /// [`item`](Self::item) too.
    #[inline(never)]
    pub fn label(self, f: impl Fn(&T) -> &str + 'static) -> Self {
        self.format_label(move |item| f(item).to_owned())
    }

    /// Like [`label`](Self::label) for computed text.
    #[inline(never)]
    pub fn format_label(mut self, f: impl Fn(&T) -> String + 'static) -> Self {
        self.items.rows.label = Some(Rc::new(f));
        self
    }

    /// Shows each row with a view of your own. It is built when the row comes
    /// into sight and gets a [`Row`] to read the item through, so that edits
    /// update it in place.
    ///
    /// The view is dropped when the row scrolls out of sight, with any state
    /// inside it (focus, a half typed draft, an open section). Keep what must
    /// last in your model, by key.
    ///
    /// Rows take the height of their view, at least the theme's row height.
    #[inline(never)]
    pub fn item<V: View + 'static>(mut self, f: impl Fn(Row<T>) -> V + 'static) -> Self {
        self.items.rows.view = Some(RowView::new(Rc::new(move |row, _: &K| f(row).boxed())));
        self
    }

    /// The height of each row. Default: the theme's row height, or the height
    /// of the [`item`](Self::item) view. Called for every item, not only the
    /// visible ones, when the data changes.
    #[inline(never)]
    pub fn row_height(mut self, f: impl Fn(&T) -> f64 + 'static) -> Self {
        self.items.rows.height = Some(Rc::new(f));
        self
    }

    /// The chosen key. Removing the item from a local source clears it; a
    /// filter does not.
    #[inline(never)]
    pub fn selected(mut self, value: impl Bind<Option<K>>) -> Self {
        self.plain.selected = Some(value.bind());
        self
    }

    /// Several chosen keys: a `Vec` keeps the order they were chosen in, a
    /// `HashSet` does not. With
    /// [`selected`](Self::selected) too, that one follows the last chosen row.
    #[inline(never)]
    pub fn selected_many<C: SelectedKeys<K>>(mut self, value: impl Bind<C>) -> Self {
        self.plain.many = Some(C::selection(value.bind()));
        self
    }

    /// A check box on every row, for [`selected_many`](Self::selected_many):
    /// a click, a tap or Space ticks or unticks the row without a modifier, and
    /// Shift adds a range. The keyboard moves without changing the selection.
    /// Without `selected_many` there are no boxes.
    #[inline(never)]
    pub fn checkboxes(mut self) -> Self {
        self.plain.checkboxes = true;
        self
    }

    /// The application promises that a row with the same key never changes, as
    /// in a log. What [`filter`](Self::filter) and
    /// [`filter_text`](Self::filter_text) said about a key is then remembered,
    /// so a write to the items asks about new keys only, and rows that stay are
    /// not read again. A change of a signal they read, or of the search text,
    /// asks again.
    ///
    /// If the promise is broken, a row that changed keeps the answer and the
    /// view of its old content: it may stay shown though it no longer matches,
    /// or stay hidden though it does. Give changed content a new key. The
    /// filter and the label must also depend on nothing but the row and
    /// signals.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::list;
    /// let lines = signal(vec![(1u64, "started".to_owned())]);
    /// let view = list(lines, |line| line.0)
    ///     .label(|line| &line.1)
    ///     .immutable_rows();
    /// ```
    #[inline(never)]
    pub fn immutable_rows(mut self) -> Self {
        self.plain.immutable = Some(Keyed::set_immutable);
        self
    }

    /// Writes the number of rows that [`filter`](Self::filter) and
    /// [`filter_text`](Self::filter_text) leave to `count`, those of closed
    /// groups included. For the total of a remote source use
    /// [`Remote::total_into`](crate::Remote::total_into).
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::list;
    /// let cities = signal(vec!["Recife".to_owned()]);
    /// let shown = signal(0);
    /// let view = list(cities, |city| city.clone())
    ///     .label(|city| city)
    ///     .shown_into(shown);
    /// ```
    #[inline(never)]
    pub fn shown_into(mut self, count: RwSignal<usize>) -> Self {
        self.plain.shown = Some((count, crate::engine::count_into));
        self
    }

    /// Rows that cannot be chosen. The keyboard skips them.
    #[inline(never)]
    pub fn disabled_if(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        self.items.rules.disabled = Some(Rc::new(f));
        self
    }

    /// Puts items with the same text under a heading that stays at the top while
    /// they scroll. A remote source is not reordered: it gets a heading wherever
    /// the text changes.
    #[inline(never)]
    pub fn group_by<S: Into<String>>(mut self, f: impl Fn(&T) -> S + 'static) -> Self {
        self.items.rules.group = Some(Grouping::new(Rc::new(move |item| f(item).into())));
        self
    }

    /// Lets the headings of [`group_by`](Self::group_by) close their group, by
    /// click, or from the keyboard: Up and Down reach them, Left closes, Right
    /// opens, Enter and Space toggle. All groups start open. Which are closed is
    /// kept here by group name, and selected rows in a closed group stay
    /// selected. Ctrl+A and Shift leave closed rows out. A remote source hides
    /// the loaded rows of a closed group; rows still to come show until they
    /// arrive.
    #[inline(never)]
    pub fn collapsible_groups(mut self) -> Self {
        self.plain.collapsible = Some(list_fold::install::<K>);
        self
    }

    /// Hairlines between rows.
    #[inline(never)]
    pub fn separators(mut self) -> Self {
        self.plain.style.separators = true;
        self
    }

    /// Hides local items the function rejects. Signals it reads are tracked. A
    /// remote source is not filtered.
    #[inline(never)]
    pub fn filter(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        self.items.rules.filter = Some(Rc::new(f));
        self
    }

    /// Lets the rows be moved, by drag (the whole selection, if the row is part
    /// of it), by finger after a long press, and with Alt+Up and Alt+Down. The
    /// list reports the move in keys and changes nothing itself: apply it to the
    /// items, for instance with [`crate::Reorder::apply`].
    ///
    /// Rows do not move while the list is filtered to fewer rows, grouped or
    /// remote, since what it shows is then not the order being changed. See
    /// [`List::reorder_in_any_view`].
    #[inline(never)]
    pub fn on_reorder(mut self, report: impl Fn(crate::Reorder<K>) + 'static) -> Self {
        self.plain.reorder = Some(list_reorder::plugin(Rc::new(report)));
        self
    }
    /// Lets `on_reorder` move rows while filtered, grouped or remote too. The
    /// target and side are then those on screen.
    #[inline(never)]
    pub fn reorder_in_any_view(mut self, any: bool) -> Self {
        self.plain.reorder_any_view = any;
        self
    }

    /// Shows the items whose [`label`](Self::label) has every word of `text`,
    /// in any order, ignoring case and accents, and marks a match. A new text scrolls to the top,
    /// empty text shows everything, and [`filter`](Self::filter) still applies.
    /// While there is text, closed groups show their matches, and they close
    /// again after. With a remote source the text is sent to the loader as
    /// [`Query::text`](crate::Query) instead.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::list;
    /// let cities = signal(vec!["Recife".to_owned()]);
    /// let typed = signal(String::new());
    /// let view = list(cities, |city| city.clone())
    ///     .label(|city| city)
    ///     .filter_text(typed);
    /// ```
    #[inline(never)]
    pub fn filter_text(mut self, text: impl IntoReactive<String>) -> Self {
        self.items.matcher = Some(matcher);
        self.plain.search = Some((search, text.into_reactive()));
        self
    }

    /// Enter or a double click on a row.
    #[inline(never)]
    pub fn on_activate(mut self, f: impl Fn(&K) + 'static) -> Self {
        self.plain.on_activate = Some(Rc::new(f));
        self
    }

    /// One click activates a row, which [`on_activate`](Self::on_activate) is
    /// told, as on a table: for a list that leads elsewhere. The pointer is a
    /// hand over the rows. A click with Ctrl or Shift only selects, a drag does
    /// nothing, and a button in a row keeps its press.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::list;
    /// let pages = signal(vec!["Ada".to_owned()]);
    /// let view = list(pages, |name| name.clone())
    ///     .label(|name| name)
    ///     .on_activate(|name| println!("open {name}"))
    ///     .activate_on_click();
    /// ```
    #[inline(never)]
    pub fn activate_on_click(mut self) -> Self {
        self.plain.open = Some(click_open);
        self
    }

    /// A context menu for a row, on right click, the menu key or Shift+F10. The
    /// row is selected first if it was not.
    #[inline(never)]
    pub fn row_menu(mut self, f: impl Fn(&T) -> Vec<MenuItem> + 'static) -> Self {
        self.items.rows.menu = Some(Rc::new(f));
        self.plain.menu = Some(|cx, items, at| {
            if !items.is_empty() {
                cx.popup(popup_menu(items)).anchor(at).gap(0.).open();
            }
        });
        self
    }

    /// Shown when there are no rows. Default: a localized "No items".
    #[inline(never)]
    pub fn empty<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.plain.status.empty = Some(Rc::new(move || f().boxed()));
        self
    }

    /// Shown while a [`remote`](crate::remote) source loads, in place of the
    /// rows or after them. Default: a localized "Loading".
    #[inline(never)]
    pub fn loading<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.plain.status.loading = Some(Rc::new(move || f().boxed()));
        self
    }

    /// Shown when loading failed, with the message (localized when the loader
    /// gave none) and a function that tries again. Default: the message and a
    /// Retry button.
    #[inline(never)]
    pub fn failed<V: View + 'static>(
        mut self,
        f: impl Fn(String, Rc<dyn Fn()>) -> V + 'static,
    ) -> Self {
        self.plain.status.failed = Some(Rc::new(move |message, retry| f(message, retry).boxed()));
        self
    }

    /// Stays at the end while new rows arrive, as a log does. It stops when the
    /// user scrolls up, and starts again when they come back to the end or
    /// [`scroll_to_bottom`](ScrollHandle::scroll_to_bottom) is called.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::list;
    /// let lines = signal(vec![(1u64, "started".to_owned())]);
    /// let view = list(lines, |line| line.0)
    ///     .label(|line| &line.1)
    ///     .follow_end(true);
    /// ```
    #[inline(never)]
    pub fn follow_end(mut self, follow: bool) -> Self {
        self.plain.style.follow_end = follow;
        self
    }

    /// As tall as its rows, up to `rows` of them, instead of a height of its
    /// own. More rows scroll. A group header counts as a row, and an empty list
    /// is tall enough for what it says. A height the list is given, or a lower
    /// limit of its parent, still wins.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::list;
    /// let few = signal(vec![1u32, 2]);
    /// let view = list(few, |n| *n).format_label(u32::to_string).max_rows(8);
    /// ```
    #[inline(never)]
    pub fn max_rows(mut self, rows: usize) -> Self {
        self.plain.style.max_rows = Some(rows);
        self
    }

    /// Removes the border, background and rounded corners, for a list inside a
    /// card. A focus ring still shows for the keyboard.
    ///
    /// ```
    /// use sagui_core::reactive::signal;
    /// use sagui_widgets::list;
    /// let few = signal(vec![1u32, 2]);
    /// let view = list(few, |n| *n).format_label(u32::to_string).frameless();
    /// ```
    #[inline(never)]
    pub fn frameless(mut self) -> Self {
        self.plain.style.frameless = true;
        self
    }

    /// Lets the app read and move the position, and
    /// [`scroll_to_key`](ScrollHandle::scroll_to_key).
    #[inline(never)]
    pub fn scroll_handle(mut self, handle: ScrollHandle) -> Self {
        self.plain.handle = Some(handle);
        self
    }
}

/// Whether a row has the text searched for.
fn matcher<T: 'static>(label: Option<Label<T>>) -> Matcher<T> {
    let finder = std::cell::RefCell::new(crate::fold::Finder::default());
    Rc::new(move |item, text| {
        let label = label.as_ref().map(|label| label(item));
        finder.borrow_mut().matches(text, label)
    })
}

/// The part of the search that is the same for every item type. Call once the
/// matcher is set.
fn search<K: Clone + Eq + Hash + 'static>(data: &mut ListData<K>, source: ReactiveProp<String>) {
    let engine = data.engine.clone();
    engine.set_narrowing();
    let query = signal(String::new());
    data.query = Some(query);
    data.mark = Some(crate::fold::find);
    let mut text = String::new();
    Effect::new(move || {
        source.update(&mut text);
        let text = text.trim();
        reactive::untracked(|| {
            // First, so that closed groups know there is a search.
            query.set_if_changed(text.to_owned());
            engine.set_text(text);
        });
    });
    // Text there from the start is asked for at once, not after a pause.
    data.engine.want(true);
}

/// [`Items`] for the code that builds a list, which is compiled once for each key
/// type.
trait MakeRows<K> {
    fn rows(self: Box<Self>) -> Box<dyn RowItems<K>>;
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> MakeRows<K> for Items<T, K> {
    fn rows(self: Box<Self>) -> Box<dyn RowItems<K>> {
        let this = *self;
        let (mut rules, mut rows) = (this.rules, this.rows);
        rows.disabled = rules.disabled.clone();
        rules.matcher = this.matcher.map(|make| make(rows.label.clone()));
        let engine = (this.engine)(rules);
        Box::new(ListItems { engine, rows })
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> View for List<T, K> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        build(tree, self.plain, self.items)
    }
}

#[inline(never)]
fn build<K: Clone + Eq + Hash + 'static>(
    tree: &mut UiTree,
    mut plain: Box<Plain<K>>,
    items: Box<dyn MakeRows<K>>,
) -> NodeId {
    tree.mount(move |tree| finish(tree, &mut plain, items.rows()))
}

/// Makes the pane around `items`.
fn finish<K: Clone + Eq + Hash + 'static>(
    tree: &mut UiTree,
    plain: &mut Plain<K>,
    items: Box<dyn RowItems<K>>,
) -> NodeId {
    let engine = items.engine().clone();
    if let Some(immutable) = plain.immutable {
        immutable(&engine);
    }
    let checks = plain.checkboxes && plain.many.is_some();
    let (selection, last) = match (plain.many.take(), plain.selected.take()) {
        (Some(many), last) => (Some(many), last),
        (None, single) => (single.map(Selection::Single), None),
    };
    let mut data = ListData::new(items, selection);
    data.last = last;
    data.checks = checks;
    if let Some((search, text)) = plain.search.take() {
        search(&mut data, text);
    }
    data.fold = plain
        .collapsible
        .map(|make| make(engine.clone(), data.query));
    engine.start();
    // Once the search is in place: counting asks what matches.
    if let Some((count, watch)) = plain.shown {
        watch(engine.clone(), count);
    }
    data.on_activate = plain.on_activate.take();
    data.open = plain.open.map(|make| make());
    data.menu = plain.menu;
    data.reorder = plain
        .reorder
        .take()
        .map(|make| make(tree, engine, plain.reorder_any_view));
    let style = std::mem::take(&mut plain.style);
    let status = std::mem::take(&mut plain.status);
    let id = ListPane::insert(tree, Box::new(data), style, status, plain.handle.take());
    std::mem::take(&mut plain.modifiers).apply(tree, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_dropdown_pane_highlights_without_selecting_and_fits_its_rows() {
        let source = signal((0..100u32).collect::<Vec<_>>());
        let selected = signal(Some(40u32));
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let log = chosen.clone();
        let mut tree = UiTree::new();
        let root = tree.mount(|tree| {
            let engine = Engine::new(source, |n: &u32| *n, Rules::default());
            engine.start();
            let rows = Rows {
                label: Some(Rc::new(|n: &u32| n.to_string())),
                ..Rows::default()
            };
            let items = ListItems { engine, rows };
            let selection = Selection::Single(selected.bind());
            let mut data = ListData::new(Box::new(items), Some(selection));
            data.on_activate = Some(Rc::new(move |n: &u32| log.borrow_mut().push(*n)));
            let style = PaneStyle {
                picker: Some(Picker::new(8)),
                separators: false,
                bare: false,
                ..PaneStyle::default()
            };
            ListPane::insert(tree, Box::new(data), style, StatusViews::default(), None)
        });
        tree.set_root(root);
        tree.process_reactive_updates();
        let theme = tree.theme();
        let height = tree.measure_desired(Size::new(300., 1000.)).height;
        let row = f64::from(theme.floating.row_height);
        assert_eq!(height, 8. * row + 2. * f64::from(theme.floating.padding));
        tree.layout(Size::new(300., height));

        let press = |tree: &mut UiTree, key| {
            tree.dispatch_event(&Event::KeyDown {
                key,
                modifiers: Modifiers::empty(),
            });
            tree.layout(Size::new(300., height));
        };
        #[cfg(feature = "a11y")]
        assert!(
            tree.semantics().iter().any(|n| n.name() == "40"),
            "it opens at the selection"
        );
        // Keys work without the focus, which stays with the field.
        press(&mut tree, Key::Down);
        press(&mut tree, Key::Down);
        assert_eq!(
            selected.get(),
            Some(40),
            "the highlight is not the selection"
        );
        press(&mut tree, Key::Enter);
        assert_eq!(selected.get(), Some(42));
        assert_eq!(*chosen.borrow(), [42]);
        #[cfg(feature = "a11y")]
        {
            let shown = tree.semantics();
            assert!(shown.iter().any(|n| n.current && n.name() == "42"));
            assert!(shown.len() <= 11, "{}", shown.len());
        }
        assert_eq!(tree.focused(), None);
        // A search that drops the highlighted row highlights the first match.
        source.update(|rows| rows.retain(|n| *n < 10));
        tree.process_reactive_updates();
        tree.layout(Size::new(300., height));
        press(&mut tree, Key::Enter);
        assert_eq!(selected.get(), Some(0));
    }

    #[test]
    fn enter_ticks_one_more_in_a_multiple_dropdown() {
        let source = signal((0..5u32).collect::<Vec<_>>());
        let many = signal(vec![3u32]);
        let mut tree = UiTree::new();
        let root = tree.mount(|tree| {
            let engine = Engine::new(source, |n: &u32| *n, Rules::default());
            engine.start();
            let selection = Selection::Several(Box::new(many.bind()));
            let items = Box::new(ListItems {
                engine,
                rows: Rows::default(),
            });
            let data = ListData::new(items, Some(selection));
            let style = PaneStyle {
                picker: Some(Picker::new(8)),
                separators: false,
                bare: false,
                ..PaneStyle::default()
            };
            ListPane::insert(tree, Box::new(data), style, StatusViews::default(), None)
        });
        tree.set_root(root);
        tree.layout(Size::new(300., 300.));
        for key in [Key::Home, Key::Enter] {
            tree.dispatch_event(&Event::KeyDown {
                key,
                modifiers: Modifiers::empty(),
            });
            tree.layout(Size::new(300., 300.));
        }
        assert_eq!(many.get(), [3, 0]);
    }
}
