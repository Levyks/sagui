use crate::control_line::ControlLine;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::Alignment;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, ViewTuple, Widget};

/// A panel placed at the width it measured gets it back through sums of its
/// position, which may come out a hair narrower: that must not wrap a line.
const SLACK: f64 = 0.01;

pub struct WrapPanel {
    modifiers: sagui_core::tree::Modifiers,
    h_spacing: ReactiveProp<f64>,
    v_spacing: ReactiveProp<f64>,
    padding: ReactiveProp<Insets>,
    background: ReactiveProp<Option<Color>>,
    line_up: Option<LineUp>,
    align: ReactiveProp<Alignment>,
    children: Vec<sagui_core::tree::AnyView>,
}

/// Flows children left-to-right and wraps onto new rows when available width is exceeded.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn wrap_panel<C: ViewTuple>(children: C) -> WrapPanel {
    WrapPanel {
        modifiers: Default::default(),
        h_spacing: ReactiveProp::Static(0.0),
        v_spacing: ReactiveProp::Static(0.0),
        padding: ReactiveProp::Static(Insets::ZERO),
        background: ReactiveProp::Static(None),
        line_up: None,
        align: ReactiveProp::Static(Alignment::Start),
        children: children.into_children(),
    }
}

impl WrapPanel {
    #[inline(never)]
    pub fn gap(self, gap: impl IntoReactive<f64> + Clone) -> Self {
        self.spacing(gap)
    }
    #[inline(never)]
    pub fn spacing(mut self, spacing: impl IntoReactive<f64> + Clone) -> Self {
        self.h_spacing = spacing.clone().into_reactive();
        self.v_spacing = spacing.into_reactive();
        self
    }

    #[inline(never)]
    pub fn spacing_xy(mut self, h: impl IntoReactive<f64>, v: impl IntoReactive<f64>) -> Self {
        self.h_spacing = h.into_reactive();
        self.v_spacing = v.into_reactive();
        self
    }

    #[inline(never)]
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = padding.into_reactive();
        self
    }

    /// Places the views of each line so that the middles of their controls line up,
    /// as [`align_controls`](crate::stack::StackPanel::align_controls) does for a
    /// row. Takes the place of [`align`](Self::align).
    #[inline(never)]
    pub fn align_controls(mut self) -> Self {
        self.line_up = Some(LineUp {
            measure: WrapPanelWidget::measure_controls,
            arrange: WrapPanelWidget::arrange_controls,
        });
        self
    }

    /// Where the items of a line stand across it, as in a stack. Default
    /// [`Alignment::Start`], at its top.
    #[inline(never)]
    pub fn align(mut self, align: impl IntoReactive<Alignment>) -> Self {
        self.align = align.into_reactive();
        self
    }

    #[inline(never)]
    pub fn background(mut self, color: impl IntoReactive<Color>) -> Self {
        self.background = color.into_reactive().map(Some);
        self
    }
}

/// How a panel places the views of each line by their controls. Set by
/// [`align_controls`](WrapPanel::align_controls), so that applications without it
/// link none of it.
#[derive(Clone, Copy)]
struct LineUp {
    /// Returns the height of all lines.
    measure: fn(&mut WrapPanelWidget, &mut TreeLayoutCx<'_>, &[NodeId], f64) -> f64,
    arrange: fn(&WrapPanelWidget, &mut TreeLayoutCx<'_>, &[NodeId], Rect),
}

struct WrapPanelWidget {
    source_h_spacing: ReactiveProp<f64>,
    source_v_spacing: ReactiveProp<f64>,
    source_padding: ReactiveProp<Insets>,
    source_background: ReactiveProp<Option<Color>>,
    source_align: ReactiveProp<Alignment>,
    align: Alignment,
    h_spacing: f64,
    v_spacing: f64,
    padding: Insets,
    background: Option<Color>,
    child_sizes: Vec<Size>,
    line_up: Option<LineUp>,
    /// Each child's control, when the lines are aligned by them.
    controls: Vec<(Alignment, (f64, f64))>,
}

impl WrapPanel {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for WrapPanel {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let ids = sagui_core::tree::build_children(self.children, tree);
            tree.insert_widget(
                WrapPanelWidget {
                    source_h_spacing: self.h_spacing,
                    source_v_spacing: self.v_spacing,
                    source_padding: self.padding,
                    source_background: self.background,
                    line_up: self.line_up,
                    controls: Vec::new(),
                    source_align: self.align,
                    align: Alignment::Start,
                    h_spacing: 0.0,
                    v_spacing: 0.0,
                    padding: Insets::ZERO,
                    background: None,
                    child_sizes: Vec::new(),
                },
                ids,
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl Widget for WrapPanelWidget {
    fn hit_test_visible(&self) -> bool {
        self.background.is_some_and(|color| color.a > 0)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            self.source_h_spacing.update(&mut self.h_spacing)
                | self.source_v_spacing.update(&mut self.v_spacing)
                | self.source_padding.update(&mut self.padding)
                | self.source_background.update(&mut self.background)
                | self.source_align.update(&mut self.align)
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.child_sizes.clear();
        let max_w = (constraints.max.width - self.padding.x_value()).max(0.0);
        let child_constraints = BoxConstraints::loose(Size::new(max_w, f64::INFINITY));
        let children = &crate::stack::measure_present(cx, children, child_constraints)[..];

        let mut line_w = 0.0_f64;
        let mut line_h = 0.0_f64;
        let mut total_w = 0.0_f64;
        let mut total_h = 0.0_f64;
        let mut items_on_line = 0usize;

        for &child in children {
            let size = cx.measure_in_line(child, child_constraints);
            self.child_sizes.push(size);

            let needed = if items_on_line > 0 {
                self.h_spacing + size.width
            } else {
                size.width
            };

            if items_on_line > 0 && line_w + needed > max_w + SLACK {
                total_w = total_w.max(line_w);
                total_h += line_h + self.v_spacing;
                line_w = size.width;
                line_h = size.height;
                items_on_line = 1;
            } else {
                line_w += needed;
                line_h = line_h.max(size.height);
                items_on_line += 1;
            }
        }

        if items_on_line > 0 {
            total_w = total_w.max(line_w);
            total_h += line_h;
        }

        if let Some(line_up) = self.line_up {
            total_h = (line_up.measure)(self, cx, children, max_w);
        }

        Size::new(
            total_w + self.padding.x_value(),
            total_h + self.padding.y_value(),
        )
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let children = &crate::stack::arrange_present(cx, children)[..];
        if let Some(line_up) = self.line_up {
            return (line_up.arrange)(self, cx, children, bounds);
        }
        let max_w = (bounds.width() - self.padding.x_value()).max(0.0);
        let size = |i: usize| self.child_sizes.get(i).copied().unwrap_or(Size::ZERO);
        let origin_x = bounds.x0 + self.padding.x0;
        let mut y = bounds.y0 + self.padding.y0;
        let mut start = 0;
        while start < children.len() {
            // A line is known whole before its items are placed in it.
            let mut end = start + 1;
            let mut width = size(start).width;
            let mut line_h = size(start).height;
            while end < children.len() && width + self.h_spacing + size(end).width <= max_w + SLACK
            {
                width += self.h_spacing + size(end).width;
                line_h = line_h.max(size(end).height);
                end += 1;
            }
            let mut x = origin_x;
            for (i, &child) in children.iter().enumerate().take(end).skip(start) {
                let mut item = size(i);
                let room = line_h - item.height;
                // The item's own setting goes before the panel's.
                let (_, own) = cx.alignment(child);
                let align = if own != Alignment::Stretch {
                    own
                } else {
                    self.align
                };
                let down = match align {
                    Alignment::Start => 0.0,
                    Alignment::Center => room * 0.5,
                    Alignment::End => room,
                    Alignment::Stretch => {
                        item.height = line_h;
                        0.0
                    }
                };
                cx.arrange_child(child, Rect::from_origin_size(Point::new(x, y + down), item));
                x += item.width + self.h_spacing;
            }
            y += line_h + self.v_spacing;
            start = end;
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if let Some(bg) = self.background {
            cx.fill_rect(bounds, bg);
        }
    }
}

impl WrapPanelWidget {
    /// The child after the last of the line that starts at `first`.
    fn line_end(&self, first: usize, max_w: f64) -> usize {
        let mut width = self.child_sizes[first].width;
        let mut end = first + 1;
        while let Some(size) = self.child_sizes.get(end) {
            width += self.h_spacing + size.width;
            if width > max_w + SLACK {
                break;
            }
            end += 1;
        }
        end
    }

    fn line(&self, items: std::ops::Range<usize>) -> ControlLine {
        let mut line = ControlLine::default();
        for i in items {
            let (own, control) = self.controls[i];
            line.add(own, self.child_sizes[i].height, control);
        }
        line
    }

    /// Returns the height of all lines.
    fn measure_controls(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        max_w: f64,
    ) -> f64 {
        self.controls = children
            .iter()
            .zip(&self.child_sizes)
            .map(|(&child, &size)| (cx.alignment(child).1, cx.control_box(child, size)))
            .collect();
        let (mut first, mut height) = (0, 0.0);
        while first < children.len() {
            let end = self.line_end(first, max_w);
            if first > 0 {
                height += self.v_spacing;
            }
            height += self.line(first..end).height();
            first = end;
        }
        height
    }

    fn arrange_controls(&self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let max_w = (bounds.width() - self.padding.x_value()).max(0.0);
        let (mut first, mut y) = (0, bounds.y0 + self.padding.y0);
        while first < children.len() {
            let end = self.line_end(first, max_w);
            let line = self.line(first..end);
            let mut x = bounds.x0 + self.padding.x0;
            let placed = self.child_sizes[first..end]
                .iter()
                .zip(&self.controls[first..end]);
            for (&child, (&size, &(own, control))) in children[first..end].iter().zip(placed) {
                let at = Point::new(x, y + line.offset(own, size.height, control));
                cx.arrange_child(child, Rect::from_origin_size(at, size));
                x += size.width + self.h_spacing;
            }
            y += line.height() + self.v_spacing;
            first = end;
        }
    }
}
