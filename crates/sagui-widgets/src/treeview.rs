use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::FxHashSet;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// Recursive tree node model for `TreeView`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeNode {
    pub id: String,
    pub label: String,
    pub expanded: bool,
    pub children: Vec<TreeNode>,
}

impl TreeNode {
    pub fn leaf(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            expanded: false,
            children: Vec::new(),
        }
    }

    pub fn branch(
        id: impl Into<String>,
        label: impl Into<String>,
        expanded: bool,
        children: Vec<TreeNode>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            expanded,
            children,
        }
    }
}

pub struct TreeView {
    selected: RwSignal<Option<String>>,
    roots: RwSignal<Vec<TreeNode>>,
    row_height: f64,
    indent: f64,
    width: f64,
    height: f64,
    out_id: Option<*mut NodeId>,
}

/// Creates a virtualized hierarchical `TreeView` with expand/collapse and keyboard navigation.
pub fn tree_view(selected: RwSignal<Option<String>>, roots: RwSignal<Vec<TreeNode>>) -> TreeView {
    TreeView {
        selected,
        roots,
        row_height: 26.0,
        indent: 18.0,
        width: 260.0,
        height: 200.0,
        out_id: None,
    }
}

impl TreeView {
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

#[derive(Debug, Clone)]
struct FlatRow {
    id: String,
    label: String,
    depth: usize,
    has_children: bool,
    expanded: bool,
}

struct TreeViewWidget {
    selected: RwSignal<Option<String>>,
    roots: RwSignal<Vec<TreeNode>>,
    cached_selected: Option<String>,
    cached_roots: Vec<TreeNode>,
    flat: Vec<FlatRow>,
    row_height: f64,
    indent: f64,
    width: f64,
    height: f64,
    scroll_y: f64,
    viewport_h: f64,
    hovered_row: Option<usize>,
    scrollbar: VScrollbar,
}

impl View for TreeView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = tree.insert_widget(
            TreeViewWidget {
                selected: self.selected,
                roots: self.roots,
                cached_selected: None,
                cached_roots: Vec::new(),
                flat: Vec::new(),
                row_height: self.row_height,
                indent: self.indent,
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

fn flatten_nodes(nodes: &[TreeNode], depth: usize, out: &mut Vec<FlatRow>) {
    for n in nodes {
        out.push(FlatRow {
            id: n.id.clone(),
            label: n.label.clone(),
            depth,
            has_children: !n.children.is_empty(),
            expanded: n.expanded,
        });
        if n.expanded && !n.children.is_empty() {
            flatten_nodes(&n.children, depth + 1, out);
        }
    }
}

fn toggle_node_expanded(nodes: &mut [TreeNode], target_id: &str, force: Option<bool>) -> bool {
    for n in nodes {
        if n.id == target_id {
            if !n.children.is_empty() {
                n.expanded = force.unwrap_or(!n.expanded);
                return true;
            }
            return false;
        }
        if toggle_node_expanded(&mut n.children, target_id, force) {
            return true;
        }
    }
    false
}

impl TreeViewWidget {
    fn content_height(&self) -> f64 {
        self.flat.len() as f64 * self.row_height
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
        if idx >= 0 && (idx as usize) < self.flat.len() {
            Some(idx as usize)
        } else {
            None
        }
    }

    fn selected_flat_index(&self) -> Option<usize> {
        let sel = self.cached_selected.as_deref()?;
        self.flat.iter().position(|r| r.id == sel)
    }
}

impl Widget for TreeViewWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((sel, roots), deps) =
            reactive::track_reads(|| (self.selected.get(), self.roots.get()));
        let changed = sel != self.cached_selected || roots != self.cached_roots;
        if changed {
            self.cached_selected = sel;
            self.cached_roots = roots;
            self.flat.clear();
            flatten_nodes(&self.cached_roots, 0, &mut self.flat);
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
        }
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
        let last = (first + visible_count).min(self.flat.len());

        cx.with_clip(inner, |cx| {
            for idx in first..last {
                let row = &self.flat[idx];
                let y = bounds.y0 + idx as f64 * self.row_height - self.scroll_y;
                let row_rect = Rect::from_origin_size(
                    Point::new(bounds.x0 + 2.0, y),
                    Size::new((bounds.width() - 4.0).max(0.0), self.row_height),
                );
                let is_sel = self.cached_selected.as_deref() == Some(row.id.as_str());
                let is_hov = self.hovered_row == Some(idx);

                if is_sel {
                    cx.fill_rounded_rect(RoundedRect::from_rect(row_rect, 4.0), theme.accent);
                } else if is_hov {
                    cx.fill_rounded_rect(RoundedRect::from_rect(row_rect, 4.0), theme.surface_alt_bg);
                }

                let x_base = bounds.x0 + 8.0 + row.depth as f64 * self.indent;
                let text_y = y + (self.row_height - 15.0) * 0.5;
                let text_color = if is_sel {
                    theme.accent_text
                } else {
                    theme.text
                };

                if row.has_children {
                    let ch = if row.expanded { "v" } else { ">" };
                    let ch_color = if is_sel {
                        theme.accent_text
                    } else {
                        theme.muted_text
                    };
                    cx.draw_text(ch.to_owned(), Point::new(x_base, text_y), 12.5, ch_color);
                }
                cx.draw_text(
                    row.label.clone(),
                    Point::new(x_base + 16.0, text_y),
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
                if let Some(idx) = self.row_at_y(bounds, pos.y) {
                    let row = self.flat[idx].clone();
                    let chevron_x0 = bounds.x0 + 4.0 + row.depth as f64 * self.indent;
                    let chevron_x1 = chevron_x0 + 20.0;
                    if row.has_children && pos.x >= chevron_x0 && pos.x <= chevron_x1 {
                        self.roots.update(|roots| {
                            toggle_node_expanded(roots, &row.id, None);
                        });
                    }
                    self.selected.set(Some(row.id));
                    self.ensure_row_visible(idx);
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
                let len = self.flat.len();
                if len == 0 {
                    return Propagation::Continue;
                }
                let cur = self.selected_flat_index();
                match key {
                    Key::Down => {
                        let next = cur.map_or(0, |i| (i + 1).min(len - 1));
                        self.selected.set(Some(self.flat[next].id.clone()));
                        self.ensure_row_visible(next);
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Up => {
                        let next = cur.map_or(0, |i| i.saturating_sub(1));
                        self.selected.set(Some(self.flat[next].id.clone()));
                        self.ensure_row_visible(next);
                        cx.request_paint();
                        Propagation::Stop
                    }
                    Key::Right => {
                        if let Some(idx) = cur {
                            let row = &self.flat[idx];
                            if row.has_children && !row.expanded {
                                let id = row.id.clone();
                                self.roots.update(|roots| {
                                    toggle_node_expanded(roots, &id, Some(true));
                                });
                                cx.request_paint();
                            }
                        }
                        Propagation::Stop
                    }
                    Key::Left => {
                        if let Some(idx) = cur {
                            let row = &self.flat[idx];
                            if row.has_children && row.expanded {
                                let id = row.id.clone();
                                self.roots.update(|roots| {
                                    toggle_node_expanded(roots, &id, Some(false));
                                });
                                cx.request_paint();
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
    fn accessibility(&self, _bounds: Rect, _state: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Tree);
        if let Some(sel) = &self.cached_selected {
            node.set_value(sel.clone());
        }
        Some(node)
    }
}
