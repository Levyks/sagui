//! `UniformGrid` layout panel — arranges children in equal-sized rows and columns.

use rustc_hash::FxHashSet;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, ViewTuple, Widget};

pub struct UniformGrid {
    modifiers: sagui_core::tree::Modifiers,
    children: Vec<sagui_core::tree::AnyView>,
    rows: ReactiveProp<usize>,
    columns: ReactiveProp<usize>,
    spacing: ReactiveProp<f64>,
    fit: Option<Box<Fit>>,
}

/// Columns chosen by the width. Only `.min_column_width(..)` links its code.
struct Fit {
    source: ReactiveProp<f64>,
    min: f64,
    measure: fn(&UniformGridWidget, &mut TreeLayoutCx<'_>, &[NodeId], BoxConstraints) -> Size,
    arrange: fn(&UniformGridWidget, &mut TreeLayoutCx<'_>, &[NodeId], Rect),
}

/// Creates a `UniformGrid` with optional explicit `rows` / `columns` (0 = auto-compute square).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn uniform_grid<C: ViewTuple>(children: C) -> UniformGrid {
    UniformGrid {
        modifiers: Default::default(),
        children: children.into_children(),
        rows: ReactiveProp::Static(0),
        columns: ReactiveProp::Static(0),
        spacing: ReactiveProp::Static(0.0),
        fit: None,
    }
}

impl UniformGrid {
    #[inline(never)]
    pub fn rows(mut self, rows: impl IntoReactive<usize>) -> Self {
        self.rows = rows.into_reactive();
        self
    }

    #[inline(never)]
    pub fn columns(mut self, columns: impl IntoReactive<usize>) -> Self {
        self.columns = columns.into_reactive();
        self
    }

    /// As many equal columns as fit with at least `width` each and the gap
    /// between them: never more than there are visible children, at least one,
    /// and one narrower than `width` when the place is. With
    /// [`columns`](Self::columns) too, that is the most there are.
    ///
    /// Hidden children take no cell, each row is as tall as its tallest child,
    /// and [`rows`](Self::rows) is ignored. Where the width has no end, as in a
    /// horizontal scroll, every visible child gets a column, as wide as the
    /// widest child and at least `width`.
    ///
    /// ```
    /// # use sagui_widgets::{label, uniform_grid};
    /// let cards = uniform_grid((label("One"), label("Two")))
    ///     .min_column_width(280.0)
    ///     .gap(16.0);
    /// ```
    #[inline(never)]
    pub fn min_column_width(mut self, width: impl IntoReactive<f64>) -> Self {
        self.fit = Some(Box::new(Fit {
            source: width.into_reactive().map(|v| v.max(0.0)),
            min: 0.0,
            measure: UniformGridWidget::measure_fit,
            arrange: UniformGridWidget::arrange_fit,
        }));
        self
    }

    #[inline(never)]
    pub fn gap(self, gap: impl IntoReactive<f64> + Clone) -> Self {
        self.spacing(gap)
    }
    #[inline(never)]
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
    fit: Option<Box<Fit>>,
    resolved_rows: usize,
    resolved_cols: usize,
}

impl UniformGrid {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for UniformGrid {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let children = sagui_core::tree::build_children(self.children, tree);
            tree.insert_widget(
                UniformGridWidget {
                    source_rows: self.rows,
                    source_columns: self.columns,
                    source_spacing: self.spacing,
                    rows: 0,
                    columns: 0,
                    spacing: 0.0,
                    fit: self.fit,
                    resolved_rows: 1,
                    resolved_cols: 1,
                },
                children,
            )
        };
        self.modifiers.apply(tree, id)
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

/// The columns for one width, and how tall each row of them is.
struct Plan {
    shown: Vec<NodeId>,
    columns: usize,
    cell: f64,
    rows: Vec<f64>,
}

impl UniformGridWidget {
    fn plan(&self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], width: f64) -> Plan {
        let min = self.fit.as_ref().map_or(0.0, |fit| fit.min);
        let shown: Vec<NodeId> = children
            .iter()
            .copied()
            .filter(|&child| cx.participates(child))
            .collect();
        let most = match self.columns {
            0 => shown.len(),
            limit => limit.min(shown.len()),
        }
        .max(1);
        let (columns, cell) = if width.is_finite() {
            // Half a pixel, so that snapping to pixels does not lose a column.
            let fit = (width + self.spacing + 0.5) / (min + self.spacing).max(1.0);
            let columns = (fit as usize).clamp(1, most);
            let gaps = self.spacing * (columns - 1) as f64;
            (columns, ((width - gaps) / columns as f64).max(0.0))
        } else {
            let loose = BoxConstraints::loose(Size::new(f64::INFINITY, f64::INFINITY));
            let widest = shown
                .iter()
                .map(|&child| cx.measure_child(child, loose).width)
                .fold(min, f64::max);
            (most, widest)
        };
        let room = BoxConstraints::loose(Size::new(cell, f64::INFINITY));
        let rows = shown
            .chunks(columns)
            .map(|row| {
                row.iter()
                    .map(|&child| cx.measure_child(child, room).height)
                    .fold(0.0, f64::max)
            })
            .collect();
        Plan {
            shown,
            columns,
            cell,
            rows,
        }
    }

    fn measure_fit(
        &self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        for &child in children {
            if !cx.participates(child) {
                cx.measure_child(child, constraints);
            }
        }
        let plan = self.plan(cx, children, constraints.max.width);
        if plan.shown.is_empty() {
            return constraints.constrain(Size::ZERO);
        }
        let between = |count: usize| self.spacing * count.saturating_sub(1) as f64;
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            plan.cell * plan.columns as f64 + between(plan.columns)
        };
        let height = plan.rows.iter().sum::<f64>() + between(plan.rows.len());
        constraints.constrain(Size::new(width, height))
    }

    fn arrange_fit(&self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        for &child in children {
            if !cx.participates(child) {
                cx.arrange_child(child, Rect::ZERO);
            }
        }
        let plan = self.plan(cx, children, bounds.width());
        let mut y = bounds.y0;
        for (row, &height) in plan.shown.chunks(plan.columns).zip(&plan.rows) {
            for (column, &child) in row.iter().enumerate() {
                let x = bounds.x0 + column as f64 * (plan.cell + self.spacing);
                let size = Size::new(plan.cell, height);
                let cell = Rect::from_origin_size(Point::new(x, y), size);
                let cell = crate::stack::aligned_in_cell(cx, child, cell);
                cx.arrange_child(child, cell);
            }
            y += height + self.spacing;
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
                | match &mut self.fit {
                    Some(fit) => fit.source.update(&mut fit.min),
                    None => false,
                }
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if let Some(fit) = &self.fit {
            return (fit.measure)(self, cx, children, constraints);
        }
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
        if let Some(fit) = &self.fit {
            return (fit.arrange)(self, cx, children, bounds);
        }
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
