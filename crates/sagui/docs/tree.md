# Checkable trees

Run `cargo run -p sagui --example permissions` for a complete application, with search, icons and counts ([source](../examples/permissions.rs)).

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

Keys should be unique throughout the tree and must be stable across reorders. Items with the same key are all shown, and selection, checks and expansion count for each of them. A model can be non-cloneable. Provide `.selected(signal(None))` and `.expanded(signal(HashSet::new()))` for controlled selection and expansion. Otherwise the tree owns these. Omit checks for a plain tree or call `.checkboxes()` for local checks.

## Checking

- Cascade applies a toggle to eligible descendants, including collapsed and filtered out rows. Mixed becomes checked. A parent's mark summarizes all of its participating descendants. Disabled branches are excluded. A row excluded by `.checkable_if` can still group checkable children.
- Independent mode stores each check separately. Custom mode delegates toggles to `.on_check`. Write the decision to the check signal, or keep it in your own model and supply the marks, mixed included, with `.check_state(|key| ..)`.
- `checks.with(|c| c.state(&id))` reads the current state. `checked()` enumerates checked keys, including parents, after reconciliation.
- Checks of keys that leave a local source are dropped. `.keep_missing_checks()` keeps them for when the item returns. A remote source never drops them.

## Filtering

`.filter_text(query)` shows the labels that have every word of the text, in any order, ignoring case and accents, with their ancestors. `.filter(|item| ..)` does the same with your own rule, and tracks the signals it reads. While a filter hides something, branches above a match are open. `expanded` is not written, so clearing the filter brings back exactly what was open. A matching branch with no match below it starts closed, and opening it shows all of its children.

A parent's check box still stands for all of its descendants, hidden ones included. `.check_visible_only()` changes only the leaves on screen. A matching group with nothing matching below it stands for all of them.

Items of a lazy branch that is not loaded are not searched. Opening a matching lazy branch loads it.

## Rows

- A click on the chevron opens or closes, a click on the box checks, a click on the label selects. `.toggle_on_label_click()` also checks from the label.
- `.on_activate(|key| ..)` runs for Enter and a double click on the label. `.activate_on_click()` makes it a single click.
- `.expand_on_click()` makes a click on a branch's name, or Enter on it, open or close the branch, with or without a filter. Do not open branches by writing `expanded` from `on_activate`: it has no effect while a filter is on.
- `.selected_many(set)` allows several rows. Ctrl or Cmd adds or removes, Shift takes a range, by pointer or arrow keys.
- `.icon(..)` adds an icon. `.trailing(|row| ..)` adds a view at the end of a row, such as a count: `row.checked_count` and `row.leaf_count` are the checked and all checkable leaves below.
- `.group_roots()` sets top rows in semibold with a line between groups. `.lines(false)` hides the tree lines.
- `.row(|row| ..)` replaces the label. Controls inside a row consume their own gestures.

Keyboard: arrows, Page Up and Down, Home and End move the focus and select nothing. Selecting is Space or Enter.

| Key | One row | `.selected_many` |
| --- | --- | --- |
| Arrows, Page Up and Down, Home, End | move | move |
| Shift with those | move | take a range |
| Left, Right | close and open, or go to the parent and first child | the same |
| Space | ticks the box | ticks the box, or without boxes adds or removes the row |
| Enter | selects and activates | activates, keeping a selection that holds the row, else selects it |
| Ctrl or Cmd with A | | selects every row on screen |

## Without rows

A tree with no rows says "No items", or shows loading or the failure with Retry. `.empty(|| view)`, `.loading(|| view)` and `.failed(|message, retry| view)` replace these, as on `table` and `list`. A branch that loads, fails or is empty keeps its own row.

## Motion

A branch the user opens or closes slides, and its arrow turns. Rows, input and
assistive technology are in their final places at once, and only drawing lags,
so the cost does not grow with the size of the branch. Anything else jumps: a
change from the application, a filter, new data, or a key repeating faster than
the rows move. Reduced motion in the system turns it off.

Rows on their way out are drawn as they were, custom rows and trailing views
included, but no longer take clicks or focus and are not read. Their views are
kept for the slide, so opening the branch again before it ends does not build
them again. Focus that was in one of them, or in any view of a branch that
closes, moves to the branch row.

## Loading

`.lazy(has_children, |key, load| ..)` runs for open, unloaded branches. Complete on the UI thread with `load.complete(children)` or `load.fail()`. `.load_children(has_children, |key, reply| ..)` passes a `Reply` instead, which can move to a worker thread:

```rust
tree(folders, |folder| folder.id)
    .children(|folder| &folder.children)
    .label(|folder| &folder.name)
    .load_children(
        |folder| folder.has_children,
        |&id, reply| {
            std::thread::spawn(move || match fetch(id) {
                Ok(children) => reply.page(children, false),
                Err(error) => reply.fail(error.to_string()),
            });
        },
    )
```

Where the answer comes as a future, `.await_children(has_children, |&id| fetch(id))` takes one that gives `Result<Vec<_>, _>`, polled as that of [`load`](async-work.md) is, also in a browser. Futures under way stop when the tree goes away.

What is selected or checked among children that `load_children` or `await_children` got stays so while the items are written again without them, but `CheckSet::set` does not reach those rows until their branch loads again.

While it waits, the branch shows a loading row. A failure shows the message with Retry, which the pointer, the Right key or closing and opening the branch trigger. A branch that loads nothing shows "No items". Completions are rejected after the request is invalidated. A pending branch inherits the latest cascade intent.

The top rows can come from `remote(..)`: `tree(remote(load).page_size(100), |folder| folder.id)`. It shows the same rows, asks for the next page when the end comes into view and receives the `.filter_text` value as `Query::text`. `.filter(..)` still applies to what was loaded.

## Scrolling

`.scroll_handle(handle)` reads and moves the position, and `handle.scroll_to_key(id)` goes to a row once it is shown. A new filter text goes to the top. When the source changes the position is kept. Use `.on_source_change(ScrollBehavior::Top)` for results that replace each other.

A change of what your own `.filter(..)` accepts keeps the position, since the tree cannot tell a new search from any other signal the rule reads. To start a new search at the top, ask for it:

```rust,ignore
let scroll = scroll_handle();
Effect::new(move || {
    query.with(|_| ());
    scroll.scroll_to_top();
});
tree(items, |item| item.id)
    .filter(move |item| sagui::search::matches_words(&item.name, &query.get()))
    .scroll_handle(scroll)
```

## Tests and cost

Use `ui.tree_item("Zeus NG").tree_item("Read").check()` to disambiguate repeated names. Only realized rows have hit regions. Expand and scroll a parent to expose its items.

```powershell
cargo test -p sagui --features headless --test checkable_tree -- --include-ignored --nocapture
cargo test --manifest-path tests/consumer/Cargo.toml --no-default-features --features pixels
```

One Windows x64 debug run with 100,000 items and eight visible rows took 168 ms to mount, 30 ms for 1,000 selection updates, 2.5 ms for 100 wheel events, 100 ms to check the root and 0.11 ms to collapse it. Peak process working set was about 25 MiB. These are measurements of this fixture, not release targets. Selection and scrolling reuse the index. A source revision rebuilds it. Cascading through a whole subtree still requires processing the check state.

The test-only font is Inter Regular from the cosmic-text 0.15.0 fixture, distributed with [its SIL Open Font License](https://github.com/Levyks/sagui/blob/main/tests/consumer/fonts/Inter-LICENSE). Use `SoftwareRenderer::pinned` to keep all styles on that face. Set `SAGUI_UPDATE_SNAPSHOTS=1` only for a deliberate baseline update and inspect the results before committing.
