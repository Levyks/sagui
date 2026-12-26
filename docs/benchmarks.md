# Benchmarks and methodology

## 0.4 versus 0.5

Measured on 25 December 2026 on Windows 11 x64 with a Ryzen 7 8700F, a Radeon
RX 7600 (driver 32.0.32031.5009) and Rust 1.98.0. The PC was idle: the
processor load was 0% before and 1% after. Everything is built in release mode
with fat LTO, one codegen unit and stripped binaries, and the versions take
turns. Numbers are medians.

In short: 0.5 selects in a large tree thousands of times faster, redraws small
changes several times faster, and builds faster after an edit. The new list does
more work: showing 100,000 rows takes longer, and so does each event in it.
Programs are larger.

### Speed

A headless probe, seven runs, p50 / p95.

| Operation | 0.4.0 | 0.5 |
| --- | ---: | ---: |
| First frame of the probe | 81 µs | 128 µs |
| Process start to first frame reported | 17.7 ms | 17.7 ms |
| 1,000 idle harness pumps | 0.8 / 0.9 µs | 3.2 / 3.2 µs |
| Checkbox click and resulting frame | 1.7 / 1.8 µs | 2.6 / 2.7 µs |
| Select all and replace about 8 KiB of text | 164 / 194 µs | 167 / 201 µs |
| Change list selection, 100,000 items | 2.4 / 3.1 µs | 9.1 / 11.3 µs |
| Change tree selection, 100,000 leaves | 18,043 / 19,653 µs | 3.7 / 4.8 µs |
| Replace a dynamic subtree | 1.8 / 3.3 µs | 1.8 / 3.4 µs |

No idle pump drew a frame in either version.

A list of 100,000 rows. In 0.5 the key of a row is its text or a number:

| Operation | 0.4.0 | 0.5, text as key | 0.5, number as key |
| --- | ---: | ---: | ---: |
| Create and show the list | 0.06 ms | 13.0 ms | 1.7 ms |
| One wheel step | 3.7 µs | 16.8 µs | 14.1 µs |
| One click on a row | 3.7 µs | 15.8 µs | 13.9 µs |
| Change one row and show it | 0.4 ms | 26.2 ms | 0.3 ms |

**Give large lists a number as the key.** After a change of the rows the list reads
all keys again, and copying 100,000 texts takes longer than a frame.

Why the slower ones are slower:

- **Lists:** the 0.5 list is a new widget on the data engine that tables and
  trees share. It selects by key, so it reads all keys when it is made. It also
  keeps a keyboard cursor and draws rows with more states.
- **Idle pumps and clicks:** each one now also looks for a due tooltip, native
  views and a long press.

### Drawing

Milliseconds for a frame at 1920 × 1080, 0.4.1 → 0.5. For Direct2D it is the
processor time of the whole program, because the end of its frame waits for the
screen. Time on the graphics card is not in it.

| Page | Change | GDI | Direct2D | Software |
| --- | --- | ---: | ---: | ---: |
| Tree | all of it | 3.55 → 3.45 | 1.09 → 1.00 | 1.09 → 1.17 |
| Tree | scrolled | 3.54 → 3.55 | 1.09 → 1.02 | 1.07 → 1.22 |
| Tree | pointer over a row | 3.58 → 0.46 | 1.09 → 0.47 | 0.87 → 0.14 |
| Tree | a button | 0.58 → 0.25 | 1.02 → 0.51 | 1.75 → 0.03 |
| Table | all of it | 4.21 → 3.60 | 1.20 → 1.27 | 1.37 → 1.02 |
| Table | scrolled | 4.18 → 3.67 | 1.20 → 1.26 | 1.10 → 1.07 |
| Table | pointer over a row | 4.26 → 0.87 | 1.20 → 0.52 | 1.02 → 0.17 |
| Table | a button | 1.23 → 0.36 | 1.14 → 0.33 | 1.47 → 0.02 |
| Chart | all of it | 200 → 29.1 | 164 → 1.72 | 31.2 → 30.7 |
| Chart | a button over it | 126 → 0.06 | 164 → 0.40 | 0.03 → 0.04 |

At 3840 × 2160 whole frames take GDI about 12 ms and software 3 to 4 ms for the
tree and the table. Scrolling there is up to a third slower than in 0.4.1 with
GDI and software (GDI 11.8 → 13.1 ms for the tree, software 3.1 → 4.0 ms).
Direct2D stays near 1 ms.

### Memory and idle processor time

MiB in Task Manager (private working set) / private bytes, three seconds after
start, five runs.

| Program | Renderer | 0.4.0 | 0.5 |
| --- | --- | ---: | ---: |
| counter | GDI | 2.7 / 3.5 | 2.6 / 3.3 |
| counter | software | 7.6 / 9.0 | 7.7 / 9.0 |
| data_table | GDI | 3.7 / 4.4 | 3.7 / 4.3 |
| data_table | software | 9.5 / 10.3 | 8.7 / 9.5 |

Replacing 80,000 subtrees leaves memory flat in both versions. No sagui program
used measurable processor time while idle.

### Build times

The counter example with all its dependencies, two runs in seconds.

| Profile | Build | 0.4.0 | 0.5 |
| --- | --- | ---: | ---: |
| dev | clean | 24–32 | 22–24 |
| dev | after an edit | 1.3 | 1.3 |
| release | clean | 51 | 47 |
| release | after an edit | 20 | 12 |

### Sizes

Programs are larger. [Binary size](../crates/sagui/docs/binary-size.md) has the sizes of the examples
in both versions, the reasons and what you can do about it.

## Beside other frameworks

The same day and PC, five rounds over all programs. The sources of the first
group are in `benchmarks/competitors`. Memory is what Task Manager shows /
private bytes, in MiB.

**Most of the memory of the others is the graphics card's driver.** It loads
into every program that draws with OpenGL, Vulkan or Direct3D 12, and how much it
takes depends on the card: the [laptop below](#on-a-laptop-with-intel-graphics) gives
other numbers and another order. iced, Slint and Floem can draw without it, so they are
listed both ways. sagui's default on Windows is Direct2D, which uses the card
too; GDI does not.

A window with a virtualized list of 2,000 rows:

| Program | Draws with | Size | Memory |
| --- | --- | ---: | ---: |
| **sagui**, default | Direct2D | 2.33 MiB | 17.8 / 32.5 |
| **sagui**, `gdi,a11y,dialogs` | GDI | 2.26 MiB | 4.9 / 5.6 |
| **sagui**, `sw,a11y,dialogs` | processor | 3.36 MiB | 10.6 / 11.3 |
| **sagui**, `wgpu,a11y,dialogs` | wgpu | 8.00 MiB | 79.6 / 148.7 |
| Slint 1.19 | OpenGL | 15.87 MiB | 79.6 / 215.5 |
| Slint 1.19, software | processor | 15.87 MiB | 5.1 / 5.9 |
| iced 0.14 | wgpu | 10.68 MiB | 134.9 / 315.7 |
| iced 0.14, tiny-skia | processor | 10.68 MiB | 7.9 / 9.4 |
| egui (eframe 0.38) | wgpu | 14.88 MiB | 141.6 / 523.6 |
| Floem 0.2 | wgpu | 14.67 MiB | 267.2 / 459.6 |
| Floem 0.2, tiny-skia | processor | 14.67 MiB | 36.6 / 143.9 |

A counter with a few buttons:

| Program | Draws with | Size | Memory |
| --- | --- | ---: | ---: |
| **sagui**, default | Direct2D | 1.55 MiB | 17.3 / 31.2 |
| **sagui**, `gdi` | GDI | 1.01 MiB | 2.6 / 3.3 |
| **sagui**, `sw` | processor | 2.24 MiB | 7.7 / 9.0 |
| **sagui**, `wgpu` | wgpu | 6.77 MiB | 69.4 / 137.0 |
| GPUI 0.3 | Direct3D 11 | 12.47 MiB | 17.8 / 37.7 |
| Slint 1.19 | OpenGL | 12.10 MiB | 77.2 / 209.9 |
| Slint 1.19, software | processor | 12.10 MiB | 3.3 / 4.1 |
| iced 0.14 | wgpu | 10.73 MiB | 132.1 / 312.9 |
| iced 0.14, tiny-skia | processor | 10.73 MiB | 3.6 / 4.8 |
| Vizia 0.4 | OpenGL | 20.63 MiB | 131.2 / 288.5 |
| egui (eframe 0.37) | wgpu | 14.43 MiB | 136.7 / 518.6 |
| Floem 0.2 | wgpu | 12.38 MiB | 264.3 / 451.6 |
| Floem 0.2, tiny-skia | processor | 12.38 MiB | 31.4 / 138.8 |

What to know when reading them:

- The programs show the same content but not the same features. Styling, input
  methods and accessibility differ.
- Size counts everything a program was built with. The rows without the graphics
  card are the same files as those with it, told to draw differently, so a build
  made for that alone would be smaller.
- **Idle processor time** was 0% for all but three. GPUI used 0.7% of a core.
  egui and Floem kept a whole core busy, which comes from this PC's graphics
  driver and not from them: the busy thread belongs to `amdvlk64.dll`, and Floem
  used nothing when told to draw with Direct3D 12. On the [laptop with Intel
  graphics](#on-a-laptop-with-intel-graphics) neither does it.
- **Start** is not compared. A window was on the screen after 21 to 32 ms in every
  program but GPUI (114 ms), but that does not say when something is drawn in it.

## On a laptop with Intel graphics

The same program files on a Core 7 250U with Intel Graphics (driver
32.0.101.7084), 32 GB, plugged in, with the "Balanced" power plan of Windows 11.
The processor load was 3% before and 0% after. Three rounds for the windows and
the drawing, seven for the probe.

Memory as above, Task Manager / private bytes in MiB:

| Program | Draws with | List of 2,000 rows | Counter |
| --- | --- | ---: | ---: |
| **sagui**, GDI | GDI | 5.7 / 6.4 | 2.8 / 3.4 |
| **sagui**, software | processor | 12.4 / 13.1 | 8.0 / 9.2 |
| **sagui**, default | Direct2D | 27.6 / 43.0 | 24.5 / 39.7 |
| **sagui**, wgpu | wgpu | 102.1 / 129.0 | 93.6 / 119.7 |
| Slint | OpenGL | 28.5 / 44.9 | 25.1 / 41.3 |
| Slint, software | processor | 5.9 / 6.7 | 3.5 / 4.2 |
| Vizia | OpenGL | | 30.1 / 46.4 |
| GPUI | Direct3D 11 | | 32.0 / 59.6 |
| iced | wgpu | 75.0 / 102.8 | 72.0 / 99.8 |
| iced, tiny-skia | processor | 9.2 / 10.8 | 4.0 / 5.1 |
| Floem | wgpu | 215.1 / 243.9 | 209.4 / 237.9 |
| Floem, tiny-skia | processor | 51.2 / 71.1 | 47.1 / 66.1 |
| egui | wgpu | 250.7 / 282.5 | 250.0 / 281.8 |

What differs from the PC with the Radeon:

- Slint with OpenGL takes about as much memory as sagui's default, not four times
  as much, and Vizia only a little more.
- sagui's own wgpu renderer takes more than iced.
- egui uses no processor time while idle, and Floem at most 0.8% of a core. GPUI uses
  2.2%. No sagui program used any.

Milliseconds for a frame at 1920 × 1080, 0.4.1 → 0.5:

| Page | Change | GDI | Direct2D | Software |
| --- | --- | ---: | ---: | ---: |
| Tree | all of it | 3.05 → 3.15 | 1.31 → 1.25 | 1.84 → 1.87 |
| Tree | scrolled | 3.20 → 3.35 | 1.29 → 1.19 | 1.59 → 2.01 |
| Tree | pointer over a row | 3.32 → 0.42 | 1.30 → 0.79 | 1.74 → 0.22 |
| Table | all of it | 3.57 → 4.02 | 1.45 → 1.55 | 2.50 → 2.82 |
| Table | scrolled | 3.53 → 3.80 | 1.43 → 1.49 | 1.84 → 2.83 |
| Table | pointer over a row | 4.03 → 1.45 | 1.41 → 1.29 | 1.65 → 0.48 |
| Chart | all of it | 221 → 26.3 | 198 → 1.77 | 30.3 → 29.8 |
| Chart | a button over it | 158 → 0.13 | 203 → 0.66 | 0.06 → 0.06 |

The rounds differ more here than on the desktop PC, by up to two or three times for
the smallest changes. Scrolling with the software renderer and at 3840 × 2160 with
GDI (8.0 → 10.2 ms for the tree) is slower than in 0.4.1 here too.

The speed of the widgets is close to that of the desktop PC: selecting in a tree
of 100,000 leaves went from 18.4 ms to 3.6 µs, and showing a list of 100,000 rows
from 0.07 ms to 1.7 ms with a number as the key and 12.2 ms with a text.

## Reproduce on Windows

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
these files. The drawing table comes from `cargo run --release` in
`benchmarks/render`. The list, memory, framework and build-time figures come from
separate one-off scripts.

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
