#![cfg(windows)]
use sagui_core::color::Color;
use sagui_core::geometry::Point;
use sagui_core::render::{RenderCommand, RenderList, Renderer, TextMeasurer};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_gdi::GdiRenderer;

const W: usize = 260;

fn draw(renderer: &mut GdiRenderer, text: &str, font: FontSpec, color: Color) -> Vec<u8> {
    let mut list = RenderList::new();
    list.push(RenderCommand::DrawText {
        text: text.to_owned(),
        origin: Point::new(40., 4.),
        font_size: 30.,
        font,
        color,
    });
    renderer.begin_frame(W as u32, 56, 1., Color::WHITE);
    renderer.replay(&list);
    renderer.end_frame();
    renderer.pixels_bgra().to_vec()
}

/// Leftmost and rightmost columns with ink.
fn ink(pixels: &[u8]) -> (usize, usize) {
    let columns = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, p)| p[..3].iter().any(|&c| c < 200))
        .map(|(i, _)| i % W);
    columns.fold((W, 0), |(lo, hi), x| (lo.min(x), hi.max(x)))
}

/// Tahoma has no italic file, so GDI slants it; the others have their own.
fn specs() -> Vec<FontSpec> {
    let mut specs = Vec::new();
    for family in [
        FontFamily::System,
        FontFamily::Monospace,
        FontFamily::named("Tahoma"),
    ] {
        for weight in [FontWeight::Normal, FontWeight::Semibold, FontWeight::Bold] {
            specs.push(FontSpec::new(family.clone(), weight));
        }
    }
    specs
}

/// The font cache of the renderer and of the measurer must tell the two apart.
#[test]
fn italic_and_normal_stay_apart_in_either_order() {
    let text = "Hill fjord";
    for spec in specs() {
        let italic_spec = spec.clone().italic();
        let normal = draw(&mut GdiRenderer::new(), text, spec.clone(), Color::BLACK);
        let italic = draw(
            &mut GdiRenderer::new(),
            text,
            italic_spec.clone(),
            Color::BLACK,
        );
        assert!(normal != italic, "{spec:?} italic draws like normal");
        let mut r = GdiRenderer::new();
        assert!(draw(&mut r, text, spec.clone(), Color::BLACK) == normal);
        assert!(draw(&mut r, text, italic_spec.clone(), Color::BLACK) == italic);
        let mut r = GdiRenderer::new();
        assert!(draw(&mut r, text, italic_spec.clone(), Color::BLACK) == italic);
        assert!(draw(&mut r, text, spec.clone(), Color::BLACK) == normal);

        let width = |m: &sagui_gdi::GdiTextMeasurer, spec: &FontSpec| {
            m.measure_text_styled(text, 30., spec).width
        };
        let fresh = |spec: &FontSpec| width(&GdiRenderer::new().text_measurer(), spec);
        let (a, b) = (fresh(&spec), fresh(&italic_spec));
        for (first, second) in [(&spec, &italic_spec), (&italic_spec, &spec)] {
            let shared = GdiRenderer::new().text_measurer();
            width(&shared, first);
            let wanted = if second.italic { b } else { a };
            assert!((width(&shared, second) - wanted).abs() <= 1., "{second:?}");
        }
        // Painted ink ends about where the advance says, give or take the slant.
        let right = ink(&italic).1 as f64 - 40.;
        assert!(
            (right - b).abs() <= 30. * 0.25,
            "{spec:?}: ink ends at {right}, measured {b}"
        );
    }
}

/// Nothing is cut at either end, opaque or translucent.
#[test]
fn a_leaning_letter_is_not_cut_by_the_box_it_is_drawn_in() {
    for spec in specs() {
        let spec = spec.italic();
        for text in ["j", "ff"] {
            let opaque = ink(&draw(
                &mut GdiRenderer::new(),
                text,
                spec.clone(),
                Color::BLACK,
            ));
            let faded = Color::rgba(0, 0, 0, 254);
            let faded = ink(&draw(&mut GdiRenderer::new(), text, spec.clone(), faded));
            // ClearType and grey coverage can differ by a faint column.
            assert!(
                opaque.0.abs_diff(faded.0) <= 1 && opaque.1.abs_diff(faded.1) <= 1,
                "{spec:?} {text:?}: {opaque:?} against {faded:?}"
            );
        }
    }
}
