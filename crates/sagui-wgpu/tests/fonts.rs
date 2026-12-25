//! A bundled font, tabular digits and letter spacing in wgpu: what is drawn
//! ends where it was measured. Passes where there is no adapter.

use sagui_core::color::Color;
use sagui_core::geometry::Point;
use sagui_core::render::{Frame, FrameRenderer, RenderCommand, RenderList, TextMeasurer};
use sagui_core::style::{FontFamily, FontSpec, FontWeight};
use sagui_wgpu::{WgpuRenderer, WgpuTextMeasurer, bundle_font};

const INTER: &[u8] = include_bytes!("../../../tests/consumer/fonts/Inter-Regular.ttf");
const W: usize = 640;
const SIZE: f64 = 30.;

#[test]
fn a_bundled_font_is_drawn_as_measured() {
    assert!(bundle_font("Sagui Test Wgpu", INTER.to_vec().into()));
    let Ok(mut gpu) = WgpuRenderer::new_headless(W as u32, 56) else {
        return;
    };
    let plain = FontSpec::new(FontFamily::named("Sagui Test Wgpu"), FontWeight::Normal);
    for spec in [
        plain.clone(),
        plain.clone().tabular(),
        plain.clone().spacing(100),
    ] {
        let text = "Total 0000000000";
        let measured = WgpuTextMeasurer::new(None)
            .measure_text_styled(text, SIZE, &spec)
            .width;
        let mut list = RenderList::new();
        list.push(RenderCommand::DrawText {
            text: text.to_owned(),
            origin: Point::new(0., 4.),
            font_size: SIZE,
            font: spec.clone(),
            color: Color::BLACK,
        });
        gpu.render(Frame {
            width: W as u32,
            height: 56,
            scale: 1.,
            clear: Color::WHITE,
            damage: None,
            list: &list,
        })
        .unwrap();
        let pixels = gpu.readback().unwrap();
        let ink = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, p)| p[1] < 160)
            .map(|(i, _)| i % W + 1)
            .max()
            .unwrap() as f64;
        let end = measured - spec.spacing_at(SIZE);
        assert!((ink - end).abs() <= 4., "{spec:?}: {ink} {end}");
    }
}
