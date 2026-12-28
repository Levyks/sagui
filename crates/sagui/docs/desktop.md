# Desktop applications

What an application on Windows, macOS and Linux does besides drawing: it opens its window where it was, and runs once. Both go by the name of the application, `App::app_id`, and without one the application panics at start and says so. Its icon is in [The application's icon](app-icon.md).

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

## Titles and the tray in other languages

`App::title`, the title given to `cx.open_window` and `open_window_remembered`, and the tooltip of `TrayIconConfig::new` take what a label takes. A signal or closure renames the window or changes the tooltip when it changes:

```rust,ignore
let locale = signal(packs::english());
let title = move || match locale.with(|l| l.formats().language_tag.clone()) {
    tag if tag == "pt-BR" => "Notas".to_owned(),
    _ => "Notes".to_owned(),
};
App::new().title(title).localization_signal(locale)
```

The items of a tray menu are plain text, read once. With several languages, give the tray `menu_builder` instead of `menu`: it is called again for the current texts.

```rust,ignore
TrayIconConfig::new(title).menu_builder(move || {
    vec![TrayMenuItem::action(quit_text(locale), quit)]
})
```

## The window's place

With `remember_window`, the main window opens where and as large as it was when it was last closed, and maximized if it was. `size` and `startup_location` are what the first start uses.

- A maximized window is remembered with the size it goes back to. Minimized and fullscreen are never remembered.
- `min_size` and `max_size` still hold.
- The place is used only if enough of the title bar is on a screen that is there now. Otherwise the size is kept and the system places the window.
- Wayland neither tells a window where it is nor lets it choose, so only the size and whether it is maximized are kept.
- It is written half a second after the window stops moving, and when the application ends. An application that is killed keeps what was written last.

Secondary windows are remembered if they are opened with a name of their own. `size` is what the first one has:

```rust,no_run
use sagui::prelude::*;

fn view() -> impl View {
    button("Show the log").on_click_with(|cx| {
        cx.open_window_remembered("log", "Log", Size::new(600.0, 400.0), text("..."));
    })
}
```

The name is 1 to 64 of `a`-`z`, `0`-`9`, `-` and `_`, and anything else panics. Without `remember_window` this is `open_window`. Windows of one name open at the same place, and what was written last counts.

## One copy at a time

With `single_instance`, a second start by the same user in the same session hands its arguments (without the program's name) and its folder to the copy that runs, and ends with code 0 before it makes a window. The running one restores its window, brings it to the front and calls your function on the UI thread. An application with only a tray icon is called as well.

With any doubt the second start goes on as a first one: the running copy does not answer, is of another user, or ran as administrator while the second did not. A crash leaves nothing behind that stops the next start. At most 64 KiB of arguments are handed over; a start with more runs on its own.

### Before a slow start

`App::single_instance` acts inside `run`, so a second start first does everything `main` does before it. If that is slow, or must happen once (migrations, a log file), ask at the start of `main`:

```rust,no_run
use sagui::prelude::*;

fn main() {
    if !sagui::is_first_instance("dev.example.notes") {
        return;
    }
    // Open the database, then:
    App::new()
        .app_id("dev.example.notes")
        .single_instance(|start| println!("{:?}", start.args))
        .run(|| text("Notes"));
}
```

On `false` the running copy already has the arguments and the folder. Second starts that arrive while the first one is still setting up are answered and wait for it. Without `App::single_instance` a second start still hands over and brings the window to the front, and the arguments go nowhere. The name must be the one of `App::app_id`: another one, or none, panics when the application starts. In a browser and on Android it is always `true`.

- **Windows:** the taskbar button may only flash if Windows does not let the window take the front.
- **Linux:** it needs `XDG_RUNTIME_DIR`, which desktop sessions set. A window manager may only mark the window as wanting attention, and on Wayland that is all an application can do.
- **macOS:** only compiled, never tried. Opening a second time from the Finder or the Dock starts no process, so your function is not called.

## What is kept where

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| window places (`remember_window`; `window-<name>` for a secondary one) | `%LOCALAPPDATA%\<app_id>\window` | `~/Library/Application Support/<app_id>/window` | `$XDG_STATE_HOME/<app_id>/window`, or `~/.local/state/<app_id>/window` |
| the running copy (`single_instance`) | a mutex of the session, nothing on disk | `<app_id>.lock` and `.sock` in `$TMPDIR` | `<app_id>-<display>.lock` and `.sock` in `$XDG_RUNTIME_DIR` |

The window file is two short lines of text. A file that is damaged, or that sagui did not write, is ignored.

In a browser and on Android these calls do nothing: a page has no window of its own, and Android places the one there is and runs one copy by itself.

## Size

The code of each is in an application only if it calls it.
