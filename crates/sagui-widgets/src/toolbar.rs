//! Horizontal `ToolBar` strip container for action buttons and separators.

use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, ViewTuple, Widget};

pub struct ToolBar {
    modifiers: sagui_core::tree::Modifiers,
    children: Vec<sagui_core::tree::AnyView>,
    spacing: Option<f64>,
    padding: Option<Insets>,
}

/// Creates a styled horizontal `ToolBar` strip for buttons, toggles, and separators.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn tool_bar<T: ViewTuple>(children: T) -> ToolBar {
    ToolBar {
        modifiers: Default::default(),
        children: children.into_children(),
        spacing: None,
        padding: None,
    }
}

impl ToolBar {
    #[inline(never)]
    pub fn gap(self, gap: impl Into<f64>) -> Self {
        self.spacing(gap)
    }
    #[inline(never)]
    pub fn spacing(mut self, spacing: impl Into<f64>) -> Self {
        self.spacing = Some(spacing.into());
        self
    }

    #[inline(never)]
    pub fn padding(mut self, padding: Insets) -> Self {
        self.padding = Some(padding);
        self
    }
}

struct ToolBarWidget {
    spacing: Option<f64>,
    padding: Option<Insets>,
    /// The two above, or the theme's, as of the last measure.
    gap: f64,
    inset: Insets,
    child_sizes: Vec<Size>,
}

impl ToolBar {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for ToolBar {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let id = {
            let ids = sagui_core::tree::build_children(self.children, tree);
            tree.insert_widget(
                ToolBarWidget {
                    spacing: self.spacing,
                    padding: self.padding,
                    gap: 0.0,
                    inset: Insets::ZERO,
                    child_sizes: Vec::new(),
                },
                ids,
            )
        };
        self.modifiers.apply(tree, id)
    }
}

impl Widget for ToolBarWidget {
    fn keeps_focus_on_press(&self, _pos: Point, _bounds: Rect) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        self.gap = self
            .spacing
            .unwrap_or_else(|| f64::from(theme.metrics.gap_label));
        let (x, y) = (
            f64::from(theme.row.padding_x),
            f64::from(theme.floating.padding),
        );
        self.inset = self.padding.unwrap_or(Insets::new(x, y, x, y));
        let mut max_h = f64::from(theme.metrics.control_height);
        self.child_sizes.clear();
        let mut total_w = self.inset.x_value();
        let room = BoxConstraints::loose(Size::new(f64::INFINITY, constraints.max.height));
        let present = crate::stack::measure_present(cx, children, room);
        for (i, &c) in present.iter().enumerate() {
            let sz = cx.measure_child(c, room);
            if i > 0 {
                total_w += self.gap;
            }
            total_w += sz.width;
            max_h = max_h.max(sz.height);
            self.child_sizes.push(sz);
        }
        let w = if constraints.max.width.is_finite() {
            constraints
                .max
                .width
                .max(total_w)
                .min(constraints.max.width)
        } else {
            total_w
        };
        Size::new(w, max_h + self.inset.y_value())
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let mut x = bounds.x0 + self.inset.x0;
        let inner_h = (bounds.height() - self.inset.y_value()).max(0.0);
        let present = crate::stack::arrange_present(cx, children);
        for (&c, &sz) in present.iter().zip(self.child_sizes.iter()) {
            let y = bounds.y0 + self.inset.y0 + (inner_h - sz.height).max(0.0) * 0.5;
            cx.arrange_child(c, Rect::new(x, y, x + sz.width, y + sz.height));
            x += sz.width + self.gap;
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        cx.fill_rect(bounds, theme.colors.surface);
        cx.draw_line(
            Point::new(bounds.x0, bounds.y1 - 0.5),
            Point::new(bounds.x1, bounds.y1 - 0.5),
            theme.colors.hairline,
            1.0,
        );
        let total_w: f64 = self.child_sizes.iter().map(|s| s.width).sum::<f64>()
            + self.gap * (self.child_sizes.len().saturating_sub(1) as f64)
            + self.inset.x_value();
        if total_w > bounds.width() + 1.0 {
            // Fade out what is cut and point onwards.
            let width = f64::from(theme.metrics.icon_size) + self.inset.x1;
            let tail = Rect::new(bounds.x1 - width, bounds.y0, bounds.x1, bounds.y1 - 1.0);
            cx.fill_rect(tail, theme.colors.surface);
            crate::icons::disclosure(cx, tail.center(), false, theme.colors.muted);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Toolbar,
        ))
    }
}

/// Multi-band `ToolBarHost` stacking multiple `ToolBar` bands vertically (equivalent to MewUI's `ToolBarHost`).
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn tool_bar_host<T: ViewTuple>(bands: T) -> crate::stack::StackPanel {
    crate::stack::vstack(bands).spacing(0.0)
}
