//! `list`: keyed, virtualized rows over the shared data engine.
//!
//! `List<T, K>` is a thin builder. Everything that draws and reacts to input is
//! [`ListPane`], which sees the items only through [`ListModel`], so dropdowns
//! can show the same pane.

use crate::{
    engine::{Engine, IntoSource, Move, Row, Selection, Selector, Status, TypeAhead, step},
    menu::{MenuItem, popup_menu},
    rich_text::{TextTrimming, trim_line},
    scroll::{RowKey, ScrollHandle},
    virtual_rows::{Built, RowViews, VirtualRows},
};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::{
    event::{Event, Key, Modifiers, MouseButton, Propagation},
    geometry::{BoxConstraints, Point, Rect, RoundedRect, Size},
    id::{NodeId, SignalId},
    localization::{Localization, Message},
    reactive::{self, Bind, Binding, signal},
    render::PaintCx,
    style::{FontSpec, Theme},
    tree::{AnyView, ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget},
};
use std::{cell::Cell, collections::HashSet, hash::Hash, ops::Range, rc::Rc};

type Label<T> = Rc<dyn Fn(&T) -> String>;
type ItemView<T> = Rc<dyn Fn(Row<T>) -> AnyView>;
type Predicate<T> = Rc<dyn Fn(&T) -> bool>;
type Menu<T> = Rc<dyn Fn(&mut Cx<'_>, &T, Point)>;
type Retry = Rc<dyn Fn()>;
type Height<T> = Rc<dyn Fn(&T) -> f64>;
type Activate<K> = Rc<dyn Fn(&K)>;
type Group<T> = Rc<dyn Fn(&T) -> String>;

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
    pub removed: FxHashSet<u64>,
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
}

/// Custom looks for the states without rows. `None` uses the localized default.
#[derive(Default)]
pub(crate) struct StatusViews {
    pub empty: Option<Rc<dyn Fn() -> AnyView>>,
    pub loading: Option<Rc<dyn Fn() -> AnyView>>,
    pub failed: Option<Rc<dyn Fn(String, Retry) -> AnyView>>,
}

/// A pane inside a dropdown: the keyboard stays with the opener, whose popup
/// hands it the arrows, and the highlight is not the selection.
#[derive(Clone, Copy)]
pub(crate) struct Picker {
    /// Rows shown before it scrolls.
    pub max_rows: usize,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PaneStyle {
    pub picker: Option<Picker>,
    /// Hairlines between rows.
    pub separators: bool,
}

#[derive(Clone, PartialEq)]
enum Shown {
    Empty,
    Loading,
    Failed(String),
}

struct Fitted {
    full: String,
    width: f64,
    shown: String,
}

/// The non-generic list widget.
pub(crate) struct ListPane {
    model: Box<dyn ListModel>,
    rows: VirtualRows,
    style: PaneStyle,
    views: StatusViews,
    groups: Vec<(usize, Rc<str>)>,
    /// What the row sizes were computed for, to redo them only on change.
    sized: Option<(u64, f64)>,
    version: u64,
    hover: Option<usize>,
    /// The highlight was last moved by keyboard.
    keyboard: bool,
    type_ahead: TypeAhead,
    fitted: FxHashMap<u64, Fitted>,
    /// Size of a sample string. It changes with the text service and scale.
    probe: Size,
    /// Width of the painted status text.
    status_width: f64,
    status: Option<(Shown, Option<NodeId>)>,
    /// Position of the status view among the children.
    status_child: usize,
    row_height: f64,
    /// `NoItems`, `Loading`, `LoadFailed`.
    texts: [String; 3],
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
        let texts = [Message::NoItems, Message::Loading, Message::LoadFailed].map(|m| {
            match tree.language_tag() {
                Some(_) => tree.localization().message(m).to_owned(),
                None => String::new(),
            }
        });
        let pane = ListPane {
            model,
            rows: VirtualRows::new(false, handle),
            style,
            views,
            groups: Vec::new(),
            sized: None,
            version: 1,
            hover: None,
            keyboard: false,
            type_ahead: TypeAhead::new(),
            fitted: FxHashMap::default(),
            probe: Size::ZERO,
            status_width: 0.,
            status: None,
            status_child: usize::MAX,
            row_height: 1.,
            texts,
        };
        tree.insert_widget(pane, Default::default())
    }

    fn frame_padding(theme: &Theme) -> f64 {
        f64::from(theme.floating.padding)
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
        self.rows.padding = f64::from(theme.row.padding_x);
        self.rows.min_extent = row_height;
        self.rows.margin = f64::from(theme.metrics.gap_label);
        let len = self.model.len();
        let heights = self.model.has_heights();
        self.rows.measured = self.model.has_views() && !heights;
        if !heights && !self.rows.measured {
            self.rows.set_uniform(len, row_height);
        } else if self.sized != Some((self.version, row_height)) {
            let model = &self.model;
            self.rows.set_sizes(len, row_height, |row| {
                if heights { model.height(row) } else { None }
            });
            self.sized = Some((self.version, row_height));
        }
    }

    fn wanted_status(&self) -> Option<Shown> {
        let status = self.model.status();
        if self.model.len() == 0 {
            Some(match status {
                Status::Loading | Status::LoadingMore => Shown::Loading,
                Status::Failed(message) => Shown::Failed(message),
                Status::Idle | Status::Ready => Shown::Empty,
            })
        } else {
            match status {
                Status::LoadingMore => Some(Shown::Loading),
                Status::Failed(message) => Some(Shown::Failed(message)),
                _ => None,
            }
        }
    }

    fn failed_text(&self, message: &str) -> String {
        if message.is_empty() {
            self.texts[2].clone()
        } else {
            message.to_owned()
        }
    }

    /// Mounts the view of the current state, if it has one.
    fn update_status(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let wanted = self.wanted_status();
        if self.status.as_ref().map(|(shown, _)| shown) == wanted.as_ref() {
            return;
        }
        let Some(shown) = wanted else {
            self.status = None;
            return;
        };
        let gap = f64::from(cx.theme().metrics.gap_label);
        let view = match &shown {
            Shown::Empty => self
                .views
                .empty
                .as_ref()
                .map(|make| cx.mount_child(&**make)),
            Shown::Loading => self
                .views
                .loading
                .as_ref()
                .map(|make| cx.mount_child(&**make)),
            Shown::Failed(message) => {
                let message = self.failed_text(message);
                let retry = self.model.retry();
                Some(match &self.views.failed {
                    Some(make) => cx.mount_child(|| make(message, retry)),
                    None => cx.mount_child(|| default_failed(message, retry, gap)),
                })
            }
        };
        self.status = Some((shown, view));
    }

    /// The text painted for a state without a view of its own.
    fn status_text(&self) -> Option<&str> {
        match &self.status {
            Some((Shown::Empty, None)) => Some(&self.texts[0]),
            Some((Shown::Loading, None)) => Some(&self.texts[1]),
            _ => None,
        }
    }

    fn status_text_rect(&self) -> Rect {
        if self.model.len() > 0 {
            self.rows.footer_rect()
        } else {
            self.rows.viewport
        }
    }

    fn fit_text(&mut self, cx: &mut TreeLayoutCx<'_>) {
        let theme = cx.theme();
        let size = f64::from(theme.typography.body.size);
        let padding = f64::from(theme.row.padding_x);
        let probe = cx.measure_text("Ag...", size);
        if probe != self.probe {
            self.probe = probe;
            self.fitted.clear();
        }
        if self.model.has_views() {
            return;
        }
        let mut previous = std::mem::take(&mut self.fitted);
        for row in self.rows.realized.clone() {
            let Some(full) = self.model.label(row) else {
                continue;
            };
            let width = (self.rows.item_rect(row).width() - 2. * padding).max(0.);
            let id = self.model.id(row);
            let fitted = match previous.remove(&id) {
                Some(fitted) if fitted.width == width && fitted.full == full => fitted,
                _ => {
                    let measure = |s: &str| cx.measure_text(s, size).width;
                    let shown = trim_line(&full, width, TextTrimming::CharacterEllipsis, &measure);
                    Fitted { full, width, shown }
                }
            };
            self.fitted.insert(id, fitted);
        }
    }

    fn reveal_cursor(&mut self) {
        if let Some(row) = self.model.cursor() {
            self.rows.reveal(row);
        }
    }

    /// Moves the highlight. In a list, the selection goes with it.
    fn go(&mut self, row: usize, modifiers: Modifiers) {
        let range = modifiers.contains(Modifiers::SHIFT);
        let keep = modifiers.intersects(Modifiers::CTRL | Modifiers::META);
        if self.style.picker.is_none() && !(self.model.multiple() && keep && !range) {
            self.model.choose(row, keep, range);
        }
        self.model.set_cursor(row);
        self.keyboard = true;
        self.rows.reveal(row);
    }

    fn step_to(&mut self, by: Move) -> Option<usize> {
        let model = &self.model;
        step(model.cursor(), by, self.rows.page(), model.len(), |row| {
            model.enabled(row)
        })
    }

    /// Returns whether the key was taken.
    fn key(&mut self, cx: &mut Cx<'_>, key: Key, modifiers: Modifiers) -> bool {
        let picker = self.style.picker.is_some();
        let by = match key {
            Key::Up => Some(Move::Up),
            Key::Down => Some(Move::Down),
            Key::PageUp => Some(Move::PageUp),
            Key::PageDown => Some(Move::PageDown),
            Key::Home => Some(Move::Home),
            Key::End => Some(Move::End),
            _ => None,
        };
        if let Some(by) = by {
            if let Some(row) = self.step_to(by) {
                self.go(row, modifiers);
            }
            return true;
        }
        let cursor = self.model.cursor().filter(|&row| self.model.enabled(row));
        match key {
            Key::Enter => {
                if let Some(row) = cursor {
                    if picker || !self.model.selected(row) {
                        let toggle = picker && self.model.multiple();
                        self.model.choose(row, toggle, false);
                    }
                    self.activate(cx, row);
                }
                true
            }
            // A dropdown leaves Space and letters to the field that owns it.
            Key::Space if !picker => {
                if let Some(row) = cursor {
                    self.model.choose(row, self.model.multiple(), false);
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
        self.model.activate(row);
        if self.style.picker.is_some() && !self.model.multiple() {
            cx.choose_popup();
        }
    }
}

pub(crate) fn default_failed(message: String, retry: Retry, gap: f64) -> AnyView {
    crate::vstack((
        crate::label(message),
        crate::localized_button(Message::Retry).on_click(move || retry()),
    ))
    .gap(gap)
    .align(sagui_core::style::Alignment::Center)
    .boxed()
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
        for (text, message) in
            self.texts
                .iter_mut()
                .zip([Message::NoItems, Message::Loading, Message::LoadFailed])
        {
            *text = localization.message(message).to_owned();
        }
        // A failed view holds a localized text.
        self.status = None;
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (_, mut dependencies) = self.rows.poll();
        let (_, more) = reactive::track_reads(|| {
            let synced = self.model.sync();
            if synced.data {
                self.version += 1;
                self.rows.touch(&synced.removed);
                self.groups = self.model.groups();
                self.rows.groups = self.groups.iter().map(|(row, _)| *row).collect();
                self.hover = self.hover.filter(|&row| row < self.model.len());
            }
            // A dropdown highlights a row for Enter to take, and opens at it.
            if synced.data && self.style.picker.is_some() {
                if self.model.cursor().is_none()
                    && let Some(row) = self.step_to(Move::Home)
                {
                    self.model.set_cursor(row);
                }
                self.reveal_cursor();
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
        let height = match self.style.picker {
            Some(picker) => {
                self.configure(&theme);
                let rows = if self.model.len() == 0 {
                    self.row_height
                } else {
                    self.rows
                        .content()
                        .min(picker.max_rows as f64 * self.row_height)
                };
                rows + 2. * Self::frame_padding(&theme)
            }
            None => 200.,
        };
        constraints.constrain(Size::new(220., height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let padding = Self::frame_padding(&theme);
        let viewport = bounds.inset(-padding);
        self.configure(&theme);
        self.update_status(cx);
        let status = self.status.as_ref().and_then(|(shown, view)| {
            let footer = self.model.len() > 0;
            view.map(|id| (id, footer, shown.clone()))
        });
        let mut size = Size::ZERO;
        self.rows.footer = 0.;
        if let Some((id, footer, _)) = &status {
            let width = if *footer { viewport.width() } else { 0. };
            size = cx.measure_child(
                *id,
                BoxConstraints::new(
                    Size::new(width, 0.),
                    Size::new(viewport.width(), viewport.height().max(0.)),
                ),
            );
            if *footer {
                self.rows.footer = size.height;
            }
        } else if self.model.len() > 0 && self.status.is_some() {
            self.rows.footer = self.row_height;
        }
        let model: &mut dyn ListModel = &mut *self.model;
        let mut ids = self.rows.layout(cx, viewport, model);
        self.status_child = usize::MAX;
        if let Some((id, footer, _)) = status {
            let rect = if footer {
                self.rows.footer_rect()
            } else {
                Rect::from_origin_size(
                    Point::new(
                        viewport.center().x - size.width * 0.5,
                        viewport.center().y - size.height * 0.5,
                    ),
                    size,
                )
            };
            cx.arrange_child(id, rect);
            self.status_child = ids.len();
            ids.push(id);
        }
        cx.realize(ids);
        self.fit_text(cx);
        let body = f64::from(theme.typography.body.size);
        self.status_width = self
            .status_text()
            .map_or(0., |text| cx.measure_text(text, body).width);
        // Painted text follows the items even when nothing moved.
        cx.request_paint();
        self.model.near(self.rows.realized.clone());
    }

    fn child_clip(&self, _: Rect, child: usize) -> Option<ChildClip> {
        Some(ChildClip::rect(if child == self.status_child {
            self.rows.viewport
        } else {
            self.rows.clip()
        }))
    }

    fn hit_test_overlay(&self, _: Rect, position: Point) -> bool {
        // The scrollbar, and a stuck header that covers the rows under it.
        self.rows.on_scrollbar(position)
            || (self.rows.viewport.contains(position) && !self.rows.clip().contains(position))
    }

    fn claims_touch_drag(&self, position: Point, _: f64, _: f64, _: Rect) -> bool {
        self.rows.on_thumb(position)
    }

    fn scroll_to_rect(&mut self, viewport: Rect, target: Rect) -> bool {
        self.rows.scroll_to_rect(viewport, target)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let (colors, typography) = (theme.colors, theme.typography);
        let picker = self.style.picker.is_some();
        // A dropdown is already a surface.
        if !picker {
            let frame = RoundedRect::from_rect(bounds, f64::from(theme.container.radius));
            cx.fill_rounded_rect(frame, colors.surface);
            let edge = if state.contains(NodeFlags::FOCUS_VISIBLE) {
                colors.focus_ring
            } else {
                colors.hairline
            };
            cx.stroke_rounded_rect(frame, edge, 1.);
        }
        let focused = picker || state.contains(NodeFlags::FOCUSED);
        let ring = !picker && state.contains(NodeFlags::FOCUS_VISIBLE) || picker && self.keyboard;
        let size = f64::from(typography.body.size);
        let padding = f64::from(theme.row.padding_x);
        let cursor = self.model.cursor();
        cx.with_clip(self.rows.clip(), |cx| {
            for row in self.rows.realized.clone() {
                let rect = self.rows.item_rect(row);
                let selected = self.model.selected(row);
                let enabled = self.model.enabled(row);
                let highlighted = self.hover == Some(row) || picker && cursor == Some(row);
                crate::chrome::row(cx, rect, focused, selected, highlighted && enabled);
                if ring && cursor == Some(row) {
                    let width = f64::from(theme.button.focus_width);
                    cx.stroke_rounded_rect(
                        RoundedRect::from_rect(
                            rect.inset(-width * 0.5),
                            f64::from(theme.row.radius),
                        ),
                        colors.focus_ring,
                        width,
                    );
                }
                let grouped = self.groups.binary_search_by_key(&row, |g| g.0).is_ok();
                if self.style.separators && row > 0 && !grouped {
                    cx.fill_rect(
                        Rect::new(rect.x0 + padding, rect.y0, rect.x1 - padding, rect.y0 + 1.),
                        colors.hairline,
                    );
                }
                if self.model.has_views() {
                    continue;
                }
                let Some(full) = self.model.label(row) else {
                    // A row still on its way.
                    let bar = Rect::new(
                        rect.x0 + padding,
                        rect.center().y - size * 0.25,
                        rect.x0 + padding + rect.width() * 0.4,
                        rect.center().y + size * 0.25,
                    );
                    cx.fill_rounded_rect(RoundedRect::from_rect(bar, size * 0.25), colors.hover);
                    continue;
                };
                let text = match self.fitted.get(&self.model.id(row)) {
                    Some(fitted) if fitted.full == full => fitted.shown.clone(),
                    _ => full,
                };
                let color = if enabled && !state.contains(NodeFlags::DISABLED) {
                    colors.text
                } else {
                    colors.disabled_text
                };
                cx.draw_text(
                    text,
                    Point::new(rect.x0 + padding, rect.center().y - self.probe.height * 0.5),
                    size,
                    color,
                );
            }
        });
        if let Some(text) = self.status_text() {
            let rect = self.status_text_rect();
            cx.with_clip(self.rows.viewport, |cx| {
                cx.draw_text(
                    text.to_owned(),
                    Point::new(
                        rect.center().x - self.status_width * 0.5,
                        rect.center().y - self.probe.height * 0.5,
                    ),
                    size,
                    colors.muted,
                );
            });
        }
    }

    fn paint_overlay(&self, cx: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {
        let theme = *cx.theme();
        let (colors, label) = (theme.colors, theme.typography.label);
        let surface = if self.style.picker.is_some() {
            colors.surface_raised
        } else {
            colors.surface
        };
        let padding = f64::from(theme.row.padding_x);
        cx.with_clip(self.rows.viewport, |cx| {
            for (group, rect) in self.rows.headers() {
                cx.fill_rect(rect, surface);
                if group > 0 {
                    cx.fill_rect(
                        Rect::new(rect.x0, rect.y0, rect.x1, rect.y0 + 1.),
                        colors.hairline,
                    );
                }
                cx.draw_text_styled(
                    self.groups[group].1.to_string(),
                    Point::new(
                        rect.x0 + padding,
                        rect.center().y - f64::from(label.line_height) * 0.5,
                    ),
                    f64::from(label.size),
                    FontSpec::new(Default::default(), label.weight),
                    colors.muted,
                );
            }
        });
        self.rows.paint_scrollbar(cx);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, state: NodeFlags) -> Propagation {
        if let Some(taken) = self.rows.event(cx, event) {
            self.hover = None;
            return taken;
        }
        let picker = self.style.picker.is_some();
        match *event {
            Event::PointerMove { pos, .. } => {
                let hover = self.rows.item_at(pos);
                if hover != self.hover {
                    self.hover = hover;
                    if let Some(row) = hover.filter(|&row| picker && self.model.enabled(row)) {
                        self.model.set_cursor(row);
                        self.keyboard = false;
                    }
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
                    return Propagation::Continue;
                };
                if !self.model.enabled(row) {
                    return Propagation::Stop;
                }
                self.keyboard = false;
                self.model.set_cursor(row);
                if button == MouseButton::Right {
                    if !self.model.selected(row) {
                        self.model.choose(row, false, false);
                    }
                    self.model.menu(cx, row, pos);
                } else {
                    let multiple = self.model.multiple();
                    let toggle = modifiers.intersects(Modifiers::CTRL | Modifiers::META)
                        // Ticking several in a dropdown needs no Ctrl.
                        || picker && multiple;
                    self.model
                        .choose(row, toggle, modifiers.contains(Modifiers::SHIFT));
                    if picker || click_count == 2 {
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
                let model = &self.model;
                let found = self
                    .type_ahead
                    .push(typed, model.cursor(), model.len(), |row| {
                        model.label(row).filter(|_| model.enabled(row))
                    });
                if let Some(row) = found {
                    self.go(row, Modifiers::empty());
                    cx.request_layout();
                }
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
        if let Some(text) = self.status_text() {
            let mut node = Node::new(Role::Status);
            node.set_label(text.to_owned());
            node.set_disabled();
            nodes.push(SemanticChild::new("status", self.rows.viewport, node));
        }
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
            node.set_position_in_set(row + 1);
            node.set_size_of_set(total);
            if self.model.enabled(row) {
                node.add_action(Action::Click);
            } else {
                node.set_disabled();
            }
            let mut child = SemanticChild::new(format!("row:{}", self.model.id(row)), rect, node);
            child.current = cursor == Some(row);
            child.parent = group.map(|group| format!("group:{group}"));
            nodes.push(child);
        }
        nodes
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

/// The items of a [`List`]: the engine, the selection and the row callbacks.
pub(crate) struct ListData<T: 'static, K: 'static> {
    pub(crate) engine: Engine<T, K>,
    pub(crate) selector: Selector<K>,
    /// Follows the last chosen row next to a multiple selection.
    pub(crate) last: Option<Binding<Option<K>>>,
    pub(crate) label: Option<Label<T>>,
    pub(crate) view: Option<ItemView<T>>,
    pub(crate) heights: Option<Height<T>>,
    pub(crate) disabled: Option<Predicate<T>>,
    pub(crate) on_activate: Option<Activate<K>>,
    pub(crate) menu: Option<Menu<T>>,
    pub(crate) cursor: Option<K>,
    /// The single selection the cursor last followed.
    pub(crate) followed: Option<K>,
    pub(crate) revision: u64,
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> ListData<T, K> {
    pub fn new(engine: Engine<T, K>, selection: Option<Selection<K>>) -> Self {
        let selection = selection.unwrap_or_else(|| Selection::Single(signal(None::<K>).bind()));
        Self {
            engine,
            selector: Selector::new(selection),
            last: None,
            label: None,
            view: None,
            heights: None,
            disabled: None,
            on_activate: None,
            menu: None,
            cursor: None,
            followed: None,
            revision: 0,
        }
    }

    fn key(&self, row: usize) -> Option<K> {
        self.engine.with(|rows| rows.key(row).cloned())
    }

    fn item<R>(&self, row: usize, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.engine.with(|rows| rows.item(row).map(f))
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> RowViews for ListData<T, K> {
    fn id(&self, row: usize) -> u64 {
        // A row that is not loaded has no key: its position stands in.
        self.engine
            .with(|rows| rows.key(row).map(|key| key_id(key)))
            .unwrap_or_else(|| key_id(&(row, "not loaded")))
    }

    fn mount(&mut self, row: usize, cx: &mut TreeLayoutCx<'_>) -> Option<Built> {
        let make = self.view.clone()?;
        let key = self.key(row)?;
        let engine = self.engine.clone();
        let disabled = self.disabled.clone();
        let handle = Cell::new(None);
        let node = cx.mount_child(|| {
            let item = engine.row(key);
            handle.set(Some(item));
            let view = make(item);
            match disabled {
                Some(off) => view
                    .disabled_when(move || item.try_with(|item| off(item)).unwrap_or(false))
                    .boxed(),
                None => view,
            }
        });
        let touch = handle.get().map(|item: Row<T>| {
            let touch: Box<dyn Fn()> = Box::new(move || item.touch());
            touch
        });
        Some(Built { node, touch })
    }

    fn find(&self, key: RowKey<'_>) -> Option<usize> {
        let key = key.get::<K>()?;
        self.engine.with(|rows| rows.position(key))
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> ListModel for ListData<T, K> {
    fn sync(&mut self) -> Synced {
        let mut synced = Synced::default();
        let revision = self.engine.revision();
        if revision != self.revision {
            self.revision = revision;
            let changed = self.engine.take_changes();
            synced.data = true;
            synced.removed = changed.removed.iter().map(key_id).collect();
            self.engine.prune(&self.selector);
            if let Some(cursor) = &self.cursor
                && !self.engine.with(|rows| rows.contains(cursor))
            {
                self.cursor = None;
            }
        }
        if let Selection::Single(value) = &self.selector.selection {
            let now = value.with(Clone::clone);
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
        self.engine.with(|rows| rows.len())
    }

    fn total(&self) -> usize {
        self.engine.total().unwrap_or_else(|| self.len())
    }

    fn status(&self) -> Status {
        self.engine.status()
    }

    fn groups(&self) -> Vec<(usize, Rc<str>)> {
        self.engine.with(|rows| rows.groups().to_vec())
    }

    fn label(&self, row: usize) -> Option<String> {
        self.item(row, |item| {
            self.label.as_ref().map_or_else(String::new, |f| f(item))
        })
    }

    fn enabled(&self, row: usize) -> bool {
        self.engine.with(|rows| rows.is_enabled(row))
    }

    fn selected(&self, row: usize) -> bool {
        self.engine
            .with(|rows| rows.key(row).is_some_and(|key| self.selector.contains(key)))
    }

    fn multiple(&self) -> bool {
        self.selector.is_multiple()
    }

    fn cursor(&self) -> Option<usize> {
        let key = self.cursor.as_ref()?;
        self.engine.with(|rows| rows.position(key))
    }

    fn set_cursor(&mut self, row: usize) {
        if let Some(key) = self.key(row) {
            self.cursor = Some(key);
        }
    }

    fn choose(&mut self, row: usize, toggle: bool, range: bool) {
        let selector = &mut self.selector;
        self.engine
            .with(|rows| selector.choose(&rows, row, toggle, range));
        if let Some(last) = &self.last
            && let Some(key) = self.key(row).filter(|_| self.enabled(row))
        {
            last.set(Some(key));
        }
    }

    fn select_all(&mut self) {
        let selector = &mut self.selector;
        self.engine.with(|rows| selector.select_all(&rows));
    }

    fn activate(&mut self, row: usize) {
        if let (Some(f), Some(key)) = (self.on_activate.clone(), self.key(row)) {
            f(&key);
        }
    }

    fn menu(&mut self, cx: &mut Cx<'_>, row: usize, at: Point) -> bool {
        let Some(menu) = self.menu.clone() else {
            return false;
        };
        self.item(row, |item| menu(cx, item, at)).is_some()
    }

    fn has_views(&self) -> bool {
        self.view.is_some()
    }

    fn height(&self, row: usize) -> Option<f64> {
        let heights = self.heights.as_ref()?;
        self.item(row, |item| heights(item))
    }

    fn has_heights(&self) -> bool {
        self.heights.is_some()
    }

    fn near(&mut self, rows: Range<usize>) {
        self.engine.ensure_range(rows);
    }

    fn retry(&self) -> Retry {
        let engine = self.engine.clone();
        Rc::new(move || engine.retry())
    }
}

/// A keyed list of one column. Create with [`list`].
pub struct List<T: 'static, K: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    engine: Box<dyn FnOnce() -> Engine<T, K>>,
    label: Option<Label<T>>,
    view: Option<ItemView<T>>,
    heights: Option<Height<T>>,
    selected: Option<Binding<Option<K>>>,
    many: Option<Selection<K>>,
    disabled: Option<Predicate<T>>,
    filter: Option<Predicate<T>>,
    group: Option<Group<T>>,
    separators: bool,
    on_activate: Option<Activate<K>>,
    menu: Option<Menu<T>>,
    status: StatusViews,
    handle: Option<ScrollHandle>,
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
pub fn list<T: 'static, K: Clone + Eq + Hash + 'static>(
    source: impl IntoSource<T> + 'static,
    key: impl Fn(&T) -> K + 'static,
) -> List<T, K> {
    List {
        modifiers: Default::default(),
        engine: Box::new(move || Engine::new(source, key)),
        label: None,
        view: None,
        heights: None,
        selected: None,
        many: None,
        disabled: None,
        filter: None,
        group: None,
        separators: false,
        on_activate: None,
        menu: None,
        status: StatusViews::default(),
        handle: None,
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> List<T, K> {
    common_modifiers!();
    common_size!();
    common_width!();
    common_height!();

    /// The text of a row, borrowed from the item. It is also the row's
    /// accessible name and what typing searches, so set it with
    /// [`item`](Self::item) too.
    pub fn label(self, f: impl Fn(&T) -> &str + 'static) -> Self {
        self.format_label(move |item| f(item).to_owned())
    }

    /// Like [`label`](Self::label) for computed text.
    pub fn format_label(mut self, f: impl Fn(&T) -> String + 'static) -> Self {
        self.label = Some(Rc::new(f));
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
    pub fn item<V: View + 'static>(mut self, f: impl Fn(Row<T>) -> V + 'static) -> Self {
        self.view = Some(Rc::new(move |row| f(row).boxed()));
        self
    }

    /// The height of each row. Default: the theme's row height, or the height
    /// of the [`item`](Self::item) view. Called for every item, not only the
    /// visible ones, when the data changes.
    pub fn row_height(mut self, f: impl Fn(&T) -> f64 + 'static) -> Self {
        self.heights = Some(Rc::new(f));
        self
    }

    /// Same as [`selected`](Self::selected).
    pub fn selection(self, value: impl Bind<Option<K>>) -> Self {
        self.selected(value)
    }

    /// The chosen key. Removing the item from a local source clears it; a
    /// filter does not.
    pub fn selected(mut self, value: impl Bind<Option<K>>) -> Self {
        self.selected = Some(value.bind());
        self
    }

    /// Several chosen keys, in the order they were chosen. With
    /// [`selected`](Self::selected) too, that one follows the last chosen row.
    pub fn selected_many(mut self, value: impl Bind<Vec<K>>) -> Self {
        self.many = Some(Selection::Ordered(value.bind()));
        self
    }

    /// Like [`selected_many`](Self::selected_many) for a set.
    pub fn multi_selection(mut self, value: impl Bind<HashSet<K>>) -> Self {
        self.many = Some(Selection::Set(value.bind()));
        self
    }

    /// Rows that cannot be chosen. The keyboard skips them.
    pub fn disabled_if(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        self.disabled = Some(Rc::new(f));
        self
    }

    /// Puts items with the same text under a heading that stays at the top while
    /// they scroll. A remote source is not reordered: it gets a heading wherever
    /// the text changes.
    pub fn group_by<S: Into<String>>(mut self, f: impl Fn(&T) -> S + 'static) -> Self {
        self.group = Some(Rc::new(move |item| f(item).into()));
        self
    }

    /// Hairlines between rows.
    pub fn separators(mut self) -> Self {
        self.separators = true;
        self
    }

    /// Hides local items the function rejects. Signals it reads are tracked. A
    /// remote source is not filtered.
    pub fn filter(mut self, f: impl Fn(&T) -> bool + 'static) -> Self {
        self.filter = Some(Rc::new(f));
        self
    }

    /// Enter or a double click on a row.
    pub fn on_activate(mut self, f: impl Fn(&K) + 'static) -> Self {
        self.on_activate = Some(Rc::new(f));
        self
    }

    /// A context menu for a row, on right click, the menu key or Shift+F10. The
    /// row is selected first if it was not.
    pub fn row_menu(mut self, f: impl Fn(&T) -> Vec<MenuItem> + 'static) -> Self {
        self.menu = Some(Rc::new(move |cx, item, at| {
            let items = f(item);
            if !items.is_empty() {
                cx.popup(popup_menu(items)).anchor(at).gap(0.).open();
            }
        }));
        self
    }

    /// Shown when there are no rows. Default: a localized "No items".
    pub fn empty<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.status.empty = Some(Rc::new(move || f().boxed()));
        self
    }

    /// Shown while a [`remote`](crate::remote) source loads, in place of the
    /// rows or after them. Default: a localized "Loading".
    pub fn loading<V: View + 'static>(mut self, f: impl Fn() -> V + 'static) -> Self {
        self.status.loading = Some(Rc::new(move || f().boxed()));
        self
    }

    /// Shown when loading failed, with the message (localized when the loader
    /// gave none) and a function that tries again. Default: the message and a
    /// Retry button.
    pub fn failed<V: View + 'static>(
        mut self,
        f: impl Fn(String, Rc<dyn Fn()>) -> V + 'static,
    ) -> Self {
        self.status.failed = Some(Rc::new(move |message, retry| f(message, retry).boxed()));
        self
    }

    /// Lets the app read and move the position, and
    /// [`scroll_to_key`](ScrollHandle::scroll_to_key).
    pub fn scroll_handle(mut self, handle: ScrollHandle) -> Self {
        self.handle = Some(handle);
        self
    }
}

impl<T: 'static, K: Clone + Eq + Hash + 'static> View for List<T, K> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(move |tree| {
            let engine = (self.engine)();
            engine.set_filter(self.filter);
            engine.set_disabled(self.disabled.clone());
            engine.set_group(self.group);
            engine.start();
            let (selection, last) = match (self.many, self.selected) {
                (Some(many), last) => (Some(many), last),
                (None, single) => (single.map(Selection::Single), None),
            };
            let mut data = ListData::new(engine, selection);
            data.last = last;
            data.label = self.label;
            data.view = self.view;
            data.heights = self.heights;
            data.disabled = self.disabled;
            data.on_activate = self.on_activate;
            data.menu = self.menu;
            let style = PaneStyle {
                picker: None,
                separators: self.separators,
            };
            let id = ListPane::insert(tree, Box::new(data), style, self.status, self.handle);
            self.modifiers.apply(tree, id)
        })
    }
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
            let engine = Engine::new(source, |n: &u32| *n);
            engine.start();
            let mut data = ListData::new(engine, Some(Selection::Single(selected.bind())));
            data.label = Some(Rc::new(|n: &u32| n.to_string()));
            data.on_activate = Some(Rc::new(move |n: &u32| log.borrow_mut().push(*n)));
            let style = PaneStyle {
                picker: Some(Picker { max_rows: 8 }),
                separators: false,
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
            let engine = Engine::new(source, |n: &u32| *n);
            engine.start();
            let data = ListData::new(engine, Some(Selection::Ordered(many.bind())));
            let style = PaneStyle {
                picker: Some(Picker { max_rows: 8 }),
                separators: false,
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
