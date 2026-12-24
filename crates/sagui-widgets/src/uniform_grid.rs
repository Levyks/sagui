//! `UniformGrid` layout panel — arranges children in equal-sized rows and columns.

use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, ViewTuple, Widget};

pub struct UniformGrid<C> {
    modifiers: sagui_core::tree::Modifiers,
    children: C,
    rows: ReactiveProp<usize>,
    columns: ReactiveProp<usize>,
    spacing: ReactiveProp<f64>,
}

/// Creates a `UniformGrid` with optional explicit `rows` / `columns` (0 = auto-compute square).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn uniform_grid<C: ViewTuple>(children: C) -> UniformGrid<C> {
    UniformGrid {
        modifiers: Default::default(),
        children,
        rows: ReactiveProp::Static(0),
        columns: ReactiveProp::Static(0),
        spacing: ReactiveProp::Static(0.0),
    }
}

impl<C> UniformGrid<C> {
    pub fn rows(mut self, rows: impl IntoReactive<usize>) -> Self {
        self.rows = rows.into_reactive();
        self
    }

    pub fn columns(mut self, columns: impl IntoReactive<usize>) -> Self {
        self.columns = columns.into_reactive();
        self
    }

    pub fn gap(self, gap: impl IntoReactive<f64> + Clone) -> Self {
        self.spacing(gap)
    }
    pub fn spacing(mut self, spacing: impl IntoReactive<f64>) -> Self {
        self.spacing = spacing.into_reactive().map(|v| v.max(0.0));
        self
    }
}

struct UniformGridWidget {
    source_rows: ReactiveProp<usize>,
    source_columns: ReactiveProp<usize>,
    source_spacing: ReactiveProp<f64>,
    rows: usize,
    columns: usize,
    spacing: f64,
    resolved_rows: usize,
    resolved_cols: usize,
}

impl<C: ViewTuple> UniformGrid<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: ViewTuple> View for UniformGrid<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let children = self.children.build_all(tree);
            tree.insert_widget(
                UniformGridWidget {
                    source_rows: self.rows,
                    source_columns: self.columns,
                    source_spacing: self.spacing,
                    rows: 0,
                    columns: 0,
                    spacing: 0.0,
                    resolved_rows: 1,
                    resolved_cols: 1,
                },
                children,
            )
        };
        modifiers.apply(tree, id)
    }
}

impl UniformGridWidget {
    fn resolve_dims(&self, count: usize) -> (usize, usize) {
        if count == 0 {
            return (1, 1);
        }
        match (self.rows, self.columns) {
            (0, 0) => {
                let cols = (count as f64).sqrt().ceil() as usize;
                let rows = count.div_ceil(cols);
                (rows.max(1), cols.max(1))
            }
            (r, 0) => (r.max(1), count.div_ceil(r.max(1)).max(1)),
            (0, c) => (count.div_ceil(c.max(1)).max(1), c.max(1)),
            (r, c) => (r.max(1), c.max(1)),
        }
    }
}

impl Widget for UniformGridWidget {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.source_rows.update(&mut self.rows)
                | self.source_columns.update(&mut self.columns)
                | self.source_spacing.update(&mut self.spacing)
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let (rows, cols) = self.resolve_dims(children.len());
        self.resolved_rows = rows;
        self.resolved_cols = cols;

        let gap_w = self.spacing * (cols.saturating_sub(1) as f64);
        let gap_h = self.spacing * (rows.saturating_sub(1) as f64);
        let cell_max_w = if constraints.max.width.is_finite() {
            ((constraints.max.width - gap_w) / cols as f64).max(0.0)
        } else {
            f64::INFINITY
        };
        let cell_max_h = if constraints.max.height.is_finite() {
            ((constraints.max.height - gap_h) / rows as f64).max(0.0)
        } else {
            f64::INFINITY
        };
        let cell_c = BoxConstraints::loose(Size::new(cell_max_w, cell_max_h));

        let mut max_w = 0.0_f64;
        let mut max_h = 0.0_f64;
        for &child in children {
            let sz = cx.measure_child(child, cell_c);
            max_w = max_w.max(sz.width);
            max_h = max_h.max(sz.height);
        }
        let total = Size::new(max_w * cols as f64 + gap_w, max_h * rows as f64 + gap_h);
        constraints.constrain(total)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let rows = self.resolved_rows.max(1);
        let cols = self.resolved_cols.max(1);
        let gap_w = self.spacing * (cols.saturating_sub(1) as f64);
        let gap_h = self.spacing * (rows.saturating_sub(1) as f64);
        let cell_w = ((bounds.width() - gap_w) / cols as f64).max(0.0);
        let cell_h = ((bounds.height() - gap_h) / rows as f64).max(0.0);

        for (i, &child) in children.iter().enumerate() {
            let r = i / cols;
            let c = i % cols;
            let x = bounds.x0 + c as f64 * (cell_w + self.spacing);
            let y = bounds.y0 + r as f64 * (cell_h + self.spacing);
            let cell = Rect::from_origin_size(Point::new(x, y), Size::new(cell_w, cell_h));
            let cell = crate::stack::aligned_in_cell(cx, child, cell);
            cx.arrange_child(child, cell);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}
