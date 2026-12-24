//! Text in fonts linked to Segoe UI: what is measured is what is drawn, and a
//! heavier weight looks heavier.
#![cfg(windows)]
use tiny_gdi::{GdiCanvas, GdiTextMeasurer, Rgba};

const WIDTH: usize = 600;

/// How far right of its origin `text` has ink, how much ink it has, and the
/// width it measures, all in pixels.
fn drawn(text: &str, weight: u16) -> (f32, u64, f32) {
    let measurer = GdiTextMeasurer::new().unwrap();
    measurer.set_dpi_scale(1.5);
    let mut canvas = GdiCanvas::new(WIDTH as u32, 60, 1.5).unwrap();
    canvas.clear(Rgba::BLACK);
    canvas.draw_text_styled(text, 4., 4., 14., "Segoe UI", weight, Rgba::WHITE);
    canvas.flush();
    let (mut right, mut ink) = (0, 0);
    for (i, pixel) in canvas.pixels_bgra().chunks(4).enumerate() {
        if pixel[1] > 40 {
            right = right.max(i % WIDTH + 1);
        }
        ink += u64::from(pixel[1]);
    }
    let width = measurer
        .measure_text_styled(text, 14., "Segoe UI", weight)
        .width;
    (right as f32 - 6., ink / 255, width * 1.5)
}

#[test]
fn measured_width_is_the_extent_of_the_ink() {
    for text in [
        "アカウント設定",
        "直接入力できます",
        "中文测试内容",
        "설정 한국어",
        "ポート ab 12",
    ] {
        for weight in [400, 600, 700] {
            let (right, _, width) = drawn(text, weight);
            // Less the side bearing of the last glyph.
            assert!(
                (width - right).abs() <= 4.,
                "{text} at {weight}: ink ends at {right}, measured {width}"
            );
        }
    }
}

#[test]
fn semibold_is_heavier_than_regular_in_every_script() {
    // Without the East Asian fonts there is nothing to compare.
    if drawn("ポ", 400).1 == 0 {
        return;
    }
    for text in [
        "アカウント設定",
        "ポート",
        "中文测试内容",
        "설정 한국어",
        "Latin only",
    ] {
        let (regular, semibold) = (drawn(text, 400).1, drawn(text, 600).1);
        assert!(
            semibold * 100 > regular * 130,
            "{text}: {semibold} of ink at 600, {regular} at 400"
        );
    }
}
