# Checkable trees

Run `cargo run -p sagui --example permissions` for a complete application. The example uses [the public builder](../crates/sagui/examples/permissions.rs) with a custom interactive row area. The tree provides the disclosure and checkbox hit regions.

```rust
use sagui::prelude::*;

struct Folder {
    id: u64,
    name: String,
    children: Vec<Folder>,
}

fn folders(model: Signal<Vec<Folder>>, checks: Signal<CheckSet<u64>>) -> impl View {
    tree(model, |item| item.id)
        .children(|item| &item.children)
        .label(|item| &item.name)
        .checked(checks)
        .check_behavior(CheckBehavior::Cascade)
        .height(260)
}
```

Keys must be unique throughout the tree and stable across reorders. A model can be non-cloneable. Provide `.selected(signal(None))` and `.expanded(signal(HashSet::new()))` for controlled selection and expansion. Otherwise the tree owns these. Omit checks for a plain tree or call `.checkboxes()` for local checks.

## Checking and loading

- Cascade applies a toggle to eligible descendants, including collapsed rows. Mixed becomes checked. Parent state summarizes participating descendants. Disabled branches are excluded. A row excluded by `.checkable_if` can still group checkable children.
- Independent mode stores each check separately. Custom mode delegates toggles to `.on_check`. Write the application decision back to the supplied check signal.
- `checks.with(|c| c.state(&id))` reads the current state. `checked()` enumerates checked keys, including parents, after reconciliation. The application decides how to persist groups and future permissions.
- `.lazy(predicate, |key, load| …)` runs for expanded, unloaded branches. Complete on the UI thread with `load.complete(children)` or `load.fail()`. Collapse and reopen to retry. Completions are rejected after invalidation. A pending branch inherits the latest cascade intent. Loading and mixed are independent states.
- A disclosure click changes expansion. A checkbox click changes checks. A label click changes selection. Use arrows and Home/End to move focus, Space to check and Enter to select. Custom content receives a typed row context. Controls inside a row consume their own gestures.

## Tests and cost

Use `ui.tree_item("Zeus NG").tree_item("Read").check()` to disambiguate repeated names. Only realized rows have hit regions. Expand and scroll a parent to expose its items.

```powershell
cargo test -p sagui --features headless --test checkable_tree -- --include-ignored --nocapture
cargo test --manifest-path tests/consumer/Cargo.toml --no-default-features --features pixels
```

One Windows x64 debug run with 100,000 items and eight visible rows took 168 ms to mount, 30 ms for 1,000 selection updates, 2.5 ms for 100 wheel events, 100 ms to check the root and 0.11 ms to collapse it. Peak process working set was about 25 MiB. These are measurements of this fixture, not release targets. Selection and scrolling reuse the index. A source revision rebuilds it. Cascading through a whole subtree still requires processing the check state.

The test-only font is Inter Regular from the cosmic-text 0.15.0 fixture, distributed with [its SIL Open Font License](../tests/consumer/fonts/Inter-LICENSE). Use `SoftwareRenderer::pinned` to keep all styles on that face. Set `SAGUI_UPDATE_SNAPSHOTS=1` only for a deliberate baseline update and inspect the results before committing.
