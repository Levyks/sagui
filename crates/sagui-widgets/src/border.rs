use crate::chrome;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::reactive::{self, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

pub struct Border<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    padding: Option<ReactiveProp<Insets>>,
    background: Option<Color>,
    border_color: Option<Color>,
    border_width: f64,
    corner_radius: Option<f64>,
    themed_surface: bool,
}

/// Wraps a single child view with optional background, border stroke, corner radius, and padding.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn border<C: View>(child: C) -> Border<C> {
    Border {
        modifiers: Default::default(),
        child,
        padding: None,
        background: None,
        border_color: None,
        border_width: 1.0,
        corner_radius: None,
        themed_surface: false,
    }
}

/// A card: the theme's surface colour, a hairline, and the container radius and
/// padding of `theme.container`. It casts no shadow.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn card<C: View>(child: C) -> Border<C> {
    Border {
        modifiers: Default::default(),
        child,
        padding: None,
        background: None,
        border_color: None,
        border_width: 1.0,
        corner_radius: None,
        themed_surface: true,
    }
}

impl<C> Border<C> {
    pub fn padding(mut self, padding: impl IntoReactive<Insets>) -> Self {
        self.padding = Some(padding.into_reactive());
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = Some(color);
        self
    }

    pub fn border_width(mut self, width: f64) -> Self {
        self.border_width = width.max(0.0);
        self
    }

    pub fn corner_radius(mut self, radius: f64) -> Self {
        self.corner_radius = Some(radius);
        self
    }
}

struct BorderWidget {
    padding_prop: Option<ReactiveProp<Insets>>,
    padding: Insets,
    background: Option<Color>,
    border_color: Option<Color>,
    border_width: f64,
    corner_radius: Option<f64>,
    themed_surface: bool,
}

impl<C: View> Border<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for Border<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child_id = self.child.build(tree);

            tree.insert_widget(
                BorderWidget {
                    padding_prop: self.padding,
                    padding: Insets::ZERO,
                    background: self.background,
                    border_color: self.border_color,
                    border_width: self.border_width,
                    corner_radius: self.corner_radius,
                    themed_surface: self.themed_surface,
                },
                smallvec![child_id],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for BorderWidget {
    fn hit_test_visible(&self) -> bool {
        // Mirrors `paint`: a card's unset colors come from the theme.
        let paints = |color: Option<Color>| color.map_or(self.themed_surface, |c| c.a > 0);
        paints(self.background) || (self.border_width > 0.0 && paints(self.border_color))
    }
    fn update_reactive(&mut self) -> (bool, rustc_hash::FxHashSet<sagui_core::id::SignalId>) {
        reactive::track_reads(|| {
            let padding = &mut self.padding;
            self.padding_prop
                .as_ref()
                .is_some_and(|prop| prop.update(padding))
        })
    }
    fn prefers_fill_width(&self) -> bool {
        self.themed_surface
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        if self.padding_prop.is_none() && self.themed_surface {
            self.padding = Insets::uniform(cx.theme().container.padding.into());
        }
        let bw = if self.themed_surface || self.border_color.is_some() {
            self.border_width
        } else {
            0.0
        };
        let extra_w = self.padding.x_value() + bw * 2.0;
        let extra_h = self.padding.y_value() + bw * 2.0;

        let inner = BoxConstraints::new(
            Size::new(
                (constraints.min.width - extra_w).max(0.0),
                (constraints.min.height - extra_h).max(0.0),
            ),
            Size::new(
                (constraints.max.width - extra_w).max(0.0),
                (constraints.max.height - extra_h).max(0.0),
            ),
        );

        let child_size = children
            .first()
            .map(|&c| cx.measure_child(c, inner))
            .unwrap_or(Size::ZERO);

        Size::new(child_size.width + extra_w, child_size.height + extra_h)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let Some(&child) = children.first() else {
            return;
        };
        let bw = if self.themed_surface || self.border_color.is_some() {
            self.border_width
        } else {
            0.0
        };
        let inner = Rect::from_origin_size(
            Point::new(
                bounds.x0 + self.padding.x0 + bw,
                bounds.y0 + self.padding.y0 + bw,
            ),
            Size::new(
                (bounds.width() - self.padding.x_value() - bw * 2.0).max(0.0),
                (bounds.height() - self.padding.y_value() - bw * 2.0).max(0.0),
            ),
        );
        cx.arrange_child(child, inner);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let bg = self
            .background
            .or_else(|| self.themed_surface.then_some(theme.colors.surface));
        let bc = self
            .border_color
            .or_else(|| self.themed_surface.then_some(theme.colors.hairline));
        let radius = self.corner_radius.unwrap_or(if self.themed_surface {
            theme.container.radius.into()
        } else {
            0.0
        });
        let rr = chrome::rounded(bounds, radius as f32);
        if let Some(bg) = bg {
            if radius > 0.0 {
                cx.fill_rounded_rect(rr, bg);
            } else {
                cx.fill_rect(bounds, bg);
            }
        }
        if let Some(bc) = bc
            && self.border_width > 0.0
        {
            if radius > 0.0 {
                cx.stroke_rounded_rect(rr, bc, self.border_width);
            } else {
                cx.stroke_rect(bounds, bc, self.border_width);
            }
        }
    }
}
