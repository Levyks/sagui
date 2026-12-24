//! One field of each kind, to try typing in the browser: hardware keyboards,
//! input methods and phone keyboards. `scripts/ime-smoke.mjs` drives it, and
//! `web_fields.html` next to this file shows it to a person.

#![allow(linker_messages)]

use sagui::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    /// The page's own function, told every time a value changes.
    #[wasm_bindgen(js_name = saguiFields)]
    fn report(values: &str);
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn fields() -> impl View {
    let name = signal(String::new());
    let other = signal(String::new());
    let password = signal(String::new());
    let amount = signal(0.0_f64);
    let notes = signal(String::new());
    let presses = signal(0);
    let code = signal(String::new());
    let time = signal(None::<SimpleTime>);
    let date = signal(SimpleDate::new(2026, 1, 15));
    let signed = signal(0.0_f64);
    let found = signal(0);
    // A shortcut of the application's own that browsers use too.
    let find = action("Find (Ctrl+K)")
        .shortcut(KeyChord::new(Key::Char('k'), Modifiers::CTRL))
        .run(move || found.update(|n| *n += 1));
    col![
        text_box(name).placeholder("Name").width(300.0),
        text_box(other).placeholder("Other").width(300.0),
        password_box(password),
        numeric_up_down(amount).range(0.0, 1000.0),
        multi_line_text_box(notes),
        button("A button").on_click(move || presses.update(|n| *n += 1)),
        // Not driven by the check, but worth a try on a phone.
        code_box(code).width(300.0),
        time_input(time),
        date_picker(date),
        numeric_up_down(signed),
        text_box(signal("Read only".to_owned()))
            .read_only(true)
            .width(300.0),
        button(find),
        // An empty label whose text is rebuilt on every change, to tell the page.
        text(move || {
            let values = format!(
                "name={:?}\nother={:?}\npassword={:?}\namount={}\nnotes={:?}\npresses={}\nfound={}",
                name.get(),
                other.get(),
                password.get(),
                amount.get(),
                notes.get(),
                presses.get(),
                found.get()
            );
            #[cfg(target_arch = "wasm32")]
            report(&values);
            #[cfg(not(target_arch = "wasm32"))]
            drop(values);
            String::new()
        }),
    ]
    .gap(12)
    .padding(16)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start(mount: Option<String>, width: Option<f64>) {
    let mut app = App::new()
        .title("Fields")
        .size(width.unwrap_or(340.0), 900.0);
    if let Some(id) = mount {
        app = app.mount_id(id);
    }
    app.run(fields);
}
