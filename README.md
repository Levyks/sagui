# `sagui`

A tiny, agile, code-first cross-platform Rust GUI framework with reactive `Copy` signals, retained per-node paint caching, dirty-region rendering, pluggable desktop backends (**Win32 GDI/GDI+**, **CPU Software**, **wgpu GPU**), **Windows UI Automation (UIA)** via `accesskit`, and a **headless test harness**.

## Highlights

- **Tiny footprint**: A `--release` Win32 GDI app compiles to **~0.68 MB** and uses **~6.2 MB Private RAM**.
- **Event-driven & idle-free**: `0%` CPU/GPU when idle (`ControlFlow::Wait`), automatic frame scheduling only while animations run.
- **Ergonomic `Copy` reactive signals**: Thread-local arena-backed `RwSignal<T>` — pass into closures without `.clone()` boilerplate.
- **Per-node retained `RenderList` caching + dirty regions**: Unchanged widgets skip `paint()` completely; `sw` and `gdi` clip rasterization and `BitBlt` to the dirty rectangle.
- **Windows UI Automation (UIA) / Accessibility**: Built-in `accesskit` + `accesskit_winit` integration — inspectable and drivable by `Inspect.exe`, FlaUI, pywinauto, and screen readers (plus macOS VoiceOver & Linux AT-SPI).
- **Deterministic headless testing**: `sagui-headless::TestHarness` + `VirtualClock` runs UI, layout, input, popup, accessibility, and animation tests in milliseconds under `cargo test`.
- **System Tray + Custom Window Chrome**: Native & rendered system-tray menus (with cascading OS popup windows and safe-triangle menu-aim) plus borderless window primitives (`window_drag_area`, `WindowCommand`).

## Benchmarks (`--release`, Windows)

### Binary Size & Memory (`counter.exe`)

| Backend | Cargo Features | `.exe` Size | Private RAM | Working Set |
| :--- | :--- | ---: | ---: | ---: |
| **`gdi`** (`tiny-gdi` + ClearType) | `--no-default-features --features winit,gdi` | **0.68 MB** | **6.19 MB** | **29.22 MB** |
| **`sw`** (`tiny-skia` + `swash`) | `--no-default-features --features winit,sw` | 2.21 MB | 8.55 MB | 31.44 MB |
| **`wgpu`** (`wgpu` 24 + `swash`) | `--no-default-features --features winit,wgpu` | 6.77 MB | 66.52 MB | 103.49 MB |

### Frame Time & Sustained FPS (`bench.exe`, 975×700 @ 1.25x DPI)

| Workload | Avg | p95 | Sustained FPS |
| :--- | ---: | ---: | ---: |
| `tree.paint` (retained cache) | 0.002 ms | 0.002 ms | ~651,000 FPS |
| `sw` (dirty 120×36) | 0.242 ms | 0.411 ms | ~4,132 FPS |
| `wgpu` (full frame) | 0.483 ms | 1.057 ms | ~2,070 FPS |
| `gdi` (dirty 120×36) | 0.551 ms | 1.279 ms | ~1,816 FPS |
| `gdi` (full frame) | 1.806 ms | 3.654 ms | ~554 FPS |
| `sw` (full frame) | 6.111 ms | 11.868 ms | ~164 FPS |

## Workspace Crates

| Crate | Purpose |
| :--- | :--- |
| `sagui` | Facade crate + `prelude` + examples |
| `sagui-core` | Reactive signals, `UiTree`, layout, retained paint cache, dirty regions, animations, `accesskit` |
| `sagui-widgets` | 25+ desktop controls (`Button`, `TextBox`, `MultiLineTextBox`, `CheckBox`, `RadioButton`, `ToggleSwitch`, `Slider`, `ProgressBar`, `TabControl`, `MenuBar`, `ContextMenu`, `ComboBox`, `ToolTip`, `ListBox`, `TreeView`, `GridView`, `Expander`, `Splitter`, `NumericUpDown`, `DatePicker`, `ColorPicker`, `WindowDragArea`, layout panels) |
| `sagui-winit` | Desktop `PlatformHost` (`winit` 0.30, multi-backend, `accesskit_winit`, system tray) |
| `sagui-gdi` | Native Win32 GDI/GDI+ + ClearType renderer adapter |
| `tiny-gdi` | Standalone Win32 GDI/GDI+ 2D canvas (zero `sagui` deps) |
| `sagui-sw` | Cross-platform CPU software renderer (`tiny-skia` + `swash` + `softbuffer`) |
| `sagui-wgpu` | GPU renderer (`wgpu` 24 instanced SDF + `R8Unorm` glyph atlas) |
| `sagui-headless` | Parallel headless `TestHarness`, `VirtualClock`, and `RecordingRenderer` |

## Running Examples

```powershell
# Full widget gallery on GDI, Software, or wgpu
cargo run --release -p sagui --features gdi,wgpu --example gallery -- --backend gdi
cargo run --release -p sagui --features gdi,wgpu --example gallery -- --backend sw
cargo run --release -p sagui --features gdi,wgpu --example gallery -- --backend wgpu

# Minimal counter app
cargo run --release -p sagui --example counter

# Custom borderless window chrome
cargo run --release -p sagui --example custom_chrome

# System tray (rendered & native cascading menus)
cargo run --release -p sagui --features tray --example tray

# Frame-time & FPS benchmark
cargo run --release -p sagui --features gdi,wgpu --example bench

# Run all headless + backend unit tests
cargo test --workspace
```

## Inspiration

`sagui` is heavily inspired by [**MewUI**](https://github.com/aprillz/MewUI) — particularly its code-first ergonomic API, minimalist desktop footprint, and hybrid Win32 GDI/GDI+ rendering strategy.

## License

MIT — see [LICENSE](LICENSE) for details.
