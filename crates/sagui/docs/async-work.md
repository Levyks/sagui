# Async: loading, actions and streams

Sagui needs no async runtime. A future is polled on the UI thread and woken through the event loop, which works on the desktop, on Android and in the browser. A future must not block.

## Load one thing

```rust
let selected = signal(1);
let server = load(move || {
    let id = selected.get();          // a change loads again
    async move { api.server(id).await }
});
server.view(|info: Server| server_details(info))
```

`view` shows "Loading…", then the value, or why it failed with a Retry button.

- Read signals **before** the `async` block. What is read while the closure makes the future is followed, as in a `memo`. A read inside the block is not, and on native targets a signal cannot move into it.
- A change drops the request under way, so a late answer of an older one never arrives.
- The request stops when the view that called `load` goes away.
- A request that writes a signal it read panics: it would load again for ever.
- `error()` is the `Display` of the future's error, made each time it is read. An error whose `Display` uses the messages of [`sagui-i18n`](translations.md) changes with the language while it is on screen. A future that panics counts as failed, with an empty error.
- `error_as::<ApiError>()` is the error itself, to tell one from another, also inside `error_view` and `on_error`. Name the type that the future gives.

The handle is `Copy`:

| Call | What it gives or does |
| :--- | :--- |
| `state()` | `Loading`, `Ready`, `Refreshing` or `Failed` |
| `value()`, `error()` | the last value, and why the last request failed, as text |
| `error_as::<E>()` | the error itself |
| `is_loading()`, `is_refreshing()` | the first value is on its way, or a newer one is |
| `refresh()`, `retry()` | ask again; a value that is there stays, also if this fails |
| `every(duration)` | refresh on a timer |
| `loading_view(..)`, `error_view(..)` | your own views in place of the defaults |

```rust
let streams = load(move || async move { api.streams().await })
    .every(Duration::from_secs(5))
    .loading_view(|| skeleton_text(4))
    .error_view(|message, retry| {
        col![text(move || message.clone()), button("Try again").on_click(move || retry())]
    });
```

`view` needs `T: Clone + PartialEq`, so that a refresh that brings the same value does not build the view again. Without a view, read `value()` where you like.

`every` waits for a slow request and never runs two. It pauses while the window is minimised, the page or the Android activity is in the background, or every `view` of the load is hidden, and catches up when it is seen again. A headless test with `every` never becomes idle, so drive it with `advance_time`.

## Actions

For what the user starts, such as a deletion:

```rust
let delete = task(move |()| {
    let name = name.get();
    async move { api.delete_stream(name).await }
})
.on_success(move |()| streams.refresh())
.on_error(move |message| {
    notes.danger(message);
});

button("Delete stream").danger().action(delete)
```

The button is busy until it is over, keeps the keyboard focus and cannot start it twice. After a failure it has a red outline, and the message is its tooltip and what a screen reader says. With an argument, call `delete.run(id)` from `on_click` and give the button `.busy(move || delete.busy())`.

## A future of your own

`load`, `task` and the tree's `await_children` cover most needs. For anything else, `start` runs a future without a runtime and gives its result to a closure on the UI thread, or `None` if it panicked. It returns the task, and dropping that stops the future:

```rust
use sagui::core::{reactive::on_cleanup, task};

let dispatcher = ui_dispatcher().expect("a mounted view");
let running = task::start(&dispatcher, save(draft), move |result| {
    saved.set(matches!(result, Some(Ok(()))));
});
on_cleanup(move || drop(running));
```

## Tokio, or another executor

Tell the application how to start a future:

```rust
let runtime = tokio::runtime::Runtime::new()?;
let handle = runtime.handle().clone();
App::new()
    .spawner(move |future| {
        handle.spawn(future);
    })
    .run(app);
```

`load` and `task` then run there, and their answers still come back to the UI thread. When a request is no longer wanted, its future is dropped at its next wake. The [example](https://github.com/Levyks/sagui/blob/main/crates/sagui/examples/load_async.rs) does this.

The future and its result have to be `Send` on native targets, with or without a spawner. In the browser they do not, so a future around `fetch` works there, and there is no spawner. The code in the view is the same.

## Streams

For many messages, such as a subscription, use `UiDispatcher::batches`. It delivers what arrived as one `Batch`, at most once per frame. A batch reads as a slice and iterates by value. The queue has a limit; when it is full, the oldest message is dropped, and `batch.dropped()` says how many were lost since the batch before. `sender.dropped()` and `sender.dropped_signal()` have the total.

```rust
let lines = signal(Vec::new());
let sender = ui_dispatcher().unwrap().batches(1_000, move |batch: Batch<String>| {
    lines.update(|lines| lines.extend(batch));
});
let dropped = sender.dropped_signal();
std::thread::spawn(move || {
    while let Some(line) = read_line() {
        if sender.send(line).is_err() {
            break;                    // the view is gone
        }
    }
});
```

`channel` delivers one message at a time and refuses when full; `latest_channel` keeps only the newest.

A browser has no threads, and `std::thread::spawn` panics there. Send from an `interval`, or from the callback of a `WebSocket`; the sender is the same. See [what a browser does not have](wasm.md#what-a-browser-does-not-have).

## Testing

`sagui::headless::Replies` stands for the server. The test answers, fails or leaves each request waiting, and no real time passes.

```rust
let replies = Replies::<String>::new();
let server = replies.clone();
let mut ui = TestApp::builder().mount(move || page(move || server.request()));
ui.by_text("Loading…").expect_count(1);
replies.fail("no route to host");
ui.run_tasks();
ui.by_text("no route to host").expect_count(1);
ui.button("Retry").click();
replies.answer("orders".into());
ui.run_tasks();
ui.by_text("orders").expect_count(1);
```

`waiting()`, `requested()` and `abandoned()` say what the application asked for and what it gave up. `advance_time` moves the virtual clock, and `set_window_hidden` stands for minimising.
