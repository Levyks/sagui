# Binary size

What a sagui application weighs, what makes it grow, and what you can do about
it. Nothing here is required: sagui works with Cargo's default release profile.

All numbers are for Windows x64 (MSVC), Rust 1.98.0, with
`default-features = false, features = ["winit", "gdi", "locale-en"]`.
MiB and KiB are powers of 1024. They are measurements of one machine and
toolchain, not guarantees.

## Release settings

Sizes of two examples. "Stock" is `cargo build --release` in a project with no
profile settings.

| Settings | counter | form |
|---|---:|---:|
| stock | 0.78 MiB | 1.81 MiB |
| `lto = "fat"`, `codegen-units = 1` | 0.72 MiB | 1.70 MiB |
| `strip = true` | 0.78 MiB | 1.81 MiB |
| `panic = "abort"` | 0.55 MiB | 1.21 MiB |
| all of them | 0.52 MiB | 1.19 MiB |

```toml
[profile.release]
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"
```

**`lto` and `codegen-units = 1`** remove 6 to 7%. The cost is build time: the
release build no longer uses several cores for the last step, and relinking
after a small change takes much longer.

**`strip`** does nothing on Windows with MSVC, where symbols are in a separate
`.pdb` file anyway. On Linux and macOS it removes the symbol table from the
program; a stripped program gives less readable crash reports.

**`panic = "abort"`** is the largest saving, about a third, because the code that
cleans up while a panic unwinds is most of what generic code adds. It changes
how your application fails:

- A panic on any thread ends the whole process at once. With the default, a
  panic on a background thread ends only that thread.
- Nothing is cleaned up: destructors do not run, so work saved in `Drop` is
  lost and buffered writes are not flushed.
- `std::panic::catch_unwind` catches nothing, in your code and in your
  dependencies. A library that relies on it to isolate failures no longer does.
- The panic hook still runs, so a hook that writes a log still works.
- `cargo test` is not affected.

sagui itself uses `catch_unwind` in its reactive runtime and in the tree update,
only to put its own state back and then raise the same panic again. No sagui
feature depends on continuing after a panic.

## The allocator

Two lines in `main.rs` make a program about a tenth smaller, on Windows and in the
browser, and change nothing about how it fails:

```rust
#[global_allocator]
static ALLOCATOR: sagui::Allocator = sagui::Allocator::system();
```

| `lto = "fat"`, `codegen-units = 1` | without | with |
|---|---:|---:|
| counter | COUNTER0 | COUNTER1 |
| form | FORM0 | FORM1 |
| gallery | GALLERY0 | GALLERY1 |

Memory comes from the system as before. Rust puts the system's calls, and what happens
when no memory is left, at every place that makes or drops a string, a list or a box.
`sagui::Allocator` has them once, and tells the compiler that a request never fails, so
that it leaves out the rest. It needs `lto = "fat"`: without it the standard library is
already compiled.

A program that runs out of memory ends with the same message as before. Only
`Vec::try_reserve` and the like differ: they end the program too, instead of returning an
error. An application has one allocator, so sagui leaves the choice to you. If yours has
another already, wrap that:

```rust
#[global_allocator]
static ALLOCATOR: sagui::Allocator<MiMalloc> = sagui::Allocator::over(MiMalloc);
```

## What makes an application grow

The example above is a starting cost. After it, each **kind** of widget you use
for the first time adds its code once. Then each further page adds:

| A further page with | stock | `panic = "abort"` |
|---|---:|---:|
| text, a check box and two buttons | 5 KiB | 3 KiB |
| a form of five fields with its own struct | 17 KiB | 10 KiB |
| a table of an item type used before | 6 KiB | 3 KiB |
| a table of a new item type | 30 KiB | 12 KiB |
| a list of a new item type | 11 KiB | 6 KiB |
| a tree of a new item type | 24 KiB | 16 KiB |
| a select of a new item type | 16 KiB | 8 KiB |

Growth is linear in the number of pages. Measure it for your toolchain with
`python benchmarks/growth.py --profiles stock abort`.

The data widgets are generic over your item and key types, and the compiler
makes a copy of the part that reads items for every new item type; the part
that needs only keys is compiled once for each key type. What you can do, if size
matters to you:

- Give several tables or lists the same item type. A common small row struct
  (an id and the texts to show) costs one copy instead of one for each type.
- Write page and helper functions for concrete types. A generic function of your
  own that builds widgets is copied for every type it is used with.

## The examples

Sizes in bytes. "fat LTO" is the profile of this repository (`lto = "fat"`,
`codegen-units = 1`, `strip`); "abort" is stock release with `panic = "abort"`.
`scripts/check-size.ps1` fails when an example is over its limit in
`benchmarks/size-limits.json`, which leaves one percent over the fat LTO sizes below.

| Example | fat LTO | stock | abort |
|---|---:|---:|---:|
| counter | 730,112 | 798,720 | 554,496 |
| permissions | 1,567,744 | 1,672,192 | 1,159,168 |
| form | 1,771,520 | 1,875,968 | 1,271,296 |
| data_table | 1,604,096 | 1,714,688 | 1,200,640 |
