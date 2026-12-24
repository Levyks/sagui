# `sagui`

A tiny, agile, code-first cross-platform Rust GUI framework with reactive `Copy` signals, retained per-node paint caching, dirty-region rendering, pluggable desktop backends (**Win32 GDI/GDI+**, **CPU Software**, **wgpu GPU**), **Windows UI Automation (UIA)** via `accesskit`, a **headless test harness**, and a **WebAssembly** target.

```rust
use sagui::prelude::*;

fn main() {
    App::new()
        .title("Hello, sagui!")
        .size(360.0, 160.0)
        .run(|| {
            let count = RwSignal::new(0);            // Copy, thread-local signal
            vstack((
                label("Hello, sagui!").font_size(22.0),
                label(move || format!("Clicks: {}", count.get())),  // tracked closure
                button("Click me").on_click(move |_| count.update(|c| *c += 1)),
            ))
            .spacing(12.0)
            .padding(20.0)
        });
}
```

The view builder runs **once** — there is no diffing and no rebuild-per-frame.
Signals update exactly the nodes that read them.

## Quick start

```powershell
cargo new my-app && cd my-app
cargo add sagui
# paste the snippet above into src/main.rs
cargo run
```

## Documentation

| Guide | Contents |
| :--- | :--- |
| [Getting started](docs/getting-started.md) | ten-minute tutorial: signals, memos, effects, keyed collections, layout rules |
| [Layout & overflow contract](docs/layout-contract.md) | the five rules that prevent clipping/overflow surprises — read this once |
| [Reactivity matrix](docs/reactivity.md) | binding API reference and invalidation contracts |
| [Headless testing](docs/headless-testing.md) | deterministic windowless UI tests with `TestHarness` + `VirtualClock` |
| [WebAssembly](docs/wasm.md) | build and run sagui in the browser |
| [Accessibility](docs/accessibility.md) | UIA/screen-reader integration — what works, what doesn't yet |
| [Localization](docs/localization.md) | live locale switching, custom catalogs, formatting rules |
| [Benchmarks](docs/benchmarks.md) | full tables + measurement methodology |
| Interactive component catalog | `docs/index.html` — a live sagui-wasm application (serve with `python -m http.server`) |

## Platform support

| Platform | Status | Backends |
| :--- | :--- | :--- |
| Windows | primary, fully supported | GDI/GDI+ (`gdi`), Direct2D (`d2d`), Software (`sw`), wgpu (`wgpu`), UIA accessibility, tray, native dialogs |
| Linux / macOS | software backend via `winit` + `softbuffer` (`sw`) | core rendering/input/a11y pipeline is cross-platform; native-integration features (tray, OS dialogs) are Windows-first |
| Web (`wasm32`) | supported through the software backend | full widget/reactivity/layout stack — see [docs/wasm.md](docs/wasm.md) |
| Headless | any platform, no window | `sagui-headless` harness for tests |

## Feature flags

| Feature | Effect |
| :--- | :--- |
| `winit` | desktop windowing host (in default) |
| `sw` / `gdi` / `d2d` / `wgpu` | renderer backends — pick what you ship (default: `sw`) |
| `a11y` | `accesskit` accessibility trees + UIA (in default) |
| `dialogs` | native file/message dialogs (in default) |
| `devtools` | live diagnostics overlay (in default; compiles away entirely when off) |
| `tray` | system tray with native + rendered cascading menus |
| `headless` | test harness integration |
| `locale-en` (default) + `locale-pt-br/es-es/zh-cn/de-de/fr-fr/ja-jp` | built-in widget localization catalogs |

Minimal footprint builds disable everything optional:

```toml
sagui = { version = "0.3.4", default-features = false, features = ["winit", "gdi"] }
```

Automatic desktop backend selection tries the compiled backends in order of Direct2D, GDI, wgpu and software. The default build includes only software.

**0.3 limitations.** Built-in widgets use theme colors directly. Attaching a `StyleSheet` class does not override their paint. All four renderers ignore transform commands, and `rotation_decorator` does not rotate its child. The wgpu path only draws images up to 32 × 32. For wrapping forms, [disable horizontal scrolling](docs/layout-contract.md#wrapping-in-a-scroll-viewer).

## Why sagui

- **~1 MiB binaries, single-digit RAM** — release builds on Win32 GDI are **0.78 MiB** for a minimal app and **1.0–1.5 MiB** for a realistic full-featured one (measured 2026-12: `counter` at 0.78 MiB/3.6 MiB private RAM, `bench_app` at 1.01–1.48 MiB/5.7–6.0 MiB — details in [docs/benchmarks.md](docs/benchmarks.md), comparison with iced/slint/floem/egui included).
- **Event-driven & idle-free** — `0%` CPU/GPU when idle (`ControlFlow::Wait`); frames are scheduled only while animations run.
- **Solid-style fine-grained reactivity** — `Copy` `RwSignal<T>`, `Memo<T>`, `Effect`, `ValidatedSignal<T>`, `O(changed)` dirty tracking, structural combinators (`show`, `either`, `dyn_view`, `transition_content`, `for_each`/`for_each_keyed`).
- **Retained per-node paint caching + dirty regions** — unchanged widgets skip `paint()` completely; rasterization clips to what actually changed. In a mostly-static UI, frame cost is bounded by the dirty region, not the scene.
- **Real accessibility** — inspectable and drivable by Inspect.exe, FlaUI, pywinauto, and screen readers.
- **Deterministic headless testing** — UI tests run as fast as unit tests: real layout, input routing, popups, and accessibility trees with a virtual clock. See [docs/headless-testing.md](docs/headless-testing.md).
- **Layout you can reason about** — an explicit, documented [overflow/clipping contract](docs/layout-contract.md) instead of framework magic, plus a DevTools overlay whose overflow counter makes violations visible.
- **40+ widgets** — `SyntaxViewer` and a highlighting `MultiLineTextBox` (Rust/JSON/C#/XML, `{{placeholder}}` spans, read-only, word wrap), `Calendar`, `TextBlock`/`MarkupTextBlock`, `GridView` (sortable/resizable, virtualized), `TreeView`, `ListBox` (virtualized), `TabControl`, `NavigationView`, `ComboBox`, `ColorPicker`, `DatePicker`, `NumericUpDown`, `Popup`, `BusyIndicator`, `AdornerLayer`, `Splitter` (px/auto/star panes), `Canvas`, `Viewbox`, `UniformGrid`, and the full set of standard controls — plus vector `PathGeometry`, gradients, dashed strokes, image filters, `ThemeSeed`, `CommandRouter` + multi-key `InputMap`, IME, and in-app drag-and-drop.

## Workspace crates

| Crate | Purpose |
| :--- | :--- |
| `sagui` | Facade crate + `prelude` + examples |
| `sagui-core` | Reactive signals, `UiTree`, layout, retained paint cache, dirty regions, animations, `accesskit` |
| `sagui-widgets` | The desktop control set and layout panels |
| `sagui-winit` | Desktop `PlatformHost` (`winit` 0.30, multi-backend, `accesskit_winit`, system tray) |
| `sagui-gdi` / `tiny-gdi` | Native Win32 GDI/GDI+ + ClearType renderer |
| `sagui-sw` | Cross-platform CPU software renderer (`tiny-skia` + `swash` + `softbuffer`) |
| `sagui-wgpu` | GPU renderer (`wgpu` instanced SDF + glyph atlas) |
| `sagui-headless` | Parallel headless `TestHarness`, `VirtualClock`, `RecordingRenderer` |
| `sagui-wasm-demo` | Browser build of the interactive component catalog |

## Localization

Sagui defaults to US English; opt-in feature flags add built-in packs for
Brazilian Portuguese, Spanish, Simplified Chinese, German, French, and
Japanese — covering built-in widget text, calendar names, date order, and
decimal separators. Because the locale can be a **signal**, switching
languages updates every widget and open dialog live, in place:

```rust
let locale = RwSignal::new(packs::english());
App::new().localization_signal(locale).run(move || {
    vstack((
        hstack((
            button("English").on_click(move |_| locale.set(packs::english())),
            button("Português")
                .on_click(move |_| locale.set(packs::brazilian_portuguese())),
        )),
        date_picker(RwSignal::new(SimpleDate::new(2026, 12, 31))),
    ))
});
```

Custom catalogs, per-message overrides, and the full formatting rules are in
[docs/localization.md](docs/localization.md); `examples/localization.rs` is a
runnable tour.

## Examples

Annotated, runnable references — `cargo run --example <name>`:

| Example | Demonstrates |
| :--- | :--- |
| `hello_world` | the smallest possible app, heavily commented |
| `counter` | signals, events, basic layout |
| `form` | validated inputs, composable row helpers, submit/cancel — the most common real app shape |
| `data_table` | sortable/resizable virtualized `GridView` + selection detail pane + row mutation |
| `layout_overflow` | interactive tour of the layout/overflow contract, with DevTools |
| `theming` | live reactive dark/light theme switching |
| `localization` | live language switching (needs `--features locale-pt-br`) |
| `reactivity` | memos, validated signals, keyed collections |
| `xml_editor` | `MultiLineTextBox` with XML + `{{placeholder}}` highlighting, word wrap, horizontal scrolling, and a read-only selectable view |
| `gallery` | the full widget catalog, backend switching, snapshot mode |
| `parity_showcase` | gradients, adorners, busy indicators, DevTools overlay |
| `custom_chrome` | borderless windows, drag areas, window commands |
| `tray` | system tray menus (needs `--features tray`) |
| `bench` / `bench_app` | frame-time benchmark / the comparison application |
| `snapshot` | offscreen deterministic rendering |

Backend selection, e.g. the gallery: `cargo run --release -p sagui --features gdi,wgpu --example gallery -- --backend wgpu`

## Inspiration & status

`sagui` is heavily inspired by [**MewUI**](https://github.com/aprillz/MewUI) — particularly its code-first ergonomic API, minimalist desktop footprint, and hybrid Win32 rendering strategy — and reaches full widget-parity with it while adding dirty-region rendering, the overflow diagnostics counter, wasm, and the headless harness.

Sagui is pre-1.0: the core architecture is stable and tested (100+ headless behavioral tests), but API details may still evolve between minor versions.

## License

MIT — see [LICENSE](LICENSE) for details.
