use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct ListBox {
    selected: RwSignal<Option<usize>>,
    items: RwSignal<Vec<String>>,
    row_height: f64,
    width: f64,
    height: f64,
    out_id: Option<*mut NodeId>,
}

/// Creates a virtualized `ListBox` â€” only rows inside the viewport are painted, so tens of
/// thousands of items render in constant time.
pub fn list_box(selected: RwSignal<Option<usize>>, items: RwSignal<Vec<String>>) -> ListBox {
    ListBox {
        selected,
        items,
        row_height: 28.0,
        width: 240.0,
        height: 180.0,
        out_id: None,
    }
}

impl ListBox {
    pub fn row_height(mut self, h: f64) -> Self {
        self.row_height = h.max(16.0);
        self
    }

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

struct ListBoxWidget {
    selected: RwSignal<Option<usize>>,
    items: RwSignal<Vec<String>>,
    cached_selected: Option<usize>,
    cached_items: Vec<String>,
    row_height: f64,
    width: f64,
    height: f64,
    scroll_y: f64,
    viewport_h: f64,
    hovered_row: Option<usize>,
    scrollbar: VScrollbar,
}

impl View for ListBox {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            ListBoxWidget {
                selected: self.selected,
                items: self.items,
                cached_selected: None,
                cached_items: Vec::new(),
                row_height: self.row_height,
                width: self.width,
                height: self.height,
                scroll_y: 0.0,
                viewport_h: self.height,
                hovered_row: None,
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

impl ListBoxWidget {
    fn content_height(&self) -> f64 {
        self.cached_items.len() as f64 * self.row_height
    }

    fn max_scroll_y(&self) -> f64 {
        (self.content_height() - self.viewport_h).max(0.0)
    }

    fn ensure_row_visible(&mut self, row: usize) {
        let top = row as f64 * self.row_height;
        let bottom = top + self.row_height;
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
        let idx = ((y - bounds.y0 + self.scroll_y) / self.row_height).floor() as isize;
        if idx >= 0 && (idx as usize) < self.cached_items.len() {
            Some(idx as usize)
        } else {
            None
        }
    }
}

impl Widget for ListBoxWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((sel, items), deps) =
            reactive::track_reads(|| (self.selected.get(), self.items.get()));
        let changed = sel != self.cached_selected || items != self.cached_items;
        self.cached_selected = sel;
        self.cached_items = items;
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
        (changed, deps)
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

        let first = (self.scroll_y / self.row_height).floor().max(0.0) as usize;
        let visible_count = (bounds.height() / self.row_height).ceil() as usize + 1;
        let last = (first + visible_count).min(self.cached_items.len());

        cx.with_clip(inner, |cx| {
            for idx in first..last {
                let y = bounds.y0 + idx as f64 * self.row_height - self.scroll_y;
                let row_rect = Rect::from_origin_size(
                    Point::new(bounds.x0 + 2.0, y),
                    Size::new((bounds.width() - 4.0).max(0.0), self.row_height),
                );
                let is_sel = self.cached_selected == Some(idx);
                let is_hov = self.hovered_row == Some(idx);

                if is_sel {
                    cx.fill_rounded_rect(RoundedRect::from_rect(row_rect, 4.0), theme.accent);
                } else if is_hov {
                    cx.fill_rounded_rect(RoundedRect::from_rect(row_rect, 4.0), theme.surface_alt_bg);
                }

                let text_color = if is_sel {
                    theme.accent_text
                } else {
                    theme.text
                };
                cx.draw_text(
                    self.cached_items[idx].clone(),
                    Point::new(row_rect.x0 + 10.0, row_rect.y0 + (self.row_height - 16.0) * 0.5),
                    13.5,
                    text_color,
                );
            }
        });

        self.scrollbar
            .paint(cx, bounds, self.scroll_y, self.content_height());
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
                let next = if self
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
                ..
            } => {
                if let Some(row) = self.row_at_y(bounds, pos.y) {
                    self.selected.set(Some(row));
                    self.ensure_row_visible(row);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                Propagation::Continue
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
                let len = self.cached_items.len();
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
                    self.selected.set(Some(row));
                    self.ensure_row_visible(row);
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
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::ListBox);
        if let Some(sel) = self.cached_selected.and_then(|i| self.cached_items.get(i)) {
            node.set_value(sel.clone());
        }
        Some(node)
    }
}
