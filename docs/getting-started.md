# Getting started with sagui

This tutorial builds a small but real application — a counter with a
resettable history list — introducing the five concepts every sagui app uses:
signals, views, tracked closures, events, and layout. It takes about ten
minutes.

## 1. Create the project

```powershell
cargo new hello-sagui
cd hello-sagui
cargo add sagui
```

Default features select software rendering on all desktop platforms. When multiple
backends are enabled, automatic selection tries Direct2D, GDI, wgpu, then software,
skipping unavailable backends. Use `run_with_backend` to request one explicitly. For the smallest possible binary
see [the feature table in the README](../README.md#feature-flags).

## 2. Hello, world

Replace `src/main.rs`:

```rust
use sagui::prelude::*;

fn main() {
    App::new()
        .title("Hello, sagui!")
        .size(360.0, 160.0)
        .run(|| {
            vstack((
                label("Hello, sagui!").font_size(22.0),
                button("Click me").on_click(|_| println!("clicked")),
            ))
            .spacing(12.0)
            .padding(20.0)
        });
}
```

`cargo run` shows a window. Two things already matter:

- **The view builder runs once.** `run` takes a closure that is called a
  single time to build the retained widget tree. It is *not* a per-frame
  render function — there is no rebuilding, no diffing, no virtual DOM.
- **Views compose as plain Rust.** `vstack`, `label`, and `button` are
  functions returning `impl View`. Nesting them is the entire layout system.

## 3. Signals: state that updates the UI

A static app is boring. Add state with `RwSignal<T>` — a `Copy`, thread-local,
arena-backed reactive cell:

```rust
.run(|| {
    let count = RwSignal::new(0);

    vstack((
        label(move || format!("Count: {}", count.get())),
        button("Increment").on_click(move |_| count.update(|c| *c += 1)),
    ))
    .spacing(12.0)
    .padding(20.0)
});
```

Two different reactive techniques are at play:

- `label(move || ...)` — a **tracked closure**. While the label evaluates the
  closure, every `.get()` is recorded. When any of those signals change, the
  label re-evaluates and only its own text updates. Reads inside branching
  code are re-tracked every evaluation, so `if`/ `match` logic just works.
- `button(...).on_click(...)` — an **event**. Events are where mutations
  belong. `count.update` writes the signal, which schedules invalidation of
  exactly the nodes that read it.

Because signals are `Copy`, you can move them into as many closures as you
need without clones or `Rc`.

## 4. Derived state: memos and effects

Two more primitives cover most remaining needs:

```rust
let doubled = Memo::new(move || count.get() * 2);
label(move || format!("Doubled: {}", doubled.get()));

Effect::new(move || {
    // Runs once immediately, then again whenever `count` changes.
    println!("count is now {}", count.get());
});
```

- **`Memo`** caches a derived value and only re-notifies when the result
  actually changes. Use it for expensive projections shared by several
  consumers.
- **`Effect`** is the escape hatch for side effects: logging, persistence,
  synchronizing one signal into another. If you find yourself writing an
  effect, ask whether a memo or a tracked closure would do — effects are the
  least declarative primitive.

## 5. Collections: keyed rows

Real apps display lists. `for_each_keyed` renders a signal of items and
preserves row identity across edits — focus, animations, and control state
survive insertions, removals, and reordering:

```rust
let history = RwSignal::new(vec!["first entry".to_owned()]);

vstack((
    button("Record").on_click(move |_| {
        history.update(|h| h.push(format!("entry {}", h.len() + 1)));
    }),
    for_each_keyed(
        history,
        |row: &String| row.clone(),        // unique, stable key per row
        |index, item| label(move || format!("{}: {}", index.get(), item.get())),
    ),
));
```

Keys must be unique — duplicates panic immediately, because they would make
reconciliation ambiguous. Removing a key unmounts just that row; changing an
item updates its per-row signals in place. For simple cases where row identity
does not matter, positional `for_each(items, |index, item| ...)` rebuilds rows
on every collection update instead.

(The complete versions of these snippets are runnable: see
`examples/hello_world.rs`, `examples/form.rs`, and `examples/data_table.rs`.)

## 6. Layout: the five rules

Sagui follows the same explicit contract as MewUI — read
[layout-contract.md](layout-contract.md) once, because it prevents the most
common newcomer surprises. The short version:

1. **Stacks are rigid.** They don't shrink, wrap, or scroll. Use `wrap_panel`
   for adaptive toolbars and `scroll_viewer` for document content.
2. **Scrolling is explicit.** A `vstack` that outgrows the window clips at the
   window edge — nothing scrolls unless you say so:
   `scroll_viewer(vstack(...))`.
3. **Clipping is opt-in** via `.clip_to_bounds(true)`. Unclipped overflow is
   visible *and clickable* — painting and hit-testing always agree.
4. **Text doesn't shrink itself.** Labels/buttons respect their constraints
   and clip; opt into `…` with `.trimming(TextTrimming::CharacterEllipsis)`.
5. **Splitters need absolute minimums**, not just ratios:
   `.min_first(160.0).min_second(160.0)`.

Run `cargo run --example layout_overflow` in the sagui repository for a guided
interactive tour of all six rules, with the DevTools overflow counter visible.

## 7. DevTools

The `devtools` feature (on by default) gives you a live performance overlay:

```rust
dev_tools_overlay(show_overlay_signal, your_app_content)
```

It reports frame timings, node counts, primitive statistics, and — unique to
sagui — an **overflow counter** that lights up when content escapes a
non-clipping container. When the counter is non-zero, your layout has a bug
the framework intentionally did not hide. The overlay is hit-test-invisible
(it never intercepts clicks) and compiles away entirely in minimal builds.

## 8. Test it headlessly

Everything above runs in milliseconds without a window — see
[headless-testing.md](headless-testing.md). This is a core part of the sagui
workflow, not an afterthought: write the test first when fixing a UI bug.

## Where next

- [reactivity.md](reactivity.md) — the binding API matrix and invalidation contracts
- [layout-contract.md](layout-contract.md) — overflow, clipping, and sizing rules
- [wasm.md](wasm.md) — running sagui in the browser
- `examples/` — annotated, runnable references for forms, tables, theming,
  localization, and more
