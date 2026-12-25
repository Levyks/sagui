# Desktop applications

What an application on Windows, macOS and Linux does besides drawing: it opens its window where it was, and runs once. Both go by the name of the application, `App::app_id`, and without one the application panics at start and says so.

```rust,no_run
use sagui::prelude::*;

fn view() -> impl View {
    let opened = signal(String::new());
    text(move || opened.get())
}

fn main() {
    let second = signal(0);
    App::new()
        .title("Notes")
        .app_id("dev.example.notes")
        .remember_window()
        .single_instance(move |start| {
            for file in &start.args {
                // A relative path is from the folder of the second start.
                let path = start.cwd.join(file);
                println!("open {}", path.display());
            }
            second.update(|n| *n += 1);
        })
        .run(view);
}
```

## The window's place

With `remember_window`, the main window opens where and as large as it was when it was last closed, and maximized if it was. `size` and `startup_location` are what the first start uses.

- A maximized window is remembered with the size it goes back to. Minimized and fullscreen are never remembered.
- `min_size` and `max_size` still hold.
- The place is used only if enough of the title bar is on a screen that is there now. Otherwise the size is kept and the system places the window.
- Wayland neither tells a window where it is nor lets it choose, so only the size and whether it is maximized are kept.
- It is written half a second after the window stops moving, and when the application ends. An application that is killed keeps what was written last.

Only the main window is remembered.

## One copy at a time

With `single_instance`, a second start by the same user in the same session hands its arguments (without the program's name) and its folder to the copy that runs, and ends with code 0 before it makes a window. The running one restores its window, brings it to the front and calls your function on the UI thread. An application with only a tray icon is called as well.

With any doubt the second start goes on as a first one: the running copy does not answer, is of another user, or ran as administrator while the second did not. A crash leaves nothing behind that stops the next start. At most 64 KiB of arguments are handed over; a start with more runs on its own.

The second start ends inside `run`. What `main` does before that, it does too, so keep what is slow or must happen once (migrations, a log file) after the check, such as in the view or behind `App::on_dispatcher_ready`.

- **Windows:** the taskbar button may only flash if Windows does not let the window take the front.
- **Linux:** it needs `XDG_RUNTIME_DIR`, which desktop sessions set. A window manager may only mark the window as wanting attention, and on Wayland that is all an application can do.
- **macOS:** only compiled, never tried. Opening a second time from the Finder or the Dock starts no process, so your function is not called.

## What is kept where

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| window place (`remember_window`) | `%LOCALAPPDATA%\<app_id>\window` | `~/Library/Application Support/<app_id>/window` | `$XDG_STATE_HOME/<app_id>/window`, or `~/.local/state/<app_id>/window` |
| the running copy (`single_instance`) | a mutex of the session, nothing on disk | `<app_id>.lock` and `.sock` in `$TMPDIR` | `<app_id>-<display>.lock` and `.sock` in `$XDG_RUNTIME_DIR` |

The window file is two short lines of text. A file that is damaged, or that sagui did not write, is ignored.

In a browser and on Android both calls do nothing: a page has no window of its own, and Android places the one there is and runs one copy by itself.

## Size

The code of each is in an application only if it calls it.
