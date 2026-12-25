# Popups and dialogs

A popup is a surface above the window's content: a menu, a dropdown, a picker, a
tooltip, a dialog. All of them use one layer, and so can an application.

## A declarative popup

`popup(is_open, anchor, content)` shows `content` next to `anchor` while the signal,
or anything else that binds a `bool`, is true. Any dismissal sets the signal back to false.

```rust
fn help() -> impl View {
    let open = signal(false);
    popup(
        open,
        button("Help").on_click(move || open.set(true)),
        || card(text("Press F1 for the manual.")),
    )
    .placement(PopupPlacement::Top)
}
```

## A popup from an event handler

`Cx::popup(view)` anchors to the widget handling the event. `open()` returns a
`PopupHandle`.

```rust
fn sizes(chosen: RwSignal<&'static str>) -> impl View {
    button(move || format!("Size: {}", chosen.get())).on_click_with(move |cx| {
        let choice = move |name: &'static str| {
            button(name).on_click_with(move |cx| {
                chosen.set(name);
                cx.choose_popup();
            })
        };
        cx.popup(card(col![choice("Small"), choice("Large")]))
            .side(Side::Bottom)
            .focus(PopupFocus::MoveInside)
            .open();
    })
}
```

If the popup needs a signal, memo or effect of its own, make it inside
`scoped_view`, and it goes when the popup closes:
`cx.popup(scoped_view(|_| my_view()))`. Made in the click handler itself, it
belongs to no view and stays.

`crates/sagui/examples/custom_picker.rs` is a complete picker with keyboard grid
navigation, built with the prelude alone.

## Placement

The anchor is a widget (`Anchor::Node`), a rectangle or a point. Options: `side`,
`align`, `gap`, `shift`, `match_width`, `max_height`.

A popup anchored to a widget follows it when it scrolls, moves or the window resizes,
and closes with `CloseReason::OwnerGone` once the widget is scrolled completely out of
view. When the preferred side has no room the popup flips; along the other axis it
slides to stay in the window.

When neither side is tall enough, a popup whose root scrolls (a `scroll`, a menu, a
select list) shrinks to the larger side. Any other popup slides over its anchor. Put
content that can be long directly in a `scroll`.

**Popups stay inside their window.** A popup cannot be larger than the window or
extend past its edges. In a small window, such as 320x200, use a scrolling root. Tray
menus are the exception: they are separate windows.

## Focus and keys

| `PopupFocus` | Focus | Keys | Tab |
| --- | --- | --- | --- |
| `KeepOwner` (default) | stays on the opener | popup first, then the focused widget | closes the popup and moves on |
| `MoveInside` | first focusable inside, restored on close | focused widget inside | walks the popup's controls; past either end, leaves from the opener (a modal or `Manual` popup wraps instead) |
| `None` | untouched | none | passive, like a tooltip |

A `popup()` keeps the focus on its anchor, and Tab from there enters its content when
something in it can take focus. Shift+Tab goes back to the anchor, and Tab past the
end closes the popup and goes on after the anchor. `PopupOptions::tab_into` asks for
the same in a custom popup.

A tooltip also shows when its control gets focus from the keyboard, after the same
delay, and hides on Escape or when the focus leaves.

`on_key` says which keys a popup takes. It sees every key press while the popup is the
topmost one, before any widget. Return `true` to take the key. With `KeepOwner` this
lets a text field keep typing while the popup handles the arrows:

```rust
fn suggestions(query: RwSignal<String>, row: RwSignal<usize>) -> impl View {
    popup(signal(false), text_box(query), || text("Suggestions"))
        .on_key(move |_, key, _| match key {
            Key::Down => {
                row.update(|r| *r += 1);
                true
            }
            Key::Up => {
                row.update(|r| *r = r.saturating_sub(1));
                true
            }
            _ => false,
        })
}
```

A custom widget at the root of a popup can do the same by returning
`Propagation::Stop` from `event`.

## Dismissal

`Dismiss::Light` (default) closes on Escape and on a press outside. `Dismiss::Escape`
closes on Escape only. `Dismiss::Manual` closes on neither, and Escape reaches the
popup as a key. Escape always acts on the topmost popup alone. A press outside closes
from the top down to the popup that was pressed, and is used up doing so: the next
click is the one that reaches what was pressed. That suits menus and selects, where a
press outside usually means "never mind". `press_through()` closes the popup and
delivers the same press to what is under it. The suggestion list of a text field does
this, so typing a value and clicking Save is one click. A modal popup underneath keeps
the press either way.

`on_close` receives a `CloseReason`: `Escape`, `OutsidePress`, `OwnerGone`, `Chosen`
(`Cx::choose_popup`, or `Cx::choose_popup_of` for a whole chain such as a menu and its
submenus) or `Closed` (by code, a sibling popup, or Tab).

Popups form a tree. Opening one from inside another keeps its ancestors and closes its
siblings. Closing one closes what was opened from it. A menu item may open a popup: it
survives the menu closing.

## Command palette

`command_palette()` is a search box over a list of the application's `action`
values, opened near the top of the window. It takes no space where it is placed.

```rust,ignore
command_palette()
    .group("File", [open_file, save])
    .actions([settings])
    .shortcut(KeyChord::ctrl(Key::Char('k')))
```

No key opens it unless `shortcut` gives one; Ctrl+K is a common choice.
`open(signal)` opens it from a button or menu item. Each row shows the action's
icon, label, group and shortcut. Typing searches labels, groups and the words
given to `action(..).keywords(..)`, without regard to case or accents, and the
words of a search may come in any order. The best matches come first, whatever
their group: the label itself, then the start of a label, then the start of a
word, then anywhere in a label, then the second line, then group or keywords.
Ties keep your order. With no text, the commands run last come first; they are
remembered while the palette's view is mounted. Enter runs the highlighted
command after the palette has closed and focus is back where it was, so a command
acts on what the user was working on. Escape or a press beside it closes it.

See the `command_palette` example.

### Results from your data

`results(group, find)` adds a group that is looked for while the palette is open.
`find` gets the search text and returns the entries for it. It is called again
when a signal it read changes. Everything it returns is listed, so matching the
text is its job. `palette_item` adds a second line and a text at the right end.

```rust,ignore
command_palette().results("Streams", move |text| {
    streams.with(|all| {
        all.iter()
            .filter(|stream| search::matches_words(&stream.name, text))
            .map(|stream| {
                palette_item(action(stream.name.clone()).run(open(stream.id)))
                    .description(stream.cluster.clone())
                    .trailing(stream.messages_text())
                    .key(stream.id)
            })
            .collect::<Vec<_>>()
    })
})
```

The highlight stays on its result when the list changes, once the user has moved
it. Until then it is on the best match. A result is told apart by its `key`, or
else by its label and second line.

### Results that take time

`remote_results(group, source, entry)` takes a [`remote`](data-controls.md)
loader, with its delay and `min_chars`. Its first page is listed, so set
`page_size` to as many as you want. The palette says when it is loading and
shows a failure with a Retry button. Enter does not run a result of an earlier
search text.

```rust,ignore
let orders = remote(move |query: Query, reply: Reply<Order>| server.search(query.text, reply));
command_palette().remote_results("Orders", orders, move |order| {
    palette_item(action(order.name.clone()).run(show(order.id))).key(order.id)
})
```

`group_limit(5)` lists five entries of each group, followed by one that shows the
rest. Commands without a group are not limited.

## Dialogs

`dialog(open, || view)` is a modal layer inside the window: the rest is dimmed and
cannot be reached by pointer, keyboard or screen reader. Focus moves in, Tab stays in,
and focus returns on close.

```rust
fn rename(open: RwSignal<bool>, name: RwSignal<String>, dirty: RwSignal<bool>) -> impl View {
    dialog(open, move || {
        col![
            text_box(name),
            button("Save").primary().on_click(move || open.set(false)),
        ]
    })
    .title("Rename")
    .default_action(move |_| open.set(false))
    .cancel(move |_| name.set(String::new()))
    .on_close_request(move || !dirty.get())
}
```

Enter runs `default_action` unless the focused control uses it. Escape asks
`on_close_request`; if it returns `true`, `cancel` runs and the dialog closes. A press
on the dimmed area does nothing. Setting `open` to false closes without asking.

The dialog takes no space where it is declared, and closes if that place is hidden or
removed. `message_box_view` inside a dialog draws no card of its own, and its title
names the dialog when `title` is not set.

[Toasts](navigation-and-feedback.md) stay above a dialog and make room for it.

`App` hosts keep dialogs open when the window loses focus; other popups close.
