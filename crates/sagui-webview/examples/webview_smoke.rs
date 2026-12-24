//! What `scripts/webview-smoke.mjs` drives: two web views in the browser, one of
//! another origin and one with markup of the app's own.

#![allow(linker_messages)]

#[cfg(target_arch = "wasm32")]
mod app {
    use sagui::prelude::*;
    use sagui_webview::{WebMessage, web_view, web_view_handle};

    const OWN: &str = r#"<!doctype html><meta charset="utf-8">
<body style="margin:0;background:#d7f0ff;font:14px sans-serif">
<input id="own" placeholder="own field">
<script>
window.ipc.postMessage('own ready ' + document.compatMode);
addEventListener('mousedown', () => window.ipc.postMessage('own mousedown'));
</script>"#;

    fn log(line: String) {
        let _ = js_sys::eval(&format!("(window.smokeLog ||= []).push({line:?})"));
    }

    fn said(who: &'static str) -> impl Fn(&WebMessage) {
        move |m: &WebMessage| log(format!("{who}|{}|{}", m.url, m.text))
    }

    fn build() -> impl View {
        // Told by the address of this page: the server of the other origin, and
        // an address to show instead of its page.
        let param = |name: &str| {
            js_sys::eval(&format!(
                "new URL(location.href).searchParams.get('{name}')"
            ))
            .ok()
            .and_then(|v| v.as_string())
        };
        let other = param("other").unwrap_or_default();
        let url = signal(param("url").unwrap_or_else(|| format!("{other}/framed.html")));
        let next = format!("{other}/framed.html?second");
        let name = signal(String::new());
        let open = signal(false);
        let present = signal(true);
        let (cross, own) = (web_view_handle(), web_view_handle());
        col![
            row![
                button("Dialog")
                    .frame_width(90)
                    .on_click(move || open.set(true)),
                button("Navigate")
                    .frame_width(90)
                    .on_click(move || url.set(next.clone())),
                button("Script").frame_width(90).on_click(move || {
                    own.run_script("window.ipc.postMessage('script ran')");
                }),
                button("Reload")
                    .frame_width(90)
                    .on_click(move || cross.reload()),
                button("Remove")
                    .frame_width(90)
                    .on_click(move || present.set(false)),
            ]
            .gap(10)
            .frame_height(32),
            text_box(name).placeholder("before").frame_height(32),
            when(present, move || {
                web_view(url)
                    .handle(cross)
                    .on_message(said("cross"))
                    .frame_height(160)
            }),
            web_view("")
                .html(OWN)
                .handle(own)
                .on_message(said("own"))
                .frame_height(80),
            button("After")
                .frame_height(32)
                .on_click(|| log("after".into()))
                .with_tooltip("A tooltip\nover the page\nabove"),
            dialog(open, move || {
                button("Close").on_click(move || open.set(false))
            }),
        ]
        .gap(8)
        .padding(10)
    }

    pub fn run() {
        App::new()
            .title("Web view smoke")
            .size(520.0, 420.0)
            .run(build);
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    app::run();
}
