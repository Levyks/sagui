//! The smallest interactive application, to compare the size and speed of renderers:
//! a counter and one text field.

#![allow(linker_messages)]

use sagui::prelude::*;

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn counter() -> impl View {
    let count = signal(0);
    let name = signal(String::new());
    col![
        text(move || format!("Count: {}", count.get())).heading(),
        row![
            button("Increment")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
            button("Reset").on_click(move || count.set(0)),
        ]
        .gap(8),
        text_box(name).placeholder("Type here"),
    ]
    .gap(12)
    .padding(20)
}

/// `font` may be empty: the software renderer then has no font to draw with.
/// `mount` names the element that takes the canvas, `sagui-root` if not given.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start(font: &[u8], mount: Option<String>) {
    let mut app = App::new().title("Counter").size(360.0, 200.0);
    if let Some(id) = mount {
        app = app.mount_id(id);
    }
    if !font.is_empty() {
        app = app.font_bytes(std::sync::Arc::<[u8]>::from(font));
    }
    app.run(counter);
}
