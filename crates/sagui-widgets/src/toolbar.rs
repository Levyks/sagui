//! Horizontal `ToolBar` strip container for action buttons and separators.

use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, ViewTuple, Widget};

pub struct ToolBar<T: ViewTuple> {
    modifiers: sagui_core::tree::Modifiers,
    children: T,
    spacing: f64,
    padding: Insets,
}

/// Creates a styled horizontal `ToolBar` strip for buttons, toggles, and separators.
pub fn tool_bar<T: ViewTuple>(children: T) -> ToolBar<T> {
    ToolBar {
        modifiers: Default::default(),
        children,
        spacing: 6.0,
        padding: Insets::new(8.0, 5.0, 8.0, 5.0),
    }
}

impl<T: ViewTuple> ToolBar<T> {
    pub fn gap(self, gap: impl Into<f64>) -> Self {
        self.spacing(gap)
    }
    pub fn spacing(mut self, spacing: impl Into<f64>) -> Self {
        let spacing = spacing.into();
        self.spacing = spacing;
        self
    }

    pub fn padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }
}

struct ToolBarWidget {
    spacing: f64,
    padding: Insets,
    child_sizes: Vec<Size>,
}

impl<T: ViewTuple> ToolBar<T> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<T: ViewTuple> View for ToolBar<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let ids = self.children.build_all(tree);
            tree.insert_widget(
                ToolBarWidget {
                    spacing: self.spacing,
                    padding: self.padding,
                    child_sizes: Vec::new(),
                },
                ids,
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ToolBarWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.child_sizes.clear();
        let mut total_w = self.padding.x_value();
        let mut max_h = 28.0f64;
        for (i, &c) in children.iter().enumerate() {
            let sz = cx.measure_child(
                c,
                BoxConstraints::loose(Size::new(f64::INFINITY, constraints.max.height)),
            );
            if i > 0 {
                total_w += self.spacing;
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
        Size::new(w, max_h + self.padding.y_value())
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let mut x = bounds.x0 + self.padding.x0;
        let inner_h = (bounds.height() - self.padding.y_value()).max(0.0);
        for (&c, &sz) in children.iter().zip(self.child_sizes.iter()) {
            let y = bounds.y0 + self.padding.y0 + (inner_h - sz.height).max(0.0) * 0.5;
            cx.arrange_child(c, Rect::new(x, y, x + sz.width, y + sz.height));
            x += sz.width + self.spacing;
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
            + self.spacing * (self.child_sizes.len().saturating_sub(1) as f64)
            + self.padding.x_value();
        if total_w > bounds.width() + 1.0 {
            cx.draw_text(
                ">>",
                Point::new(bounds.x1 - 20.0, bounds.y0 + (bounds.height() - 14.0) * 0.5),
                12.0,
                theme.colors.muted,
            );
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
pub fn tool_bar_host<T: ViewTuple>(bands: T) -> crate::stack::StackPanel<T> {
    crate::stack::vstack(bands).spacing(0.0)
}
