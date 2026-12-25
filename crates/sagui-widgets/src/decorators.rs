//! Visual decorators (`ShadowDecorator`) and
//! swappable [`ControlTemplate`] wrapper (equivalent to MewUI's decorators & `ControlTemplate`).

use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;

/// Renders a layered soft drop shadow behind its child.
pub struct ShadowDecorator<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    blur_radius: f64,
    offset: Point,
    /// The theme's container radius and shadow colour until set.
    corner_radius: Option<f64>,
    color: Option<Color>,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn shadow_decorator<C: View>(child: C) -> ShadowDecorator<C> {
    ShadowDecorator {
        modifiers: Default::default(),
        child,
        blur_radius: 10.0,
        offset: Point::new(0.0, 4.0),
        corner_radius: None,
        color: None,
    }
}

impl<C> ShadowDecorator<C> {
    pub fn blur(mut self, radius: f64) -> Self {
        self.blur_radius = radius.max(0.0);
        self
    }

    pub fn offset(mut self, dx: f64, dy: f64) -> Self {
        self.offset = Point::new(dx, dy);
        self
    }

    pub fn corner_radius(mut self, radius: f64) -> Self {
        self.corner_radius = Some(radius.max(0.0));
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

struct ShadowDecoratorWidget {
    blur_radius: f64,
    offset: Point,
    corner_radius: Option<f64>,
    color: Option<Color>,
}

impl<C: View> ShadowDecorator<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for ShadowDecorator<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child = self.child.build(tree);
            tree.insert_widget(
                ShadowDecoratorWidget {
                    blur_radius: self.blur_radius,
                    offset: self.offset,
                    corner_radius: self.corner_radius,
                    color: self.color,
                },
                smallvec![child],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ShadowDecoratorWidget {
    fn paint_bounds(&self, b: Rect) -> Rect {
        let spread = self.blur_radius * 0.5 + 1.;
        b.union(b.inflate(spread, spread) + self.offset.to_vec2())
    }
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        children
            .first()
            .map(|&c| cx.measure_child(c, constraints))
            .unwrap_or(Size::ZERO)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = cx.theme();
        let color = self.color.unwrap_or(theme.colors.shadow);
        let radius = self
            .corner_radius
            .unwrap_or_else(|| f64::from(theme.container.radius));
        let layers = 4;
        for i in (1..=layers).rev() {
            let t = i as f64 / layers as f64;
            let spread = self.blur_radius * t * 0.5;
            let alpha = (f64::from(color.a) * (1.0 - t * 0.72)).clamp(2.0, 255.0) as u8;
            let r = Rect::new(
                bounds.x0 + self.offset.x - spread,
                bounds.y0 + self.offset.y - spread,
                bounds.x1 + self.offset.x + spread,
                bounds.y1 + self.offset.y + spread,
            );
            cx.fill_rounded_rect(
                RoundedRect::from_rect(r, radius + spread * 0.5),
                Color::rgba(color.r, color.g, color.b, alpha),
            );
        }
    }
}

type TemplateFn<T> = Box<dyn FnOnce(T) -> Box<dyn FnOnce(&mut UiTree) -> NodeId>>;

/// Swappable visual control template (equivalent to MewUI's `ControlTemplate` / `DelegateControlTemplate`).
pub struct ControlTemplate<T> {
    modifiers: sagui_core::tree::Modifiers,
    state: T,
    template: TemplateFn<T>,
}

impl<T: 'static> ControlTemplate<T> {
    pub fn new<V: View + 'static>(state: T, build: impl FnOnce(T) -> V + 'static) -> Self {
        Self {
            modifiers: Default::default(),
            state,
            template: Box::new(move |s| {
                let view = build(s);
                Box::new(move |tree| view.build(tree))
            }),
        }
    }
}

impl<T: 'static> ControlTemplate<T> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<T: 'static> View for ControlTemplate<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let builder = (self.template)(self.state);
            builder(tree)
        };
        modifiers.apply(tree, id)
    }
}
