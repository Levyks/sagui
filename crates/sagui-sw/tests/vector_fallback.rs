//! The CPU fallback which GDI, Direct2D and wgpu use for paths, checked against
//! tiny-skia at the usual Windows scales.
use sagui_core::{
    color::{Color, StrokeLineCap, StrokeLineJoin, StrokeStyle},
    geometry::{Point, Rect, RoundedRect},
    render::{FillRule, Frame, FrameRenderer, PathGeometry, RenderCommand as Cmd, RenderList},
};
use sagui_sw::SoftwareRenderer;

const SIDE: f64 = 24.;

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

fn shapes() -> Vec<(&'static str, Cmd)> {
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

#[test]
fn fallback_coverage_matches_tiny_skia() {
    let mut failures = Vec::new();
    for scale in [1., 1.25, 1.5, 2.] {
        let side = (SIDE * scale) as u32;
        for (name, cmd) in shapes() {
            let mut list = RenderList::new();
            list.push(cmd.clone());
            let mut sw = SoftwareRenderer::new(None);
            sw.render(Frame {
                width: side,
                height: side,
                scale,
                clear: Color::BLACK,
                damage: None,
                list: &list,
            })
            .unwrap();
            let Some(Cmd::DrawImage { rect, image }) = cmd.raster_fallback(side, side, scale)
            else {
                panic!("{name} was not lowered");
            };
            let (x0, y0) = (
                (rect.x0 * scale).round() as usize,
                (rect.y0 * scale).round() as usize,
            );
            let mut lowered = vec![0f64; (side * side) as usize];
            for y in 0..image.height as usize {
                for x in 0..image.width as usize {
                    let px = &image.rgba[(y * image.width as usize + x) * 4..][..4];
                    lowered[(y0 + y) * side as usize + x0 + x] =
                        f64::from(px[0]) * f64::from(px[3]) / 255.;
                }
            }
            let (mut worst, mut total, mut ink) = (0f64, 0f64, 0f64);
            for (i, native) in sw.pixmap().data().chunks(4).enumerate() {
                let native = f64::from(native[0]);
                let diff = (native - lowered[i]).abs();
                worst = worst.max(diff);
                total += diff;
                ink += native;
            }
            // Antialiasing differs on edge pixels only: no pixel may flip, and
            // the whole shape may not gain or lose weight.
            if worst > 100. || total > ink * 0.1 {
                failures.push(format!(
                    "{name} @{scale}: worst {worst:.0}, mean error {:.3}",
                    total / ink
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
