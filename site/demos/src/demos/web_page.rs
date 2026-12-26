use sagui::prelude::*;
use sagui_webview::{web_view, web_view_handle};

const PAGE: &str = r#"<!doctype html><meta charset="utf-8">
<body style="font: 15px system-ui; margin: 20px; background: #fff; color: #222">
<h3 id="title">A page of the system's web engine</h3>
<button onclick="window.ipc.postMessage('Hello from the page')">Tell the application</button>"#;

pub fn view() -> impl View {
    let page = web_view_handle();
    let said = signal("The page has said nothing yet".to_owned());
    col![
        row![
            button("Tell the page").on_click(move || {
                page.run_script("document.getElementById('title').textContent = 'Hello from sagui'");
            }),
            text(said).muted(),
        ]
        .gap(12)
        .align(Alignment::Center),
        web_view("")
            .html(PAGE)
            .handle(page)
            .on_message(move |message| {
                // Only this markup, which has no address. Anything else is a stranger.
                if message.url == "about:blank" {
                    said.set(message.text.clone());
                }
            })
            .flex(1),
    ]
    .gap(14)
    .stretch()
    .padding(24)
}
