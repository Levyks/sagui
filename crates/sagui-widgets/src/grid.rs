use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::held::RcFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, Memo, ReactiveProp, ReadSignal, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{AnyView, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// WPF/MewUI-style track sizing unit for `Grid` rows and columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GridLength {
    /// Fixed size in DIPs.
    Px(f64),
    /// Sizes to fit the largest child in this track.
    Auto,
    /// Takes a proportional share of remaining space.
    Star(f64),
}

impl GridLength {
    pub const STAR: Self = Self::Star(1.0);
}

/// Conversion accepted by reactive grid row/column definition setters.
pub trait IntoGridTracks {
    fn into_grid_tracks(self) -> ReactiveProp<Vec<GridLength>>;
}

impl IntoGridTracks for Vec<GridLength> {
    fn into_grid_tracks(self) -> ReactiveProp<Vec<GridLength>> {
        ReactiveProp::Static(self)
    }
}

impl<const N: usize> IntoGridTracks for [GridLength; N] {
    fn into_grid_tracks(self) -> ReactiveProp<Vec<GridLength>> {
        ReactiveProp::Static(self.to_vec())
    }
}

impl IntoGridTracks for RwSignal<Vec<GridLength>> {
    fn into_grid_tracks(self) -> ReactiveProp<Vec<GridLength>> {
        self.into_reactive()
    }
}

impl IntoGridTracks for ReadSignal<Vec<GridLength>> {
    fn into_grid_tracks(self) -> ReactiveProp<Vec<GridLength>> {
        self.into_reactive()
    }
}

impl IntoGridTracks for Memo<Vec<GridLength>> {
    fn into_grid_tracks(self) -> ReactiveProp<Vec<GridLength>> {
        self.into_reactive()
    }
}

impl<F: Fn() -> Vec<GridLength> + 'static> IntoGridTracks for F {
    fn into_grid_tracks(self) -> ReactiveProp<Vec<GridLength>> {
        ReactiveProp::Dynamic(RcFn::new(std::rc::Rc::new(self)))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GridPlacement {
    pub row: usize,
    pub col: usize,
    pub row_span: usize,
    pub col_span: usize,
}

pub struct GridItem<V> {
    pub placement: GridPlacement,
    pub view: V,
}

impl<V> GridItem<V> {
    #[inline(never)]
    pub fn row_span(mut self, span: usize) -> Self {
        self.placement.row_span = span.max(1);
        self
    }

    #[inline(never)]
    pub fn col_span(mut self, span: usize) -> Self {
        self.placement.col_span = span.max(1);
        self
    }
}

/// Extension method `.grid_cell(row, col)` on any `View`.
pub trait GridCellExt: View + Sized {
    fn grid_cell(self, row: usize, col: usize) -> GridItem<Self> {
        GridItem {
            placement: GridPlacement {
                row,
                col,
                row_span: 1,
                col_span: 1,
            },
            view: self,
        }
    }
}

impl<V: View> GridCellExt for V {}

pub trait IntoGridEntry: 'static {
    fn into_entry(self) -> GridItem<AnyView>;
}

impl<V: View> IntoGridEntry for GridItem<V> {
    fn into_entry(self) -> GridItem<AnyView> {
        GridItem {
            placement: self.placement,
            view: self.view.into_child(),
        }
    }
}

impl<V: View> IntoGridEntry for V {
    fn into_entry(self) -> GridItem<AnyView> {
        self.grid_cell(0, 0).into_entry()
    }
}

pub trait GridTuple: 'static {
    fn into_entries(self) -> Vec<GridItem<AnyView>>;
}

impl<V: View> GridTuple for Vec<GridItem<V>> {
    fn into_entries(self) -> Vec<GridItem<AnyView>> {
        self.into_iter().map(IntoGridEntry::into_entry).collect()
    }
}

macro_rules! impl_grid_tuple {
    ($($idx:tt : $T:ident),+) => {
        impl<$($T: IntoGridEntry),+> GridTuple for ($($T,)+) {
            fn into_entries(self) -> Vec<GridItem<AnyView>> {
                vec![$(self.$idx.into_entry()),+]
            }
        }
    };
}

impl_grid_tuple!(0: G0);
impl_grid_tuple!(0: G0, 1: G1);
impl_grid_tuple!(0: G0, 1: G1, 2: G2);
impl_grid_tuple!(0: G0, 1: G1, 2: G2, 3: G3);
impl_grid_tuple!(0: G0, 1: G1, 2: G2, 3: G3, 4: G4);
impl_grid_tuple!(0: G0, 1: G1, 2: G2, 3: G3, 4: G4, 5: G5);
impl_grid_tuple!(0: G0, 1: G1, 2: G2, 3: G3, 4: G4, 5: G5, 6: G6);
impl_grid_tuple!(0: G0, 1: G1, 2: G2, 3: G3, 4: G4, 5: G5, 6: G6, 7: G7);

pub struct Grid {
    modifiers: sagui_core::tree::Modifiers,
    rows: ReactiveProp<Vec<GridLength>>,
    cols: ReactiveProp<Vec<GridLength>>,
    row_spacing: ReactiveProp<f64>,
    col_spacing: ReactiveProp<f64>,
    padding: ReactiveProp<Insets>,
    background: ReactiveProp<Option<Color>>,
    children: Vec<GridItem<AnyView>>,
}

/// Creates a WPF/MewUI-style `Grid` supporting `Px`, `Auto`, and `Star` rows/columns.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn grid<C: GridTuple>(children: C) -> Grid {
    Grid {
        modifiers: Default::default(),
        rows: ReactiveProp::Static(vec![GridLength::STAR]),
        cols: ReactiveProp::Static(vec![GridLength::STAR]),
        row_spacing: ReactiveProp::Static(0.0),
        col_spacing: ReactiveProp::Static(0.0),
        padding: ReactiveProp::Static(Insets::ZERO),
        background: ReactiveProp::Static(None),
        children: children.into_entries(),
    }
}

impl Grid {
    #[inline(never)]
    pub fn rows(mut self, rows: impl IntoGridTracks) -> Self {
        self.rows = rows.into_grid_tracks().map(nonempty_tracks);
        self
    }

    #[inline(never)]
    pub fn columns(mut self, cols: impl IntoGridTracks) -> Self {
        self.cols = cols.into_grid_tracks().map(nonempty_tracks);
        self
    }

    #[inline(never)]
    pub fn gap(self, gap: impl IntoReactive<f64> + Clone) -> Self {
        self.spacing(gap)
    }
    #[inline(never)]
    pub fn spacing(mut self, spacing: impl IntoReactive<f64> + Clone) -> Self {
        self.row_spacing = spacing.clone().into_reactive();
        self.col_spacing = spacing.into_reactive();
        self
    }

    #[inline(never)]
    pub fn row_spacing(mut self, spacing: impl IntoReactive<f64>) -> Self {
        self.row_spacing = spacing.into_reactive();
        self
    }

    #[inline(never)]
    pub fn col_spacing(mut self, spacing: impl IntoReactive<f64>) -> Self {
        self.col_spacing = spacing.into_reactive();
        self
    }

    #[inline(never)]
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }

    #[inline(never)]
    pub fn background(mut self, color: impl IntoReactive<Color>) -> Self {
        self.background = color.into_reactive().map(Some);
        self
    }
}

fn nonempty_tracks(mut tracks: Vec<GridLength>) -> Vec<GridLength> {
    if tracks.is_empty() {
        tracks.push(GridLength::STAR);
    }
    tracks
}

struct GridWidget {
    source_rows: ReactiveProp<Vec<GridLength>>,
    source_cols: ReactiveProp<Vec<GridLength>>,
    source_row_spacing: ReactiveProp<f64>,
    source_col_spacing: ReactiveProp<f64>,
    source_padding: ReactiveProp<Insets>,
    source_background: ReactiveProp<Option<Color>>,
    rows: Vec<GridLength>,
    cols: Vec<GridLength>,
    row_spacing: f64,
    col_spacing: f64,
    padding: Insets,
    background: Option<Color>,
    placements: Vec<GridPlacement>,
    measured_col_widths: Vec<f64>,
    measured_row_heights: Vec<f64>,
}

impl Grid {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Grid {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let (ids, placements) = self
                .children
                .into_iter()
                .map(|item| (item.view.build(tree), item.placement))
                .unzip::<_, _, SmallVec<_>, Vec<_>>();
            tree.insert_widget(
                GridWidget {
                    source_rows: self.rows,
                    source_cols: self.cols,
                    source_row_spacing: self.row_spacing,
                    source_col_spacing: self.col_spacing,
                    source_padding: self.padding,
                    source_background: self.background,
                    rows: vec![GridLength::STAR],
                    cols: vec![GridLength::STAR],
                    row_spacing: 0.0,
                    col_spacing: 0.0,
                    padding: Insets::ZERO,
                    background: None,
                    placements,
                    measured_col_widths: Vec::new(),
                    measured_row_heights: Vec::new(),
                },
                ids,
            )
        };
        modifiers.apply(tree, id)
    }
}

fn resolve_tracks(
    defs: &[GridLength],
    auto_sizes: &[f64],
    available: f64,
    spacing: f64,
) -> Vec<f64> {
    let n = defs.len();
    let total_gap = if n > 1 { spacing * (n - 1) as f64 } else { 0.0 };
    let mut sizes = vec![0.0; n];
    let mut fixed_sum = 0.0;
    let mut star_weight_sum = 0.0;

    for (i, &def) in defs.iter().enumerate() {
        match def {
            GridLength::Px(px) => {
                sizes[i] = px.max(0.0);
                fixed_sum += sizes[i];
            }
            GridLength::Auto => {
                sizes[i] = auto_sizes.get(i).copied().unwrap_or(0.0);
                fixed_sum += sizes[i];
            }
            GridLength::Star(w) => {
                star_weight_sum += w.max(0.0);
            }
        }
    }

    if star_weight_sum > 0.0 {
        if available.is_finite() {
            let rem = (available - total_gap - fixed_sum).max(0.0);
            for (i, &def) in defs.iter().enumerate() {
                if let GridLength::Star(w) = def {
                    sizes[i] = rem * (w.max(0.0) / star_weight_sum);
                }
            }
        } else {
            for (i, &def) in defs.iter().enumerate() {
                if matches!(def, GridLength::Star(_)) {
                    sizes[i] = auto_sizes.get(i).copied().unwrap_or(0.0);
                }
            }
        }
    }

    sizes
}

impl Widget for GridWidget {
    fn hit_test_visible(&self) -> bool {
        self.background.is_some_and(|color| color.a > 0)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.source_rows.update(&mut self.rows)
                | self.source_cols.update(&mut self.cols)
                | self.source_row_spacing.update(&mut self.row_spacing)
                | self.source_col_spacing.update(&mut self.col_spacing)
                | self.source_padding.update(&mut self.padding)
                | self.source_background.update(&mut self.background)
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let num_rows = self.rows.len();
        let num_cols = self.cols.len();
        let mut auto_cols = vec![0.0_f64; num_cols];
        let mut auto_rows = vec![0.0_f64; num_rows];

        // Pass 1: measure children for Auto/Star intrinsic hints.
        let mut widths = Vec::with_capacity(children.len());
        for (idx, &child) in children.iter().enumerate() {
            let p = self.placements[idx];
            let r = p.row.min(num_rows - 1);
            let c = p.col.min(num_cols - 1);
            let max_w = if p.col_span == 1 {
                match self.cols[c] {
                    GridLength::Px(px) => px,
                    _ => f64::INFINITY,
                }
            } else {
                f64::INFINITY
            };
            let max_h = if p.row_span == 1 {
                match self.rows[r] {
                    GridLength::Px(px) => px,
                    _ => f64::INFINITY,
                }
            } else {
                f64::INFINITY
            };
            let size = cx.measure_child(child, BoxConstraints::loose(Size::new(max_w, max_h)));
            widths.push(size.width);
            if p.col_span == 1 {
                auto_cols[c] = auto_cols[c].max(size.width);
            }
            if p.row_span == 1 {
                auto_rows[r] = auto_rows[r].max(size.height);
            }
        }

        let inner_w = (constraints.max.width - self.padding.x_value()).max(0.0);
        let inner_h = (constraints.max.height - self.padding.y_value()).max(0.0);
        self.measured_col_widths =
            resolve_tracks(&self.cols, &auto_cols, inner_w, self.col_spacing);
        // Text that gets less than its width may wrap, and its row be taller for it.
        for (idx, &child) in children.iter().enumerate() {
            let p = self.placements[idx];
            let r = p.row.min(num_rows - 1);
            let width = self
                .cell_size(p, &self.measured_col_widths, &auto_rows)
                .width;
            if p.row_span == 1 && self.rows[r] == GridLength::Auto && width < widths[idx] - 0.01 {
                let room = BoxConstraints::loose(Size::new(width, f64::INFINITY));
                auto_rows[r] = auto_rows[r].max(cx.measure_child(child, room).height);
            }
        }
        self.measured_row_heights =
            resolve_tracks(&self.rows, &auto_rows, inner_h, self.row_spacing);

        // Pass 2: re-measure children inside their resolved cell sizes.
        for (idx, &child) in children.iter().enumerate() {
            let p = self.placements[idx];
            let cell = self.cell_size(p, &self.measured_col_widths, &self.measured_row_heights);
            let _ = cx.measure_child(child, BoxConstraints::loose(cell));
        }

        let total_w: f64 = self.measured_col_widths.iter().sum::<f64>()
            + self.col_spacing * num_cols.saturating_sub(1) as f64
            + self.padding.x_value();
        let total_h: f64 = self.measured_row_heights.iter().sum::<f64>()
            + self.row_spacing * num_rows.saturating_sub(1) as f64
            + self.padding.y_value();
        Size::new(total_w, total_h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let inner_w = (bounds.width() - self.padding.x_value()).max(0.0);
        let inner_h = (bounds.height() - self.padding.y_value()).max(0.0);
        let col_widths = resolve_tracks(
            &self.cols,
            &self.measured_col_widths,
            inner_w,
            self.col_spacing,
        );
        let row_heights = resolve_tracks(
            &self.rows,
            &self.measured_row_heights,
            inner_h,
            self.row_spacing,
        );

        let mut col_x = Vec::with_capacity(col_widths.len());
        let mut x = bounds.x0 + self.padding.x0;
        for &w in &col_widths {
            col_x.push(x);
            x += w + self.col_spacing;
        }

        let mut row_y = Vec::with_capacity(row_heights.len());
        let mut y = bounds.y0 + self.padding.y0;
        for &h in &row_heights {
            row_y.push(y);
            y += h + self.row_spacing;
        }

        for (idx, &child) in children.iter().enumerate() {
            let p = self.placements[idx];
            let r = p.row.min(row_heights.len() - 1);
            let c = p.col.min(col_widths.len() - 1);
            let size = self.cell_size(p, &col_widths, &row_heights);
            let cell = Rect::from_origin_size(Point::new(col_x[c], row_y[r]), size);
            let cell = crate::stack::aligned_in_cell(cx, child, cell);
            cx.arrange_child(child, cell);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if let Some(bg) = self.background {
            cx.fill_rect(bounds, bg);
        }
    }
}

impl GridWidget {
    fn cell_size(&self, p: GridPlacement, col_widths: &[f64], row_heights: &[f64]) -> Size {
        let c0 = p.col.min(col_widths.len() - 1);
        let c1 = (c0 + p.col_span.max(1)).min(col_widths.len());
        let r0 = p.row.min(row_heights.len() - 1);
        let r1 = (r0 + p.row_span.max(1)).min(row_heights.len());

        let w: f64 = col_widths[c0..c1].iter().sum::<f64>()
            + self.col_spacing * (c1 - c0).saturating_sub(1) as f64;
        let h: f64 = row_heights[r0..r1].iter().sum::<f64>()
            + self.row_spacing * (r1 - r0).saturating_sub(1) as f64;
        Size::new(w, h)
    }
}

impl GridTuple for sagui_core::tree::Children {
    fn into_entries(self) -> Vec<GridItem<AnyView>> {
        Vec::new()
    }
}
impl<C: GridTuple, V: IntoGridEntry> GridTuple for sagui_core::tree::Append<C, V> {
    fn into_entries(self) -> Vec<GridItem<AnyView>> {
        let mut entries = self.0.into_entries();
        entries.push(self.1.into_entry());
        entries
    }
}
