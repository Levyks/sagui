# Views for phones

These work on every platform. On a desktop they answer to the mouse and the keyboard as well.

A window counts as a phone while it is narrower than 600 DIP and the theme has controls for fingers, as `Theme::sagui().density(Density::Touch)` does. Nothing else decides it. A laptop with a touch screen gets no sheets, however narrow its window, unless the application chose touch density.

`dialog(..).sheet(false)` keeps one dialog in the middle, and `.sheet(true)` makes it a sheet on every screen. `.configure(|t| t.floating.sheets = false)` on the theme turns sheets off for the whole application: dialogs, selects and pickers stay where they are on a desktop.

| View | What it does on a phone | Without a finger |
| --- | --- | --- |
| `page_stack` | Pages over each other; Back closes the top one | The arrow in the bar, Alt+Left, a mouse's back button |
| `navigation_view(..).bottom_bar()` | Destinations along the bottom | Arrow keys and Enter; a side pane in a wide window |
| `dialog` | A sheet from the bottom, pulled down to close | A centred dialog, closed with Escape |
| `bottom_sheet` | The same sheet, also in wide windows | A press beside it, or Escape |
| `select`, `date_picker`, `color_picker` | Open at the bottom | Open next to the field |
| `pull_to_refresh` | Pull a list down to load again | F5 |
| `swipe_actions` | Swipe a row to uncover its actions | The context menu |
| `zoomable` | Two fingers zoom, one moves, a double tap does both | Ctrl and the wheel, dragging, a double click |

## Pages

```rust
use sagui::prelude::*;

fn app() -> impl View {
    let pages = Pages::new();
    page_stack(
        pages,
        button("Details").on_click(move || pages.push("Details", || label("More here"))),
    )
}
```

`Pages` can be copied into every closure. `pop` goes back one page and `pop_all` to the first. The pages below keep their state. `push_bare` opens a page without a bar.

For anything else that Back should do, such as leaving a selection mode, use `.on_back(active, run)` on a view. It counts while the view is shown and `active` is true.

## Navigation

```rust
use sagui::prelude::*;

fn app() -> impl View {
    navigation_view(
        signal(0),
        vec![nav_item("Home", label("Home")), nav_item("Settings", label("Settings"))],
    )
    .display_mode(PaneDisplayMode::Auto)
    .bottom_bar()
}
```

With more than five destinations the last place opens a pane with all of them.

## Lists

```rust
use sagui::prelude::*;

fn inbox(busy: RwSignal<bool>) -> impl View {
    let row = swipe_actions(label("Message").padding(16))
        .trailing([swipe_action("Delete", || println!("deleted")).danger()]);
    pull_to_refresh(scroll_viewer(row), busy, move || busy.set(true))
}
```

Set `busy` back to false when the data is there. Swiping most of the way runs the outermost action at once.

## Layouts that change with the width

`breakpoints` shows another view from a given width on, and `responsive` hands the size to your code. Neither is needed for the views above.

## Text and menus under a finger

Holding a word selects it, with handles and a bar for Cut, Copy and Paste, and holding anything else opens its context menu. Applications on Android and in the browser have this. On a desktop, `App::new().touch_screen()` adds it: most screens there have no touch, and it would make every program a little larger. Taps, scrolling and dragging with a finger work without it.

## Writing your own

A widget gets these from the tree. The hosts send them where there is a touch screen.

- `Event::LongPress`: a finger rests. Without a taker, it asks for the context menu.
- `Event::Pinch`: two fingers. Call `UiTree::use_pinch` when the widget is built, and return `Propagation::Stop` from the first one to get the rest.
- `Event::PointerPan`, with `Cx::capture_pan` to keep the finger, and `Event::PanEnd` when it lifts.
- `Cx::haptic` vibrates. Only Android does it today.
- `Cx::from_finger` and `Cx::is_fling` say where a movement comes from.
- `Widget::touch_info`, with `Event::MoveSelection` and `Event::TextTools`: handles and a bar for selected text.
