# Benchmarks and methodology

## 0.3.4 versus the 0.4 overhaul

The final paired run used the corrected local tag at `9f13086`. Measured on 24 December 2026 on Windows x64 with a Ryzen 7 8700F and Rust 1.98.0. These are **development measurements** against the tagged 0.3.4 source, taken while other builds were active. Expect scheduler noise. Repeat on a quiet machine before setting a hard performance budget.

Both builds used release mode with fat LTO, one codegen unit and stripped binaries. The counter and renderer benchmark enabled only `winit,gdi`. The separate consumer probe enabled only `headless,locale-en`. We alternated five fresh processes per version. Each pair below is the median of five per-run p50s and the median of five per-run p95s.

| Operation | 0.3.4 p50 / p95 | 0.4 p50 / p95 |
| --- | ---: | ---: |
| 1,000 idle harness pumps | 0.9 / 0.9 µs | 0.8 / 1.3 µs |
| Checkbox click and resulting frame | 1.6 / 1.7 µs | 1.6 / 1.8 µs |
| Select all and replace about 8 KiB of text | 2,036 / 2,504 µs | 170 / 211 µs |
| Change list selection, 100,000 items | 2.3 / 3.2 µs | 3.0 / 3.5 µs |
| Change tree selection, 100,000 leaves | 20,805 / 25,094 µs | 3.4 / 6.7 µs |
| Replace a dynamic subtree with 4 KiB of local state | 1.8 / 3.4 µs | 1.8 / 2.4 µs |
| Replay retained paint commands | 3 / 3 µs | 3 / 4 µs |
| GDI offscreen full frame | 1.584 / 2.075 ms | 1.890 / 2.443 ms |
| GDI offscreen dirty 120 × 36 DIP region | 0.469 / 0.541 ms | 0.476 / 0.550 ms |

| Per-process measurement | 0.3.4 | 0.4 |
| --- | ---: | ---: |
| Minimal GDI counter | 850,432 bytes | 1,008,128 bytes |
| Process start to first headless frame reported | 15.63 ms | 16.86 ms |
| Initial two-control build, layout and command recording alone | 73 µs | 108 µs |
| Extra frames from 100,000 idle pumps | 0 | 0 |
| Private memory growth during 2,000 dynamic replacements | 7.30 MiB | 0.16 MiB |
| Working set growth during 2,000 dynamic replacements | 7.40 MiB | 0.15 MiB |
| Live 4 KiB state buffers after the replacements | 2,001 | 1 |
| Live state buffers after dropping the tree | 2,001 | 0 |

### What changed

- The new tree reuses its model index during selection. The test changes a visible selection through a string key and records a new frame. It excludes initial indexing, cascading and loading. See [the tree measurements](tree.md) for those separate costs.
- The list now supports selection by a stable application key. The candidate includes allocating the selected string key while the previous list used a plain index. Allow for the observed 0.7 µs p50 increase when comparing those different operations.
- Bounding prefix measurement reduced repeated work on long text. The probe uses the harness's approximate metrics, so native shaping and raster costs are outside this timing.
- In the lifetime fixture each new subtree allocates a fresh signal with a 4 KiB buffer. The same implicit allocation pattern retains earlier buffers on 0.3.4. Explicit ownership was available there. The 0.4 mount owns and disposes the state automatically. The live counts use a drop sentinel, since the allocator can keep freed pages.
- The minimal counter grew by 154 KiB. This comparison includes the example migration to the new text and layout APIs. In an earlier intermediate build, bypassing the new GDI vector fallback reduced the binary from 973,824 to 865,280 bytes, about 106 KiB. The fallback implements paths, dashes and gradients. This reduced build does not implement that contract and is unsuitable for distribution.
- The GDI benchmark uses 780 × 560 logical units at 125% scale, or 975 × 700 physical pixels. It runs 200 full and 200 dirty frames per process after warmup. The standard widget scene now emits 67 commands instead of 65. The full-frame p50 rose 19%. In an additional three-run comparison, removing vector fallback did not recover the lost full-frame time. The dirty-region p50 was similar but its p95 rose.

The process-start figures include Windows startup and pipe synchronization. They span roughly 13–59 ms and the OS file cache was warm. They cannot establish a meaningful speedup in cold window presentation. Idle checks count additional rendered frames and do not measure desktop CPU or GPU utilization. No interactive windows were opened for this comparison.

### Reproduce on Windows

Use PowerShell 7 with cached dependencies for both revisions. The [driver](../scripts/compare-releases.ps1) builds the same [headless probe](../scripts/headless_probe.rs) twice and copies each version's GDI benchmark into `target/perf`. The comparison needs a clean baseline source directory and the current repository checkout.

```powershell
$baseline = Join-Path $env:TEMP ("sagui-034-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $baseline | Out-Null
git archive v0.3.4 -o "$baseline/source.tar"
tar -xf "$baseline/source.tar" -C $baseline
./scripts/compare-releases.ps1 -Baseline $baseline -Runs 5
```

Raw measurements are in `target/perf/baseline.txt` and `target/perf/candidate.txt`. Add `-SummarizeOnly` to recompute the medians from these files.

## Historical measurements

The following tables predate the overhaul. They are preserved as historical context and cover different applications and test conditions. Do not combine these values with the paired comparison above.

All numbers measure the artifacts in this repository — nothing is outsourced
to vendor claims. **Historical numbers measured 2026-12-03** on a quiet Windows 11 machine with
the workspace release profile (`lto = "fat"`, `codegen-units = 1`,
`strip = true`). Sizes are in MiB (1 MiB = 1,048,576 bytes).

You can reproduce every sagui row with `scripts/measure_benchmarks.sh` plus
the commands at the bottom.

### How measurements are taken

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

**Frame time** — `bench.exe` renders a fixed scene (975×700 physical at 1.25×
DPI, 65 render commands: 21 fills, 11 strokes, 29 text runs, 2 clips) for 200
frames per workload; reported numbers are medians across 5 consecutive process
runs on an idle machine. Sub-millisecond rows vary ±50% run-to-run on a
desktop OS — treat them as orders of magnitude, not precision measurements.

- *full frame* — cost of rasterizing the entire scene after warmup;
- *dirty 120×36* — the hot path: one small region changed, e.g. a label
  updating. This is what interactive applications hit most of the time.

### Rust GUI head-to-head (`bench_app`, 780×560 with 2,000-row virtualized list)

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

### Minimal counter (`counter.exe`, `--no-default-features --features winit,<backend>`)

| Backend | `.exe` Size | Private RAM | Working Set |
| :--- | ---: | ---: | ---: |
| **`gdi`** (`tiny-gdi` + ClearType) | **0.78 MiB** | **3.5 MiB** | **17.0 MiB** |
| **`sw`** (`tiny-skia` + `swash`) | 1.93 MiB | 6.3 MiB | 18.9 MiB |
| **`wgpu`** (`wgpu` 29 + `swash`) | 7.10 MiB | 82.2 MiB | 116.6 MiB |

### Frame time (`bench.exe`, 975×700 @ 1.25× DPI, median of 5 runs)

| Workload | p50 | p95 | Sustained FPS (p50) |
| :--- | ---: | ---: | ---: |
| `tree.paint` (retained cache) | 0.003 ms | 0.004 ms | noise-bound; effectively free |
| `sw` (dirty 120×36) | 0.049 ms | 0.093 ms | ~20,400 FPS |
| `gdi` (dirty 120×36) | 0.434 ms | 1.21 ms | ~2,300 FPS |
| `wgpu` (full frame) | 0.905 ms | 1.80 ms | ~1,100 FPS |
| `gdi` (full frame) | 1.641 ms | 3.37 ms | ~610 FPS |
| `sw` (full frame) | 0.968 ms | 2.07 ms | ~1,030 FPS |

Unchanged widgets can skip `paint()`. Traversal, retained command replay and presentation still contribute to the total frame cost.

### Reproduce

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
