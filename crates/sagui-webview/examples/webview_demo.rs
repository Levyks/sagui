//! A web page among sagui controls, inside a scroll area.
//!
//! `--gdi` or `--d2d` picks the renderer; `--top` keeps the window above others;
//! `--two` adds a second page, `--bad` one that cannot be loaded.
//! What the page reports is printed, one line each.

// The test rig of the Windows and Linux engines.
#[cfg(any(windows, x11))]
mod app {
    use sagui::prelude::*;
    use sagui_webview::{web_view, web_view_handle};

    const PAGE: &str = r##"<!doctype html><meta charset="utf-8">
<style>
 html,body{margin:0;background:#fff7d6;font:14px sans-serif}
 #mark{height:8px;background:#f00}
 div{padding:8px 12px} input,button,a{font:inherit;margin-right:8px}
 :focus{outline:3px solid #0a7;outline-offset:1px}
 .fill{height:40px;border-bottom:1px solid #ccc}
</style>
<div id="mark" style="padding:0"></div>
<div><input id="one" placeholder="first field" size="14"><a id="two" href="#x">a link</a><button id="three">page button</button></div>
<div id="log">nothing yet</div>
<script>
 const say = t => { document.getElementById('log').textContent = t; window.ipc.postMessage(t) };
 addEventListener('focusin', e => say('focus ' + e.target.id));
 addEventListener('mousedown', e => say('mousedown ' + (e.target.id || e.target.tagName)));
 addEventListener('keydown', e => say('key ' + (e.shiftKey ? 'shift+' : '') + e.key));
 addEventListener('blur', () => say('page blur'));
 for (let i = 1; i <= 8; i++) document.body.insertAdjacentHTML('beforeend', '<div class="fill">page row ' + i + '</div>');
 say('ready ' + innerWidth + 'x' + innerHeight + ' @' + devicePixelRatio);
</script>"##;

    fn flag(name: &str) -> bool {
        std::env::args().any(|a| a == name)
    }

    pub fn run() {
        println!("engine {:?}", sagui_webview::runtime_version());
        let app = App::new()
            .title("sagui web view proof")
            .size(600, 640)
            .always_on_top(flag("--top"));
        #[cfg(windows)]
        app.run_with_backend(
            if flag("--gdi") {
                sagui::winit::RenderBackend::Gdi
            } else {
                sagui::winit::RenderBackend::Direct2D
            },
            build,
        );
        #[cfg(not(windows))]
        app.run(build);
    }

    fn say(line: impl std::fmt::Display) {
        use std::io::Write;
        println!("{line}");
        let _ = std::io::stdout().flush();
    }

    fn build() -> impl View {
        let status = signal(String::from("no message"));
        let fruit = signal(None::<String>);
        let open = signal(true);
        let dialog_open = signal(false);
        let name = signal(String::new());
        let present = signal(true);
        let notes = toasts();
        let second = flag("--two").then(|| {
            web_view("")
                .html("<body style='background:#d7f0ff'>second page <input></body>")
                .frame_height(80.0)
        });
        let fruits = [
            "Apple", "Banana", "Cherry", "Damson", "Elder", "Fig", "Grape", "Kiwi",
        ]
        .map(String::from)
        .to_vec();
        let page = web_view_handle();
        let root = col![
            row![
                button("Toolbar").on_click(|| say("sagui toolbar")),
                button("Dialog").on_click(move || dialog_open.set(true)),
                button("Fold").on_click(move || open.update(|o| *o = !*o)),
                button("Toast").on_click(move || {
                    notes.show("A toast over the page").persistent();
                }),
                button("Remove").on_click(move || present.update(|p| *p = !*p)),
                button("Window").on_click_with(|cx| {
                    let view = col![
                        button("In the other window"),
                        web_view("").html(PAGE)
                            .on_message(|m| say(format_args!("other: {}", m.text)))
                            .frame_height(200.0),
                    ]
                    .padding(8)
                    .gap(8);
                    cx.open_window("second window", Size::new(420.0, 300.0), view);
                }),
            ]
            .gap(8),
            row![
                button("Back").on_click(move || page.back()),
                button("Forward").on_click(move || page.forward()),
                button("Reload").on_click(move || page.reload()),
                button("Script").on_click(move || {
                    page.run_script("window.ipc.postMessage('script ran in ' + document.title)");
                }),
                text(move || status.get()),
            ]
            .gap(8),
            scroll_viewer(
                col![
                    text_box(name).placeholder("sagui field before"),
                    select_of(signal(fruits)).selected(fruit),
                    custom_paint(200.0, 8.0, |cx, r| {
                        cx.fill_rect(r, Color::rgb(0, 0, 255))
                    }),
                    button("Tip").with_tooltip("A tooltip\nthat is long\nenough\nto reach\nthe page\nbelow it\nand more\nand more"),
                    expander(
                        "The page",
                        open,
                        when(present, move || {
                            web_view("").html(PAGE)
                                .handle(page)
                                .on_message(move |m| {
                                    say(format_args!("page: {} from {}", m.text, m.url));
                                    status.set(m.text.clone());
                                })
                                .on_error(|e| say(format_args!("error: {e}")))
                                .frame_height(260.0)
                        }),
                    ),
                    second,
                    flag("--bad").then(|| {
                        web_view("http://127.0.0.1:47999/")
                            .on_error(|e| say(format_args!("error: {e}")))
                            .frame_height(100.0)
                    }),
                    button("After the page")
                        .on_click(|| say("sagui after")),
                    text("One"),
                    button("Lower one"),
                    custom_paint(200.0, 320.0, |_, _| {}),
                    text("The end"),
                ]
                .gap(10)
                .padding(12)
            )
            .flex(1.0),
            dialog(dialog_open, move || col![
                text("A dialog over the page"),
                button("Close").on_click(move || dialog_open.set(false))
            ]
            .gap(8)),
        ]
        .gap(8)
        .padding(8);
        toast_host(notes, root)
    }
}

fn main() {
    #[cfg(any(windows, x11))]
    app::run();
}
