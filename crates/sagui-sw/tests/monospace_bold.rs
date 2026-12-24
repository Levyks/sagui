use sagui_core::color::Color;
use sagui_core::geometry::Point;
use sagui_core::render::{RenderCommand, RenderList, Renderer, TextMeasurer};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_sw::SoftwareRenderer;

fn ink(renderer: &mut SoftwareRenderer, font: FontSpec) -> Vec<u8> {
    let mut list = RenderList::new();
    list.push(RenderCommand::DrawText {
        text: "Hill mono 0123".to_owned(),
        origin: Point::new(4., 4.),
        font_size: 20.,
        font,
        color: Color::BLACK,
    });
    renderer.begin_frame(220, 36, 1., Color::WHITE);
    renderer.replay(&list);
    renderer.pixmap().data().to_vec()
}

/// How much is inked, whatever the shapes.
fn weight_of(pixels: &[u8]) -> u64 {
    pixels.chunks(4).map(|p| 255 - u64::from(p[0])).sum()
}

#[test]
fn monospace_bold_is_heavier_and_keeps_the_columns() {
    if !cfg!(target_os = "windows") {
        return;
    }
    let spec = |weight| FontSpec::new(FontFamily::Monospace, weight);
    let mut renderer = SoftwareRenderer::default();
    let measure = renderer.text_measurer();
    let width = |spec: &FontSpec| {
        measure
            .measure_text_styled("Hill mono 0123", 20., spec)
            .width
    };
    for italic in [false, true] {
        let [mut normal, mut semibold, mut bold] =
            [FontWeight::Normal, FontWeight::Semibold, FontWeight::Bold].map(spec);
        for font in [&mut normal, &mut semibold, &mut bold] {
            font.italic = italic;
        }
        let light = ink(&mut renderer, normal.clone());
        let heavy = ink(&mut renderer, bold.clone());
        assert!(
            weight_of(&heavy) * 10 > weight_of(&light) * 11,
            "italic {italic}: bold draws like regular"
        );
        // Consolas has no Semibold, which then is Bold as elsewhere.
        assert!(ink(&mut renderer, semibold.clone()) == heavy);
        assert!(ink(&mut renderer, normal.clone()) == light);
        assert_eq!(width(&normal), width(&bold), "italic {italic}");
        assert_eq!(width(&normal), width(&semibold), "italic {italic}");
    }
}
