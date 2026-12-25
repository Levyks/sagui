//! Fonts an application brings, weights by number, tabular digits and letter
//! spacing, as the software renderer measures and draws them.
#![cfg(feature = "sw")]

use sagui::{
    core::{
        render::{Frame, FrameRenderer, RenderCommand, RenderList, TextMeasurer},
        style::{FontFamily, FontSpec, FontWeight},
    },
    prelude::*,
    sw::{SoftwareRenderer, SwashTextMeasurer},
};

const INTER: &[u8] = include_bytes!("../../../tests/consumer/fonts/Inter-Regular.ttf");
const NAME: &str = "Bundled Test";
const W: u32 = 700;
const SIZE: f64 = 30.;

fn bundle(name: &str) {
    let _app = App::new().font(name, INTER.to_vec());
}

fn named(name: &'static str) -> FontSpec {
    FontSpec::new(FontFamily::named(name), FontWeight::Normal)
}

fn width(text: &str, spec: &FontSpec) -> f64 {
    let measurer: SwashTextMeasurer = SoftwareRenderer::default().text_measurer();
    measurer.measure_text_styled(text, SIZE, spec).width
}

/// The columns which hold ink, and how much ink there is.
fn draw(text: &str, spec: &FontSpec) -> (usize, usize) {
    let mut list = RenderList::new();
    list.push(RenderCommand::DrawText {
        text: text.to_owned(),
        origin: Point::new(0., 0.),
        font_size: SIZE,
        font: spec.clone(),
        color: Color::BLACK,
    });
    let mut renderer = SoftwareRenderer::default();
    renderer
        .render(Frame {
            width: W,
            height: 60,
            scale: 1.,
            clear: Color::WHITE,
            damage: None,
            list: &list,
        })
        .unwrap();
    let mut right = 0;
    let mut ink = 0;
    for (i, pixel) in renderer.pixmap().pixels().iter().enumerate() {
        let dark = 255 - usize::from(pixel.green());
        ink += dark;
        if dark > 96 {
            right = right.max(i % W as usize + 1);
        }
    }
    (right, ink)
}

#[test]
fn a_bundled_family_is_found_by_its_name_and_drawn_as_measured() {
    bundle(NAME);
    let spec = named(NAME);
    let text = "Quarterly revenue 0123456789";
    let measured = width(text, &spec);
    let unknown = width(text, &named("No Such Family"));
    assert!((measured - unknown).abs() > 5., "{measured} {unknown}");
    let (right, _) = draw(text, &spec);
    assert!((right as f64 - measured).abs() <= 3., "{right} {measured}");
}

#[test]
fn tabular_digits_are_of_one_width_and_drawn_as_measured() {
    bundle(NAME);
    let plain = named(NAME);
    let tabular = plain.clone().tabular();
    assert!((width("1111111111", &plain) - width("0000000000", &plain)).abs() > 10.);
    let ones = width("1111111111", &tabular);
    assert!((ones - width("0000000000", &tabular)).abs() < 1e-6);
    // Text without digits is as it was.
    assert_eq!(width("Settings", &plain), width("Settings", &tabular));
    let (right, _) = draw("0000000000", &tabular);
    assert!((right as f64 - ones).abs() <= 4., "{right} {ones}");
    // A centred 1 ends before the end of its cell.
    let (right, _) = draw("1111111111", &tabular);
    assert!(
        right as f64 <= ones && right as f64 > ones - 12.,
        "{right} {ones}"
    );
}

#[test]
fn letter_spacing_follows_every_character() {
    bundle(NAME);
    let plain = named(NAME);
    let wide = plain.clone().spacing(100);
    let tight = plain.clone().spacing(-20);
    let text = "Spacing";
    let each = SIZE * 0.1;
    assert!((width(text, &wide) - width(text, &plain) - 7. * each).abs() < 1e-6);
    assert!(width(text, &tight) < width(text, &plain));
    assert_eq!(width("", &wide), 0.);
    let (right, _) = draw(text, &wide);
    let end = width(text, &wide) - each;
    assert!((right as f64 - end).abs() <= 3., "{right} {end}");
}

#[test]
fn a_family_without_a_weight_thickens_its_nearest_face() {
    bundle(NAME);
    let weight = |weight| FontSpec::new(FontFamily::named(NAME), weight);
    let (_, regular) = draw("Weight", &weight(FontWeight::Normal));
    let (_, medium) = draw("Weight", &weight(FontWeight::Number(500)));
    let (_, semibold) = draw("Weight", &weight(FontWeight::Semibold));
    let (_, six) = draw("Weight", &weight(FontWeight::Number(600)));
    let (_, black) = draw("Weight", &weight(FontWeight::Number(900)));
    assert_eq!(regular, medium);
    assert_eq!(semibold, six);
    assert!(regular < semibold && semibold < black);
    assert_eq!(
        width("Weight", &weight(FontWeight::Normal)),
        width("Weight", &weight(FontWeight::Number(900)))
    );
}

/// Inter with another weight written in its `OS/2` table.
fn inter_of_weight(weight: u16) -> Vec<u8> {
    let mut data = INTER.to_vec();
    let tables = usize::from(u16::from_be_bytes([data[4], data[5]]));
    let record = (0..tables)
        .map(|i| 12 + i * 16)
        .find(|&at| &data[at..at + 4] == b"OS/2")
        .unwrap();
    let os2 = u32::from_be_bytes(data[record + 8..record + 12].try_into().unwrap()) as usize;
    data[os2 + 4..os2 + 6].copy_from_slice(&weight.to_be_bytes());
    data
}

#[test]
fn faces_of_one_name_are_one_family() {
    let _app = App::new()
        .font("Two Weights", INTER.to_vec())
        .font("Two Weights", inter_of_weight(700));
    let measurer = SoftwareRenderer::default().text_measurer();
    let face = |weight| {
        let spec = FontSpec::new(FontFamily::named("Two Weights"), weight);
        std::ptr::from_ref(measurer.resolve(&spec).unwrap())
    };
    assert_eq!(face(FontWeight::Normal), face(FontWeight::Number(300)));
    assert_eq!(face(FontWeight::Bold), face(FontWeight::Semibold));
    assert_ne!(face(FontWeight::Normal), face(FontWeight::Bold));
}

/// The only test here which chooses the families of the interface and of code,
/// as the choice is the process's.
#[test]
fn the_interface_and_code_take_the_chosen_families() {
    bundle(NAME);
    let measurer = SoftwareRenderer::default().text_measurer();
    let face = |family: FontFamily| {
        std::ptr::from_ref(
            measurer
                .resolve(&FontSpec::new(family, FontWeight::Normal))
                .unwrap(),
        )
    };
    let ours = face(FontFamily::named(NAME));
    assert_ne!(face(FontFamily::System), ours);
    assert_ne!(face(FontFamily::Monospace), ours);
    let _app = App::new().ui_font(NAME);
    assert_eq!(face(FontFamily::System), ours);
    assert_ne!(face(FontFamily::Monospace), ours);
    let _app = App::new().mono_font(NAME);
    assert_eq!(face(FontFamily::Monospace), ours);
}

/// Bahnschrift, a variable font which Windows 10 and later ship.
#[test]
fn a_variable_font_is_set_to_the_weight_asked_for() {
    let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\bahnschrift.ttf") else {
        return;
    };
    let _app = App::new().font("Variable Test", bytes);
    let weight = |n| FontSpec::new(FontFamily::named("Variable Test"), FontWeight::Number(n));
    let inks = [300, 400, 550, 700].map(|n| draw("Weight 123", &weight(n)).1);
    assert!(inks.is_sorted_by(|a, b| a < b), "{inks:?}");
}
