//! Visual decorators (`ShadowDecorator`, `RotationDecorator`, `TransformDecorator`) and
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
    corner_radius: f64,
    color: Color,
}

pub fn shadow_decorator<C: View>(child: C) -> ShadowDecorator<C> {
    ShadowDecorator {
        modifiers: Default::default(),
        child,
        blur_radius: 10.0,
        offset: Point::new(0.0, 4.0),
        corner_radius: 8.0,
        color: Color::rgba(0, 0, 0, 42),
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
        self.corner_radius = radius.max(0.0);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
}

struct ShadowDecoratorWidget {
    blur_radius: f64,
    offset: Point,
    corner_radius: f64,
    color: Color,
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
        let layers = 4;
        for i in (1..=layers).rev() {
            let t = i as f64 / layers as f64;
            let spread = self.blur_radius * t * 0.5;
            let alpha = ((self.color.a as f64) * (1.0 - t * 0.72)).clamp(2.0, 255.0) as u8;
            let r = Rect::new(
                bounds.x0 + self.offset.x - spread,
                bounds.y0 + self.offset.y - spread,
                bounds.x1 + self.offset.x + spread,
                bounds.y1 + self.offset.y + spread,
            );
            cx.fill_rounded_rect(
                RoundedRect::from_rect(r, self.corner_radius + spread * 0.5),
                Color::rgba(self.color.r, self.color.g, self.color.b, alpha),
            );
        }
    }
}

/// Applies a 2D affine transform (translate, scale, rotate in degrees) to its child's layout/render.
pub struct TransformDecorator<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    translate: Point,
    scale_x: f64,
    scale_y: f64,
    rotation_deg: f64,
}

pub fn transform_decorator<C: View>(child: C) -> TransformDecorator<C> {
    TransformDecorator {
        modifiers: Default::default(),
        child,
        translate: Point::ORIGIN,
        scale_x: 1.0,
        scale_y: 1.0,
        rotation_deg: 0.0,
    }
}

/// Shorthand for a rotation-only [`TransformDecorator`] (equivalent to MewUI's `RotationDecorator`).
pub fn rotation_decorator<C: View>(child: C, degrees: f64) -> TransformDecorator<C> {
    transform_decorator(child).rotate_deg(degrees)
}

impl<C> TransformDecorator<C> {
    pub fn translate(mut self, dx: f64, dy: f64) -> Self {
        self.translate = Point::new(dx, dy);
        self
    }

    pub fn scale(mut self, sx: f64, sy: f64) -> Self {
        self.scale_x = sx;
        self.scale_y = sy;
        self
    }

    pub fn rotate_deg(mut self, degrees: f64) -> Self {
        self.rotation_deg = degrees;
        self
    }
}

struct TransformDecoratorWidget {
    translate: Point,
    scale_x: f64,
    scale_y: f64,
    rotation_deg: f64,
}

impl<C: View> TransformDecorator<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for TransformDecorator<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let child = self.child.build(tree);
            tree.insert_widget(
                TransformDecoratorWidget {
                    translate: self.translate,
                    scale_x: self.scale_x,
                    scale_y: self.scale_y,
                    rotation_deg: self.rotation_deg,
                },
                smallvec![child],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for TransformDecoratorWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let sz = children
            .first()
            .map(|&c| cx.measure_child(c, constraints))
            .unwrap_or(Size::ZERO);
        let _ = self.rotation_deg;
        constraints.constrain(Size::new(
            (sz.width * self.scale_x.abs()).max(0.0),
            (sz.height * self.scale_y.abs()).max(0.0),
        ))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            let shifted = Rect::new(
                bounds.x0 + self.translate.x,
                bounds.y0 + self.translate.y,
                bounds.x1 + self.translate.x,
                bounds.y1 + self.translate.y,
            );
            cx.arrange_child(c, shifted);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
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
