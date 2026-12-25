# Benchmarks and methodology

## 0.4.0 versus 0.5

Measured on 24 December 2026 on Windows x64 with a Ryzen 7 8700F and Rust
1.98.0, against the `v0.4.0` tag. Both versions were built in release mode with
fat LTO, one codegen unit and stripped binaries. **Other builds were running**,
so treat small differences as noise and repeat on a quiet machine before setting
a budget.

In short: 0.5 starts and replaces text about as fast or faster, selects in a
large tree thousands of times faster and idles without using the processor. A
selection change, a wheel step and a click in a long list are slower, idle pumps
cost more, clean release builds take longer and programs are larger.

### Speed

A headless probe and the GDI benchmark, p50 / p95.

| Operation | 0.4.0 | 0.5 |
| --- | ---: | ---: |
| First frame of the probe | 117 µs | 140 µs |
| Process start to first frame reported | 24.3 ms | 23.2 ms |
| 1,000 idle harness pumps | 1.0 / 1.4 µs | 3.3 / 6.1 µs |
| Checkbox click and resulting frame | 2.6 / 3.0 µs | 2.6 / 4.2 µs |
| Select all and replace about 8 KiB of text | 241 / 336 µs | 177 / 305 µs |
| Change list selection, 100,000 items | 2.5 / 4.5 µs | 14.3 / 15.5 µs |
| Change tree selection, 100,000 leaves | 26,344 / 30,832 µs | 4.2 / 8.6 µs |
| Replace a dynamic subtree | 2.0 / 3.4 µs | 2.1 / 3.5 µs |
| Replay retained paint commands | 4 / 5 µs | 4 / 5 µs |
| GDI offscreen full frame | 2.35 / 3.26 ms | 2.29 / 3.23 ms |
| GDI offscreen dirty 120 × 36 region | 0.59 / 0.81 ms | 0.56 / 0.81 ms |

No idle pump drew a frame in either version.

A list of 100,000 rows, fastest of 30 alternating runs of a headless test:

| Operation | 0.4.0 | 0.5 |
| --- | ---: | ---: |
| Create and show the list | 2.2 ms | 1.6 ms |
| One wheel step | 3 µs | 10 µs |
| One click on a row | 3 µs | 11 µs |
| Change one row and show it | 2.6 ms | 0.2 ms |

Why the slower ones are slower:

- **List selection, wheel and click:** the 0.5 list is a new widget on the data
  engine that tables and trees share. It selects by key, keeps a keyboard cursor
  that follows the selection and draws rows with more states. The cost is
  microseconds for each event, far below a frame.
- **Idle pumps:** each one now also looks for a due tooltip, native views and a
  long press. It is 3 ns a pump.

### Memory and idle processor time

Private bytes / working set in MiB a few seconds after start, the range of two
runs.

| Program | Renderer | 0.4.0 | 0.5 |
| --- | --- | ---: | ---: |
| counter | GDI | 3.3–3.5 / 18.1–20.9 | 3.3–3.4 / 18.2–18.5 |
| counter | software | 7.4 / 21.0–22.1 | 7.5–8.9 / 22.1–22.3 |
| data_table | GDI | 4.4–4.5 / 19.3–22.3 | 4.3–4.4 / 19.7–20.4 |
| data_table | software | 9.3–10.2 / 23.9–24.4 | 10.3 / 24.5–26.0 |

The data page of the 0.5 gallery, after start and after 800 scroll steps (0.4.0
has no way to open that page from a script, so there is nothing to compare):

| Renderer | After start | After 800 steps |
| --- | ---: | ---: |
| GDI | 9.2 / 28.2 | 9.2 / 28.3 |
| software | 17.0 / 34.8 | 17.0 / 34.9 |

Replacing 80,000 subtrees leaves memory flat in both versions: 0.4.0 stays at
24.98 MiB and 0.5 at 19.12 MiB.

**Idle processor time** over 10 seconds was 0 ms for every 0.5 run. 0.4.0 also
measured 0 ms except in two GDI runs, 109 ms for the counter and 47 ms for
data_table, which did not repeat.

### Build times

Two runs, in seconds.

| Profile | Build | 0.4.0 | 0.5 |
| --- | --- | ---: | ---: |
| dev | clean | 41–56 | 31–63 |
| dev | after an edit | 2.1–2.5 | 1.8–4.2 |
| release | clean | 75–105 | 141–143 |
| release | after an edit | 31–48 | 54–69 |

**Clean release builds take about 1.4 to 1.9 times as long.** Release builds
after an edit are slower too. Dev builds are too noisy to call.

### Sizes

Programs are larger. [Binary size](../crates/sagui/docs/binary-size.md) has the sizes of the examples
in both versions, the reasons and what you can do about it.

### Reproduce on Windows

Use PowerShell 7 with cached dependencies for both revisions. The
[driver](../scripts/compare-releases.ps1) builds the same
[headless probe](../scripts/headless_probe.rs) twice and copies each version's
GDI benchmark into `target/perf`. It needs a clean baseline source directory and
the current repository checkout.

```powershell
$baseline = Join-Path $env:TEMP ("sagui-040-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $baseline | Out-Null
git archive v0.4.0 -o "$baseline/source.tar"
tar -xf "$baseline/source.tar" -C $baseline
./scripts/compare-releases.ps1 -Baseline $baseline -Runs 5
```

Raw measurements are in `target/perf/baseline.txt` and
`target/perf/candidate.txt`. Add `-SummarizeOnly` to recompute the medians from
these files. The list, memory and build-time figures come from separate one-off
scripts.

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
- The cargo-default configuration of that day compiled only the `sw` backend and
  measured the same as the Software row. Since 0.5, `cargo add sagui` draws with
  Direct2D and GDI on Windows and does not compile the software renderer.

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
