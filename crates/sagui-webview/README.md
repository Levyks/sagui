# `sagui-webview`

A web page inside a [sagui](https://github.com/Levyks/sagui) layout, drawn by the web engine of the system. No engine is shipped with your application.

```rust,ignore
use sagui::prelude::*;
use sagui_webview::web_view;

web_view("https://example.com")
    .on_navigate(|url| url.starts_with("https://example.com/"))
    .on_message(|message| println!("{} said {}", message.url, message.text))
```

| Platform | |
| --- | --- |
| Windows | WebView2, which Windows 11 has and Windows 10 usually has |
| Browser build | an `iframe` over the canvas; a page can refuse to be framed |
| macOS | compiled only, never run |
| Linux, X11 | WebKitGTK; the application needs GTK 3 and `libwebkit2gtk-4.1` to start |
| Linux, Wayland | offers to open the address in the browser of the system |

Read the [crate documentation](https://docs.rs/sagui-webview) before you act on messages of a page: it says which checks are yours. Licence: MIT.
