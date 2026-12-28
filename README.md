# sagui

Sagui is a retained Rust GUI framework for desktop and WebAssembly. Compose views with Rust functions, share local state through copyable signals and test the same controls without opening a window.

**With a coding agent:** give it the [guide for AI agents](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/ai-agents.md), which has a text for your `AGENTS.md` or `CLAUDE.md`, and the [inspector](#inspector-for-you-and-your-ai-agent) as an MCP server, so that it can see and use what it builds.

## Start

```sh
cargo add sagui
```

Put this in `src/main.rs` and `cargo run`: there is nothing else to choose.

```rust
use sagui::prelude::*;

fn counter() -> impl View {
    let count = signal(0);
    col![
        text(move || format!("Count: {}", count.get())).heading(),
        row![
            button("Increment").primary().on_click(move || count.update(|n| *n += 1)),
            button("Reset").on_click(move || count.set(0)),
        ].gap(8),
    ].gap(12).padding(20)
}

fn main() {
    App::new().title("Counter").size(360, 160).run(counter);
}
```

The root factory runs once per mount. Signal reads in bindings determine which nodes update. Keyed collections and conditional factories can mount or remove individual subtrees.

In a clone of the repository, the examples and the tests run like this:

```powershell
cargo run -p sagui --example counter
cargo run -p sagui --example permissions -- --pt
cargo test -p sagui --features headless --test checkable_tree
```

For an application on 0.4, start with the [migration guide](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/migrating-to-0.5.md) and [release notes](https://github.com/Levyks/sagui/blob/main/CHANGELOG.md).

## Inspector, for you and your AI agent

`sagui-inspect` looks into your running application and uses it, like the developer tools of a browser: which line of code made a widget, why it has its size, and which text is cut off. People use its window (Ctrl+Shift+I in the application), scripts its commands, and coding agents its MCP server.

```sh
cargo install sagui-inspector
sagui-inspect run -- cargo run --features sagui/inspect
claude mcp add sagui-inspect -- sagui-inspect mcp
```

The first line installs it, the second starts your application so that it can be inspected, and the third is for Claude Code. Other agents take the command `sagui-inspect` with the argument `mcp` as a server on standard input and output. An agent that cannot take a server uses the commands. Every action says what changed on screen:

```text
$ sagui-inspect fill Email nope
input "Email" #7: "nope", focused, error: "Enter a work email address."
button "Discard" #17: enabled
```

A release build contains none of it. See the [inspector guide](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/inspector.md), and give your agent the [guide for AI agents](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/ai-agents.md), which `cargo add sagui` puts on your disk with all the others.

## Platform support

| Platform | Status | What a default build draws with | Also selectable |
| :--- | :--- | :--- | :--- |
| Windows | primary, fully supported; UIA accessibility, tray, native dialogs | Direct2D, and GDI if it cannot | software (`sw`), wgpu (`wgpu`) |
| Linux | run on Debian 13 under WSLg, not on a real desktop, see [docs/rendering.md](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/rendering.md#linux); the tray and light/dark through the desktop's services | software (`winit` + `softbuffer`) | wgpu (`wgpu`) |
| macOS | compiled, never run | software (`winit` + `softbuffer`) | wgpu (`wgpu`) |
| Web (`wasm32`) | full widget, reactivity and layout stack, see [docs/wasm.md](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/wasm.md) | Canvas 2D | software (`sw`) |
| Android | new; tried on an emulator and one phone, see [docs/android.md](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/android.md) | Android's own Canvas (`android`) | |
| Headless | any platform, no window | none: `sagui-headless` records commands | software pixels (`pixels`) |

- Smallest Windows build: `default-features = false, features = ["winit", "gdi", "locale-en"]`.
- Without a GPU: `gdi` on Windows, `sw` anywhere.
- Browser: the same `cargo add sagui`, built for `wasm32-unknown-unknown`.

## Test by role and name

Enable `headless` for tests. The harness uses the shared semantic tree and real event routing. Add `pixels` for optional PNG capture and diffs.

```rust
#[test]
fn increments() {
    let mut ui = sagui::headless::TestApp::builder()
        .size(360, 160)
        .scale(1.25)
        .mount(counter);
    ui.button("Increment").click();
    ui.expect_text("Count: 1");
    ui.expect_no_overflow();
}
```

## Documentation

| Guide | Contents |
| :--- | :--- |
| [Getting started](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/getting-started.md) | ten-minute tutorial: signals, memos, effects, keyed collections, layout rules |
| [Migration to 0.5](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/migrating-to-0.5.md) | upgrading from 0.4: compile errors by old name and silent changes |
| [Migration to 0.4](https://github.com/Levyks/sagui/blob/main/docs/migration-0.4.md) | breaking changes, typed styles, shared actions and worker communication |
| [Async](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/async-work.md) | loading, actions, streams, tokio and how to test them |
| [Forms](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/forms.md) | validation, reset, live field projections and optional derives |
| [Theming](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/theming.md) | presets, accent, density, system light/dark, tokens and text presets |
| [Data controls](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/data-controls.md) | typed tables, lists, selection and virtualization |
| [Menus, groups, colour and pictures](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/controls.md) | context menus, menu and tool bars, expander, colour picker, custom paint, images |
| [Writing a widget](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/custom-widgets.md) | measure, paint, events, focus, accessibility and a test |
| [Popups and dialogs](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/popups.md) | anchored popups, dialogs, how they close and where focus goes |
| [Drag and drop](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/drag-and-drop.md) | reordering, drop zones and files from the system |
| [Icons](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/icons.md) | the Lucide set and your own icons |
| [Navigation and feedback](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/navigation-and-feedback.md) | navigation, tabs, toasts, badges, empty states, segmented and date ranges |
| [Routes](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/navigation.md) | router, history, links, browser addresses, deep links |
| [Checkable trees](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/tree.md) | mixed states, cascading, lazy loading and custom rows |
| [Binary size](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/binary-size.md) | release settings, what each further page costs, what `panic = "abort"` changes |
| [Rendering](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/rendering.md) | backend contracts, damage, supported operations and text limits |
| [Layout & overflow contract](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/layout-contract.md) | the five rules that prevent clipping/overflow surprises — read this once |
| [Reactivity matrix](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/reactivity.md) | binding API reference and invalidation contracts |
| [Headless testing](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/headless-testing.md) | deterministic windowless UI tests with `TestHarness` + `VirtualClock` |
| [Inspector](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/inspector.md) | look into a running application and use it: on the desktop, in a browser and on Android |
| [AI agents](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/ai-agents.md) | for a coding agent that builds with sagui: what to read, common mistakes, how to check its work |
| [WebAssembly](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/wasm.md) | build and run sagui in the browser |
| [Android](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/android.md) | build and run sagui on a phone |
| [Views for phones](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/phone.md) | pages, sheets, a bottom bar and gestures |
| [Desktop applications](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/desktop.md) | app id, remembered windows, one copy at a time, tray and closing |
| [The application's icon](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/app-icon.md) | in the title bar, the taskbar and the list of applications |
| [System services](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/system.md) | links, sharing, files, permissions and notifications on each platform |
| [Accessibility](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/accessibility.md) | UIA/screen-reader integration — what works, what doesn't yet |
| [Localization](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/localization.md) | live locale switching, custom catalogs, formatting rules |
| [Translations](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/translations.md) | the texts of your application with `sagui-i18n`: typed, checked at build time, with plurals |
| [Charts, bytes and web pages](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/more-crates.md) | the widgets that are crates of their own: line charts, a hex view, a web page |
| [Benchmarks](https://github.com/Levyks/sagui/blob/main/docs/benchmarks.md) | full tables + measurement methodology |
| Documentation site | [the guides with live examples of every control](https://github.com/Levyks/sagui/tree/main/site), as it is built from this repository |

## Feature flags

| Feature | Effect |
| :--- | :--- |
| `winit` | desktop windowing host (in default) |
| `native` | the best renderers for the target (in default): Direct2D and GDI on Windows, Canvas 2D in the browser, software elsewhere |
| `sw` / `gdi` / `d2d` / `wgpu` | one renderer each, in addition to `native` or instead of it |
| `canvas` | browser builds only: the browser's own Canvas 2D draws shapes and text |
| `a11y` | screen readers and other assistive technology (in default) |
| `dialogs` | native file/message dialogs (in default) |
| `icons` | the Lucide icon set as `sagui::icons`, linked only as far as used |
| `android` | the Android host (part of `native`; does nothing on other targets) |
| `d2d-offscreen` | `d2d`, plus drawing with Direct2D into memory without a window |
| `devtools` | live diagnostics overlay (in default; compiles away entirely when off) |
| `inspect` | lets [`sagui-inspect`](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/inspector.md), a browser-style inspector for people and AI agents, connect to debug builds |
| `tray` | system tray with native + rendered cascading menus |
| `headless` | command recorder, virtual clock and semantic test driver |
| `pixels` | headless testing with software pixels and PNG comparisons |
| `derive` | optional Store and Form procedural macros |
| `chrono` | `SimpleDate` and `SimpleTime` convert to and from `chrono`'s `NaiveDate` and `NaiveTime` |
| `locale-en` (default) + `locale-pt-br/es-es/zh-cn/de-de/fr-fr/ja-jp` | built-in widget localization catalogs |

Minimal footprint builds disable everything optional:

```toml
sagui = { version = "0.6", default-features = false, features = ["winit", "gdi"] }
```

Without default features, `winit` needs `native` or a renderer named. Automatic backend selection tries the compiled ones in order of Canvas (in the browser), Direct2D, GDI, wgpu and software.

## Design and performance

- Build static content once and update bindings selectively. `show` retains state while hidden. `when` and `switch` dispose the old branch.
- Use `col!`, `row!`, `grid!` and ordinary Rust functions. Combine `spacer()`, weighted flex, and vertically scrolling content.
- Share one action across controls, menus and shortcuts. Use `Binding<T>` for writable values, including projections of a non-cloneable record.
- The [benchmarks](https://github.com/Levyks/sagui/blob/main/docs/benchmarks.md) include speed, drawing times, program size and memory, also beside other frameworks. The [renderer notes](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/rendering.md) describe limitations including complex-script text and unsupported interactive transforms.

## Workspace crates

| Crate | Purpose |
| :--- | :--- |
| `sagui` | Facade crate + `prelude` + examples |
| `sagui-derive` | Optional field projection and form derives |
| `sagui-d2d` | Windows Direct2D and DirectWrite |
| `sagui-native` | Implementation detail of the `native` feature: the renderers of each target |
| `sagui-core` | Reactive signals, `UiTree`, layout, retained paint cache, dirty regions, animations, `accesskit` |
| `sagui-widgets` | The desktop control set and layout panels |
| `sagui-winit` | Desktop `PlatformHost` (own host on Windows and in browsers, `winit` elsewhere; renderers, accessibility, tray) |
| `sagui-android` | Android host: draws with the system's Canvas in a View |
| `sagui-canvas` | Browser Canvas 2D renderer |
| `sagui-gdi` / `tiny-gdi` | Native Win32 GDI/GDI+ + ClearType renderer |
| `sagui-sw` | Cross-platform CPU software renderer (`tiny-skia` + `swash` + `softbuffer`) |
| `sagui-wgpu` | GPU renderer (`wgpu` instanced SDF + glyph atlas) |
| `sagui-headless` | Parallel headless `TestHarness`, `VirtualClock`, `RecordingRenderer` |
| `sagui-icons` | Lucide icons as compact data |
| `sagui-i18n` / `sagui-i18n-macros` | Typed translations for applications |
| `sagui-charts` | Line charts and sparklines |
| `sagui-extras` | Widgets most applications do not need: a hex view |
| `sagui-inspect` | Connects a running application to its inspector (the `inspect` feature) |
| `sagui-inspector` | The `sagui-inspect` program: window, commands and MCP server |
| `sagui-webview` | A web page in a layout, drawn by the system's web engine |
| `sagui-wasm-demo` | Small browser applications that the scripts measure and test |

## Localization

Sagui defaults to US English; opt-in feature flags add built-in packs for
Brazilian Portuguese, Spanish, Simplified Chinese, German, French, and
Japanese — covering built-in widget text, calendar names, date order, and
decimal separators. Because the locale can be a **signal**, switching
languages updates every widget and open dialog live, in place. This needs the
`locale-pt-br` feature:

```rust
use sagui::{localization::packs, prelude::*};

fn main() {
    let locale = RwSignal::new(packs::english());
    App::new().localization_signal(locale).run(move || {
        vstack((
            hstack((
                button("English").on_click(move || locale.set(packs::english())),
                button("Português")
                    .on_click(move || locale.set(packs::brazilian_portuguese())),
            )),
            date_picker(RwSignal::new(SimpleDate::new(2026, 12, 31))),
        ))
    });
}
```

Custom catalogs, per-message overrides, and the full formatting rules are in
[docs/localization.md](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/localization.md); `examples/localization.rs` is a
runnable tour.

## Examples

Annotated, runnable references — `cargo run --example <name>`:

| Example | Demonstrates |
| :--- | :--- |
| `orders` | a whole application: remote table, search, forms, dialogs, a remembered layout (needs `--features icons`) |
| `hello_world` | the smallest possible app, heavily commented |
| `counter` | signals, events, basic layout |
| `form` | validated fields, shared actions, discard and close veto |
| `data_table` | typed, sortable and filterable data with stable selection |
| `select` | searched, multiple, grouped and remote choices |
| `select_async` | a `select` loaded through an async runtime |
| `command_palette` | a command palette over the application's actions |
| `custom_picker` | an emoji picker of your own, from a popup and buttons |
| `drag_drop` | cards between columns, and files from the system |
| `split_tabs` | two groups of tabs, with tabs moved between them |
| `permissions` | checkable device tree, lazy groups and a summary tab, with optional `--pt` |
| `layout_overflow` | interactive tour of the layout/overflow contract, with DevTools |
| `theming` | live reactive dark/light theme switching |
| `localization` | live language switching (needs `--features locale-pt-br`) |
| `reactivity` | memos, validated signals, keyed collections |
| `xml_editor` | `MultiLineTextBox` with XML + `{{placeholder}}` highlighting, word wrap, horizontal scrolling, and a read-only selectable view |
| `gallery` | every control on a few pages (needs `--features icons`) |
| `custom_chrome` | borderless windows, drag areas, window commands |
| `tray` | system tray menus (needs `--features tray`) |
| `bench` / `bench_app` | frame-time benchmark / the comparison application |
| `snapshot` | offscreen deterministic rendering |

Backend selection, e.g. the gallery: `cargo run --release -p sagui --features icons,gdi,wgpu --example gallery -- --backend wgpu`

## Inspiration

Sagui takes inspiration from [MewUI](https://github.com/aprillz/MewUI), particularly its code-first API, compact applications and native Windows rendering.

## License

MIT — see [LICENSE](https://github.com/Levyks/sagui/blob/main/LICENSE) for details.
