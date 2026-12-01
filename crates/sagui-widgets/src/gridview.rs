use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// Column definition for `GridView`.
#[derive(Debug, Clone)]
pub struct GridColumn {
    pub title: String,
    pub width: f64,
    pub min_width: f64,
}

impl GridColumn {
    pub fn new(title: impl Into<String>, width: f64) -> Self {
        Self {
            title: title.into(),
            width: width.max(40.0),
            min_width: 48.0,
        }
    }
}

pub struct GridView {
    columns: Vec<GridColumn>,
    rows: RwSignal<Vec<Vec<String>>>,
    selected: RwSignal<Option<usize>>,
    row_height: f64,
    width: f64,
    height: f64,
    out_id: Option<*mut NodeId>,
}

/// Creates a virtualized `GridView` with clickable sortable headers, draggable column resizing,
/// mouse-wheel scrolling, and keyboard navigation.
pub fn grid_view(
    columns: Vec<GridColumn>,
    rows: RwSignal<Vec<Vec<String>>>,
    selected: RwSignal<Option<usize>>,
) -> GridView {
    GridView {
        columns,
        rows,
        selected,
        row_height: 26.0,
        width: 440.0,
        height: 200.0,
        out_id: None,
    }
}

impl GridView {
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct GridViewWidget {
    columns: Vec<GridColumn>,
    rows: RwSignal<Vec<Vec<String>>>,
    selected: RwSignal<Option<usize>>,
    cached_rows: Vec<Vec<String>>,
    cached_selected: Option<usize>,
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

impl View for GridView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            GridViewWidget {
                columns: self.columns,
                rows: self.rows,
                selected: self.selected,
                cached_rows: Vec::new(),
                cached_selected: None,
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
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

fn compare_cells(a: &str, b: &str) -> Ordering {
    if let (Ok(na), Ok(nb)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        if let Some(ord) = na.partial_cmp(&nb) {
            return ord;
        }
    }
    a.to_lowercase().cmp(&b.to_lowercase())
}

impl GridViewWidget {
    fn rebuild_order(&mut self) {
        self.sorted_order = (0..self.cached_rows.len()).collect();
        if let Some((col, dir)) = self.sort {
            let rows = &self.cached_rows;
            self.sorted_order.sort_by(|&ia, &ib| {
                let a = rows[ia].get(col).map(String::as_str).unwrap_or("");
                let b = rows[ib].get(col).map(String::as_str).unwrap_or("");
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
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((rows, sel), deps) =
            reactive::track_reads(|| (self.rows.get(), self.selected.get()));
        let rows_changed = rows != self.cached_rows;
        let sel_changed = sel != self.cached_selected;
        if rows_changed {
            self.cached_rows = rows;
            self.rebuild_order();
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
        }
        self.cached_selected = sel;
        (rows_changed || sel_changed, deps)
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
        cx.fill_rounded_rect(rr, theme.surface_bg);
        let border_color = if state.contains(NodeFlags::FOCUS_VISIBLE) {
            theme.focus_ring
        } else {
            theme.border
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
            cx.fill_rect(header_rect, theme.surface_alt_bg);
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
                        format!("{}{}", col.title, indicator),
                        Point::new(x + 8.0, header_rect.y0 + 7.0),
                        13.0,
                        theme.text,
                    );
                });
                x += col.width;
                cx.fill_rect(
                    Rect::new(x - 1.0, header_rect.y0 + 4.0, x, header_rect.y1 - 4.0),
                    theme.border,
                );
            }
            cx.fill_rect(
                Rect::new(header_rect.x0, header_rect.y1 - 1.0, header_rect.x1, header_rect.y1),
                theme.border,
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
                let is_sel = self.cached_selected == Some(data_idx);
                let is_hov = self.hovered_row == Some(display_idx);

                if is_sel {
                    cx.fill_rect(row_rect, theme.accent);
                } else if is_hov {
                    cx.fill_rect(row_rect, theme.surface_alt_bg);
                } else if display_idx % 2 == 1 {
                    cx.fill_rect(row_rect, sagui_core::color::Color::rgba(128, 128, 128, 12));
                }

                let text_color = if is_sel {
                    theme.accent_text
                } else {
                    theme.text
                };
                let row = &self.cached_rows[data_idx];
                let mut x = bounds.x0;
                for (col_idx, col) in self.columns.iter().enumerate() {
                    let cell_text = row.get(col_idx).map(String::as_str).unwrap_or("");
                    let cell_clip = Rect::new(x, y, x + col.width, y + self.row_height);
                    cx.with_clip(cell_clip, |cx| {
                        cx.draw_text(
                            cell_text.to_owned(),
                            Point::new(x + 8.0, y + (self.row_height - 15.0) * 0.5),
                            13.0,
                            text_color,
                        );
                    });
                    x += col.width;
                }
            }
        });

        self.scrollbar
            .paint(cx, body_rect, self.scroll_y, self.content_height());
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let body_rect = Rect::new(
            bounds.x0 + 1.0,
            (bounds.y0 + self.header_height).min(bounds.y1),
            bounds.x1 - 1.0,
            bounds.y1 - 1.0,
        );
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
                if let Some((col_idx, start_x, start_w)) = self.resizing_col {
                    if state.contains(NodeFlags::PRESSED) {
                        let col = &mut self.columns[col_idx];
                        col.width = (start_w + (pos.x - start_x)).max(col.min_width);
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                }
                let next = if self
                    .scrollbar
                    .hit_track(body_rect, pos, self.scroll_y, self.content_height())
                {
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
                ..
            } => {
                if let Some(col_idx) = self.divider_at(bounds, pos) {
                    self.resizing_col = Some((col_idx, pos.x, self.columns[col_idx].width));
                    return Propagation::Stop;
                }
                if let Some(col_idx) = self.header_col_at(bounds, pos) {
                    self.sort = match self.sort {
                        Some((c, SortDirection::Ascending)) if c == col_idx => {
                            Some((col_idx, SortDirection::Descending))
                        }
                        Some((c, SortDirection::Descending)) if c == col_idx => None,
                        _ => Some((col_idx, SortDirection::Ascending)),
                    };
                    self.rebuild_order();
                    cx.request_paint();
                    return Propagation::Stop;
                }
                if let Some(display_idx) = self.display_row_at_y(bounds, pos.y) {
                    let data_idx = self.sorted_order[display_idx];
                    self.selected.set(Some(data_idx));
                    self.ensure_display_row_visible(display_idx);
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
            Event::PointerWheel { delta_y, .. } => {
                let max_scroll = self.max_scroll_y();
                if max_scroll > 0.0 {
                    let next =
                        (self.scroll_y - delta_y * self.row_height * 2.0).clamp(0.0, max_scroll);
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
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Grid);
        Some(node)
    }
}
