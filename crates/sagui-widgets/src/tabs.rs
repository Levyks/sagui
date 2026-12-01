use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct TabItem {
    header: String,
    builder: Box<dyn FnOnce(&mut UiTree) -> NodeId>,
}

/// Creates a tab entry with a header label and content view.
pub fn tab_item<V: View + 'static>(header: impl Into<String>, content: V) -> TabItem {
    TabItem {
        header: header.into(),
        builder: Box::new(move |tree| content.build(tree)),
    }
}

pub struct TabControl {
    selected: RwSignal<usize>,
    tabs: Vec<TabItem>,
    out_id: Option<*mut NodeId>,
}

/// Creates a `TabControl` bound to a reactive `selected` tab index.
pub fn tab_control(selected: RwSignal<usize>, tabs: Vec<TabItem>) -> TabControl {
    TabControl {
        selected,
        tabs,
        out_id: None,
    }
}

impl TabControl {
    pub fn capture_id(mut self, slot: &mut NodeId) -> Self {
        self.out_id = Some(slot as *mut NodeId);
        self
    }
}

struct TabControlWidget {
    selected: RwSignal<usize>,
    cached_selected: usize,
    headers: Vec<String>,
    header_rects: Vec<Rect>,
    header_height: f64,
    hovered_tab: Option<usize>,
}

impl View for TabControl {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let mut headers = Vec::with_capacity(self.tabs.len());
        let mut children = SmallVec::new();
        for tab in self.tabs {
            headers.push(tab.header);
            children.push((tab.builder)(tree));
        }
        let id = tree.insert_widget(
            TabControlWidget {
                selected: self.selected,
                cached_selected: 0,
                headers,
                header_rects: Vec::new(),
                header_height: 36.0,
                hovered_tab: None,
            },
            children,
        );
        if let Some(slot) = self.out_id {
            unsafe { *slot = id };
        }
        id
    }
}

impl Widget for TabControlWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn is_child_visible(&self, index: usize) -> bool {
        index == self.cached_selected
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let max_idx = self.headers.len().saturating_sub(1);
        let (next, deps) = reactive::track_reads(|| self.selected.get().min(max_idx));
        let changed = next != self.cached_selected;
        self.cached_selected = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let mut strip_w = 0.0_f64;
        for h in &self.headers {
            strip_w += cx.measure_text(h, 14.0).width + 28.0 + 4.0;
        }
        let content_constraints = BoxConstraints::loose(Size::new(
            constraints.max.width,
            (constraints.max.height - self.header_height).max(0.0),
        ));
        let content_size = children
            .get(self.cached_selected)
            .map(|&c| cx.measure_child(c, content_constraints))
            .unwrap_or(Size::ZERO);

        Size::new(
            content_size.width.max(strip_w),
            self.header_height + content_size.height,
        )
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        self.header_rects.clear();
        let mut x = bounds.x0 + 8.0;
        for h in &self.headers {
            let tw = cx.measure_text(h, 14.0).width + 24.0;
            // Leave 1px above the bottom strip separator so inactive tabs never overlap it.
            self.header_rects.push(Rect::from_origin_size(
                Point::new(x, bounds.y0 + 4.0),
                Size::new(tw, self.header_height - 5.0),
            ));
            x += tw + 4.0;
        }

        let content_rect = Rect::new(
            bounds.x0,
            bounds.y0 + self.header_height,
            bounds.x1,
            bounds.y1.max(bounds.y0 + self.header_height),
        );
        if let Some(&active) = children.get(self.cached_selected) {
            cx.arrange_child(active, content_rect);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let strip = Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y0 + self.header_height);
        cx.fill_rect(strip, theme.surface_alt_bg);
        cx.fill_rect(
            Rect::new(bounds.x0, strip.y1 - 1.0, bounds.x1, strip.y1),
            theme.border,
        );

        for (i, (label, &rect)) in self.headers.iter().zip(&self.header_rects).enumerate() {
            let active = i == self.cached_selected;
            let hovered = self.hovered_tab == Some(i);

            if active {
                let rr = RoundedRect::from_rect(rect, 5.0);
                cx.fill_rounded_rect(rr, theme.surface_bg);
                cx.stroke_rounded_rect(rr, theme.border, 1.0);
                cx.fill_rect(
                    Rect::new(rect.x0 + 8.0, rect.y1 - 2.5, rect.x1 - 8.0, rect.y1),
                    theme.accent,
                );
            } else if hovered {
                let hover_rect = Rect::new(rect.x0, rect.y0 + 1.0, rect.x1, rect.y1 - 2.0);
                cx.fill_rounded_rect(
                    RoundedRect::from_rect(hover_rect, 5.0),
                    sagui_core::color::Color::rgba(128, 128, 128, 28),
                );
            }

            if active && state.contains(NodeFlags::FOCUS_VISIBLE) {
                cx.stroke_rounded_rect(
                    RoundedRect::from_rect(rect.inset(-1.5), 6.0),
                    theme.focus_ring,
                    1.75,
                );
            }

            let text_color = if active { theme.accent } else { theme.text };
            cx.draw_text(
                label.clone(),
                Point::new(rect.x0 + 12.0, rect.y0 + 6.5),
                14.0,
                text_color,
            );
        }
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        _bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerMove { pos, .. } => {
                let next = self.header_rects.iter().position(|r| r.contains(pos));
                if next != self.hovered_tab {
                    self.hovered_tab = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(idx) = self.header_rects.iter().position(|r| r.contains(pos)) {
                    self.selected.set(idx);
                    cx.request_layout();
                    return Propagation::Stop;
                }
                Propagation::Continue
            }
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => {
                let count = self.headers.len();
                if count == 0 {
                    return Propagation::Continue;
                }
                match key {
                    Key::Right => {
                        self.selected.set((self.cached_selected + 1) % count);
                        cx.request_layout();
                        Propagation::Stop
                    }
                    Key::Left => {
                        self.selected
                            .set((self.cached_selected + count - 1) % count);
                        cx.request_layout();
                        Propagation::Stop
                    }
                    _ => Propagation::Continue,
                }
            }
            _ => Propagation::Continue,
        }
    }
}
