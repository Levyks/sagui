use crate::control_line::ControlLine;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::Alignment;
use sagui_core::tree::{
    NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, ViewTuple, Widget,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Vertical,
    Horizontal,
}

impl IntoReactive<Orientation> for Orientation {
    fn into_reactive(self) -> ReactiveProp<Self> {
        ReactiveProp::Static(self)
    }
}

pub struct StackPanel<C> {
    modifiers: sagui_core::tree::Modifiers,
    orientation: ReactiveProp<Orientation>,
    spacing: ReactiveProp<f64>,
    padding: ReactiveProp<Insets>,
    explicit_alignment: bool,
    align: ReactiveProp<Alignment>,
    /// Set by [`align_controls`](StackPanel::align_controls), so that applications
    /// without it link none of it.
    line_up: Option<LineUp>,
    control_child: Option<ControlChild>,
    background: ReactiveProp<Option<Color>>,
    children: C,
}

/// Creates a vertical `StackPanel` from a tuple or `Vec` of child views.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn vstack<C: ViewTuple>(children: C) -> StackPanel<C> {
    StackPanel {
        modifiers: Default::default(),
        orientation: ReactiveProp::Static(Orientation::Vertical),
        spacing: ReactiveProp::Static(0.0),
        padding: ReactiveProp::Static(Insets::ZERO),
        explicit_alignment: false,
        align: ReactiveProp::Static(Alignment::Start),
        line_up: None,
        control_child: None,
        background: ReactiveProp::Static(None),
        children,
    }
}

/// Creates a horizontal `StackPanel` from a tuple or `Vec` of child views.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn hstack<C: ViewTuple>(children: C) -> StackPanel<C> {
    StackPanel {
        modifiers: Default::default(),
        orientation: ReactiveProp::Static(Orientation::Horizontal),
        spacing: ReactiveProp::Static(0.0),
        padding: ReactiveProp::Static(Insets::ZERO),
        explicit_alignment: false,
        align: ReactiveProp::Static(Alignment::Start),
        line_up: None,
        control_child: None,
        background: ReactiveProp::Static(None),
        children,
    }
}

impl<C> StackPanel<C> {
    pub fn orientation(mut self, orientation: impl IntoReactive<Orientation>) -> Self {
        self.orientation = orientation.into_reactive();
        self
    }

    pub fn gap(self, gap: impl IntoReactive<f64>) -> Self {
        self.spacing(gap)
    }
    pub fn stretch(self) -> Self {
        self.align(Alignment::Stretch)
    }
    pub fn spacing(mut self, spacing: impl IntoReactive<f64>) -> Self {
        self.spacing = spacing.into_reactive();
        self
    }

    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }

    /// Sets cross-axis alignment (`Start`, `Center`, `End`, or `Stretch`).
    pub fn align(mut self, align: impl IntoReactive<Alignment>) -> Self {
        self.explicit_alignment = true;
        self.align = align.into_reactive();
        self
    }

    pub fn background(mut self, color: impl IntoReactive<Color>) -> Self {
        self.background = color.into_reactive().map(Some);
        self
    }

    /// In a row, places the children so that the middles of their controls line
    /// up: a button stands beside the box of a labelled field, not beside its
    /// label or its error. Labels stand above, messages hang below, the row is as
    /// tall as all of that needs, and a message that appears moves nothing beside
    /// it. A view without a control of its own counts as a whole. Takes the place
    /// of [`align`](Self::align); a view with its own `v_align` is placed by that
    /// instead. A column is not affected.
    pub fn align_controls(mut self) -> Self {
        self.line_up = Some(LineUp {
            measure: StackPanelWidget::measure_controls,
            arrange: StackPanelWidget::arrange_controls,
        });
        self
    }

    /// Makes the control of the child at `index` the control of this column, as in
    /// [`field`](crate::form::field).
    pub(crate) fn control_child(mut self, index: usize) -> Self {
        self.control_child = Some(ControlChild {
            index,
            measure: StackPanelWidget::measure_control_child,
        });
        self
    }
}

/// How a row places its children by their controls.
#[derive(Clone, Copy)]
struct LineUp {
    /// Returns the height of the row.
    measure: fn(&mut StackPanelWidget, &mut TreeLayoutCx<'_>, &[NodeId]) -> f64,
    arrange: fn(&StackPanelWidget, &mut TreeLayoutCx<'_>, &[NodeId], Rect),
}

/// The child of a column whose control is the column's.
#[derive(Clone, Copy)]
struct ControlChild {
    index: usize,
    measure: fn(&mut StackPanelWidget, &mut TreeLayoutCx<'_>, &[NodeId], usize),
}

struct StackPanelWidget {
    source_orientation: ReactiveProp<Orientation>,
    source_spacing: ReactiveProp<f64>,
    source_padding: ReactiveProp<Insets>,
    source_align: ReactiveProp<Alignment>,
    source_background: ReactiveProp<Option<Color>>,
    orientation: Orientation,
    spacing: f64,
    padding: Insets,
    explicit_alignment: bool,
    align: Alignment,
    background: Option<Color>,
    child_sizes: Vec<Size>,
    line_up: Option<LineUp>,
    control_child: Option<ControlChild>,
    /// Each child's control, when the row lines them up, and the line they make.
    controls: Vec<(Alignment, (f64, f64))>,
    line: ControlLine,
    /// What [`Widget::control_box`] answers, if not the whole panel.
    control: Option<(f64, f64)>,
}

impl<C: ViewTuple> StackPanel<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: ViewTuple> View for StackPanel<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_ids = self.children.build_all(tree);
            tree.insert_widget(
                StackPanelWidget {
                    source_orientation: self.orientation,
                    source_spacing: self.spacing,
                    source_padding: self.padding,
                    source_align: self.align,
                    source_background: self.background,
                    orientation: Orientation::Vertical,
                    spacing: 0.0,
                    padding: Insets::ZERO,
                    explicit_alignment: self.explicit_alignment,
                    align: Alignment::Start,
                    background: None,
                    child_sizes: Vec::new(),
                    line_up: self.line_up,
                    control_child: self.control_child,
                    controls: Vec::new(),
                    line: ControlLine::default(),
                    control: None,
                },
                child_ids,
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for StackPanelWidget {
    fn hit_test_visible(&self) -> bool {
        self.background.is_some_and(|color| color.a > 0)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.source_orientation.update(&mut self.orientation)
                | self.source_spacing.update(&mut self.spacing)
                | self.source_padding.update(&mut self.padding)
                | self.source_align.update(&mut self.align)
                | self.source_background.update(&mut self.background)
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.child_sizes.clear();
        let pad_w = self.padding.x_value();
        let pad_h = self.padding.y_value();
        let inner_max = Size::new(
            (constraints.max.width - pad_w).max(0.0),
            (constraints.max.height - pad_h).max(0.0),
        );

        let child_constraints = match self.orientation {
            Orientation::Vertical => {
                BoxConstraints::loose(Size::new(inner_max.width, f64::INFINITY))
            }
            Orientation::Horizontal => {
                BoxConstraints::loose(Size::new(f64::INFINITY, inner_max.height))
            }
        };

        let mut main_axis = 0.0_f64;
        let mut cross_axis = 0.0_f64;

        let vertical = self.orientation == Orientation::Vertical;
        let available = if vertical {
            inner_max.height
        } else {
            inner_max.width
        };
        let mut flex = smallvec::SmallVec::<[(usize, f64, f64, f64); 4]>::new();
        let mut participating = 0;
        for (index, &child) in children.iter().enumerate() {
            self.child_sizes.push(Size::ZERO);
            if !cx.participates(child) {
                cx.measure_child(child, child_constraints);
                continue;
            }
            participating += 1;
            if participating > 1 {
                main_axis += self.spacing;
            }
            let weight = cx.flex(child);
            if weight > 0. && available.is_finite() {
                let (min, max) = cx.flex_limits(child, vertical);
                flex.push((index, weight, min, max));
                continue;
            }
            let size = cx.measure_child(child, child_constraints);
            self.child_sizes[index] = size;
            if vertical {
                main_axis += size.height;
                cross_axis = cross_axis.max(size.width);
            } else {
                main_axis += size.width;
                cross_axis = cross_axis.max(size.height);
            }
        }

        // In a table cell the row has to keep to the width of the cell.
        if !vertical
            && main_axis > available
            && let Some(squeeze) = cx.squeeze()
        {
            let before: f64 = self.child_sizes.iter().map(|s| s.width).sum();
            let room = available - (main_axis - before);
            squeeze(cx, children, &mut self.child_sizes, room, child_constraints);
            main_axis += self.child_sizes.iter().map(|s| s.width).sum::<f64>() - before;
            cross_axis = self
                .child_sizes
                .iter()
                .fold(0.0, |tallest, s| tallest.max(s.height));
        }

        // Freeze children that hit a limit and redistribute the remaining
        // space among the rest. If minima cannot fit, report real overflow.
        let mut weight = flex.iter().map(|f| f.1).sum::<f64>();
        while !flex.is_empty() {
            let unit = (available - main_axis).max(0.) / weight;
            let freeze = flex
                .iter()
                .position(|&(_, w, min, _)| unit * w < min)
                .or_else(|| flex.iter().position(|&(_, w, _, max)| unit * w > max))
                .unwrap_or(flex.len() - 1);
            let (index, w, min, max) = flex.swap_remove(freeze);
            let allocation = (unit * w).clamp(min, max);
            let mut limits = child_constraints;
            if vertical {
                limits.min.height = allocation;
                limits.max.height = allocation;
            } else {
                limits.min.width = allocation;
                limits.max.width = allocation;
            }
            let size = cx.measure_child(children[index], limits);
            self.child_sizes[index] = size;
            cross_axis = cross_axis.max(if vertical { size.width } else { size.height });
            main_axis += allocation;
            weight -= w;
        }
        self.control = None;
        if let Some(line_up) = self.line_up
            && !vertical
        {
            cross_axis = (line_up.measure)(self, cx, children);
        }
        if let Some(child) = self.control_child {
            (child.measure)(self, cx, children, child.index);
        }
        let content = match self.orientation {
            Orientation::Vertical => Size::new(cross_axis, main_axis),
            Orientation::Horizontal => Size::new(main_axis, cross_axis),
        };
        Size::new(content.width + pad_w, content.height + pad_h)
    }

    fn control_box(&self, size: Size) -> (f64, f64) {
        self.control.unwrap_or((0.0, size.height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(line_up) = self.line_up
            && self.orientation == Orientation::Horizontal
        {
            return (line_up.arrange)(self, cx, children, bounds);
        }
        let inner_w = (bounds.width() - self.padding.x_value()).max(0.0);
        let inner_h = (bounds.height() - self.padding.y_value()).max(0.0);
        let mut x = bounds.x0 + self.padding.x0;
        let mut y = bounds.y0 + self.padding.y0;

        for (idx, &child) in children.iter().enumerate() {
            if !cx.participates(child) {
                cx.arrange_child(child, Rect::ZERO);
                continue;
            }
            let size = self.child_sizes.get(idx).copied().unwrap_or(Size::ZERO);
            let child_rect = match self.orientation {
                Orientation::Vertical => {
                    // A child that fills the width gets all of it and places itself
                    // inside, up to its maximum. One that asked for a side gets it
                    // at its own size, whatever the column does with the others.
                    let fills = cx.preferred_fill_width(child);
                    let (own, _) = cx.alignment(child);
                    let align = if fills && !self.explicit_alignment {
                        Alignment::Stretch
                    } else if !fills && own != Alignment::Stretch {
                        own
                    } else {
                        self.align
                    };
                    let (cx0, cw) = match align {
                        Alignment::Start => (x, size.width),
                        Alignment::Center => {
                            (x + (inner_w - size.width).max(0.0) * 0.5, size.width)
                        }
                        Alignment::End => (x + (inner_w - size.width).max(0.0), size.width),
                        Alignment::Stretch => (x, inner_w),
                    };
                    let r = Rect::from_origin_size(Point::new(cx0, y), Size::new(cw, size.height));
                    y += size.height + self.spacing;
                    r
                }
                Orientation::Horizontal => {
                    let (_, own) = cx.alignment(child);
                    let align = if own != Alignment::Stretch {
                        own
                    } else {
                        self.align
                    };
                    let (cy0, ch) = match align {
                        Alignment::Start => (y, size.height),
                        Alignment::Center => {
                            (y + (inner_h - size.height).max(0.0) * 0.5, size.height)
                        }
                        Alignment::End => (y + (inner_h - size.height).max(0.0), size.height),
                        Alignment::Stretch => (y, inner_h),
                    };
                    let r = Rect::from_origin_size(Point::new(x, cy0), Size::new(size.width, ch));
                    x += size.width + self.spacing;
                    r
                }
            };
            cx.arrange_child(child, child_rect);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if let Some(bg) = self.background {
            cx.fill_rect(bounds, bg);
        }
    }
}

impl StackPanelWidget {
    /// Returns the height of the row.
    fn measure_controls(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId]) -> f64 {
        self.controls.clear();
        self.line = ControlLine::default();
        for (&child, &size) in children.iter().zip(&self.child_sizes) {
            let control = cx.control_box(child, size);
            let own = cx.alignment(child).1;
            self.controls.push((own, control));
            if cx.participates(child) {
                self.line.add(own, size.height, control);
            }
        }
        let (top, height) = self.line.control_box();
        self.control = Some((self.padding.y0 + top, height));
        self.line.height()
    }

    fn arrange_controls(&self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let mut x = bounds.x0 + self.padding.x0;
        let y = bounds.y0 + self.padding.y0;
        for (idx, &child) in children.iter().enumerate() {
            if !cx.participates(child) {
                cx.arrange_child(child, Rect::ZERO);
                continue;
            }
            let size = self.child_sizes.get(idx).copied().unwrap_or(Size::ZERO);
            let (own, control) = self
                .controls
                .get(idx)
                .copied()
                .unwrap_or((Alignment::Stretch, (0.0, size.height)));
            let at = Point::new(x, y + self.line.offset(own, size.height, control));
            cx.arrange_child(child, Rect::from_origin_size(at, size));
            x += size.width + self.spacing;
        }
    }

    fn measure_control_child(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        index: usize,
    ) {
        let mut y = self.padding.y0;
        for (&child, &size) in children.iter().zip(&self.child_sizes).take(index) {
            if cx.participates(child) {
                y += size.height + self.spacing;
            }
        }
        if let (Some(&child), Some(&size)) = (children.get(index), self.child_sizes.get(index)) {
            let (top, height) = cx.control_box(child, size);
            self.control = Some((y + top, height));
        }
    }
}

/// Overlay siblings in source order within the same bounds.
pub struct Layers<C> {
    modifiers: sagui_core::tree::Modifiers,
    children: C,
}
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn layers<C: ViewTuple>(children: C) -> Layers<C> {
    Layers {
        modifiers: Default::default(),
        children,
    }
}
impl<C: ViewTuple> Layers<C> {
    common_modifiers!();
    common_width!();
    common_height!();
    common_size!();
}
impl<C: ViewTuple> View for Layers<C> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let ids = self.children.build_all(tree);
        let id = tree.insert_widget(LayerPanel::default(), ids);
        self.modifiers.apply(tree, id)
    }
}
#[derive(Default)]
struct LayerPanel {
    sizes: Vec<Size>,
}
impl Widget for LayerPanel {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let mut size = Size::ZERO;
        self.sizes.clear();
        for &child in children {
            let child = cx.measure_child(child, BoxConstraints::loose(c.max));
            self.sizes.push(child);
            size.width = size.width.max(child.width);
            size.height = size.height.max(child.height);
        }
        c.constrain(size)
    }
    /// Every child gets the whole area, except along an axis it is aligned on,
    /// where it keeps its own size and takes that side.
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let place = |align, start: f64, end: f64, own: f64| {
            let own = own.min(end - start);
            match align {
                Alignment::Stretch => (start, end),
                Alignment::Start => (start, start + own),
                Alignment::Center => {
                    let from = start + (end - start - own) * 0.5;
                    (from, from + own)
                }
                Alignment::End => (end - own, end),
            }
        };
        for (index, &child) in children.iter().enumerate() {
            let own = self.sizes.get(index).copied().unwrap_or(Size::ZERO);
            let (h, v) = cx.alignment(child);
            let (x0, x1) = place(h, bounds.x0, bounds.x1, own.width);
            let (y0, y1) = place(v, bounds.y0, bounds.y1, own.height);
            cx.arrange_child(child, Rect::new(x0, y0, x1, y1));
        }
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn hit_test_visible(&self) -> bool {
        false
    }
}

/// The part of `cell` for a child of a grid. It fills the cell, except along an
/// axis it asks for a side on, where it has its own size. A child that fills the
/// width gets all of it and places itself inside, as in a column.
pub(crate) fn aligned_in_cell(cx: &mut TreeLayoutCx<'_>, child: NodeId, cell: Rect) -> Rect {
    let (h, v) = cx.alignment(child);
    let h = if cx.preferred_fill_width(child) {
        Alignment::Stretch
    } else {
        h
    };
    if h == Alignment::Stretch && v == Alignment::Stretch {
        return cell;
    }
    let own = cx.measure_child(child, BoxConstraints::loose(cell.size()));
    let place = |align, start: f64, end: f64, own: f64| {
        let own = own.min(end - start);
        match align {
            Alignment::Stretch => (start, end),
            Alignment::Start => (start, start + own),
            Alignment::Center => {
                let from = start + (end - start - own) * 0.5;
                (from, from + own)
            }
            Alignment::End => (end - own, end),
        }
    };
    let (x0, x1) = place(h, cell.x0, cell.x1, own.width);
    let (y0, y1) = place(v, cell.y0, cell.y1, own.height);
    Rect::new(x0, y0, x1, y1)
}

/// Puts `padding` around `child`, for a container that has no insets of its own.
pub(crate) fn padded(
    tree: &mut UiTree,
    child: NodeId,
    padding: Option<ReactiveProp<Insets>>,
    fill: bool,
) -> NodeId {
    let Some(source) = padding else {
        return child;
    };
    let inset = Inset {
        control: None,
        source,
        padding: Insets::ZERO,
        fill,
    };
    tree.insert_widget(inset, smallvec::smallvec![child])
}

struct Inset {
    /// The child's control, moved down by the padding.
    control: Option<(f64, f64)>,
    source: ReactiveProp<Insets>,
    padding: Insets,
    fill: bool,
}
impl Widget for Inset {
    fn prefers_fill_width(&self) -> bool {
        self.fill
    }
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        ReactiveInvalidation::Layout
    }
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| self.source.update(&mut self.padding))
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let (w, h) = (self.padding.x_value(), self.padding.y_value());
        let less = |size: Size| Size::new((size.width - w).max(0.0), (size.height - h).max(0.0));
        let inner = BoxConstraints {
            min: less(c.min),
            max: less(c.max),
        };
        let size = cx.measure_child(children[0], inner);
        let (top, height) = cx.control_box(children[0], size);
        self.control = Some((self.padding.y0 + top, height));
        c.constrain(Size::new(size.width + w, size.height + h))
    }
    fn control_box(&self, size: Size) -> (f64, f64) {
        self.control.unwrap_or((0.0, size.height))
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let p = self.padding;
        let x0 = bounds.x0 + p.x0;
        let y0 = bounds.y0 + p.y0;
        cx.arrange_child(
            children[0],
            Rect::new(
                x0,
                y0,
                (bounds.x1 - p.x1).max(x0),
                (bounds.y1 - p.y1).max(y0),
            ),
        );
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn hit_test_visible(&self) -> bool {
        false
    }
}

/// Flexible empty space along the stack's main axis.
#[inline(never)]
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn spacer() -> Layers<sagui_core::tree::Children> {
    layers(sagui_core::tree::Children).flex(1)
}
