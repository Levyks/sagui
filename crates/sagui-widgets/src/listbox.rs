use crate::items::{ItemsSelectionMode, ItemsView, SelectionSet};
use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

type RowPaintFn = Box<dyn Fn(&mut PaintCx<'_>, usize, &str, Rect, bool, bool)>;
type RowHeightFn = std::rc::Rc<dyn Fn(usize, &str) -> f64>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyLookup {
    Unique(usize),
    Missing,
    Ambiguous,
}

fn lookup_item_key(items: ItemsView<String>, key: &str) -> KeyLookup {
    items.with_slice(|slice| {
        let mut matches = slice
            .iter()
            .enumerate()
            .filter(|(_, item)| item.as_str() == key);
        let Some((first, _)) = matches.next() else {
            return KeyLookup::Missing;
        };
        if matches.next().is_some() {
            KeyLookup::Ambiguous
        } else {
            KeyLookup::Unique(first)
        }
    })
}

pub struct ListBox {
    modifiers: sagui_core::tree::Modifiers,
    selected: RwSignal<Option<usize>>,
    multi_selection: Option<RwSignal<SelectionSet>>,
    selection_mode: ItemsSelectionMode,
    items: ItemsView<String>,
    localized_items: Vec<Message>,
    row_height: f64,
    row_heights: Option<RowHeightFn>,
    width: f64,
    height: f64,
    row_painter: Option<RowPaintFn>,
}

/// Creates a virtualized `ListBox` — only rows inside the viewport are painted, and items are
/// read directly through [`ItemsView`] without cloning the backing `Vec`.
pub fn list_box(selected: RwSignal<Option<usize>>, items: RwSignal<Vec<String>>) -> ListBox {
    ListBox {
        modifiers: Default::default(),
        selected,
        multi_selection: None,
        selection_mode: ItemsSelectionMode::Single,
        items: ItemsView::new(items),
        localized_items: Vec::new(),
        row_height: 28.0,
        row_heights: None,
        width: 240.0,
        height: 180.0,
        row_painter: None,
    }
}

pub(crate) fn localized_list_box(
    selected: RwSignal<Option<usize>>,
    messages: Vec<Message>,
) -> ListBox {
    let mut view = list_box(selected, RwSignal::new(Vec::new()));
    view.localized_items = messages;
    view
}

impl ListBox {
    pub fn row_height(mut self, h: f64) -> Self {
        self.row_height = h.max(16.0);
        self.row_heights = None;
        self
    }

    /// Supplies per-row heights in logical pixels. Heights are recomputed when the item list changes.
    pub fn row_heights(mut self, f: impl Fn(usize, &str) -> f64 + 'static) -> Self {
        self.row_heights = Some(std::rc::Rc::new(f));
        self
    }

    pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> Self {
        let (width, height) = (width.into(), height.into());
        self.width = width;
        self.height = height;
        self.hug_width()
    }

    pub fn selection_mode(mut self, mode: ItemsSelectionMode) -> Self {
        self.selection_mode = mode;
        self
    }

    pub fn multi_selection(mut self, selection: RwSignal<SelectionSet>) -> Self {
        self.multi_selection = Some(selection);
        if self.selection_mode == ItemsSelectionMode::Single {
            self.selection_mode = ItemsSelectionMode::Multiple;
        }
        self
    }

    /// Custom row renderer `(cx, index, text, row_rect, is_selected, is_hovered)`.
    pub fn row_painter(
        mut self,
        f: impl Fn(&mut PaintCx<'_>, usize, &str, Rect, bool, bool) + 'static,
    ) -> Self {
        self.row_painter = Some(Box::new(f));
        self
    }
}

struct ListBoxWidget {
    selected: RwSignal<Option<usize>>,
    multi_selection: Option<RwSignal<SelectionSet>>,
    selection_mode: ItemsSelectionMode,
    items: ItemsView<String>,
    localized_items: Vec<Message>,
    cached_selected: Option<usize>,
    cached_multi: SelectionSet,
    cached_selected_key: Option<String>,
    cached_multi_keys: FxHashMap<usize, String>,
    cached_len: usize,
    item_dependencies: FxHashSet<SignalId>,
    item_epoch: Option<u64>,
    row_height: f64,
    row_heights: Option<RowHeightFn>,
    row_prefix_heights: Vec<f64>,
    anchor_key: Option<String>,
    anchor_offset: f64,
    width: f64,
    height: f64,
    scroll_y: f64,
    viewport_h: f64,
    hovered_row: Option<usize>,
    scrollbar: VScrollbar,
    row_painter: Option<RowPaintFn>,
}

impl ListBox {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for ListBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                ListBoxWidget {
                    selected: self.selected,
                    multi_selection: self.multi_selection,
                    selection_mode: self.selection_mode,
                    items: self.items,
                    localized_items: self.localized_items,
                    cached_selected: None,
                    cached_multi: SelectionSet::default(),
                    cached_selected_key: None,
                    cached_multi_keys: FxHashMap::default(),
                    cached_len: 0,
                    item_dependencies: FxHashSet::default(),
                    item_epoch: None,
                    row_height: self.row_height,
                    row_heights: self.row_heights,
                    row_prefix_heights: Vec::new(),
                    anchor_key: None,
                    anchor_offset: 0.0,
                    width: self.width,
                    height: self.height,
                    scroll_y: 0.0,
                    viewport_h: self.height,
                    hovered_row: None,
                    scrollbar: VScrollbar::default(),
                    row_painter: self.row_painter,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl ListBoxWidget {
    fn rebuild_row_metrics(&mut self) {
        self.row_prefix_heights.clear();
        let Some(heights) = &self.row_heights else {
            return;
        };
        self.row_prefix_heights.push(0.0);
        self.items.with_slice(|slice| {
            for (index, item) in slice.iter().enumerate() {
                let height = heights(index, item).max(4.0);
                let next = self.row_prefix_heights.last().copied().unwrap_or(0.0) + height;
                self.row_prefix_heights.push(next);
            }
        });
    }

    fn variable_metrics_active(&self) -> bool {
        self.row_heights.is_some() && self.row_prefix_heights.len() == self.cached_len + 1
    }

    fn row_top(&self, row: usize) -> f64 {
        if self.variable_metrics_active() {
            self.row_prefix_heights[row.min(self.cached_len)]
        } else {
            row as f64 * self.row_height
        }
    }

    fn row_bottom(&self, row: usize) -> f64 {
        if self.variable_metrics_active() {
            self.row_prefix_heights[(row + 1).min(self.cached_len)]
        } else {
            self.row_top(row) + self.row_height
        }
    }

    fn content_height(&self) -> f64 {
        if self.variable_metrics_active() {
            self.row_prefix_heights[self.cached_len]
        } else {
            self.cached_len as f64 * self.row_height
        }
    }

    fn row_at_content_y(&self, content_y: f64) -> Option<usize> {
        if content_y < 0.0 || content_y >= self.content_height() {
            return None;
        }
        if self.variable_metrics_active() {
            let idx = self
                .row_prefix_heights
                .partition_point(|top| *top <= content_y)
                - 1;
            (idx < self.cached_len).then_some(idx)
        } else {
            let idx = (content_y / self.row_height).floor() as usize;
            (idx < self.cached_len).then_some(idx)
        }
    }

    fn first_visible_row(&self) -> usize {
        self.row_at_content_y(self.scroll_y).unwrap_or(0)
    }

    fn visible_end_row(&self) -> usize {
        let bottom = self.scroll_y + self.viewport_h;
        if self.variable_metrics_active() {
            self.row_prefix_heights
                .partition_point(|top| *top <= bottom)
                .min(self.cached_len)
        } else {
            ((bottom / self.row_height).ceil() as usize + 1).min(self.cached_len)
        }
    }

    fn max_scroll_y(&self) -> f64 {
        (self.content_height() - self.viewport_h).max(0.0)
    }

    fn ensure_row_visible(&mut self, row: usize) {
        let top = self.row_top(row);
        let bottom = self.row_bottom(row);
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if bottom > self.scroll_y + self.viewport_h {
            self.scroll_y = (bottom - self.viewport_h).max(0.0);
        }
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
    }

    fn row_at_y(&self, bounds: Rect, y: f64) -> Option<usize> {
        if y < bounds.y0 || y > bounds.y1 {
            return None;
        }
        self.row_at_content_y(y - bounds.y0 + self.scroll_y)
    }

    fn is_row_selected(&self, idx: usize) -> bool {
        if self.multi_selection.is_some() {
            self.cached_multi.is_selected(idx)
        } else {
            self.cached_selected == Some(idx)
        }
    }

    fn remap_keyed_index(&self, index: usize, key: &str, len: usize) -> Option<usize> {
        match lookup_item_key(self.items, key) {
            KeyLookup::Unique(new_index) => Some(new_index),
            KeyLookup::Missing => None,
            // Duplicate display values have no stable identity. Keep their documented positional
            // behavior instead of selecting an arbitrary duplicate.
            KeyLookup::Ambiguous => (index < len).then_some(index),
        }
    }

    fn refresh_selection_key_cache(&mut self) {
        self.cached_selected_key = self
            .cached_selected
            .and_then(|index| self.items.with_item(index, Clone::clone));
        self.cached_multi_keys.clear();
        if self.multi_selection.is_some() {
            let mut indices: Vec<usize> = self.cached_multi.selected.iter().copied().collect();
            if let Some(primary) = self.cached_multi.primary {
                indices.push(primary);
            }
            indices.sort_unstable();
            indices.dedup();
            for index in indices {
                if let Some(key) = self.items.with_item(index, Clone::clone) {
                    self.cached_multi_keys.insert(index, key);
                }
            }
        }
    }

    fn refresh_scroll_anchor(&mut self) {
        let anchor_row = self.first_visible_row();
        self.anchor_key = self.items.with_item(anchor_row, Clone::clone);
        self.anchor_offset = if self.anchor_key.is_some() {
            self.scroll_y - self.row_top(anchor_row)
        } else {
            0.0
        };
    }

    fn apply_click_selection(&mut self, row: usize, ctrl: bool, shift: bool) {
        match self.selection_mode {
            ItemsSelectionMode::None => return,
            ItemsSelectionMode::Single => {
                self.selected.set(Some(row));
                if let Some(m) = self.multi_selection {
                    m.set(SelectionSet::single(row));
                }
            }
            ItemsSelectionMode::Multiple => {
                self.selected.set(Some(row));
                if let Some(m) = self.multi_selection {
                    m.update(|s| s.toggle(row));
                }
            }
            ItemsSelectionMode::Extended => {
                self.selected.set(Some(row));
                if let Some(m) = self.multi_selection {
                    m.update(|s| {
                        if shift {
                            let anchor = s.primary.unwrap_or(row);
                            s.select_range(anchor, row);
                        } else if ctrl {
                            s.toggle(row);
                        } else {
                            s.select_only(row);
                        }
                    });
                }
            }
        }
        self.ensure_row_visible(row);
    }
}

impl Widget for ListBoxWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn localization_changed(&mut self, localization: &Localization) {
        if !self.localized_items.is_empty() {
            self.items.signal().set(
                self.localized_items
                    .iter()
                    .map(|&key| localization.message(key).to_owned())
                    .collect(),
            );
        }
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::PaintOnly
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let had_items = self.item_epoch.is_some();
        let items_changed = self.item_epoch.is_none_or(|epoch| {
            reactive::dependencies_changed_since(&self.item_dependencies, epoch)
        });
        let len = if items_changed {
            let ((len,), item_deps) = reactive::track_reads(|| (self.items.len(),));
            self.item_dependencies = item_deps;
            self.item_epoch = Some(reactive::current_epoch());
            len
        } else {
            self.cached_len
        };
        let ((mut sel, mut multi), mut deps) = reactive::track_reads(|| {
            (
                self.selected.get(),
                self.multi_selection.map(|m| m.get()).unwrap_or_default(),
            )
        });
        deps.extend(self.item_dependencies.iter().copied());

        if items_changed {
            self.cached_len = len;
            self.rebuild_row_metrics();
            if had_items {
                if let Some(key) = self.anchor_key.clone()
                    && let KeyLookup::Unique(anchor_row) = lookup_item_key(self.items, &key)
                {
                    self.scroll_y = self.row_top(anchor_row) + self.anchor_offset;
                }
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
            }
        }

        if items_changed && had_items {
            if let Some(key) = self.cached_selected_key.clone() {
                let old_index = self.cached_selected.unwrap_or(0);
                match self.remap_keyed_index(old_index, &key, len) {
                    Some(new_index) => {
                        if sel != Some(new_index) {
                            self.selected.set(Some(new_index));
                            sel = Some(new_index);
                        }
                    }
                    None => {
                        if sel.is_some() {
                            self.selected.set(None);
                        }
                        sel = None;
                    }
                }
            } else if len == 0 && sel.is_some() {
                self.selected.set(None);
                sel = None;
            }

            if self.multi_selection.is_some() {
                let old_keys = self.cached_multi_keys.clone();
                let old_multi = self.cached_multi.clone();
                let mut next_multi = SelectionSet::default();
                for (old_index, key) in old_keys {
                    if let Some(new_index) = self.remap_keyed_index(old_index, &key, len) {
                        if old_multi.primary == Some(old_index) {
                            next_multi.primary = Some(new_index);
                        }
                        if old_multi.selected.contains(&old_index) {
                            next_multi.selected.insert(new_index);
                        }
                    }
                }
                if next_multi != multi {
                    if let Some(signal) = self.multi_selection {
                        signal.set(next_multi.clone());
                    }
                    multi = next_multi;
                }
            }
        }

        self.cached_selected = sel.filter(|index| *index < len);
        self.cached_multi = multi;
        self.cached_len = len;
        self.refresh_selection_key_cache();
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
        self.refresh_scroll_anchor();
        (true, deps)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        Size::new(
            self.width.min(constraints.max.width),
            self.height.min(constraints.max.height),
        )
    }

    fn arrange(&mut self, _cx: &mut TreeLayoutCx<'_>, _children: &[NodeId], bounds: Rect) {
        self.viewport_h = bounds.height();
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.colors.surface);
        let border_color = if state.contains(NodeFlags::FOCUS_VISIBLE) {
            theme.colors.focus_ring
        } else {
            theme.colors.hairline
        };
        cx.stroke_rounded_rect(rr, border_color, 1.0);

        let inner = bounds.inset(-1.0);
        if inner.width() <= 0.0 || inner.height() <= 0.0 {
            return;
        }

        let first = self.first_visible_row();
        let last = self.visible_end_row().min(self.cached_len);

        cx.with_clip(inner, |cx| {
            self.items.with_slice(|slice| {
                let end = last.min(slice.len());
                for (idx, text) in slice.iter().enumerate().take(end).skip(first) {
                    let row_height = self.row_bottom(idx) - self.row_top(idx);
                    let y = bounds.y0 + self.row_top(idx) - self.scroll_y;
                    let row_rect = Rect::from_origin_size(
                        Point::new(bounds.x0 + 2.0, y),
                        Size::new((bounds.width() - 4.0).max(0.0), row_height),
                    );
                    let is_sel = self.is_row_selected(idx);
                    let is_hov = self.hovered_row == Some(idx);

                    if let Some(ref custom) = self.row_painter {
                        custom(cx, idx, text.as_str(), row_rect, is_sel, is_hov);
                    } else {
                        crate::chrome::row(
                            cx,
                            row_rect,
                            state.contains(NodeFlags::FOCUSED),
                            is_sel,
                            is_hov,
                        );
                        let text_color = theme.colors.text;
                        cx.draw_text(
                            text.clone(),
                            Point::new(row_rect.x0 + 10.0, row_rect.y0 + (row_height - 16.0) * 0.5),
                            13.5,
                            text_color,
                        );
                    }
                }
            });
        });

        self.scrollbar
            .paint(cx, bounds, self.scroll_y, self.content_height());
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        self.scrollbar
            .hit_thumb(bounds, pos, self.scroll_y, self.content_height())
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match self
            .scrollbar
            .handle_event(event, bounds, self.scroll_y, self.content_height())
        {
            ScrollbarOutcome::Consumed(Some(next)) => {
                self.scroll_y = next;
                self.refresh_scroll_anchor();
                self.hovered_row = None;
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::Consumed(None) => {
                self.hovered_row = None;
                cx.request_paint();
                return Propagation::Stop;
            }
            ScrollbarOutcome::VisualChanged => {
                cx.request_paint();
            }
            ScrollbarOutcome::Ignored => {}
        }

        match *event {
            Event::PointerLeave => {
                if self.hovered_row.is_some() {
                    self.hovered_row = None;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerMove { pos, .. } => {
                let next =
                    if self
                        .scrollbar
                        .hit_track(bounds, pos, self.scroll_y, self.content_height())
                    {
                        None
                    } else {
                        self.row_at_y(bounds, pos.y)
                    };
                if next != self.hovered_row {
                    self.hovered_row = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
                ..
            } => {
                if let Some(row) = self.row_at_y(bounds, pos.y) {
                    self.apply_click_selection(
                        row,
                        modifiers.contains(Modifiers::CTRL),
                        modifiers.contains(Modifiers::SHIFT),
                    );
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::PointerWheel { .. } | Event::PointerPan { .. } => {
                let max_scroll = self.max_scroll_y();
                let (_, dy) = event
                    .scroll_delta(self.row_height * 2.0)
                    .unwrap_or_default();
                if max_scroll > 0.0 {
                    let next = (self.scroll_y - dy).clamp(0.0, max_scroll);
                    if (next - self.scroll_y).abs() > 0.01 {
                        self.scroll_y = next;
                        self.refresh_scroll_anchor();
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                }
                Propagation::Continue
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => {
                let len = self.cached_len;
                if len == 0 {
                    return Propagation::Continue;
                }
                let page = (self.viewport_h / self.row_height).floor().max(1.0) as usize;
                let next = match key {
                    Key::Down => Some(self.cached_selected.map_or(0, |i| (i + 1).min(len - 1))),
                    Key::Up => Some(self.cached_selected.map_or(0, |i| i.saturating_sub(1))),
                    Key::Home => Some(0),
                    Key::End => Some(len - 1),
                    Key::PageDown => {
                        Some(self.cached_selected.map_or(0, |i| (i + page).min(len - 1)))
                    }
                    Key::PageUp => Some(self.cached_selected.map_or(0, |i| i.saturating_sub(page))),
                    _ => None,
                };
                if let Some(row) = next {
                    self.apply_click_selection(row, false, false);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, b: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::{
            accesskit::{Action, Node, Role},
            tree::SemanticChild,
        };
        let mut seen = std::collections::HashSet::new();
        let mut nodes = vec![];
        self.items.with_slice(|rows| {
            for i in self.first_visible_row()..self.visible_end_row().min(rows.len()) {
                let y = b.y0 - self.scroll_y;
                let bounds = Rect::new(
                    b.x0 + 2.,
                    y + self.row_top(i),
                    b.x1 - 2.,
                    y + self.row_bottom(i),
                )
                .intersect(b.inset(-1.));
                if bounds.area() <= 0. {
                    continue;
                }
                let mut node = Node::new(Role::ListBoxOption);
                node.set_label(rows[i].clone());
                node.set_selected(self.is_row_selected(i));
                node.set_position_in_set(i + 1);
                node.set_size_of_set(rows.len());
                if self.selection_mode != ItemsSelectionMode::None {
                    node.add_action(Action::Click);
                }
                let mut key = crate::data::semantic_key(&rows[i]);
                // Only the typed list guarantees stable identity for duplicate labels.
                if !seen.insert(key.clone()) {
                    key.push_str(&format!("#{i}"));
                }
                let mut child = SemanticChild::new(key, bounds, node);
                child.current = self.cached_selected == Some(i);
                nodes.push(child);
            }
        });
        nodes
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
        let target = self.items.with_slice(|rows| {
            let mut seen = std::collections::HashSet::new();
            (self.first_visible_row()..self.visible_end_row().min(rows.len())).find(|&i| {
                let mut candidate = crate::data::semantic_key(&rows[i]);
                if !seen.insert(candidate.clone()) {
                    candidate.push_str(&format!("#{i}"));
                }
                candidate == key
            })
        });
        if let Some(i) = target {
            self.apply_click_selection(i, false, false);
            cx.request_paint();
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::ListBox);
        if let Some(sel) = self
            .cached_selected
            .and_then(|i| self.items.with_item(i, Clone::clone))
        {
            node.set_value(sel);
        }
        Some(node)
    }
}
