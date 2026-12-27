# Navigation and feedback

Pages behind a side pane or tabs, notifications, status pills, empty places, a
choice of a few and a range of dates.

Everything here is in the prelude. The icons come from `sagui::icons`, with the
`icons` feature.

## Navigation

```rust,ignore
let page = signal(0);
navigation_view(
    page,
    vec![
        nav_item("Orders", orders()).icon(icons::INBOX),
        nav_item("Settings", settings()).icon(icons::SETTINGS),
    ],
)
.display_mode(PaneDisplayMode::Auto)
```

`page` is the index of the page on show; set it to go somewhere from code. A page
is built once and kept while another is shown, so what was typed in it stays.

`PaneDisplayMode` says where the pane goes:

| Mode | The pane |
|---|---|
| `Left` (default) | beside the page; its button folds it to icons |
| `LeftCompact` | the same, starting folded |
| `LeftMinimal` | hidden behind the button, opens over the page |
| `Auto` | `Left` from about 1000 DIP wide, `LeftMinimal` below about 640, icons in between |

A pane that is open over the page closes after a choice, on Escape, on a press
beside it and when focus leaves it. Meanwhile the page is out of reach.

### Sections, header and footer

```rust
let mut items = vec![nav_item("Orders", orders()).icon(icons::INBOX)];
items.extend(nav_section("Data", [
    nav_item("Meters", meters()),
    nav_item("Queue", queue()).badge("12 late").badge_tone(BadgeTone::Warning),
]));
navigation_view(page, items)
    .header(|folded| either(move || folded.get(), mark(), logo_and_name()))
    .footer_items(vec![nav_item("Settings", settings())])
    .footer(|folded| either(move || folded.get(), status_mark(), status_line()))
```

`nav_section` puts a title over a group. It returns the items, so join sections
and single items in one list. The list can be a signal or a closure, as before.
Where the pane is folded the title becomes a gap, and a screen reader reads the
group by its name.

Indices count items only, not titles. `footer_items` come after the others, in
the keyboard order and in indices: above, "Settings" is page 3.

`header` and `footer` are views of your own. Each is built once and is told
whether the pane is folded, so it can show a short form. Read that inside
`either`, `show` or a closure. When the items do not fit they scroll, and the
header, the footer items and the footer stay. In a window too short for the
header and footer alone, the items get no room.

`header_beside_button` puts the header in the row of the pane button instead of
under it, which suits a small logo and a name. Folded to icons it is under the
button.

A badge is hidden while the pane is folded. Its tone says nothing to a screen
reader, so let the text say it. A folded item shows its name beside it, under
the pointer and at the keyboard highlight. `compact_width` sets how wide the
folded pane is.

With `LeftMinimal`, or `Auto` in a narrow window, the whole pane opens over the
page, header and footer too. With `bottom_bar`, footer items are destinations
like the others, and the bar shows no titles, header or footer. They are in the
pane that opens from the bar's last place, which is there with more than five
destinations. With five or fewer, a phone does not show the header or the footer
at all.

## A list and its details

```rust
let device = signal(None::<u32>);
master_detail(
    Binding::new(move || device.get().is_some(), move |_| device.set(None)),
    device_list(device),
    device_page(device),
)
.empty(empty_state("Choose a device"))
.list_width(Binding::new(
    move || settings.width.get(),
    move |w| settings.width.set(w),
))
```

`master_detail` takes whether something is chosen, the list and the details. It
writes `false` when the user goes back, so clear the selection there. Both views
stay alive: the details have to follow the selection themselves.

The divider is dragged, or moved with Left and Right when it has the focus.
`list_width` keeps its place; `min_list` and `min_detail` limit it. Below
`narrow_below`, the sum of the two by default, one side shows at a time. Back
then returns to the list: the arrow over the details, the back button of a mouse,
Alt+Left or the Back gesture of a phone. With nothing chosen, Back is left to
what is outside.

Pages that link to one another, with a history and addresses, take a router: see
[routes](navigation.md).

## Tabs

`tab_control` takes the index of the selected tab and a list of `tab_item`s. For
tabs that come and go, such as open files, use `keyed_tabs` with your own list
and a key:

```rust
fn files(open: RwSignal<Vec<u32>>, current: RwSignal<Option<u32>>) -> impl View {
    keyed_tabs(
        open,
        current,
        |id| *id,
        |id| format!("File {id}"),
        |id| text(format!("Contents of file {id}")),
    )
    .on_close(move |index| {
        open.update(|files| {
            files.remove(index);
        })
    })
}
```

- `on_close` turns closing on: a close button on each tab, a middle click, Delete
  on the strip and an entry in the overflow menu. It only asks; remove the tab
  from your list, or keep it to refuse, for example with unsaved changes.
  `closable(true)` without `on_close` closes nothing.
- All pages are built when the strip is, and are kept while another is shown, so
  what was typed stays. In `keyed_tabs` the key decides which page is which.
- Tabs that do not fit are listed in an overflow menu, and the strip scrolls.
- `tab_item(..).icon(..)`, `.badge(..)` and `.enabled(..)` decorate one tab.
  `.placement(..)` puts the strip on another side and `.style(..)` changes its
  shape.
- `on_reorder` lets the user move tabs, by dragging or with
  Ctrl+Shift+PageUp and PageDown. `linked(..)` with a `tab_link` moves them
  between strips, also with Ctrl+Alt+PageUp and PageDown. Both report the move
  and you change your list; a fixed `vec![tab_item(..)]` cannot be reordered.
  See [drag and drop](drag-and-drop.md).

## Notifications

```rust,ignore
let notes = toasts();
toast_host(notes, app_view(notes))

// Later, from a handler:
notes.success("Order created");
notes.danger("Could not save").persistent();
notes.show("Order deleted").action("Undo", move || restore());
notes.clear();
```

One `toast_host` goes around the root view. A toast leaves after 5 seconds unless
it is `persistent()` or given a `duration(..)`. Three show at once and the rest
wait; `max_visible(..)` changes that. `dismiss(id)` removes one and `clear()`
removes all, shown and waiting, for example on signing out.

They stack in the bottom right corner. Where that covers something, such as the
main button of a form with an action bar, `.inset(..)` holds them further from the
edges and `.placement(..)` moves them to another corner or to the top or bottom
centre:

```rust
toast_host(notes, app_view(notes))
    .placement(ToastPlacement::BottomRight)
    .inset(Insets::new(0.0, 0.0, 0.0, 56.0)) // above a footer of 56 DIP
```

A new toast fades and slides in next to the edge the stack is at (not with reduced
motion), the others move over to make room or to close up, and the keyboard and screen
readers go through them from top to bottom.

Toasts stay above dialogs and can be used while one is open, without taking the
dialog's buttons away: while a modal popup is open only as many are on screen as
fit beside it, and the rest wait, their time stopped. In a window with no room
beside it at all, the newest one shows alone, at the top or bottom edge,
whichever hides less, never the whole of the focused control. Screen readers
announce warnings and errors at once. A message the user needs in order to go on,
such as why a form could not be saved, belongs in the form as well.

## Info bar

```rust
col![
    info_bar("The device has not reported since yesterday.")
        .title("Out of date")
        .warning()
        .action(button("Read now").on_click(read)),
    show(
        move || !closed.get(),
        info_bar("Saved")
            .success()
            .on_close(move || closed.set(true))
    ),
]
```

A message that stays on the page until the application takes it away. It is grey
information by default, or `success()`, `warning()` or `danger()`, each with its
own mark. Screen readers announce it when it appears, and only `danger()`
interrupts them. In a narrow place the actions go under the text. `on_close` adds
a close button and is what takes the bar away; if the keyboard closed it, the
focus moves on to what follows.

## Badges

```rust,ignore
badge("Draft")
badge("Paid").success()
badge(move || status().name().to_owned()).tone(move || tone(status()))
count_pill(unread)
```

A badge is a short status in a pill. It takes no focus and no clicks. `tone(..)`
takes a `BadgeTone` or a signal of one. The text should say the status by itself,
since colour alone tells some people nothing. `count_pill` shows zero muted,
without the pill.

## Status dot

```rust
col![
    status_dot("Online").success(),
    status_dot(move || link.get().name())
        .tone(move || link.get().tone())
        .pulse(busy),
]
```

A small dot in the colour of a tone. The name is required: it is what a screen
reader says. Show it in text beside the dot too, or as a tooltip, for people who
cannot tell the colours apart. `pulse` sends rings out of the dot while something
is going on. With reduced motion it holds still. The rings ask for 20 frames a
second, and none while the dot is hidden or scrolled away.

## Empty states

```rust,ignore
empty_state("No orders yet")
    .icon(icons::INBOX)
    .description("Orders appear here once a customer places one.")
    .action(button("New order").primary().on_click(create))
```

For a list, page or search with nothing in it: say what would be there and what to
do. Tables and lists have `.empty(..)` to show one in place of their rows. Tell
"nothing yet" apart from "nothing matches", which wants a way to clear the filter.

## Segmented control

```rust,ignore
let period = signal("Week");
segmented(["Day", "Week", "Month"], period)
    .accessible_label("Period")
```

A few exclusive choices that are all worth showing. To the keyboard and to
assistive technology it is a radio group: one Tab stop, arrows to choose. Strings
show themselves. For your own type, say what to show with `.label(|p| p.name())`,
or with `.format_label(..)` if the text has to be built. For more than about five
choices, or long names, use `select`.

## Date ranges

```rust,ignore
let range = signal(None::<(SimpleDate, SimpleDate)>);
let today = SimpleDate::today();
date_range_picker(range)
    .label("Placed between")
    .presets([("Last 7 days", (today.add_days(-6), today))])
```

The first click in the calendar picks one end and the second the other, in either
order. The value is `None` until both are chosen. `min`, `max` and `disabled_if`
apply to both ends; disabled days may lie between them.
