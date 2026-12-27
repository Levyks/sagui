//! Declarative vector shape widgets (`shape_rect`, `shape_ellipse`, `shape_line`, `path_shape`)
//! with fill/stroke brushes and geometry hit-testing (equivalent to MewUI's `Shapes/`).

use sagui_core::color::{Brush, StrokeStyle};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::{PaintCx, PathGeometry};
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

#[derive(Clone)]
enum ShapeKind {
    Rectangle { radius: f64 },
    Ellipse,
    Line { p0: Point, p1: Point },
    Path(PathGeometry),
}

pub struct Shape {
    modifiers: sagui_core::tree::Modifiers,
    kind: ShapeKind,
    width: f64,
    height: f64,
    fill: Option<Brush>,
    stroke: Option<(Brush, StrokeStyle)>,
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn shape_rect(width: f64, height: f64) -> Shape {
    Shape {
        modifiers: Default::default(),
        kind: ShapeKind::Rectangle { radius: 0.0 },
        width,
        height,
        fill: None,
        stroke: None,
    }
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn shape_ellipse(width: f64, height: f64) -> Shape {
    Shape {
        modifiers: Default::default(),
        kind: ShapeKind::Ellipse,
        width,
        height,
        fill: None,
        stroke: None,
    }
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn shape_line(p0: Point, p1: Point) -> Shape {
    let w = p0.x.max(p1.x).max(1.0);
    let h = p0.y.max(p1.y).max(1.0);
    Shape {
        modifiers: Default::default(),
        kind: ShapeKind::Line { p0, p1 },
        width: w,
        height: h,
        fill: None,
        stroke: None,
    }
}

#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn path_shape(path: PathGeometry) -> Shape {
    let b = path.bounds();
    Shape {
        modifiers: Default::default(),
        kind: ShapeKind::Path(path),
        width: b.x1.max(b.width()).max(1.0),
        height: b.y1.max(b.height()).max(1.0),
        fill: None,
        stroke: None,
    }
}

impl Shape {
    #[inline(never)]
    pub fn radius(mut self, r: f64) -> Self {
        if let ShapeKind::Rectangle { ref mut radius } = self.kind {
            *radius = r.max(0.0);
        }
        self
    }

    #[inline(never)]
    pub fn fill(mut self, brush: impl Into<Brush>) -> Self {
        self.fill = Some(brush.into());
        self
    }

    #[inline(never)]
    pub fn stroke(mut self, brush: impl Into<Brush>, style: StrokeStyle) -> Self {
        self.stroke = Some((brush.into(), style));
        self
    }
}

struct ShapeWidget {
    kind: ShapeKind,
    width: f64,
    height: f64,
    fill: Option<Brush>,
    stroke: Option<(Brush, StrokeStyle)>,
}

impl Shape {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for Shape {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                ShapeWidget {
                    kind: self.kind,
                    width: self.width,
                    height: self.height,
                    fill: self.fill,
                    stroke: self.stroke,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ShapeWidget {
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        constraints.constrain(Size::new(self.width, self.height))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        match &self.kind {
            ShapeKind::Rectangle { radius } => {
                if *radius > 0.0 {
                    let rr = RoundedRect::from_rect(bounds, *radius);
                    if let Some(ref b) = self.fill {
                        cx.fill_rounded_rect(rr, b.clone());
                    }
                    if let Some((ref b, ref s)) = self.stroke {
                        cx.stroke_rounded_rect(rr, b.clone(), s.width);
                    }
                } else {
                    if let Some(ref b) = self.fill {
                        cx.fill_rect(bounds, b.clone());
                    }
                    if let Some((ref b, ref s)) = self.stroke {
                        cx.stroke_rect(bounds, b.clone(), s.width);
                    }
                }
            }
            ShapeKind::Ellipse => {
                let r = bounds.width().min(bounds.height()) * 0.5;
                if let Some(ref b) = self.fill {
                    cx.fill_circle(bounds.center(), r, b.primary_color());
                }
                if let Some((ref b, ref s)) = self.stroke {
                    cx.stroke_circle(bounds.center(), r, b.primary_color(), s.width);
                }
            }
            ShapeKind::Line { p0, p1 } => {
                if let Some((ref b, ref s)) = self.stroke {
                    cx.draw_line(
                        Point::new(bounds.x0 + p0.x, bounds.y0 + p0.y),
                        Point::new(bounds.x0 + p1.x, bounds.y0 + p1.y),
                        b.primary_color(),
                        s.width,
                    );
                }
            }
            ShapeKind::Path(path) => {
                let mut shifted = PathGeometry::new().fill_rule(path.fill_rule);
                let (ox, oy) = (bounds.x0, bounds.y0);
                for &op in &path.ops {
                    // handles every PathOp
                    match op {
                        sagui_core::render::PathOp::MoveTo(p) => {
                            shifted = shifted.move_to(Point::new(ox + p.x, oy + p.y));
                        }
                        sagui_core::render::PathOp::LineTo(p) => {
                            shifted = shifted.line_to(Point::new(ox + p.x, oy + p.y));
                        }
                        sagui_core::render::PathOp::QuadTo(c, t) => {
                            shifted = shifted.quad_to(
                                Point::new(ox + c.x, oy + c.y),
                                Point::new(ox + t.x, oy + t.y),
                            );
                        }
                        sagui_core::render::PathOp::CubicTo(c1, c2, t) => {
                            shifted = shifted.cubic_to(
                                Point::new(ox + c1.x, oy + c1.y),
                                Point::new(ox + c2.x, oy + c2.y),
                                Point::new(ox + t.x, oy + t.y),
                            );
                        }
                        sagui_core::render::PathOp::Close => {
                            shifted = shifted.close();
                        }
                        _ => debug_assert!(false, "a new PathOp is not handled here"),
                    }
                }
                if let Some(ref b) = self.fill {
                    cx.fill_path(shifted.clone(), b.clone());
                }
                if let Some((ref b, ref s)) = self.stroke {
                    cx.stroke_path(shifted, b.clone(), s.clone());
                }
            }
        }
    }
}
