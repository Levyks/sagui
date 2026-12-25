//! A text field over a list of ten thousand rows, to time frames in a browser.
//! `scripts/frame-times.mjs` drives it.

#![allow(linker_messages)]

use sagui::prelude::*;

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn frames() -> impl View {
    let typed = signal(String::new());
    let rows: Vec<(u32, String)> = (1..=10_000)
        .map(|n| {
            (
                n,
                format!("Row {n}: the quick brown fox jumps over the lazy dog"),
            )
        })
        .collect();
    let rows = signal(rows);
    col![
        text_box(typed).placeholder("Type here").width(300.0),
        list(rows, |row| row.0).label(|row| &row.1).height(400.0),
    ]
    .gap(8)
    .padding(8)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn renderer_needs_font() -> bool {
    !cfg!(feature = "canvas")
}

/// `font` may be empty: the software renderer then has no font to draw with.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start(font: &[u8]) {
    let mut app = App::new().title("Frames").size(720.0, 460.0);
    if !font.is_empty() {
        app = app.font_bytes(std::sync::Arc::<[u8]>::from(font));
    }
    app.run(frames);
}
