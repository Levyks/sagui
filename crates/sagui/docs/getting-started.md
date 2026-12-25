# Your first sagui 0.5 application

Build a counter, keep its last five changes, then test the same view without opening a window.

## Create a project

```powershell
cargo new hello-sagui
cd hello-sagui
cargo add sagui
```

Put this in `src/main.rs` and `cargo run`. There is nothing to configure.

```rust
use sagui::prelude::*;

fn main() {
    App::new().title("Hello").run(|| text("Hello from sagui"));
}
```

A plain dependency takes the best renderers of the platform it is built for:

| Built for | Draws with |
| --- | --- |
| Windows | Direct2D, and GDI if Direct2D cannot |
| Linux and macOS | the software renderer |
| The browser (`wasm32`) | Canvas 2D, see [the browser guide](wasm.md) |

- Smallest Windows build: `default-features = false, features = ["winit", "gdi", "locale-en"]`.
- Without a GPU: the feature `gdi` on Windows, `sw` anywhere, chosen with `default-features = false` or `run_with_backend`.
- Browser: the same dependency, built for `wasm32-unknown-unknown`.

[Rendering](rendering.md) says what each renderer does, and the [feature table](https://github.com/Levyks/sagui/blob/main/README.md#feature-flags) lists the rest.

## Build the view

Replace `src/main.rs` with the following code and run `cargo run`.

```rust
use sagui::prelude::*;

fn main() {
    App::new().title("Counter").size(360, 310).run(counter);
}

fn counter() -> impl View {
    let count = signal(0u64);
    let history = signal(Vec::<u64>::new());

    col![
        text(move || format!("Count: {}", count.get())).title(),
        row![
            button("Increment").primary().on_click(move || {
                count.update(|n| *n += 1);
                history.update(|values| {
                    if values.len() == 5 {
                        values.remove(0);
                    }
                    values.push(count.get());
                });
            }),
            button("Reset").enabled(move || count.get() > 0).on_click(move || {
                count.set(0);
                history.update(Vec::clear);
            }),
        ].gap(8),
        text("Recent changes").heading(),
        scroll(for_each_keyed(
            history,
            |value| *value,
            |_index, value| text(move || format!("Reached {}", value.get())),
        )).flex(1),
    ]
    .gap(12)
    .padding(20)
}
```

The root builder runs once per mount. The count and history handles are copyable, so each callback can capture them by value. `text(move || …)` and `.enabled(move || …)` track what they read. Changing the count refreshes those consumers. The callback passed to `.on_click` runs only when the button is activated. Use `.on_click_with(|cx| cx.close_window())` when you need window commands.

`for_each_keyed` gives every mounted row a stable identity. In this counter each recorded number is unique until the history is cleared. In an application with editable or translated text, use a permanent ID for the key. Duplicate keys cause a panic.

## Size the layout

- `col![]` and `row![]` accept mixed view types. Write `col!`, not `column!`: `column!` is a macro of Rust itself and gives a column number of the source code.
- `.padding(20)` is the same on all sides. `Insets::uniform_xy(16., 8.)` takes one value for left and right and one for top and bottom, and `Insets::new(left, top, right, bottom)` takes all four.
- The available height limits the history. Its `.flex(1)` requests the remaining space after the title, buttons, padding and gaps. `scroll` defaults to vertical scrolling, so `text(long_description).wrap()` gets a finite width.
- Controls choose preferred widths. Override an individual control with `.fill_width()`, `.hug_width()` or `.width(180)`. Use `.stretch()` to fill the entire stack's cross axis.
- For a centred page of at most 560, put it in a column with `.centered(560.)`. In a narrower window it takes the whole width. See [placing a child across a column](layout-contract.md#placing-a-child-across-a-column-or-row).
- A plain row does not wrap. Use `wrap_panel` for a toolbar whose actions should move onto another line. Use `.clip_to_bounds(true)` when overflow is intentionally clipped.

See the [layout contract](layout-contract.md) for unbounded layout, min/max constraints and overflow diagnostics.

## Test the counter

Enable the test driver for development.

```powershell
cargo add sagui --dev --features headless
```

Append this test to the same file and run `cargo test`.

```rust
#[test]
fn reset_clears_history() {
    let mut ui = sagui::headless::TestApp::builder()
        .size(320, 310)
        .scale(1.25)
        .mount(counter);

    ui.button("Reset").expect_disabled();
    ui.button("Increment").click();
    ui.expect_text("Count: 1");
    ui.expect_text("Reached 1");
    ui.button("Reset").click();
    ui.expect_text("Count: 0");
    ui.by_text("Reached 1").expect_hidden();
    ui.expect_no_overflow();
}
```

The test locates controls using their role and accessible name. It exercises the pointer route and the resulting frame. For details see [headless testing](headless-testing.md) and [accessibility](accessibility.md).

## Build a larger application

- [Reactivity](reactivity.md) covers derived state, lifecycle and worker delivery.
- [Forms](forms.md) covers writable bindings, validation and keyboard submission.
- [Checkable trees](tree.md) covers typed models and cascading checks.
- [Localization](localization.md) covers switching languages in an existing view.
- [WebAssembly](wasm.md) explains the browser host.
- [Desktop applications](desktop.md): the window opens where it was, and one copy runs at a time.
- [Running sagui on Android](android.md) and [Views for phones](phone.md) are for phones.

A view holds its children by value, so a very deeply nested view can be too large for the main thread's stack in a debug build, mostly on Windows. If an application stops with a stack overflow while it builds its view, box the parts of the page with `.boxed()`, for example in the function that makes a section.
