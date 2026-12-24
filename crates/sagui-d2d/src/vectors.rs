//! Paths and gradients as GDI+ and Direct2D draw them, checked against tiny-skia
//! at the usual Windows scales. `SAGUI_SHOTS=<dir>` also writes enlarged
//! pictures of icons and check marks for comparing by eye.
use super::D2dRenderer;
use sagui_core::{
    color::{Brush, Color, GradientStop, StrokeStyle},
    geometry::{Point, Rect, RoundedRect, Size},
    render::{Frame, FrameRenderer, Icon, PaintCx, PathGeometry, RenderCommand as Cmd, RenderList},
    style::Theme,
    tree::{UiTree, View},
};
use sagui_gdi::GdiRenderer;
use sagui_sw::{SoftwareRenderer, tiny_skia};

#[path = "../../sagui-sw/tests/support/shapes.rs"]
mod support;
use support::{SIDE, shapes};

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn stops() -> Vec<GradientStop> {
    vec![
        GradientStop::new(0.2, Color::rgb(250, 40, 20)),
        GradientStop::new(0.5, Color::rgb(30, 220, 40)),
        GradientStop::new(0.9, Color::rgba(20, 50, 230, 160)),
    ]
}

fn gradients() -> Vec<(&'static str, Cmd)> {
    let rect = Rect::new(2., 3., 22., 21.);
    let inner = Brush::linear(p(8., 9.), p(16., 15.), stops());
    let radial = Brush::radial(p(10., 11.), 8., stops());
    let curve =
        PathGeometry::new()
            .move_to(p(3., 18.))
            .cubic_to(p(6., -2.), p(14., 30.), p(21., 6.));
    vec![
        (
            "linear past its ends",
            Cmd::FillRect {
                rect,
                brush: inner.clone(),
            },
        ),
        (
            "radial past its radius",
            Cmd::FillRect {
                rect,
                brush: radial.clone(),
            },
        ),
        (
            "radial round box",
            Cmd::FillRoundedRect {
                rect: RoundedRect::from_rect(rect, 5.),
                brush: radial.clone(),
            },
        ),
        (
            "gradient frame",
            Cmd::StrokeRect {
                rect,
                brush: inner.clone(),
                width: 3.,
            },
        ),
        (
            "gradient round frame",
            Cmd::StrokeRoundedRect {
                rect: RoundedRect::from_rect(rect, 7.),
                brush: radial.clone(),
                width: 2.5,
            },
        ),
        (
            "gradient curve",
            Cmd::StrokePath {
                path: curve.clone(),
                brush: inner,
                style: StrokeStyle::solid(3.),
            },
        ),
        (
            "radial blob",
            Cmd::FillPath {
                path: curve.close(),
                brush: radial,
            },
        ),
    ]
}

fn render(
    renderer: &mut impl FrameRenderer,
    (width, height): (u32, u32),
    scale: f64,
    clear: Color,
    list: &RenderList,
) {
    renderer
        .render(Frame {
            width,
            height,
            scale,
            clear,
            damage: None,
            list,
        })
        .unwrap();
}

fn rgb(bgra: &[u8]) -> Vec<u8> {
    bgra.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|px| [px[2], px[1], px[0], 255])
        .collect()
}

#[test]
fn native_vectors_match_tiny_skia() {
    let _com = super::conformance::com();
    let mut gdi = GdiRenderer::new();
    let mut failures = Vec::new();
    for scale in [1., 1.25, 1.5, 2.] {
        let side = (SIDE * scale) as u32;
        let mut d2d = D2dRenderer::new(0, side, side).unwrap();
        let mut sw = SoftwareRenderer::new(None);
        for (name, cmd) in shapes().into_iter().chain(gradients()) {
            let mut list = RenderList::new();
            list.push(cmd);
            let size = (side, side);
            render(&mut sw, size, scale, Color::BLACK, &list);
            let expected = sw.pixmap().data();
            render(&mut gdi, size, scale, Color::BLACK, &list);
            render(&mut d2d, size, scale, Color::BLACK, &list);
            let outputs = [
                ("gdi", rgb(gdi.pixels_bgra())),
                ("d2d", rgb(&d2d.capture_bgra())),
            ];
            for (backend, actual) in outputs {
                let (mut worst, mut total, mut ink) = (0u8, 0u64, 0u64);
                for (a, e) in actual
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(expected.as_chunks::<4>().0)
                {
                    for channel in 0..3 {
                        let diff = a[channel].abs_diff(e[channel]);
                        worst = worst.max(diff);
                        total += u64::from(diff);
                        ink += u64::from(e[channel]);
                    }
                }
                // Antialiasing differs on edge pixels only: no pixel may flip,
                // and the whole shape may not gain or lose weight. GDI+ covers
                // thin lines more coarsely than the others.
                let limit = if backend == "gdi" { 0.17 } else { 0.1 };
                let error = total as f64 / ink as f64;
                if std::env::var_os("SAGUI_SHOTS").is_some() {
                    println!("MEASURE {backend} {name} @{scale} worst {worst} mean {error:.3}");
                }
                if worst > 100 || error > limit {
                    failures.push(format!(
                        "{backend} {name} @{scale}: worst {worst}, mean error {error:.3}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Check boxes as the widgets paint them, and icons at their two usual sizes.
fn icons(theme: Theme, scale: f64) -> RenderList {
    const DATA: [&[u8]; 4] = [
        // Check, chevron right, chevron down, cross.
        &[0, 40, 125, 1, 95, 180, 1, 200, 65],
        &[0, 90, 60, 1, 150, 120, 1, 90, 180],
        &[0, 60, 90, 1, 120, 150, 1, 180, 90],
        &[0, 60, 60, 1, 180, 180, 0, 180, 60, 1, 60, 180],
    ];
    let mut tree = UiTree::new();
    tree.set_theme(theme);
    tree.set_dpi_scale(scale);
    let id = sagui_widgets::vstack((
        sagui_widgets::checkbox("", sagui_core::reactive::signal(true)),
        sagui_widgets::checkbox("", sagui_core::reactive::signal(false)),
    ))
    .build(&mut tree);
    tree.set_root(id);
    tree.layout(Size::new(40., 80.));
    let mut list = RenderList::new();
    tree.paint(&mut list);
    let mut cx = PaintCx::new(&mut list, scale);
    for (i, data) in DATA.into_iter().enumerate() {
        for (row, side) in [(0., 16.), (1., 24.)] {
            let at = p(40. + i as f64 * 28., 4. + row * 24.);
            let square = Rect::from_origin_size(at, (side, side));
            cx.draw_icon(Icon::from_data(data), square, theme.colors.text);
        }
    }
    list
}

#[test]
fn pictures_of_icons() {
    let Some(dir) = std::env::var_os("SAGUI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _com = super::conformance::com();
    let mut gdi = GdiRenderer::new();
    let mut sw = SoftwareRenderer::new(None);
    for scale in [1., 1.25, 1.5, 2.] {
        for (mode, theme) in [("light", Theme::indigo()), ("dark", Theme::indigo().dark())] {
            let size = ((152. * scale) as u32, (60. * scale) as u32);
            let mut d2d = D2dRenderer::new(0, size.0, size.1).unwrap();
            let list = icons(theme, scale);
            let clear = theme.colors.window;
            render(&mut sw, size, scale, clear, &list);
            render(&mut gdi, size, scale, clear, &list);
            render(&mut d2d, size, scale, clear, &list);
            let outputs = [
                ("sw", sw.pixmap().data().to_vec()),
                ("gdi", rgb(gdi.pixels_bgra())),
                ("d2d", rgb(&d2d.capture_bgra())),
            ];
            for (backend, pixels) in outputs {
                let size = tiny_skia::IntSize::from_wh(size.0, size.1).unwrap();
                let small = tiny_skia::Pixmap::from_vec(pixels, size).unwrap();
                let k = (8. / scale).round();
                let mut big =
                    tiny_skia::Pixmap::new(small.width() * k as u32, small.height() * k as u32)
                        .unwrap();
                big.draw_pixmap(
                    0,
                    0,
                    small.as_ref(),
                    &Default::default(),
                    tiny_skia::Transform::from_scale(k as f32, k as f32),
                    None,
                );
                let name = format!("{backend}_{mode}_{}.png", (scale * 100.) as u32);
                big.save_png(dir.join(name)).unwrap();
            }
        }
    }
}
