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
| stock | 1.11 MiB | 2.36 MiB |
| `lto = "fat"`, `codegen-units = 1` | 0.98 MiB | 2.19 MiB |
| `strip = true` | 1.11 MiB | 2.36 MiB |
| `panic = "abort"` | 0.76 MiB | 1.50 MiB |
| all of them | 0.68 MiB | 1.46 MiB |

```toml
[profile.release]
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"
```

**`lto` and `codegen-units = 1`** remove 7 to 12%. The cost is build time: the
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

## What makes an application grow

The example above is a starting cost. After it, each **kind** of widget you use
for the first time adds its code once. Then each further page adds:

| A further page with | stock | `panic = "abort"` |
|---|---:|---:|
| text, a check box and two buttons | 10 KiB | 4 KiB |
| a form of five fields with its own struct | 23 KiB | 10 KiB |
| a table of an item type used before | 11 KiB | 5 KiB |
| a table of a new item type | 84 KiB | 36 KiB |
| a list of a new item type | 50 KiB | 28 KiB |
| a tree of a new item type | 40 KiB | 21 KiB |
| a select of a new item type | 72 KiB | 37 KiB |

Growth is linear in the number of pages. Measure it for your toolchain with
`python benchmarks/growth.py --profiles stock abort`.

The data widgets are generic over your item and key types, and the compiler
makes a copy of part of them for every new pair. What you can do, if size
matters to you:

- Give several tables or lists the same item type. A common small row struct
  (an id and the texts to show) costs one copy instead of one for each type.
- Write page and helper functions for concrete types. A generic function of your
  own that builds widgets is copied for every type it is used with.
