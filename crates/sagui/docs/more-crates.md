# Charts, bytes and web pages

Some widgets are crates of their own, so that applications without them carry nothing of them. Their versions match that of `sagui`:

```toml
[dependencies]
sagui = "0.6"
sagui-charts = "0.6"     # line charts and sparklines
sagui-extras = "0.6"     # a hex view
sagui-webview = "0.6"    # a web page in a layout
```

The texts of your application in several languages are a crate too: see [translations](translations.md).

## Line chart

```rust,ignore
use sagui_charts::line_chart;

line_chart(times)
    .series("Sent", sent)
    .series("Received", received)
    .area()
    .legend_values()
    .format_value(|value| format!("{value:.0} MB"))
    .accessible_label("Traffic of a day")
    .height(240)
```

`times` are seconds since 1970, ascending, and each series has one `f64` for each time. Both are a list, a signal or a closure, and the chart follows them. A value that is not finite, such as `f64::NAN`, is a gap in the line.

- `area()` fills below the lines, and the axis then starts at zero unless a value is negative.
- `legend()` names the lines above the plot; `legend_values()` adds the latest value of each.
- `color(..)` sets the colour of the series added last. The others get colours that suit the theme.
- Times are written in UTC. `local_time()` writes them as the clock of the user shows them, and `clock(|at| ..)` as another one does, given how many seconds it is ahead at a moment. Both follow a change to or from daylight saving time within the chart: the marks stay on round times. `utc_offset(minutes)` is for a clock that never changes.

Resting the pointer on the chart shows the values of the nearest time. They follow the pointer, while the line and its dots glide from one time to the next. Where the system asks for reduced motion the line jumps and nothing fades. With the focus, Left and Right move along the times, Page Up and Page Down jump, Home and End go to the ends and Esc hides the line.

## Sparkline

```rust,ignore
use sagui_charts::sparkline;

metric_card("Orders today", move || today.get().to_string())
    .chart(sparkline(week).area().accessible_label("Orders of a week").height(36))
```

A small line without axes or input, for a [metric card](controls.md#metric-card) or a table cell.

## Hex view

```rust,ignore
use sagui_extras::{HexHighlight, hex_view};

hex_view(bytes)
    .highlights(vec![HexHighlight::new(0..4, BadgeTone::Accent).label("Header")])
    .selection(selection)
    .height(320)
```

Offsets, hex and text of any number of bytes: only the rows in view are drawn. Give it a height, as to any scroll view. A row has 16 bytes, or 8 or 4 where 16 do not fit; `bytes_per_row` sets it.

A press or an arrow key selects a byte. Dragging, or Shift with a press or a key, selects a range, and Ctrl+A all. Ctrl+C copies in the form of the column in use, and Ctrl+Shift+C in that of the other. `selection` takes a signal, to read what is selected or to set it, which brings it into view. `format_hex` and `format_text` write bytes the same way elsewhere.

## Web page

```rust,ignore
use sagui_webview::{web_view, web_view_handle};

let page = web_view_handle();
web_view("https://example.com/help")
    .handle(page)
    .on_navigate(|url| url.starts_with("https://example.com/"))
    .on_error(|error| eprintln!("{error}"))
    .height(480)
```

The web engine of the system draws the page, so none is shipped with your application. `html(..)` shows markup of your own instead of an address. The handle has `reload`, `back`, `forward` and `run_script`.

The page reaches the application with `window.ipc.postMessage("..")`, which calls `on_message`. **Check `message.url` first**: links and redirects can bring a page there that is not yours, and what it says is input from a stranger. Compare the whole origin with the `/` after it.

| Platform | |
| --- | --- |
| Windows | WebView2, which Windows 11 has and Windows 10 usually has |
| Linux, X11 | WebKitGTK; the application needs GTK 3 and `libwebkit2gtk-4.1` to start |
| Linux, Wayland | No view: it offers to open the address in the browser |
| Browser | An `iframe` over the canvas. A page can refuse to be framed, and the browser does not say so |
| macOS | Compiled, never run |
| Android | Not supported |

The page is a window of the system above the pixels of sagui. Popups and tooltips show through it, but a dialog hides the page, opacity and transforms do not apply to it, and while it has the keyboard your shortcuts do not run. The [crate documentation](https://docs.rs/sagui-webview) has every limit of each platform.
