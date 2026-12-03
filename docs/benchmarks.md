# Benchmarks & methodology

All numbers measure the artifacts in this repository — nothing is outsourced
to vendor claims. **Current numbers measured 2026-12-03** on a quiet Windows 11 machine with
the workspace release profile (`lto = "fat"`, `codegen-units = 1`,
`strip = true`). Sizes are in MiB (1 MiB = 1,048,576 bytes).

You can reproduce every sagui row with `scripts/measure_benchmarks.sh` plus
the commands at the bottom.

## How measurements are taken

**Binary size** — `cargo build --release` with the documented feature set,
measuring the produced `.exe`.

**Memory** — Windows performance counters: *Private Bytes* (committed memory
the process alone owns) and *Working Set* (physical pages resident). Median of
3 runs after a 3-second idle settle. **Every row is its own binary built with
exactly one backend feature enabled** — there is no runtime backend selection
anywhere in the measurement. A row's process necessarily runs the backend
under test, and its binary contains nothing else. slint is measured in its
default femtoVG configuration; the other frameworks have a single rendering
stack by design.

**Frame time** — `bench.exe` renders a fixed scene (975×700 logical at 1.25×
DPI, 65 render commands: 21 fills, 11 strokes, 29 text runs, 2 clips) for 200
frames per workload; reported numbers are medians across 5 consecutive process
runs on an idle machine. Sub-millisecond rows vary ±50% run-to-run on a
desktop OS — treat them as orders of magnitude, not precision measurements.

- *full frame* — cold cost of rasterizing everything;
- *dirty 120×36* — the hot path: one small region changed, e.g. a label
  updating. This is what interactive applications hit most of the time.

## Rust GUI head-to-head (`bench_app`, 780×560 with 2,000-row virtualized list)

All rows measured 2026-12-03 in a single session on the same quiet machine.
Competitor numbers re-confirmed the original measurements almost exactly
(egui 283/327 MiB, iced 103/142, slint 45/95, floem 243/287 RAM) — those
rows were accurate; it was the sagui rows that needed correction.

| Framework / Backend | Renderer | `.exe` Size | Private RAM | Working Set |
| :--- | :--- | ---: | ---: | ---: |
| **`sagui` — GDI+ (minimal)** (`winit,gdi`) | Win32 GDI/GDI+ | **1.01 MiB** | **5.7 MiB** | **19.4 MiB** |
| **`sagui` — GDI+ (Windows)** (`winit,gdi,a11y,dialogs`) | Win32 GDI/GDI+ | **1.48 MiB** | **6.0 MiB** | **21.0 MiB** |
| **`sagui` — Software (Windows)** (`winit,sw,a11y,dialogs`) | `tiny-skia` + `swash` | 2.63 MiB | 11.1 MiB | 25.5 MiB |
| **`sagui` — Direct2D (Windows)** (`winit,d2d,a11y,dialogs`) | Win32 Direct2D | **1.48 MiB** | 43.6 MiB | 64.4 MiB |
| **`sagui` — wgpu (Windows)** (`winit,wgpu,a11y,dialogs`) | `wgpu 29` + `swash` | 7.79 MiB | 82.8 MiB | 123.2 MiB |
| `iced` 0.14 | `wgpu` + `tiny-skia` | 11.03 MiB | 102.8 MiB | 142.1 MiB |
| `slint` 1.19 (femtoVG default) | FemtoVG (OpenGL) | 14.96 MiB | 45.0 MiB | 95.3 MiB |
| `floem` 0.2 | `wgpu` + `tiny-skia` | 14.72 MiB | 243.3 MiB | 286.6 MiB |
| `egui` (`eframe` 0.38) | `glow` (OpenGL) | 14.86 MiB | 283.1 MiB | 327.1 MiB |

Notes on what these rows mean:

- **GDI+ (minimal)** is the smallest real sagui application: no accessibility,
  no OS dialogs, no DevTools, English-only.
- **GDI+ (Windows app)** adds UIA accessibility and native dialogs — the
  configuration a production native Windows tool would actually ship.
- **GDI+ vs Direct2D binary size is nearly identical** (~1.48 MiB) — both
  renderers live in the OS. What you pay for D2D is not binary size but GPU
  driver memory: ~44 MiB private vs GDI+'s ~6 MiB.
- **Software is the portable fallback**: it carries `tiny-skia`+`swash` in the
  binary (~2.6 MiB) but needs no GPU driver, idling at ~11 MiB everywhere.
- GPU renderers pay their driver tax honestly: wgpu's ~83 MiB private is
  dominated by driver allocations, not sagui.
- The cargo-default configuration (`cargo add sagui`) compiles only the `sw`
  backend and measures identically to the Software row in practice — the
  feature-gated DevTools overlay is dead-stripped when unused.

## Minimal counter (`counter.exe`, `--no-default-features --features winit,<backend>`)

| Backend | `.exe` Size | Private RAM | Working Set |
| :--- | ---: | ---: | ---: |
| **`gdi`** (`tiny-gdi` + ClearType) | **0.78 MiB** | **3.5 MiB** | **17.0 MiB** |
| **`sw`** (`tiny-skia` + `swash`) | 1.93 MiB | 6.3 MiB | 18.9 MiB |
| **`wgpu`** (`wgpu` 29 + `swash`) | 7.10 MiB | 82.2 MiB | 116.6 MiB |

## Frame time (`bench.exe`, 975×700 @ 1.25× DPI, median of 5 runs)

| Workload | p50 | p95 | Sustained FPS (p50) |
| :--- | ---: | ---: | ---: |
| `tree.paint` (retained cache) | 0.003 ms | 0.004 ms | noise-bound; effectively free |
| `sw` (dirty 120×36) | 0.049 ms | 0.093 ms | ~20,400 FPS |
| `gdi` (dirty 120×36) | 0.434 ms | 1.21 ms | ~2,300 FPS |
| `wgpu` (full frame) | 0.905 ms | 1.80 ms | ~1,100 FPS |
| `gdi` (full frame) | 1.641 ms | 3.37 ms | ~610 FPS |
| `sw` (full frame) | 0.968 ms | 2.07 ms | ~1,030 FPS |

The first row is the architectural point: unchanged widgets skip `paint()`
entirely, so the cost of a frame in a mostly-static UI is bounded by the dirty
region, not the scene complexity.

## Reproduce

```powershell
# Everything at once (sizes + memory matrix)
./scripts/measure_benchmarks.sh

# Frame-time benchmark — run on an idle machine, several times
cargo run --release -p sagui --features gdi,wgpu --example bench

# The comparison application, backend-selectable
cargo run --release -p sagui --features gdi,wgpu --example bench_app -- --backend wgpu

# Minimal-size counter
cargo build --release -p sagui --no-default-features --features winit,gdi --example counter
```
