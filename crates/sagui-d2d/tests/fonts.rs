//! A bundled font, tabular digits and letter spacing in Direct2D: what is drawn
//! ends where it was measured. Run with `--features offscreen`.
#![cfg(all(windows, feature = "offscreen"))]

use sagui_core::color::Color;
use sagui_core::geometry::Point;
use sagui_core::render::{Frame, FrameRenderer, RenderCommand, RenderList, TextMeasurer};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_d2d::{D2dRenderer, D2dTextMeasurer, register_font};

const INTER: &[u8] = include_bytes!("../../../tests/consumer/fonts/Inter-Regular.ttf");
const W: usize = 700;
const SIZE: f64 = 30.;

fn spec() -> FontSpec {
    assert!(register_font("Sagui Test D2D", INTER));
    FontSpec::new(FontFamily::named("Sagui Test D2D"), FontWeight::Normal)
}

fn width(text: &str, spec: &FontSpec) -> f64 {
    D2dTextMeasurer::new()
        .measure_text_styled(text, SIZE, spec)
        .width
}

fn draw(text: &str, spec: &FontSpec) -> Vec<u8> {
    let mut list = RenderList::new();
    list.push(RenderCommand::DrawText {
        text: text.to_owned(),
        origin: Point::new(0., 4.),
        font_size: SIZE,
        font: spec.clone(),
        color: Color::BLACK,
    });
    let mut renderer = D2dRenderer::offscreen(W as u32, 56, None).unwrap();
    renderer
        .render(Frame {
            width: W as u32,
            height: 56,
            scale: 1.,
            clear: Color::WHITE,
            damage: None,
            list: &list,
        })
        .unwrap();
    renderer.pixels_bgra()
}

/// The last column with ink.
fn right(text: &str, spec: &FontSpec) -> f64 {
    let pixels = draw(text, spec);
    let columns = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, p)| p[..3].iter().any(|&c| c < 160))
        .map(|(i, _)| i % W + 1);
    columns.max().unwrap_or(0) as f64
}

/// How much ink there is.
fn dark(text: &str, spec: &FontSpec) -> u64 {
    let pixels = draw(text, spec);
    let green = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| u64::from(255 - p[1]));
    green.sum()
}

#[test]
fn a_bundled_font_is_drawn_as_measured() {
    let spec = spec();
    let text = "Quarterly revenue 0000";
    let unknown = FontSpec::new(FontFamily::named("No Such Family"), FontWeight::Normal);
    let measured = width(text, &spec);
    assert!((measured - width(text, &unknown)).abs() > 5.);
    let ink = right(text, &spec);
    assert!((ink - measured).abs() <= 3., "{ink} {measured}");
    // A slanted face made up for the family leans past the upright one.
    assert!(right(text, &spec.clone().italic()) > ink);
    let mut bold = spec.clone();
    bold.weight = FontWeight::Bold;
    assert!(dark(text, &bold) > dark(text, &spec) * 11 / 10);
}

#[test]
fn tabular_digits_and_spacing_are_measured_and_drawn_alike() {
    let plain = spec();
    let tabular = plain.clone().tabular();
    assert!(width("1111111111", &plain) < width("0000000000", &plain) - 10.);
    assert!((width("1111111111", &tabular) - width("0000000000", &tabular)).abs() < 0.01);
    let ink = right("0000000000", &tabular);
    assert!((ink - width("0000000000", &tabular)).abs() <= 4.);
    let wide = plain.clone().spacing(100);
    let added = width("Spacing", &wide) - width("Spacing", &plain);
    assert!((added - 21.).abs() < 0.1, "{added}");
    let ink = right("Spacing", &wide);
    let end = width("Spacing", &wide) - 3.;
    assert!((ink - end).abs() <= 3., "{ink} {end}");
}

/// Bahnschrift, a variable font which Windows 10 and later ship. Setting a
/// weight between the named ones takes Windows 10 1809.
#[test]
fn a_variable_font_takes_the_weight_asked_for() {
    let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\bahnschrift.ttf") else {
        return;
    };
    assert!(register_font("Sagui Variable D2D", &bytes));
    let inks = [300, 450, 550, 700].map(|weight| {
        let family = FontFamily::named("Sagui Variable D2D");
        let spec = FontSpec::new(family, FontWeight::Number(weight));
        dark("Weight 123 minimum", &spec)
    });
    assert!(inks.is_sorted_by(|a, b| a < b), "{inks:?}");
}
