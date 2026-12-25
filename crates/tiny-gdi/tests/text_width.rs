//! A long run of text is drawn as wide as it is measured, or carets and
//! selections drift from the letters.
#![cfg(windows)]

use tiny_gdi::{GdiCanvas, GdiTextMeasurer, ITALIC, Rgba};

/// The column after the last one with ink.
fn ink_end(canvas: &mut GdiCanvas) -> u32 {
    canvas.flush();
    let width = canvas.width() as usize;
    let pixels = canvas.pixels_bgra();
    (0..width)
        .rev()
        .find(|&x| {
            pixels
                .chunks_exact(width * 4)
                .any(|row| row[x * 4..x * 4 + 3] != [0, 0, 0])
        })
        .map_or(0, |x| x as u32 + 1)
}

#[test]
fn drawn_text_is_as_wide_as_measured() {
    const SCALE: f32 = 2.0;
    // Pairs which kerning moves, ending in a letter with little bearing.
    let text = "AVATAR To. Ta Wo Yo LT. fi ffl 1117 1.4 ".repeat(3) + "H";
    let cases: [(&str, &str, u16, i16, bool); 6] = [
        ("regular", "Segoe UI", 400, 0, false),
        ("bold", "Segoe UI", 700, 0, false),
        ("italic", "Segoe UI", 400 | ITALIC, 0, false),
        ("monospace", "Consolas", 400, 0, false),
        ("letter spacing", "Segoe UI", 400, 40, false),
        ("tabular digits", "Segoe UI", 400, 0, true),
    ];
    let measurer = GdiTextMeasurer::new().unwrap();
    measurer.set_dpi_scale(SCALE);
    let mut wrong = Vec::new();
    for (name, family, weight, letter, tabular) in cases {
        measurer.set_text_spacing(letter, tabular);
        let measured = measurer
            .measure_text_styled(&text, 14.0, family, weight)
            .width
            * SCALE;
        for alpha in [255, 254] {
            let mut canvas = GdiCanvas::new(2400, 60, SCALE).unwrap();
            canvas.clear(Rgba::BLACK);
            canvas.set_text_spacing(letter, tabular);
            let color = Rgba::new(255, 255, 255, alpha);
            canvas.draw_text_styled(&text, 0.0, 0.0, 14.0, family, weight, color);
            let drawn = ink_end(&mut canvas) as f32;
            // The last letter's bearing, and the lean of italics.
            if (drawn - measured).abs() > 5.0 {
                wrong.push(format!(
                    "{name}, alpha {alpha}: {drawn} drawn, {measured} measured"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
