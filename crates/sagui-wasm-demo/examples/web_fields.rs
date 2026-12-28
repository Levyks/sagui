//! One field of each kind, to try typing in the browser: hardware keyboards,
//! input methods and phone keyboards. `scripts/ime-smoke.mjs` drives it, and
//! `web_fields.html` next to this file shows it to a person. With `?touch` the
//! page shows what `scripts/touch-smoke.mjs` needs besides the fields instead.

#![allow(linker_messages)]

use sagui::prelude::*;
use sagui::system::{self, FilePicker, Notification, Permission, Share};
use sagui_core::geometry::BoxConstraints;
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, Widget};

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    /// The page's own function, told every time a value changes.
    #[wasm_bindgen(js_name = saguiFields)]
    fn report(values: &str);
    /// Told how wide the picture under [`zoomable`] is laid out.
    #[wasm_bindgen(js_name = saguiZoomed)]
    fn zoomed(width: f64);
    /// Told what a system service answered.
    #[wasm_bindgen(js_name = saguiAnswered)]
    fn answered(answer: &str);
}

fn say(answer: String) {
    #[cfg(target_arch = "wasm32")]
    answered(&answer);
    #[cfg(not(target_arch = "wasm32"))]
    drop(answer);
}

/// Something to enlarge, which says how wide it is.
struct Picture;

impl View for Picture {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

impl Widget for Picture {
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(300.0, 120.0))
    }

    fn arrange(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        #[cfg(target_arch = "wasm32")]
        zoomed(bounds.width());
        #[cfg(not(target_arch = "wasm32"))]
        let _ = bounds;
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        cx.fill_rect(bounds, cx.theme().colors.accent);
    }
}

/// What a finger and the browser's services need, without the other fields.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn extras() -> impl View {
    let name = signal(String::new());
    let (level, loud) = (signal(3.0), signal(false));
    col![
        zoomable(Picture).width(300.0).height(120.0),
        row![
            button("Share").on_click(|| {
                let asked = system::share(Share::text("sagui"));
                say(format!("share {asked:?}"));
            }),
            button("Pick").on_click(|| {
                let asked = system::pick_files(FilePicker::new(), |files| {
                    let names: Vec<_> = files.iter().map(|file| file.name()).collect();
                    say(format!("picked {names:?}"));
                });
                if asked.is_err() {
                    say(format!("pick {asked:?}"));
                }
            }),
            button("Ask").on_click(|| {
                let asked = system::request_permission(Permission::Notifications, |state| {
                    say(format!("permission {state:?}"));
                });
                if asked.is_err() {
                    say(format!("ask {asked:?}"));
                }
            }),
            button("Notify").on_click(|| {
                let shown = system::notify(Notification::new(1, "sagui"));
                say(format!("notify {shown:?}"));
            }),
        ]
        .gap(8),
        text_box(name).placeholder("Name").width(300.0),
        text(move || {
            let values = format!("name={:?}", name.get());
            #[cfg(target_arch = "wasm32")]
            report(&values);
            #[cfg(not(target_arch = "wasm32"))]
            drop(values);
            String::new()
        }),
        // For `scripts/access-smoke.mjs`.
        slider(level, 0.0, 10.0),
        checkbox("Loud", loud),
        button("Say").on_click_with(move |cx| {
            cx.announce(format!("{} {}", level.get(), loud.get()));
        }),
    ]
    .gap(12)
    .padding(16)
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
        // For `scripts/copy-smoke.mjs`.
        button("Copy").on_click_with(|cx| cx.clipboard_set("from a button")),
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
pub fn start(mount: Option<String>, width: Option<f64>, touch: Option<bool>) {
    let mut app = App::new()
        .title("Fields")
        .size(width.unwrap_or(340.0), 900.0);
    if let Some(id) = mount {
        app = app.mount_id(id);
    }
    if touch == Some(true) {
        app.run(extras);
    } else {
        app.run(fields);
    }
}
