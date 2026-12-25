//! Cross-renderer scene fixtures. Run with cargo test -p sagui-d2d --features conformance.
use super::D2dRenderer;
use sagui_core::{
    color::{Brush, Color, GradientStop, StrokeStyle},
    geometry::{Point, Rect, RoundedRect},
    render::{Frame, FrameRenderer, ImageData, PathGeometry, RenderCommand as Cmd, RenderList},
};
use sagui_gdi::GdiRenderer;
use sagui_sw::{SoftwareRenderer, tiny_skia};
use sagui_wgpu::WgpuRenderer;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

const W: u32 = 240;
const H: u32 = 160;
const BLUE: Color = Color::rgb(20, 50, 230);
const GREEN: Color = Color::rgb(30, 220, 40);
const BLACK: Color = Color::BLACK;

fn scene(step: usize) -> RenderList {
    let mut list = RenderList::new();
    // The banner, text, hollow triangle and clipped image are invariant.
    list.push(Cmd::FillRect {
        rect: Rect::new(0., 0., 176., 16.),
        brush: Brush::linear(
            Point::ORIGIN,
            Point::new(176., 0.),
            vec![
                GradientStop::new(0., Color::WHITE),
                GradientStop::new(1., BLUE),
            ],
        ),
    });
    list.push(Cmd::PushClip(Rect::new(0., 24., 80., 70.)));
    list.push(Cmd::PushClip(Rect::new(6., 0., 66., 72.)));
    list.push(Cmd::DrawImage {
        rect: Rect::new(0., 16., 80., 72.),
        image: ImageData::from_rgba(45, 48, [30, 220, 40, 255].repeat(45 * 48)),
    });
    list.push(Cmd::PopClip);
    list.push(Cmd::PopClip);
    let triangle = PathGeometry::new()
        .move_to(Point::new(96., 24.))
        .line_to(Point::new(128., 24.))
        .line_to(Point::new(96., 56.))
        .close();
    list.push(Cmd::FillPath {
        path: triangle.clone(),
        brush: BLUE.into(),
    });
    list.push(Cmd::StrokePath {
        path: triangle,
        brush: Color::WHITE.into(),
        style: StrokeStyle::dashed(1., vec![3., 2.]),
    });
    list.push(Cmd::DrawText {
        text: "São João".to_owned(),
        origin: Point::new(131., 24.),
        font_size: 11.,
        font: Default::default(),
        color: Color::WHITE,
    });
    list.push(Cmd::DrawLine {
        p0: Point::new(85., 65.),
        p1: Point::new(160., 60.),
        color: GREEN,
        width: 1.5,
    });
    list.push(Cmd::FillCircle {
        center: Point::new(142., 90.),
        radius: 6.,
        color: Color::WHITE,
    });
    list.push(Cmd::StrokeCircle {
        center: Point::new(142., 90.),
        radius: 10.,
        color: BLUE,
        width: 3.,
    });
    list.push(Cmd::StrokeRect {
        rect: Rect::new(161., 80., 179., 100.),
        brush: GREEN.into(),
        width: 3.,
    });
    list.push(Cmd::FillRect {
        rect: Rect::new(141., 104., 167., 117.),
        brush: Color::rgba(240, 0, 0, 128).into(),
    });
    if step < 3 {
        let x = [8., 8., 50.][step];
        list.push(Cmd::FillRoundedRect {
            rect: RoundedRect::from_rect(Rect::new(x, 84., x + 54., 112.), 6.),
            brush: if step == 0 { BLUE.into() } else { GREEN.into() },
        });
        list.push(Cmd::StrokeRoundedRect {
            rect: RoundedRect::from_rect(Rect::new(x - 2., 82., x + 56., 114.), 8.),
            brush: Color::WHITE.into(),
            width: 1.,
        });
    }
    list
}

fn rgba(mut bgra: Vec<u8>) -> Vec<u8> {
    // Native GDI text leaves the unused alpha byte unspecified on opaque windows.
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255;
    }
    bgra
}
fn assert_equal(backend: &str, step: usize, scale: f64, actual: &[u8], expected: &[u8]) {
    if actual == expected {
        return;
    }
    let root = std::env::temp_dir().join(format!("sagui-{backend}-{step}-{scale}"));
    std::fs::create_dir_all(&root).unwrap();
    let diff = actual
        .iter()
        .zip(expected)
        .enumerate()
        .map(|(i, (a, b))| if i % 4 == 3 { 255 } else { a.abs_diff(*b) })
        .collect::<Vec<u8>>();
    for (name, bytes) in [("actual", actual), ("expected", expected), ("diff", &diff)] {
        tiny_skia::Pixmap::from_vec(bytes.to_vec(), tiny_skia::IntSize::from_wh(W, H).unwrap())
            .unwrap()
            .save_png(root.join(format!("{name}.png")))
            .unwrap();
    }
    std::fs::write(
        root.join("scene.txt"),
        format!("{backend} {step} @ {scale}x {W}x{H}"),
    )
    .unwrap();
    panic!("incremental/full mismatch; see {root:?}");
}

fn probe(backend: &str, scale: f64, rgba: &[u8], step: usize) {
    let sample = |x: f64, y: f64| {
        let offset = 4 * ((y * scale) as usize * W as usize + (x * scale) as usize);
        &rgba[offset..offset + 3]
    };
    // Ignore rasterizer-dependent edge coverage. Compare the same logical
    // interior locations, allowing only rounding and display conversion noise.
    let epsilon = match backend {
        "gdi" => 3,
        "d2d" => 2,
        "wgpu" => 2,
        _ => 1,
    };
    for (x, y, c) in [
        (1., 32., BLACK),
        (10., 32., GREEN),
        (68., 32., BLACK),
        (10., 20., BLACK),
        (102., 30., BLUE),
        (123., 50., BLACK),
        (142., 90., Color::WHITE),
        (152., 90., BLUE),
        (162., 90., GREEN),
        (150., 110., Color::rgb(120, 0, 0)),
        (
            16.,
            96.,
            match step {
                0 => BLUE,
                1 => GREEN,
                _ => BLACK,
            },
        ),
        (90., 96., if step == 2 { GREEN } else { BLACK }),
    ] {
        let pixel = sample(x, y);
        assert!(
            pixel
                .iter()
                .zip([c.r, c.g, c.b])
                .all(|(a, b)| a.abs_diff(b) <= epsilon),
            "{backend}, scale={scale}, step={step}, ({x},{y}): {pixel:?} vs {c:?}"
        );
    }
    assert!(
        sample(10., 8.)[0] > sample(150., 8.)[0] + 90,
        "{backend} lost the gradient"
    );
}

/// Initializes COM for this thread, until the value is dropped.
pub(super) fn com() -> impl Drop {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
    }
    Apartment
}

#[test]
fn shared_frames_survive_hover_move_removal_and_dpi_change() {
    let _com = com();
    let mut d2d = D2dRenderer::new(0, W, H).unwrap();
    let mut gdi = GdiRenderer::new();
    let mut sw = SoftwareRenderer::default();
    let mut gpu = WgpuRenderer::new_headless(W, H).unwrap();
    for scale in [1., 1.25] {
        // Hold the DIP layout constant while exercising each real text service.
        // Test ids must stay independent of measured text and native handles.
        for measure in [
            Box::new(sw.text_measurer()) as Box<dyn sagui_core::render::TextMeasurer>,
            Box::new(gpu.text_measurer()),
            Box::new(gdi.text_measurer()),
            Box::new(super::D2dTextMeasurer::new()),
        ] {
            use sagui_core::{
                accesskit::Role,
                geometry::Size,
                tree::{UiTree, View},
            };
            let mut tree = UiTree::new();
            tree.set_text_measurer(measure);
            tree.set_dpi_scale(scale);
            let id = sagui_widgets::button("São João")
                .test_id("save")
                .build(&mut tree);
            tree.set_root(id);
            tree.layout(Size::new(128., 40.));
            let node = tree
                .semantics()
                .into_iter()
                .find(|n| n.node.role() == Role::Button)
                .unwrap();
            assert_eq!(node.test_id.as_deref(), Some("save"));
            assert_eq!(node.name(), "São João");
            assert_eq!(node.bounds, Rect::new(0., 0., 128., 40.));
            assert_eq!(tree.hit_test(node.bounds.center()), Some(id));
        }
        for step in 0..4 {
            let list = scene(step);
            let damage = Some(Rect::new(0., 78., 120., 122.).into());
            let patch = Frame {
                width: W,
                height: H,
                scale,
                clear: BLACK,
                damage,
                list: &list,
            };
            let full = Frame {
                damage: None,
                ..patch
            };
            macro_rules! check {
                ($name:literal,$renderer:ident,$pixels:expr) => {{
                    $renderer.render(patch).unwrap();
                    let actual = $pixels;
                    $renderer.render(full).unwrap();
                    let reference = $pixels;
                    assert_equal($name, step, scale, &actual, &reference);
                    probe($name, scale, &reference, step);
                }};
            }
            check!("sw", sw, sw.pixmap().data().to_vec());
            check!("gdi", gdi, rgba(gdi.pixels_bgra().to_vec()));
            check!("d2d", d2d, rgba(d2d.pixels_bgra()));
            check!("wgpu", gpu, gpu.readback().unwrap());
        }
    }
}

#[test]
fn italic_text_is_its_own_face_in_every_renderer_in_either_order() {
    let _com = com();
    let mut d2d = D2dRenderer::new(0, W, H).unwrap();
    let mut gdi = GdiRenderer::new();
    let mut sw = SoftwareRenderer::default();
    let mut gpu = WgpuRenderer::new_headless(W, H).unwrap();
    let text = |italic: bool| {
        let font = sagui_core::style::FontSpec::default();
        let mut list = RenderList::new();
        list.push(Cmd::DrawText {
            text: "fjord Hill".to_owned(),
            origin: Point::new(20., 20.),
            font_size: 28.,
            font: if italic { font.italic() } else { font },
            color: Color::WHITE,
        });
        Frame {
            width: W,
            height: H,
            scale: 1.,
            damage: None,
            clear: BLACK,
            list: Box::leak(Box::new(list)),
        }
    };
    let (normal, italic) = (text(false), text(true));
    macro_rules! check {
        ($name:literal,$renderer:ident,$pixels:expr) => {{
            let mut draw = |frame| {
                $renderer.render(frame).unwrap();
                $pixels
            };
            let (a, b) = (draw(normal), draw(italic));
            assert!(a != b, "{} draws italic like normal", $name);
            assert!(draw(normal) == a, "{} kept the italic face", $name);
            assert!(draw(italic) == b, "{} kept the upright face", $name);
        }};
    }
    check!("sw", sw, sw.pixmap().data().to_vec());
    check!("gdi", gdi, gdi.pixels_bgra().to_vec());
    check!("d2d", d2d, d2d.pixels_bgra());
    check!("wgpu", gpu, gpu.readback().unwrap());
}

/// A scaled image reaches the edges of its rectangle: the filter has nothing
/// to fade into there.
#[test]
fn a_scaled_image_keeps_its_edges_in_gdi() {
    let _com = com();
    let mut gdi = GdiRenderer::new();
    let mut sw = SoftwareRenderer::default();
    let solid = |side: u32| {
        ImageData::from_rgba(
            side,
            side,
            [200, 40, 20, 255].repeat((side * side) as usize),
        )
    };
    // Up, far up and down.
    let images = [
        (solid(4), Rect::new(8., 8., 72., 40.)),
        (solid(2), Rect::new(88., 8., 232., 80.)),
        (solid(64), Rect::new(8., 96., 24., 112.)),
    ];
    let mut list = RenderList::new();
    for (image, rect) in &images {
        list.push(Cmd::DrawImage {
            rect: *rect,
            image: image.clone(),
        });
    }
    for scale in [1., 1.25, 2.] {
        let (w, h) = ((f64::from(W) * scale) as u32, (f64::from(H) * scale) as u32);
        let frame = Frame {
            width: w,
            height: h,
            scale,
            clear: BLACK,
            damage: None,
            list: &list,
        };
        gdi.render(frame).unwrap();
        sw.render(frame).unwrap();
        let (gdi, sw) = (
            rgba(gdi.pixels_bgra().to_vec()),
            sw.pixmap().data().to_vec(),
        );
        for (_, rect) in &images {
            // Within the rectangle by a pixel, so that rounding does not count.
            let [x0, y0] = [rect.x0, rect.y0].map(|v| (v * scale).ceil() as u32 + 1);
            let [x1, y1] = [rect.x1, rect.y1].map(|v| (v * scale).floor() as u32 - 1);
            for y in y0..y1 {
                for x in x0..x1 {
                    let at = ((y * w + x) * 4) as usize;
                    for channel in 0..3 {
                        let (a, b) = (gdi[at + channel], sw[at + channel]);
                        assert!(
                            a.abs_diff(b) <= 3,
                            "at {x}, {y} of {rect:?} and {scale}: gdi {a}, sw {b}"
                        );
                    }
                }
            }
        }
    }
}
