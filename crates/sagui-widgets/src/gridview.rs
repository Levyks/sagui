use crate::items::{ItemsSelectionMode, SelectionSet};
use crate::label::{IntoTextSource, TextSource};
use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::cmp::Ordering;

type CellPaintFn = Box<dyn Fn(&mut PaintCx<'_>, usize, usize, &str, Rect, bool)>;
type RowKeyFn = std::rc::Rc<dyn Fn(&[String]) -> String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// Column definition for `GridView`.
#[derive(Clone)]
pub struct GridColumn {
    key: String,
    data_index: Option<usize>,
    pub title: TextSource,
    pub width: f64,
    pub min_width: f64,
    pub enabled: ReactiveProp<bool>,
}

impl GridColumn {
    pub fn new(title: impl IntoTextSource, width: f64) -> Self {
        static NEXT_COLUMN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        Self {
            key: format!(
                "grid-column-{}",
                NEXT_COLUMN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ),
            data_index: None,
            title: title.into_text_source(),
            width: width.max(40.0),
            min_width: 48.0,
            enabled: true.into_reactive(),
        }
    }

    /// Sets the stable identity used to preserve sort, width, and reorder state.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub fn stable_key(&self) -> &str {
        &self.key
    }

    /// Overrides which zero-based row field this visual column displays.
    pub fn data_index(mut self, index: usize) -> Self {
        self.data_index = Some(index);
        self
    }

    /// Controls whether this column can be sorted, resized, or reordered interactively.
    pub fn enabled(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.enabled = enabled.into_reactive();
        self
    }
}

pub struct GridView {
    modifiers: sagui_core::tree::Modifiers,
    columns: ReactiveProp<Vec<GridColumn>>,
    rows: RwSignal<Vec<Vec<String>>>,
    selected: RwSignal<Option<usize>>,
    multi_selection: Option<RwSignal<SelectionSet>>,
    selection_mode: ItemsSelectionMode,
    reorderable_columns: bool,
    cell_painter: Option<CellPaintFn>,
    row_key: Option<RowKeyFn>,
    row_height: f64,
    width: f64,
    height: f64,
}

/// Creates a virtualized `GridView` with clickable sortable headers, draggable column resizing,
/// column reordering, multi-select, custom cell painters, and keyboard navigation.
pub fn grid_view(
    columns: impl IntoReactive<Vec<GridColumn>>,
    rows: RwSignal<Vec<Vec<String>>>,
    selected: RwSignal<Option<usize>>,
) -> GridView {
    GridView {
        modifiers: Default::default(),
        columns: columns.into_reactive(),
        rows,
        selected,
        multi_selection: None,
        selection_mode: ItemsSelectionMode::Single,
        reorderable_columns: false,
        cell_painter: None,
        row_key: None,
        row_height: 26.0,
        width: 440.0,
        height: 200.0,
    }
}

impl GridView {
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

    pub fn multi_selection(mut self, sel: RwSignal<SelectionSet>) -> Self {
        self.multi_selection = Some(sel);
        if self.selection_mode == ItemsSelectionMode::Single {
            self.selection_mode = ItemsSelectionMode::Multiple;
        }
        self
    }

    pub fn reorderable_columns(mut self, enabled: bool) -> Self {
        self.reorderable_columns = enabled;
        self
    }

    pub fn cell_painter(
        mut self,
        f: impl Fn(&mut PaintCx<'_>, usize, usize, &str, Rect, bool) + 'static,
    ) -> Self {
        self.cell_painter = Some(Box::new(f));
        self
    }

    /// Overrides the stable row identity used when rows are inserted, removed, sorted, or reordered.
    /// By default the first cell is treated as the row key when it is unique.
    pub fn row_key(mut self, f: impl Fn(&[String]) -> String + 'static) -> Self {
        self.row_key = Some(std::rc::Rc::new(f));
        self
    }
}

struct GridViewWidget {
    columns_source: ReactiveProp<Vec<GridColumn>>,
    columns: Vec<GridColumn>,
    user_column_order: Option<Vec<String>>,
    column_data_indices: FxHashMap<String, usize>,
    rows: RwSignal<Vec<Vec<String>>>,
    selected: RwSignal<Option<usize>>,
    multi_selection: Option<RwSignal<SelectionSet>>,
    selection_mode: ItemsSelectionMode,
    reorderable_columns: bool,
    cell_painter: Option<CellPaintFn>,
    row_key: Option<RowKeyFn>,
    cached_rows: Vec<Vec<String>>,
    cached_selected_key: Option<String>,
    rows_revision: Option<u64>,
    cached_selected: Option<usize>,
    cached_multi: SelectionSet,
    /// Display order (indices into `cached_rows`), updated on sort or data change.
    sorted_order: Vec<usize>,
    sort: Option<(usize, SortDirection)>,
    header_height: f64,
    row_height: f64,
    width: f64,
    height: f64,
    scroll_y: f64,
    viewport_body_h: f64,
    hovered_row: Option<usize>,
    resizing_col: Option<(usize, f64, f64)>, // (col_idx, start_x, start_width)
    scrollbar: VScrollbar,
}

impl GridView {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for GridView {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let initial_columns = self.columns.eval();
            tree.insert_widget(
                GridViewWidget {
                    columns_source: self.columns,
                    columns: initial_columns,
                    user_column_order: None,
                    column_data_indices: FxHashMap::default(),
                    rows: self.rows,
                    selected: self.selected,
                    multi_selection: self.multi_selection,
                    selection_mode: self.selection_mode,
                    reorderable_columns: self.reorderable_columns,
                    cell_painter: self.cell_painter,
                    row_key: self.row_key,
                    cached_rows: Vec::new(),
                    cached_selected_key: None,
                    rows_revision: None,
                    cached_selected: None,
                    cached_multi: SelectionSet::default(),
                    sorted_order: Vec::new(),
                    sort: None,
                    header_height: 30.0,
                    row_height: self.row_height,
                    width: self.width,
                    height: self.height,
                    scroll_y: 0.0,
                    viewport_body_h: (self.height - 30.0).max(0.0),
                    hovered_row: None,
                    resizing_col: None,
                    scrollbar: VScrollbar::default(),
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

pub(crate) fn compare_cells(a: &str, b: &str) -> Ordering {
    // Pick a category per value. Switching to lexical order only for
    // mixed pairs would give cycles such as 2 < 10 < "1a" < 2.
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(a), Ok(b)) => a.total_cmp(&b),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        _ => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

impl GridViewWidget {
    fn sort_by_column(&mut self, col_idx: usize) {
        self.sort = match self.sort {
            Some((c, SortDirection::Ascending)) if c == col_idx => {
                Some((col_idx, SortDirection::Descending))
            }
            Some((c, SortDirection::Descending)) if c == col_idx => None,
            _ => Some((col_idx, SortDirection::Ascending)),
        };
        self.rebuild_order();
    }
    fn choose_row(&mut self, display_idx: usize, modifiers: Modifiers) {
        let data_idx = self.sorted_order[display_idx];
        if self.selection_mode != ItemsSelectionMode::None {
            self.selected.set(Some(data_idx));
            if let Some(m) = self.multi_selection {
                m.update(|s| {
                    if self.selection_mode == ItemsSelectionMode::Multiple
                        || modifiers.contains(Modifiers::CTRL)
                    {
                        s.toggle(data_idx);
                    } else {
                        s.select_only(data_idx);
                    }
                });
                self.cached_multi = m.get();
            }
        }
        self.ensure_display_row_visible(display_idx);
    }

    #[cfg(feature = "a11y")]
    fn visible_keys(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        let first = (self.scroll_y / self.row_height).floor() as usize;
        let last = ((self.scroll_y + self.viewport_body_h) / self.row_height).ceil() as usize;
        let mut seen = std::collections::HashSet::new();
        (first..last.min(self.sorted_order.len())).map(move |pos| {
            let i = self.sorted_order[pos];
            let mut key = crate::data::semantic_key(&self.key_for_row(&self.cached_rows[i]));
            if !seen.insert(key.clone()) {
                key.push_str(&format!("#{i}"));
            }
            (pos, key)
        })
    }

    fn key_for_row(&self, row: &[String]) -> String {
        self.row_key
            .as_ref()
            .map(|key| key(row))
            .unwrap_or_else(|| row.first().cloned().unwrap_or_default())
    }

    fn unique_row_index(&self, key: &str) -> Option<usize> {
        let mut matches = self
            .cached_rows
            .iter()
            .enumerate()
            .filter(|(_, row)| self.key_for_row(row) == key);
        let (first, _) = matches.next()?;
        if matches.next().is_none() {
            Some(first)
        } else {
            None
        }
    }

    fn reconcile_columns(&mut self, source: Vec<GridColumn>) -> bool {
        let unique: FxHashSet<&str> = source.iter().map(|column| column.key.as_str()).collect();
        assert_eq!(
            unique.len(),
            source.len(),
            "Sagui grid column keys must be unique"
        );
        let source_key_order: Vec<String> =
            source.iter().map(|column| column.key.clone()).collect();

        let old_widths: FxHashMap<String, f64> = self
            .columns
            .iter()
            .map(|column| (column.key.clone(), column.width))
            .collect();
        self.column_data_indices
            .retain(|key, _| unique.contains(key.as_str()));
        let mut by_key = FxHashMap::default();
        for (source_index, mut column) in source.into_iter().enumerate() {
            if let Some(width) = old_widths.get(&column.key) {
                column.width = (*width).max(column.min_width);
            }
            let data_index = column.data_index.unwrap_or(source_index);
            let data_index = *self
                .column_data_indices
                .entry(column.key.clone())
                .or_insert(data_index);
            column.data_index = Some(data_index);
            by_key.insert(column.key.clone(), column);
        }

        let ordered_keys: Vec<String> = if let Some(user_order) = &self.user_column_order {
            let mut keys: Vec<String> = user_order
                .iter()
                .filter(|key| by_key.contains_key(*key))
                .cloned()
                .collect();
            for key in &source_key_order {
                if !keys.iter().any(|existing| existing == key) {
                    keys.push(key.clone());
                }
            }
            keys
        } else {
            source_key_order
        };

        let mut ordered = Vec::with_capacity(by_key.len());
        for key in ordered_keys {
            if let Some(column) = by_key.remove(&key) {
                ordered.push(column);
            }
        }
        let changed = ordered.len() != self.columns.len()
            || ordered.iter().zip(&self.columns).any(|(next, old)| {
                next.key != old.key
                    || next.width != old.width
                    || next.min_width != old.min_width
                    || next.enabled.eval() != old.enabled.eval()
            });
        self.columns = ordered;
        changed
    }

    fn rebuild_order(&mut self) {
        self.sorted_order = (0..self.cached_rows.len()).collect();
        if let Some((col, dir)) = self.sort {
            let data_col = self
                .columns
                .get(col)
                .and_then(|column| column.data_index)
                .unwrap_or(col);
            let rows = &self.cached_rows;
            self.sorted_order.sort_by(|&ia, &ib| {
                let a = rows[ia].get(data_col).map(String::as_str).unwrap_or("");
                let b = rows[ib].get(data_col).map(String::as_str).unwrap_or("");
                let ord = compare_cells(a, b);
                match dir {
                    SortDirection::Ascending => ord,
                    SortDirection::Descending => ord.reverse(),
                }
            });
        }
    }

    fn content_height(&self) -> f64 {
        self.sorted_order.len() as f64 * self.row_height
    }

    fn max_scroll_y(&self) -> f64 {
        (self.content_height() - self.viewport_body_h).max(0.0)
    }

    fn ensure_display_row_visible(&mut self, display_row: usize) {
        let top = display_row as f64 * self.row_height;
        let bottom = top + self.row_height;
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if bottom > self.scroll_y + self.viewport_body_h {
            self.scroll_y = (bottom - self.viewport_body_h).max(0.0);
        }
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
    }

    /// Area below the header, inside the border.
    fn body_rect(&self, bounds: Rect) -> Rect {
        Rect::new(
            bounds.x0 + 1.0,
            (bounds.y0 + self.header_height).min(bounds.y1),
            bounds.x1 - 1.0,
            bounds.y1 - 1.0,
        )
    }

    fn divider_at(&self, bounds: Rect, pos: Point) -> Option<usize> {
        if pos.y < bounds.y0 || pos.y > bounds.y0 + self.header_height {
            return None;
        }
        let mut x = bounds.x0;
        for (i, col) in self.columns.iter().enumerate() {
            x += col.width;
            if (pos.x - x).abs() <= 4.0 {
                return Some(i);
            }
        }
        None
    }

    fn header_col_at(&self, bounds: Rect, pos: Point) -> Option<usize> {
        if pos.y < bounds.y0 || pos.y > bounds.y0 + self.header_height {
            return None;
        }
        let mut x = bounds.x0;
        for (i, col) in self.columns.iter().enumerate() {
            if pos.x >= x && pos.x < x + col.width {
                return Some(i);
            }
            x += col.width;
        }
        None
    }

    fn display_row_at_y(&self, bounds: Rect, y: f64) -> Option<usize> {
        let body_y0 = bounds.y0 + self.header_height;
        if y < body_y0 || y > bounds.y1 {
            return None;
        }
        let idx = ((y - body_y0 + self.scroll_y) / self.row_height).floor() as isize;
        if idx >= 0 && (idx as usize) < self.sorted_order.len() {
            Some(idx as usize)
        } else {
            None
        }
    }
}

impl Widget for GridViewWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> sagui_core::tree::ReactiveInvalidation {
        sagui_core::tree::ReactiveInvalidation::PaintOnly
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((revision, sel, multi, columns), deps) = reactive::track_reads(|| {
            let columns = self.columns_source.eval();
            for column in &columns {
                let _ = column.enabled.eval();
            }
            (
                self.rows.revision(),
                self.selected.get(),
                self.multi_selection.map(|s| s.get()).unwrap_or_default(),
                columns,
            )
        });
        let rows_changed = self.rows_revision != Some(revision);
        let multi_changed = multi != self.cached_multi;
        self.cached_multi = multi;
        let old_selected_key = if rows_changed && self.rows_revision.is_some() {
            self.cached_selected
                .and_then(|index| self.cached_rows.get(index))
                .map(|row| self.key_for_row(row))
        } else {
            None
        };
        let mut sel = sel;
        let sel_changed = sel != self.cached_selected;
        let old_sort = self.sort.and_then(|(column, direction)| {
            self.columns
                .get(column)
                .map(|descriptor| (descriptor.key.clone(), direction))
        });
        let columns_changed = self.reconcile_columns(columns);
        if columns_changed {
            self.sort = old_sort.and_then(|(key, direction)| {
                self.columns
                    .iter()
                    .position(|column| column.key == key)
                    .map(|index| (index, direction))
            });
            self.resizing_col = None;
            self.rebuild_order();
        }
        if rows_changed {
            self.cached_rows = self.rows.get_untracked();
            if self.rows_revision.is_some()
                && let Some(key) = old_selected_key
            {
                if let Some(index) = self.unique_row_index(&key) {
                    if sel != Some(index) {
                        self.selected.set(Some(index));
                        sel = Some(index);
                    }
                } else if sel.is_some() {
                    self.selected.set(None);
                    sel = None;
                }
            }
            self.rows_revision = Some(revision);
            self.rebuild_order();
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
        }
        self.cached_selected = sel;
        self.cached_selected_key = sel
            .and_then(|index| self.cached_rows.get(index))
            .map(|row| self.key_for_row(row));
        (
            rows_changed || sel_changed || columns_changed || multi_changed,
            deps,
        )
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
        self.viewport_body_h = (bounds.height() - self.header_height).max(0.0);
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

        // Header strip
        let header_rect = Rect::new(
            inner.x0,
            inner.y0,
            inner.x1,
            (bounds.y0 + self.header_height).min(inner.y1),
        );
        cx.with_clip(header_rect, |cx| {
            cx.fill_rect(header_rect, theme.colors.hover);
            let mut x = bounds.x0;
            for (i, col) in self.columns.iter().enumerate() {
                let cell_clip = Rect::new(x, header_rect.y0, x + col.width, header_rect.y1);
                cx.with_clip(cell_clip, |cx| {
                    let indicator = match self.sort {
                        Some((sc, SortDirection::Ascending)) if sc == i => " ^",
                        Some((sc, SortDirection::Descending)) if sc == i => " v",
                        _ => "",
                    };
                    cx.draw_text(
                        format!("{}{}", col.title.eval(), indicator),
                        Point::new(x + 8.0, header_rect.y0 + 7.0),
                        13.0,
                        theme.colors.text,
                    );
                });
                x += col.width;
                cx.fill_rect(
                    Rect::new(x - 1.0, header_rect.y0 + 4.0, x, header_rect.y1 - 4.0),
                    theme.colors.hairline,
                );
            }
            cx.fill_rect(
                Rect::new(
                    header_rect.x0,
                    header_rect.y1 - 1.0,
                    header_rect.x1,
                    header_rect.y1,
                ),
                theme.colors.hairline,
            );
        });

        // Virtualized body rows
        let body_rect = Rect::new(
            inner.x0,
            (bounds.y0 + self.header_height).min(inner.y1),
            inner.x1,
            inner.y1,
        );
        if body_rect.height() <= 0.0 {
            return;
        }

        let first = (self.scroll_y / self.row_height).floor().max(0.0) as usize;
        let visible_count = (body_rect.height() / self.row_height).ceil() as usize + 1;
        let last = (first + visible_count).min(self.sorted_order.len());

        cx.with_clip(body_rect, |cx| {
            for display_idx in first..last {
                let data_idx = self.sorted_order[display_idx];
                let y = body_rect.y0 + display_idx as f64 * self.row_height - self.scroll_y;
                let row_rect = Rect::from_origin_size(
                    Point::new(body_rect.x0, y),
                    Size::new(body_rect.width(), self.row_height),
                );
                let is_sel = if self.multi_selection.is_some() {
                    self.cached_multi.is_selected(data_idx)
                } else {
                    self.cached_selected == Some(data_idx)
                };
                let is_hov = self.hovered_row == Some(display_idx);

                if is_sel || is_hov {
                    crate::chrome::row(
                        cx,
                        row_rect,
                        state.contains(NodeFlags::FOCUSED),
                        is_sel,
                        is_hov,
                    );
                } else if display_idx % 2 == 1 {
                    cx.fill_rect(row_rect, sagui_core::color::Color::rgba(128, 128, 128, 12));
                }
                let text_color = theme.colors.text;
                let row = &self.cached_rows[data_idx];
                let mut x = bounds.x0;
                for (col_idx, col) in self.columns.iter().enumerate() {
                    let data_col = self
                        .columns
                        .get(col_idx)
                        .and_then(|column| column.data_index)
                        .unwrap_or(col_idx);
                    let cell_text = row.get(data_col).map(String::as_str).unwrap_or("");
                    let cell_clip = Rect::new(x, y, x + col.width, y + self.row_height);
                    cx.with_clip(cell_clip, |cx| {
                        if let Some(ref painter) = self.cell_painter {
                            painter(cx, data_idx, col_idx, cell_text, cell_clip, is_sel);
                        } else {
                            cx.draw_text(
                                cell_text.to_owned(),
                                Point::new(x + 8.0, y + (self.row_height - 15.0) * 0.5),
                                13.0,
                                text_color,
                            );
                        }
                    });
                    x += col.width;
                }
            }
        });

        self.scrollbar
            .paint(cx, body_rect, self.scroll_y, self.content_height());
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        self.divider_at(bounds, pos)
            .is_some_and(|col| self.columns[col].enabled.eval())
            || self.scrollbar.hit_thumb(
                self.body_rect(bounds),
                pos,
                self.scroll_y,
                self.content_height(),
            )
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let body_rect = self.body_rect(bounds);
        if self.resizing_col.is_none() {
            match self.scrollbar.handle_event(
                event,
                body_rect,
                self.scroll_y,
                self.content_height(),
            ) {
                ScrollbarOutcome::Consumed(Some(next)) => {
                    self.scroll_y = next;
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
                if let Some((col_idx, start_x, start_w)) = self.resizing_col
                    && state.contains(NodeFlags::PRESSED)
                {
                    let col = &mut self.columns[col_idx];
                    col.width = (start_w + (pos.x - start_x)).max(col.min_width);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                let next = if self.scrollbar.hit_track(
                    body_rect,
                    pos,
                    self.scroll_y,
                    self.content_height(),
                ) {
                    None
                } else {
                    self.display_row_at_y(bounds, pos.y)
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
                if let Some(col_idx) = self.divider_at(bounds, pos)
                    && self.columns[col_idx].enabled.eval()
                {
                    self.resizing_col = Some((col_idx, pos.x, self.columns[col_idx].width));
                    return Propagation::Stop;
                }
                if let Some(col_idx) = self.header_col_at(bounds, pos) {
                    if !self.columns[col_idx].enabled.eval() {
                        return Propagation::Stop;
                    }
                    if self.reorderable_columns
                        && modifiers.contains(Modifiers::SHIFT)
                        && col_idx + 1 < self.columns.len()
                        && self.columns[col_idx + 1].enabled.eval()
                    {
                        self.columns.swap(col_idx, col_idx + 1);
                        self.user_column_order = Some(
                            self.columns
                                .iter()
                                .map(|column| column.key.clone())
                                .collect(),
                        );
                        self.sort = self.sort.map(|(column, direction)| {
                            if column == col_idx {
                                (col_idx + 1, direction)
                            } else if column == col_idx + 1 {
                                (col_idx, direction)
                            } else {
                                (column, direction)
                            }
                        });
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                    self.sort_by_column(col_idx);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                if let Some(display_idx) = self.display_row_at_y(bounds, pos.y) {
                    self.choose_row(display_idx, modifiers);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.resizing_col.is_some() => {
                self.resizing_col = None;
                Propagation::Stop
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
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                }
                Propagation::Continue
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => {
                let len = self.sorted_order.len();
                if len == 0 {
                    return Propagation::Continue;
                }
                let cur_display = self
                    .cached_selected
                    .and_then(|sel| self.sorted_order.iter().position(|&d| d == sel));
                let next_display = match key {
                    Key::Down => Some(cur_display.map_or(0, |i| (i + 1).min(len - 1))),
                    Key::Up => Some(cur_display.map_or(0, |i| i.saturating_sub(1))),
                    Key::Home => Some(0),
                    Key::End => Some(len - 1),
                    _ => None,
                };
                if let Some(d_idx) = next_display {
                    self.selected.set(Some(self.sorted_order[d_idx]));
                    self.ensure_display_row_visible(d_idx);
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
        let mut out = Vec::new();
        let viewport = self.body_rect(b);
        let mut x = b.x0;
        for col in &self.columns {
            let mut header = Node::new(Role::ColumnHeader);
            header.set_label(col.title.eval());
            if col.enabled.eval() {
                header.add_action(Action::Click);
            } else {
                header.set_disabled();
            }
            let rect = Rect::new(x, b.y0, x + col.width, viewport.y0).intersect(b);
            out.push(SemanticChild::new(
                format!("header:{}", col.key),
                rect,
                header,
            ));
            x += col.width;
        }
        for (pos, key) in self.visible_keys() {
            let i = self.sorted_order[pos];
            let row = &self.cached_rows[i];
            let y = viewport.y0 + pos as f64 * self.row_height - self.scroll_y;
            let rect =
                Rect::new(viewport.x0, y, viewport.x1, y + self.row_height).intersect(viewport);
            if rect.area() <= 0. {
                continue;
            }
            let mut node = Node::new(Role::Row);
            node.set_label(row.first().cloned().unwrap_or_default());
            node.set_selected(if self.multi_selection.is_some() {
                self.cached_multi.is_selected(i)
            } else {
                self.cached_selected == Some(i)
            });
            if self.selection_mode != ItemsSelectionMode::None {
                node.add_action(Action::Click);
            }
            let mut child = SemanticChild::new(key.clone(), rect, node);
            child.current = self.cached_selected == Some(i);
            out.push(child);
            let mut x = b.x0;
            for (j, col) in self.columns.iter().enumerate() {
                let mut node = Node::new(Role::GridCell);
                node.set_label(
                    row.get(col.data_index.unwrap_or(j))
                        .cloned()
                        .unwrap_or_default(),
                );
                if self.selection_mode != ItemsSelectionMode::None {
                    node.add_action(Action::Click);
                }
                let cell = Rect::new(x, y, x + col.width, y + self.row_height).intersect(viewport);
                let mut child = SemanticChild::new(format!("{key}/{}", col.key), cell, node);
                child.parent = Some(key.clone());
                out.push(child);
                x += col.width;
            }
        }
        out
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
        if let Some(column) = key.strip_prefix("header:") {
            if let Some(index) = self
                .columns
                .iter()
                .position(|col| col.key == column && col.enabled.eval())
            {
                self.sort_by_column(index);
                cx.request_paint();
            }
        } else {
            let id = key.split('/').next().unwrap_or("");
            let target = self.visible_keys().find(|(_, k)| k == id);
            if let Some((pos, _)) = target {
                self.choose_row(pos, Modifiers::empty());
                cx.request_paint();
            }
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Grid);
        Some(node)
    }
}

#[test]
fn mixed_sort_has_no_cycles() {
    let values = ["10", "2", "1a", "02", "NaN", "inf", "", "a", "A", "-0", "0"];
    for a in values {
        for b in values {
            assert_eq!(compare_cells(a, b), compare_cells(b, a).reverse());
            for c in values {
                if !compare_cells(a, b).is_gt() && !compare_cells(b, c).is_gt() {
                    assert!(!compare_cells(a, c).is_gt(), "{a:?} <= {b:?} <= {c:?}");
                }
            }
        }
    }
}
