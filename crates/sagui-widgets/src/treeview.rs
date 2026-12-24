use crate::scroll::{ScrollbarOutcome, VScrollbar};
use rustc_hash::{FxHashMap, FxHashSet};
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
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
    /// Marks a branch whose children are intentionally deferred to an expand callback.
    pub lazy: bool,
    pub children: Vec<TreeNode>,
}

impl TreeNode {
    pub fn group(id: impl Into<String>, label: impl Into<String>, children: Vec<TreeNode>) -> Self {
        Self::branch(id, label, false, children)
    }
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }

    pub fn leaf(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            expanded: false,
            lazy: false,
            children: Vec::new(),
        }
    }

    /// Creates a collapsed node whose children will be loaded by `TreeView::on_expand` or
    /// `TreeView::on_expand_async`.
    pub fn lazy(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            expanded: false,
            lazy: true,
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
            lazy: false,
            children,
        }
    }
}

fn attach_children(
    nodes: &mut [TreeNode],
    target_id: &str,
    children: &mut Option<Vec<TreeNode>>,
) -> bool {
    for node in nodes {
        if node.id == target_id {
            if let Some(children) = children.take() {
                node.children = children;
                node.lazy = false;
                node.expanded = true;
            }
            return true;
        }
        if attach_children(&mut node.children, target_id, children) {
            return true;
        }
    }
    false
}

/// Completion handle passed to `TreeView::on_expand_async`.
///
/// The handle is generation-checked on the UI thread. If the node is removed, replaced,
/// collapsed, or expanded again before `complete` runs, the write is rejected and `false`
/// is returned.
pub struct TreeLoadCompletion {
    roots: RwSignal<Vec<TreeNode>>,
    generations: std::rc::Rc<std::cell::RefCell<FxHashMap<String, u64>>>,
    node_id: String,
    generation: u64,
}

impl TreeLoadCompletion {
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_current(&self) -> bool {
        self.generations.borrow().get(&self.node_id) == Some(&self.generation)
    }

    /// Publishes loaded children when this completion is still current.
    pub fn complete(self, children: Vec<TreeNode>) -> bool {
        if !self.is_current() {
            return false;
        }
        let mut children = Some(children);
        let target = self.node_id.as_str();
        let mut attached = false;
        self.roots.update(|roots| {
            attached = attach_children(roots, target, &mut children);
        });
        attached
    }
}

type LazyExpandFn = Box<dyn FnMut(&str) -> Option<Vec<TreeNode>>>;
type AsyncExpandFn = Box<dyn FnMut(&str, TreeLoadCompletion)>;
type NodePaintFn = Box<dyn Fn(&mut PaintCx<'_>, &str, &str, usize, Rect, bool)>;

pub struct TreeView {
    modifiers: sagui_core::tree::Modifiers,
    selected: RwSignal<Option<String>>,
    multi_selection: Option<RwSignal<FxHashSet<String>>>,
    roots: RwSignal<Vec<TreeNode>>,
    on_expand: Option<LazyExpandFn>,
    on_expand_async: Option<AsyncExpandFn>,
    load_generations: std::rc::Rc<std::cell::RefCell<FxHashMap<String, u64>>>,
    node_painter: Option<NodePaintFn>,
    row_height: f64,
    indent: f64,
    width: f64,
    height: f64,
}

/// Creates a virtualized hierarchical `TreeView` with expand/collapse, lazy-load expansion,
/// multi-select, custom node painters, and keyboard navigation.
pub fn tree_view(selected: RwSignal<Option<String>>, roots: RwSignal<Vec<TreeNode>>) -> TreeView {
    TreeView {
        modifiers: Default::default(),
        selected,
        multi_selection: None,
        roots,
        on_expand: None,
        on_expand_async: None,
        load_generations: std::rc::Rc::new(std::cell::RefCell::new(FxHashMap::default())),
        node_painter: None,
        row_height: 26.0,
        indent: 18.0,
        width: 260.0,
        height: 200.0,
    }
}

impl TreeView {
    pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> Self {
        let (width, height) = (width.into(), height.into());
        self.width = width;
        self.height = height;
        self.hug_width()
    }

    pub fn multi_selection(mut self, sel: RwSignal<FxHashSet<String>>) -> Self {
        self.multi_selection = Some(sel);
        self
    }

    /// Lazy-load callback invoked when a node is expanded; returning `Some(children)` populates its children.
    pub fn on_expand(mut self, f: impl FnMut(&str) -> Option<Vec<TreeNode>> + 'static) -> Self {
        self.on_expand = Some(Box::new(f));
        self
    }

    /// Starts an asynchronous child load. Call `TreeLoadCompletion::complete` on the UI thread;
    /// stale completions are rejected if the node is removed, replaced, collapsed, or re-expanded.
    pub fn on_expand_async(mut self, f: impl FnMut(&str, TreeLoadCompletion) + 'static) -> Self {
        self.on_expand_async = Some(Box::new(f));
        self
    }

    pub fn node_painter(
        mut self,
        f: impl Fn(&mut PaintCx<'_>, &str, &str, usize, Rect, bool) + 'static,
    ) -> Self {
        self.node_painter = Some(Box::new(f));
        self
    }
}

#[derive(Debug, Clone)]
struct FlatRow {
    id: String,
    label: String,
    depth: usize,
    has_children: bool,
    lazy: bool,
    expanded: bool,
}

struct TreeViewWidget {
    selected: RwSignal<Option<String>>,
    multi_selection: Option<RwSignal<FxHashSet<String>>>,
    roots: RwSignal<Vec<TreeNode>>,
    on_expand: Option<LazyExpandFn>,
    on_expand_async: Option<AsyncExpandFn>,
    load_generations: std::rc::Rc<std::cell::RefCell<FxHashMap<String, u64>>>,
    node_painter: Option<NodePaintFn>,
    cached_selected: Option<String>,
    cached_multi: FxHashSet<String>,
    cached_roots: Vec<TreeNode>,
    expansion_overrides: FxHashMap<String, bool>,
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

impl TreeView {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for TreeView {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                TreeViewWidget {
                    selected: self.selected,
                    multi_selection: self.multi_selection,
                    roots: self.roots,
                    on_expand: self.on_expand,
                    on_expand_async: self.on_expand_async,
                    load_generations: self.load_generations,
                    node_painter: self.node_painter,
                    cached_selected: None,
                    cached_multi: FxHashSet::default(),
                    cached_roots: Vec::new(),
                    expansion_overrides: FxHashMap::default(),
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
            )
        };
        modifiers.apply(tree, id)
    }
}

fn flatten_nodes(
    nodes: &[TreeNode],
    depth: usize,
    expansion_overrides: &FxHashMap<String, bool>,
    out: &mut Vec<FlatRow>,
) {
    for n in nodes {
        let expanded = expansion_overrides
            .get(&n.id)
            .copied()
            .unwrap_or(n.expanded);
        out.push(FlatRow {
            id: n.id.clone(),
            label: n.label.clone(),
            depth,
            has_children: !n.children.is_empty() || n.lazy,
            lazy: n.lazy,
            expanded,
        });
        if expanded && !n.children.is_empty() {
            flatten_nodes(&n.children, depth + 1, expansion_overrides, out);
        }
    }
}

fn collect_tree_nodes(nodes: &[TreeNode], out: &mut FxHashMap<String, TreeNode>) {
    for node in nodes {
        out.insert(node.id.clone(), node.clone());
        collect_tree_nodes(&node.children, out);
    }
}

fn invalidate_tree_load(
    generations: &std::rc::Rc<std::cell::RefCell<FxHashMap<String, u64>>>,
    id: &str,
) {
    let mut generations = generations.borrow_mut();
    let generation = generations.entry(id.to_owned()).or_insert(0);
    *generation += 1;
}

fn toggle_node_expanded(nodes: &mut [TreeNode], target_id: &str, force: Option<bool>) -> bool {
    for n in nodes {
        if n.id == target_id {
            if !n.children.is_empty() || n.lazy {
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

    fn expand_node(&mut self, id: &str) -> bool {
        if let Some(cb) = self.on_expand.as_mut()
            && let Some(children) = cb(id)
        {
            self.expansion_overrides.insert(id.to_owned(), true);
            let mut children = Some(children);
            self.roots.update(|roots| {
                attach_children(roots, id, &mut children);
            });
            return true;
        }
        if let Some(cb) = self.on_expand_async.as_mut() {
            let generation = {
                let mut generations = self.load_generations.borrow_mut();
                let generation = generations.entry(id.to_owned()).or_insert(0);
                *generation += 1;
                *generation
            };
            let completion = TreeLoadCompletion {
                roots: self.roots,
                generations: self.load_generations.clone(),
                node_id: id.to_owned(),
                generation,
            };
            cb(id, completion);
            self.expansion_overrides.insert(id.to_owned(), true);
            return true;
        }
        false
    }
}

impl Widget for TreeViewWidget {
    fn prefers_fill_width(&self) -> bool {
        true
    }
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((sel, multi, roots), deps) = reactive::track_reads(|| {
            (
                self.selected.get(),
                self.multi_selection.map(|m| m.get()).unwrap_or_default(),
                self.roots.get(),
            )
        });
        let changed =
            sel != self.cached_selected || multi != self.cached_multi || roots != self.cached_roots;
        if changed {
            if roots != self.cached_roots && !self.cached_roots.is_empty() {
                let mut old_nodes = FxHashMap::default();
                let mut new_nodes = FxHashMap::default();
                collect_tree_nodes(&self.cached_roots, &mut old_nodes);
                collect_tree_nodes(&roots, &mut new_nodes);
                for (id, old_node) in &old_nodes {
                    if new_nodes.get(id) != Some(old_node) {
                        invalidate_tree_load(&self.load_generations, id);
                    }
                }
            }
            self.cached_selected = sel;
            self.cached_multi = multi;
            self.cached_roots = roots;
            self.flat.clear();
            flatten_nodes(
                &self.cached_roots,
                0,
                &self.expansion_overrides,
                &mut self.flat,
            );
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y());
            let pending_loads: Vec<String> = self
                .flat
                .iter()
                .filter(|row| row.expanded && row.lazy)
                .map(|row| row.id.clone())
                .collect();
            for id in pending_loads {
                self.expand_node(&id);
            }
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
                let is_sel = self.cached_selected.as_deref() == Some(row.id.as_str())
                    || self.cached_multi.contains(&row.id);
                let is_hov = self.hovered_row == Some(idx);

                if let Some(ref painter) = self.node_painter {
                    painter(cx, &row.id, &row.label, row.depth, row_rect, is_sel);
                    continue;
                }

                if is_sel {
                    cx.fill_rounded_rect(
                        RoundedRect::from_rect(row_rect, 4.),
                        if state.contains(NodeFlags::FOCUSED) {
                            theme.selection
                        } else {
                            theme.selection_inactive
                        },
                    );
                    cx.fill_rounded_rect(
                        RoundedRect::from_rect(
                            Rect::new(
                                row_rect.x0,
                                y + 5.,
                                row_rect.x0 + 3.,
                                y + self.row_height - 5.,
                            ),
                            1.5,
                        ),
                        theme.accent,
                    );
                } else if is_hov {
                    cx.fill_rounded_rect(
                        RoundedRect::from_rect(row_rect, 4.0),
                        theme.surface_alt_bg,
                    );
                }

                let x_base = bounds.x0 + 8.0 + row.depth as f64 * self.indent;
                let text_y = y + (self.row_height - 15.0) * 0.5;
                let text_color = theme.text;
                if row.has_children {
                    crate::icons::disclosure(
                        cx,
                        Point::new(x_base + 4., y + self.row_height * 0.5),
                        row.expanded,
                        theme.muted_text,
                    );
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
                if let Some(idx) = self.row_at_y(bounds, pos.y) {
                    let row = self.flat[idx].clone();
                    let chevron_x0 = bounds.x0 + 4.0 + row.depth as f64 * self.indent;
                    let chevron_x1 = chevron_x0 + 20.0;
                    if pos.x >= chevron_x0 && pos.x <= chevron_x1 {
                        if !row.expanded {
                            if !self.expand_node(&row.id) && row.has_children {
                                self.expansion_overrides.insert(row.id.clone(), true);
                                self.roots.update(|roots| {
                                    toggle_node_expanded(roots, &row.id, Some(true));
                                });
                            }
                        } else if row.has_children {
                            self.expansion_overrides.insert(row.id.clone(), false);
                            invalidate_tree_load(&self.load_generations, &row.id);
                            self.roots.update(|roots| {
                                toggle_node_expanded(roots, &row.id, Some(false));
                            });
                        }
                    }
                    if let Some(m) = self.multi_selection {
                        m.update(|set| {
                            if modifiers.contains(Modifiers::CTRL) {
                                if !set.remove(&row.id) {
                                    set.insert(row.id.clone());
                                }
                            } else {
                                set.clear();
                                set.insert(row.id.clone());
                            }
                        });
                    }
                    self.selected.set(Some(row.id));
                    self.ensure_row_visible(idx);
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
                                if !self.expand_node(&id) {
                                    self.expansion_overrides.insert(id.clone(), true);
                                    self.roots.update(|roots| {
                                        toggle_node_expanded(roots, &id, Some(true));
                                    });
                                }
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
                                self.expansion_overrides.insert(id.clone(), false);
                                invalidate_tree_load(&self.load_generations, &id);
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
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Tree);
        if let Some(sel) = &self.cached_selected {
            node.set_value(sel.clone());
        }
        Some(node)
    }
}
