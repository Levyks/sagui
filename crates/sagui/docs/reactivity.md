# Signals, bindings and lifetimes

A view builder runs once per mount. Reactive reads connect its properties to state. Use a tracked closure for formatting, a memo for shared derived work and an event handler for user changes.

```rust
use sagui::prelude::*;

fn basket() -> impl View {
    let quantity = signal(1.0);
    let subtotal = Memo::new(move || quantity.get() * 4.50);
    col![
        number_input(quantity).label("Quantity").range(1, 50),
        text(move || format!("Subtotal ${:.2}", subtotal.get())),
        button("Reset")
            .enabled(move || quantity.get() != 1.0)
            .on_click(move || quantity.set(1.0)),
    ]
    .gap(8)
}
```

## Pick a source

| Source | Semantics | Example |
| --- | --- | --- |
| Literal or owned value | Static property | `button("Save")` |
| `Signal<T>` or `RwSignal<T>` | Copyable local read/write handle | `signal(String::new())` |
| `ReadSignal<T>` | Read-only projection | `quantity.read_only()` |
| `Memo<T>` | Cached derived result with equality-based notification | `memo(move \|\| quantity.get() > 0.0)`, short for `Memo::new` |
| Tracked closure | Dependencies follow the branch taken | `text(move \|\| value.get().to_string())` |
| `SignalSlice<S, T>` | Shared and mutable access to a nested field | `field!(account.email)` |
| `Binding<T>` | Tracked reader and writer for editable controls | `Binding::new(read, write)` |
| `ValidatedSignal<T>` | Writable value and a derived validation error | `text_input(&email)` |
| `UiAction` | One handler and enabled state shared by controls | `button(save).primary()` |

`get()` clones the value, while `with(|v| …)` borrows it. Avoid holding a borrow while updating the same signal. Reading or updating other signals inside that closure is supported. `get_untracked()` reads once without adding a dependency; signals, their read-only handles, memos and bindings all have it. `set()` and `update()` notify on every write. Use `set_if_changed()` to skip an equal replacement.

`Effect::new` runs immediately and tracks the signals it reads. The runtime flushes queued effects when processing updates. `batch(|| …)` defers effect execution until the outermost batch completes. Values are readable during a batch. Immediate write observers are separate from batched effects. Memo computations must be pure. Cycles and non-settling updates produce diagnostics.

## Ownership and conditional UI

- State created while an application root, test root, dynamic page or keyed row is being built belongs to that mount. Removing its owner disposes associated signals, memos, effects and registered cleanup. Use `on_cleanup` during construction for application resources.
- Create shared application state outside a replaceable subtree. Use `ReactiveScope::run` for an explicit lifetime outside a mounted builder. A raw signal allocated outside a scope otherwise lives on the UI thread. Dropping a copy of a handle does not release its value.
- `show(condition, view)` retains the subtree and its draft state while hidden. `when(condition, build)` creates the child when true and disposes it when false. `switch(key, build)` remounts the selected branch when the key changes. Use `.boxed()` to return different view types from a match.
- Use `for_each_keyed` with unique stable keys when retained row state matters. The row receives live index and item signals. Removing a key disposes that row. A later insertion with that key starts a new mount.
- `dyn_view`, `when`, `switch` and `for_each` rebuild before the views inside them are brought up to date, so a text closure of a view that is going is not asked again. Memos and effects are different: all of them that read a changed signal run first, before any view is rebuilt, also those of a row or branch that is about to go. After `items.update(|v| v.pop())`, a `memo(move || items.with(|v| v[i].clone()))` made by the last row runs once more and panics with an index out of bounds. In a row's memos and effects, read with `.get(i)`:

```rust
use sagui::prelude::*;

fn row(items: Signal<Vec<String>>, i: usize) -> impl View {
    // `None` once the row is on its way out.
    let name = memo(move || items.with(|v| v.get(i).cloned()));
    text(move || name.get().unwrap_or_default())
}
```

- `NodeRef::resolve(&tree)` rejects stale references and references from a different tree. For application tests, prefer semantic locators over saved node handles.

## Hiding and layering

`show(condition, view)` builds `view` once. While the condition is false the subtree takes no space or gap in a row or column, is not painted, has no accessible nodes, cannot take focus and takes no clicks. Its state, such as typed text and scroll position, is still there when it is shown again.

`stack![a, b]` puts its children on top of each other in the same area. It is as large as its largest child and arranges every child in that whole area. Later children are painted above earlier ones and receive the pointer first. The stack itself never takes a click. A stack fills the width when one of its children does. Together with `show`, it puts a message over a view without rebuilding it:

```rust
use sagui::prelude::*;

fn page(content: impl View, saving: Signal<bool>) -> impl View {
    stack![
        content,
        show(saving, text("Saving").align_self(Alignment::End, Alignment::Start)),
    ]
}
```

A list, table or tree with nothing in it needs no stack: it has `.empty(..)`, see [data controls](data-controls.md#when-there-is-nothing-to-show).

## Something every so often

```rust,ignore
interval(Duration::from_secs(2), move || tick.update(|n| *n += 1));
```

`interval` runs on the UI thread and stops with the view or scope that made it.
It does not run while the window is hidden, and a late run does not catch up on
the periods it missed. Headless tests move it with `advance_time`.

## Worker threads

Signals, writes, memos and effects are local to their UI thread. Only send transferable data to a worker. Obtain a `UiDispatcher` through `App::on_dispatcher_ready` and create the receiving channel on that UI thread inside a mount or `ReactiveScope::run`.

```rust
use sagui::prelude::*;

fn progress(dispatcher: &UiDispatcher) -> impl View {
    let percent = signal(0.0);
    let sender = percent.sender(dispatcher);
    std::thread::spawn(move || {
        for value in [25.0, 50.0, 100.0] {
            if sender.send(value).is_err() {
                break;
            }
        }
    });
    progress_bar(percent).max(100.0)
}
```

A [browser](wasm.md#what-a-browser-does-not-have) has no threads, and `std::thread::spawn` panics there.

A signal sender and `dispatcher.latest_channel(handler)` coalesce outstanding updates. For ordered messages, `dispatcher.channel(capacity, handler)` returns a bounded, nonblocking sender. Handle `SendError::Full(value)` by retaining or retrying that value according to your application policy. `SendError::Closed(value)` means the owner is gone. A late delivery must never update a replacement component.

## Property and frame behavior

- Editable controls accepting `Bind<T>` include text, password, number, multiline and checkbox values. Input bindings support validated state and projections without a second writable copy. See [forms](forms.md) for submit order and the optional derives.
- Layout-affecting reads include size, margin, visibility, padding and wrapping. `ReactiveInvalidation::Layout` invalidates measurement up the parent path. `PaintOnly` refreshes the affected paint cache. Paint-phase subscriptions are separate from widget and property subscriptions.
- Tracked closures update their dependencies on each evaluation. Once a branch stops reading a signal, that signal no longer invalidates the branch. Avoid signal writes in measure or paint. Use events or effects for writes.
- Use `theme_scope` to give a subtree a whole theme, `theme_scope_with` to make one from the theme around it ([theming](theming.md#part-of-the-window)), and `App::localization_signal` to [switch catalogs](localization.md). Platform window options, callback identity and structural layout descriptors are normally set at construction.
- Typed `table`, `list`, `select` and `tree` use application keys. Keep those keys independent of translated labels and row positions. Virtualized controls realize a visible range. Keep long-lived editor state in a keyed application model. [Checkable trees](tree.md) keep expansion, selection and check state independent.
- An OS-owned tray menu or native dialog has its own lifetime. Rebuild snapshots when reopening. Rendered menus can reevaluate reactive sources while mounted.

Use the [headless driver](headless-testing.md) to verify rerenders, focus, conditional disposal and layout. Use the [benchmark fixtures](https://github.com/Levyks/sagui/blob/main/docs/benchmarks.md) to measure changes with identical features and a known backend.
