# Benchmarks

Measured on 25 December 2026 on a Windows 11 laptop with integrated graphics and
32 GB of memory, plugged in, with the "Balanced" power plan. The processor load
was 3% before and 0% after. Everything is built with Rust 1.98.0 in release mode,
with fat LTO, one codegen unit and stripped binaries. Numbers are medians. They
are measurements of one machine, not promises.

The sizes of sagui are those of 0.6. The times and the memory are of 0.5, and hold for
0.6 but for a few: both were measured one after the other on a desktop PC on 27 December
2026. Drawing took the same time and memory differed by less than 1.5 MiB. With text as
the key, a change of one row took half the time (13 ms, not 27), and showing the list a
quarter more (17 ms, not 14). Replacing 8 KiB of text took a quarter more.

## Speed

A program without a window, seven runs, p50 / p95. The times are the work of
sagui, not the time until a screen shows it.

| Operation | Time |
| --- | ---: |
| Process start to first frame reported | 18.5 ms |
| First frame | 128 µs |
| Checkbox click and resulting frame | 2.2 / 2.4 µs |
| Select all and replace about 8 KiB of text | 203 / 301 µs |
| Change list selection, 100,000 items | 8.2 / 8.9 µs |
| Change tree selection, 100,000 leaves | 3.6 / 5.0 µs |
| Replace a dynamic subtree | 1.7 / 2.0 µs |

While nothing happens, no frame is drawn.

A list of 100,000 rows. The key of a row is a number or its text:

| Operation | Number as key | Text as key |
| --- | ---: | ---: |
| Create and show the list | 1.7 ms | 12.2 ms |
| One wheel step | 15.1 µs | 15.2 µs |
| One click on a row | 15.4 µs | 16.6 µs |
| Change one row and show it | 0.3 ms | 22.0 ms |

**Give large lists a number as the key.** After a change of the rows the list reads
all keys again, and copying 100,000 texts takes longer than a frame.

## Drawing

Milliseconds for a frame, three runs. For Direct2D it is the processor time of the
whole program, because the end of its frame waits for the screen. Time on the
graphics card is not in it.

At 1920 × 1080:

| Page | Change | GDI | Direct2D | Software |
| --- | --- | ---: | ---: | ---: |
| Tree | all of it | 3.15 | 1.25 | 1.87 |
| Tree | scrolled | 3.35 | 1.19 | 2.01 |
| Tree | pointer over a row | 0.42 | 0.79 | 0.22 |
| Tree | a button | 0.30 | 0.73 | 0.05 |
| Table | all of it | 4.02 | 1.55 | 2.82 |
| Table | scrolled | 3.80 | 1.49 | 2.83 |
| Table | pointer over a row | 1.45 | 1.29 | 0.48 |
| Table | a button | 0.69 | 1.14 | 0.06 |
| Chart | all of it | 26.3 | 1.77 | 29.8 |
| Chart | a button over it | 0.13 | 0.66 | 0.06 |

At 3840 × 2160:

| Page | Change | GDI | Direct2D | Software |
| --- | --- | ---: | ---: | ---: |
| Tree | all of it | 8.13 | 1.20 | 5.85 |
| Tree | scrolled | 10.2 | 1.24 | 7.30 |
| Tree | pointer over a row | 0.83 | 0.85 | 0.96 |
| Table | all of it | 7.94 | 1.15 | 6.37 |
| Table | scrolled | 10.0 | 1.12 | 7.82 |
| Table | pointer over a row | 1.48 | 0.86 | 1.21 |
| Chart | all of it | 88.4 | 3.67 | 109 |
| Chart | a button over it | 0.14 | 0.67 | 0.06 |

The smallest changes differ between runs by up to two or three times.

## Beside other frameworks

Three rounds over all programs. The sources of the first group are in
[`benchmarks/competitors`](../benchmarks/competitors). Memory is what Task Manager
shows / private bytes, in MiB, three seconds after start.

**Most of the memory of the programs that use the graphics card is its driver**,
so it depends on the PC. iced, Slint and Floem can also draw without the card, so
they are listed both ways. sagui's default on Windows is Direct2D, which uses the
card too; GDI does not.

A window with a virtualized list of 2,000 rows:

| Program | Draws with | Size | Memory |
| --- | --- | ---: | ---: |
| **sagui**, default | Direct2D | 1.44 MiB | 27.6 / 43.0 |
| **sagui**, `gdi,a11y,dialogs` | GDI | 1.38 MiB | 5.7 / 6.4 |
| **sagui**, `sw,a11y,dialogs` | processor | 2.60 MiB | 12.4 / 13.1 |
| **sagui**, `wgpu,a11y,dialogs` | wgpu | 7.26 MiB | 102.1 / 129.0 |
| Slint 1.19 | OpenGL | 15.87 MiB | 28.5 / 44.9 |
| Slint 1.19, software | processor | 15.87 MiB | 5.9 / 6.7 |
| iced 0.14 | wgpu | 10.68 MiB | 75.0 / 102.8 |
| iced 0.14, tiny-skia | processor | 10.68 MiB | 9.2 / 10.8 |
| egui (eframe 0.38) | wgpu | 14.88 MiB | 250.7 / 282.5 |
| Floem 0.2 | wgpu | 14.67 MiB | 215.1 / 243.9 |
| Floem 0.2, tiny-skia | processor | 14.67 MiB | 51.2 / 71.1 |

A counter with a few buttons:

| Program | Draws with | Size | Memory |
| --- | --- | ---: | ---: |
| **sagui**, default | Direct2D | 0.81 MiB | 24.5 / 39.7 |
| **sagui**, `gdi` | GDI | 0.65 MiB | 2.8 / 3.4 |
| **sagui**, `sw` | processor | 2.00 MiB | 8.0 / 9.2 |
| **sagui**, `wgpu` | wgpu | 6.56 MiB | 93.6 / 119.7 |
| GPUI 0.3 | Direct3D 11 | 12.47 MiB | 32.0 / 59.6 |
| Slint 1.19 | OpenGL | 12.10 MiB | 25.1 / 41.3 |
| Slint 1.19, software | processor | 12.10 MiB | 3.5 / 4.2 |
| iced 0.14 | wgpu | 10.73 MiB | 72.0 / 99.8 |
| iced 0.14, tiny-skia | processor | 10.73 MiB | 4.0 / 5.1 |
| Vizia 0.4 | OpenGL | 20.63 MiB | 30.1 / 46.4 |
| egui (eframe 0.37) | wgpu | 14.43 MiB | 250.0 / 281.8 |
| Floem 0.2 | wgpu | 12.38 MiB | 209.4 / 237.9 |
| Floem 0.2, tiny-skia | processor | 12.38 MiB | 47.1 / 66.1 |

What to know when reading them:

- The programs show the same content but not the same features. Styling, input
  methods and accessibility differ.
- Size counts everything a program was built with. The rows without the graphics
  card are the same files as those with it, told to draw differently, so a build
  made for that alone would be smaller.
- **Idle processor time** was 0% for all but two: GPUI used 2.2% of a core, and
  Floem 0.8% with the list.
- **Start** is not compared. An earlier version of this page said when the first window
  was there, which for programs with `winit` was a helper that nobody sees. The window
  of the counter, with something drawn in it, appears after 24 ms with GDI, 97 ms with
  Direct2D and 319 ms with wgpu on that desktop PC, most of it the driver's work.

## Sizes

[Binary size](../crates/sagui/docs/binary-size.md) has the sizes of the examples,
what makes a program grow and what you can do about it.

## Repeat them

```powershell
# The drawing tables
cargo run --release --manifest-path benchmarks/render/Cargo.toml

# The window with a list, with another renderer
cargo run --release -p sagui --no-default-features --features winit,gdi --example bench_app

# The counter
cargo build --release -p sagui --no-default-features --features winit,gdi --example counter
```

Use an idle PC. The speed, memory and framework figures come from separate one-off
scripts.
