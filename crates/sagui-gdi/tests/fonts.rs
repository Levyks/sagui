//! A bundled font, tabular digits and letter spacing in GDI: what is drawn ends
//! where it was measured.
#![cfg(windows)]

use sagui_core::color::Color;
use sagui_core::geometry::Point;
use sagui_core::render::{RenderCommand, RenderList, Renderer, TextMeasurer};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_gdi::{GdiRenderer, register_font};

const INTER: &[u8] = include_bytes!("../../../tests/consumer/fonts/Inter-Regular.ttf");
const W: usize = 700;
const SIZE: f64 = 30.;

fn spec() -> FontSpec {
    assert!(register_font("Sagui Test GDI", INTER));
    FontSpec::new(FontFamily::named("Sagui Test GDI"), FontWeight::Normal)
}

fn width(text: &str, spec: &FontSpec) -> f64 {
    GdiRenderer::new()
        .text_measurer()
        .measure_text_styled(text, SIZE, spec)
        .width
}

/// The last column with ink.
fn right(text: &str, spec: &FontSpec, color: Color) -> f64 {
    let mut list = RenderList::new();
    list.push(RenderCommand::DrawText {
        text: text.to_owned(),
        origin: Point::new(0., 4.),
        font_size: SIZE,
        font: spec.clone(),
        color,
    });
    let mut renderer = GdiRenderer::new();
    renderer.begin_frame(W as u32, 56, 1., Color::WHITE);
    renderer.replay(&list);
    renderer.end_frame();
    let columns = renderer
        .pixels_bgra()
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, p)| p[..3].iter().any(|&c| c < 160))
        .map(|(i, _)| i % W + 1);
    columns.max().unwrap_or(0) as f64
}

#[track_caller]
fn ends_where_measured(text: &str, spec: &FontSpec, slack: f64) {
    for color in [Color::BLACK, Color::rgba(0, 0, 0, 254)] {
        let (ink, measured) = (right(text, spec, color), width(text, spec));
        let end = measured - spec.spacing_at(SIZE);
        assert!((ink - end).abs() <= slack, "{spec:?}: {ink} {end}");
    }
}

#[test]
fn a_bundled_font_is_drawn_as_measured() {
    let spec = spec();
    let text = "Quarterly revenue 0000";
    let unknown = FontSpec::new(FontFamily::named("No Such Family"), FontWeight::Normal);
    assert!((width(text, &spec) - width(text, &unknown)).abs() > 5.);
    ends_where_measured(text, &spec, 5.);
}

#[test]
fn tabular_digits_and_spacing_are_measured_and_drawn_alike() {
    let plain = spec();
    let tabular = plain.clone().tabular();
    assert!(width("1111111111", &plain) < width("0000000000", &plain) - 10.);
    assert_eq!(width("1111111111", &tabular), width("0000000000", &tabular));
    assert_eq!(width("Settings", &tabular), width("Settings", &plain));
    ends_where_measured("12:00 0000", &tabular, 4.);
    let wide = plain.clone().spacing(100);
    assert_eq!(width("Spacing", &wide), width("Spacing", &plain) + 7. * 3.);
    ends_where_measured("Spacing", &wide, 3.);
    ends_where_measured("100 000", &wide.tabular(), 4.);
}

/// Bahnschrift, a variable font which Windows 10 and later ship: GDI draws it
/// at its default weight and makes Bold out of that.
#[test]
fn a_variable_font_has_its_default_weight_and_bold() {
    let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\bahnschrift.ttf") else {
        return;
    };
    assert!(register_font("Sagui Variable GDI", &bytes));
    let inks = [300, 400, 700].map(|weight| {
        let family = FontFamily::named("Sagui Variable GDI");
        let spec = FontSpec::new(family, FontWeight::Number(weight));
        let mut list = RenderList::new();
        list.push(RenderCommand::DrawText {
            text: "Weight 123".to_owned(),
            origin: Point::new(0., 4.),
            font_size: SIZE,
            font: spec,
            color: Color::BLACK,
        });
        let mut renderer = GdiRenderer::new();
        renderer.begin_frame(W as u32, 56, 1., Color::WHITE);
        renderer.replay(&list);
        renderer.end_frame();
        let pixels = renderer.pixels_bgra().as_chunks::<4>().0;
        pixels.iter().map(|p| u64::from(255 - p[1])).sum::<u64>()
    });
    assert_eq!(inks[0], inks[1], "{inks:?}");
    assert!(inks[2] > inks[1], "{inks:?}");
}
