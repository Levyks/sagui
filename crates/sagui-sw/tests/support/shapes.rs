//! Shapes on a 24 DIP square, shared with the native backends' comparison in
//! `sagui-d2d`.
use sagui_core::{
    color::{Color, StrokeLineCap, StrokeLineJoin, StrokeStyle},
    geometry::{Point, Rect, RoundedRect},
    render::{FillRule, PathGeometry, RenderCommand as Cmd},
};

pub const SIDE: f64 = 24.;

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn stroke(path: PathGeometry, width: f64, round: bool) -> Cmd {
    let mut style = StrokeStyle::solid(width);
    if round {
        style.cap = StrokeLineCap::Round;
        style.join = StrokeLineJoin::Round;
    }
    Cmd::StrokePath {
        path,
        brush: Color::WHITE.into(),
        style,
    }
}

pub fn shapes() -> Vec<(&'static str, Cmd)> {
    let tick = PathGeometry::new()
        .move_to(p(4., 12.5))
        .line_to(p(9.5, 18.))
        .line_to(p(20., 6.));
    let chevron = PathGeometry::new()
        .move_to(p(8., 10.))
        .line_to(p(12., 14.))
        .line_to(p(16., 10.));
    let circle = PathGeometry::new()
        .move_to(p(20., 12.))
        .cubic_to(p(20., 16.4), p(16.4, 20.), p(12., 20.))
        .cubic_to(p(7.6, 20.), p(4., 16.4), p(4., 12.))
        .cubic_to(p(4., 7.6), p(7.6, 4.), p(12., 4.))
        .cubic_to(p(16.4, 4.), p(20., 7.6), p(20., 12.))
        .close();
    let arc = PathGeometry::new()
        .move_to(p(3., 18.))
        .quad_to(p(12., -4.), p(21., 18.));
    let triangle = PathGeometry::new()
        .move_to(p(12., 4.))
        .line_to(p(21., 20.))
        .line_to(p(3., 20.))
        .close();
    let star = PathGeometry::new()
        .move_to(p(12., 2.))
        .line_to(p(18., 21.))
        .line_to(p(2., 9.))
        .line_to(p(22., 9.))
        .line_to(p(6., 21.))
        .close();
    let mut square = StrokeStyle::solid(2.);
    square.cap = StrokeLineCap::Square;
    square.join = StrokeLineJoin::Bevel;
    let dashed = |path, style| Cmd::StrokePath {
        path,
        brush: Color::WHITE.into(),
        style,
    };
    let guide = PathGeometry::new().move_to(p(6.5, 2.)).line_to(p(6.5, 22.));
    let fill = |path, rule| Cmd::FillPath {
        path: PathGeometry::fill_rule(path, rule),
        brush: Color::WHITE.into(),
    };
    vec![
        ("tick", stroke(tick.clone(), 2., true)),
        ("chevron", stroke(chevron.clone(), 1.25, true)),
        ("chevron miter", stroke(chevron, 2., false)),
        ("ring", stroke(circle.clone(), 1.5, true)),
        ("arc", stroke(arc, 1.5, true)),
        ("triangle miter", stroke(triangle.clone(), 2., false)),
        ("bevel", dashed(tick, square)),
        (
            "guide",
            dashed(guide, StrokeStyle::dashed(1., vec![2., 2.])),
        ),
        (
            "dashed ring",
            dashed(triangle, StrokeStyle::dashed(1.5, vec![4., 3.])),
        ),
        (
            "odd dashes",
            dashed(
                PathGeometry::new()
                    .move_to(p(4., 4.))
                    .line_to(p(20., 4.))
                    .line_to(p(20., 20.))
                    .line_to(p(4., 20.))
                    .close(),
                StrokeStyle::dashed(2., vec![5.]),
            ),
        ),
        (
            "dot",
            stroke(
                PathGeometry::new()
                    .move_to(p(12., 12.))
                    .line_to(p(12., 12.)),
                5.,
                true,
            ),
        ),
        ("disc", fill(circle, FillRule::NonZero)),
        ("star", fill(star.clone(), FillRule::NonZero)),
        ("hollow star", fill(star, FillRule::EvenOdd)),
        (
            "gradient box",
            Cmd::FillRoundedRect {
                rect: RoundedRect::from_rect(Rect::new(2., 3., 22., 21.), 6.),
                brush: sagui_core::color::Brush::linear(
                    p(2., 0.),
                    p(22., 0.),
                    vec![
                        sagui_core::color::GradientStop::new(0., Color::WHITE),
                        sagui_core::color::GradientStop::new(1., Color::rgb(128, 128, 128)),
                    ],
                ),
            },
        ),
    ]
}
