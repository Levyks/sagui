use sagui_core::color::Color;
use sagui_core::geometry::Point;
use sagui_core::render::{RenderCommand, RenderList, Renderer, TextMeasurer};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_sw::{FontData, SoftwareRenderer, load_default_system_font};

fn line(renderer: &mut SoftwareRenderer, font: FontSpec) -> Vec<u8> {
    let mut list = RenderList::new();
    list.push(RenderCommand::DrawText {
        text: "Hill fjord".to_owned(),
        origin: Point::new(10., 8.),
        font_size: 24.,
        font,
        color: Color::BLACK,
    });
    renderer.begin_frame(160, 48, 1., Color::WHITE);
    renderer.replay(&list);
    renderer.end_frame();
    renderer.pixmap().data().to_vec()
}

fn specs() -> Vec<FontSpec> {
    let mono = |weight| FontSpec::new(FontFamily::Monospace, weight);
    let system = |weight| FontSpec::new(FontFamily::System, weight);
    vec![
        system(FontWeight::Normal),
        system(FontWeight::Semibold),
        system(FontWeight::Bold),
        mono(FontWeight::Normal),
    ]
}

/// The glyph cache must tell the two apart, whichever is drawn first.
fn italic_and_normal_stay_apart(make: impl Fn() -> SoftwareRenderer) {
    for spec in specs() {
        let normal = line(&mut make(), spec.clone());
        let italic = line(&mut make(), spec.clone().italic());
        assert!(normal != italic, "{spec:?} italic draws like normal");
        let mut first = make();
        assert!(line(&mut first, spec.clone()) == normal);
        assert!(
            line(&mut first, spec.clone().italic()) == italic,
            "{spec:?}"
        );
        let mut second = make();
        assert!(line(&mut second, spec.clone().italic()) == italic);
        assert!(line(&mut second, spec.clone()) == normal, "{spec:?}");
    }
}

#[test]
fn system_faces() {
    if load_default_system_font().is_none() {
        return;
    }
    italic_and_normal_stay_apart(SoftwareRenderer::default);
}

#[test]
fn a_supplied_face_is_slanted_without_changing_its_advances() {
    let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\arial.ttf") else {
        return;
    };
    let font = FontData::from_bytes(bytes).unwrap();
    italic_and_normal_stay_apart(|| SoftwareRenderer::pinned(font.clone()));
    let measure = SoftwareRenderer::pinned(font).text_measurer();
    let spec = FontSpec::default();
    assert_eq!(
        measure.measure_text_styled("Hill fjord", 24., &spec),
        measure.measure_text_styled("Hill fjord", 24., &spec.clone().italic())
    );
}

/// Without any font the built-in bitmap letters lean too.
#[test]
fn the_fallback_letters_lean() {
    let make = || SoftwareRenderer::new(None);
    // Monospace and bold load system faces, so only the default spec has none.
    let spec = FontSpec::default();
    assert!(line(&mut make(), spec.clone()) != line(&mut make(), spec.italic()));
}
