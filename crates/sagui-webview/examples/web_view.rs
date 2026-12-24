//! A web page with an address bar, and a page of the app's own that talks to it.
//!
//! `cargo run -p sagui-webview --example web_view`

use sagui::prelude::*;
use sagui_webview::{web_view, web_view_handle};

const GREETING: &str = r#"<!doctype html><meta charset="utf-8">
<body style="font:14px sans-serif">
<button onclick="window.ipc.postMessage('hello from the page')">Say hello</button>"#;

fn main() {
    App::new().title("Web view").size(800, 600).run(|| {
        let typed = signal(String::from("https://example.com/"));
        let address = signal(typed.get_untracked());
        let status = signal(String::new());
        let page = web_view_handle();
        col![
            row![
                button("Back").on_click(move || page.back()),
                button("Forward").on_click(move || page.forward()),
                button("Reload").on_click(move || page.reload()),
                text_box(typed).frame_width(360.0),
                button("Go").on_click(move || address.set(typed.get_untracked())),
            ]
            .gap(8),
            web_view(address)
                .handle(page)
                .on_navigate(|url| url.starts_with("https://"))
                .on_error(move |error| status.set(error.to_string()))
                .frame_height(380.0),
            web_view("")
                .html(GREETING)
                .on_message(move |message| {
                    // Only this app's own markup, which has no address.
                    if message.url == "about:blank" {
                        status.set(message.text.clone());
                    }
                })
                .frame_height(60.0),
            text(move || status.get()),
        ]
        .gap(8)
        .padding(8)
    });
}
