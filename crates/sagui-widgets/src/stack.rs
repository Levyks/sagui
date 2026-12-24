use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::Alignment;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, ViewTuple, Widget};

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
    orientation: ReactiveProp<Orientation>,
    spacing: ReactiveProp<f64>,
    padding: ReactiveProp<Insets>,
    align: ReactiveProp<Alignment>,
    background: ReactiveProp<Option<Color>>,
    children: C,
}

/// Creates a vertical `StackPanel` from a tuple or `Vec` of child views.
pub fn vstack<C: ViewTuple>(children: C) -> StackPanel<C> {
    StackPanel {
        orientation: ReactiveProp::Static(Orientation::Vertical),
        spacing: ReactiveProp::Static(0.0),
        padding: ReactiveProp::Static(Insets::ZERO),
        align: ReactiveProp::Static(Alignment::Start),
        background: ReactiveProp::Static(None),
        children,
    }
}

/// Creates a horizontal `StackPanel` from a tuple or `Vec` of child views.
pub fn hstack<C: ViewTuple>(children: C) -> StackPanel<C> {
    StackPanel {
        orientation: ReactiveProp::Static(Orientation::Horizontal),
        spacing: ReactiveProp::Static(0.0),
        padding: ReactiveProp::Static(Insets::ZERO),
        align: ReactiveProp::Static(Alignment::Start),
        background: ReactiveProp::Static(None),
        children,
    }
}

impl<C> StackPanel<C> {
    pub fn orientation(mut self, orientation: impl IntoReactive<Orientation>) -> Self {
        self.orientation = orientation.into_reactive();
        self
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
        self.align = align.into_reactive();
        self
    }

    pub fn background(mut self, color: impl IntoReactive<Color>) -> Self {
        self.background = color.into_reactive().map(Some);
        self
    }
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
    align: Alignment,
    background: Option<Color>,
    child_sizes: Vec<Size>,
}

impl<C: ViewTuple> View for StackPanel<C> {
    fn build(self, tree: &mut UiTree) -> NodeId {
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
                align: Alignment::Start,
                background: None,
                child_sizes: Vec::new(),
            },
            child_ids,
        )
    }
}

impl Widget for StackPanelWidget {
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

        let mut seen = false;
        for &child in children {
            let size = cx.measure_child(child, child_constraints);
            self.child_sizes.push(size);
            if !cx.participates(child) {
                continue;
            }
            if seen {
                main_axis += self.spacing;
            }
            seen = true;
            match self.orientation {
                Orientation::Vertical => {
                    main_axis += size.height;
                    cross_axis = cross_axis.max(size.width);
                }
                Orientation::Horizontal => {
                    main_axis += size.width;
                    cross_axis = cross_axis.max(size.height);
                }
            }
        }

        let content = match self.orientation {
            Orientation::Vertical => Size::new(cross_axis, main_axis),
            Orientation::Horizontal => Size::new(main_axis, cross_axis),
        };
        Size::new(content.width + pad_w, content.height + pad_h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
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
                    let (cx0, cw) = match self.align {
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
                    let (cy0, ch) = match self.align {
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
