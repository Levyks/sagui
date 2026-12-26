# Drag and drop

Values can be dragged between views of one window, and files can be dropped from the
file manager, on the desktop and in a browser. `examples/drag_drop.rs` shows both.

## Between views

```rust
use sagui::prelude::*;

#[derive(Clone, Copy)]
struct Task(u32);

fn board() -> impl View {
    let done = signal(Vec::new());
    row![
        label("Write the report").draggable(|| Task(1)),
        label(move || format!("Done: {}", done.with(|d: &Vec<u32>| d.len())))
            .on_drop(move |task: Task, _| done.update(|d| d.push(task.0))),
    ]
}
```

The payload is any `'static` type, and a target takes it by naming that type. A newtype
such as `Task` keeps one kind of drag from landing where another belongs.

| Method, on every view | Does |
| --- | --- |
| `draggable(\|\| payload)` | Makes the view a source. The closure runs when a drag begins |
| `drag_effects(effects)` | What may happen to the payload. Default: only `MOVE` |
| `drag_preview(\|\| view)` | Replaces the chip with the view's accessible name or text |
| `on_drag_end(\|effect\| ..)` | `None` if cancelled or nothing took it. A source that moves removes the item here |
| `on_drop(\|value: T, info\| ..)` | Takes values of type `T`. `info.position` is relative to the view |
| `accept_drop(\|value: &T\| bool)` | Refuses some values. An outer target may then take them |
| `drop_effects(effects)` | What this target does. Default: all |
| `drop_highlight(false)` | No accent outline while a drop would work |
| `on_drag_over(\|over\| ..)` | For a hover look of your own |

A drag begins once the pointer moves 4 DIPs with the left button down, or after a
finger rests: for 0.4 seconds in a browser, as long as the system says on Android, and
half a second elsewhere. Say so on a page for phones. A plain click stays a click, and a quick swipe still
scrolls. Sliders, splitters, scroll bars and text inside a draggable view keep their
own presses. Escape, a cancelled touch and the window losing focus cancel the drag.

Ctrl (or Cmd) asks for a copy, Shift for a move and both for a link. Without keys, or
when the keys ask for something not allowed, the first of move, copy and link that
source and target share is used. A plus or an arrow by the pointer marks copy and link.

A view is never dropped into itself. The innermost target that takes the value wins.
A widget that drags one of the items it draws can let `on_drop` views inside itself
take it, with `DragSource::into_own_view`.

While a drag rests near the edge of a `scroll_viewer`, it scrolls, faster nearer the
edge.

### Keyboard

A drag has no keyboard form of its own. Give each one another way to do the same: a
button, a menu item or a shortcut. After a move that leaves focus where it was, say
what happened with `cx.announce("Write the report moved to Done")`, in the app's
language.

## Files from other applications

```rust
fn import(notes: RwSignal<Vec<String>>) -> impl View {
    // Dropped or chosen, the files are of one type.
    let add = move |files: Vec<system::PickedFile>| {
        for file in files {
            if let Ok(bytes) = file.read() {
                notes.update(|n| n.push(String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
    };
    let choose = move || {
        let picker = system::FilePicker::new().kinds([".txt"]).multiple();
        let _ = system::pick_files(picker, add);
    };
    drop_zone(col![
        text("Drop your notes here"),
        button("Choose files").on_click(choose),
    ])
    .accept_extensions(["txt"])
    .on_files(move |files, _| add(files))
}
```

`on_files` runs once for each drop, with all the files that were accepted and the place
they were dropped at. They are the `PickedFile`s that [`pick_files`](system.md) gives too:
`name()`, `mime()`, `size()` and `read()`. On a desktop `path()` says where the file is.
Reading a large file takes a while: there, do it on a thread of its own. The button is for
people who do not drag, and for phones.

`drop_zone` is outlined while files it would take are over it; `on_drag_over` and
`drop_highlight` work on it too. On a desktop `App::on_file_drop` still runs once per
file, wherever it was dropped, and a file nothing takes also reaches the root widget as
`Event::FileDropped`. Neither happens in a browser, where files have no path.

| Platform | Files dropped | Which view |
| --- | --- | --- |
| Windows | Yes | The one under the pointer, also while hovering |
| macOS | Yes | Unreliable, see below |
| Linux, X11 | Yes | The one under the pointer, also while hovering |
| Linux, Wayland | No | winit 0.30 has no file drop there |
| Browser | Yes, on a `drop_zone` | The one under the pointer, also while hovering |

winit 0.30 reports no pointer position with a file drop, and no pointer movement
arrives while another application drags over the window. On Windows sagui asks the
system for the pointer (every 30 ms while files hover, and at the drop), and on X11 the
server. On macOS it can only use where the pointer was last seen in the window, which is
usually where it left it or the top left corner. There, a window with one drop zone
should make that zone cover the whole window. X11 has been tried with a test program as
the source, not with a file manager.

In a browser a file has no path, and its content is in memory before `on_files` runs. A
folder cannot be read and is left out. Until the drop a browser tells only the kinds of
the files, so `accept_extensions` lights the zone up by those and decides by name at the
drop. With a `drop_zone` in the application, files dropped beside it do nothing; without
one the browser opens them, as on any page.

## Reordering

`on_reorder` lets the user move items. Tabs, tables, lists and trees have it.

```rust,ignore
keyed_tabs(rows, selected, key, title, page)
    .on_reorder(move |moved: Reorder<u32>| {
        rows.update(|rows| {
            moved.apply(rows, key);
        })
    })
```

The application owns the data, so the widget only reports the move: `moved` keys, a
`target` key and `DropEdge::Before` or `After`. Nothing changes until your list does,
and ignoring the call refuses the move. The new order comes back through the same
reactive list the widget reads, so a fixed `vec![tab_item(..)]` cannot be reordered.

Tabs move by dragging a header, after a long press with a finger, or with
Ctrl+Shift+PageUp and PageDown on the selected tab. The selection stays on the moved
tab, and a strip that overflows scrolls while a header is held near one of its ends.
A strip does not take headers from another.

Table rows move by dragging a row, after a long press with a finger, or with Alt+Up
and Alt+Down on the row under the cursor. A selected row takes the whole selection
with it, and `moved` lists it in the order shown; rows that were apart end up together.
A press on a check box, a detail arrow or a column header starts no row drag. The
table scrolls while rows are held near its top or bottom.

```rust,ignore
table(rows, |task| task.id)
    .columns(columns)
    .on_reorder(move |moved: Reorder<u32>| {
        rows.update(|rows| {
            moved.apply(rows, |task| task.id);
        })
    })
```

A table does not move rows while it is sorted, filtered to fewer rows, grouped or
remote, because what it shows is then not the order being changed. If your code can
make sense of a move there, ask for it with `.reorder_in_any_view(true)`: the target
and side are those on screen.

Lists work the same way, with the same keys and `.reorder_in_any_view`, and do not
move rows while filtered to fewer of them, grouped or remote. A list of your own views
with no `.label` announces "the item" for a single one. Dropdowns do not reorder.

With the opt-in on a grouped table or list, a drop into another group reports a row of
that group as the target: give the moved items that row's group as well as its place.
The edge between two groups can be crossed without passing a row. A group header takes
no drop. With the opt-in on a remote source, only rows that have arrived can be moved
or be a target, and a selection moves what of it has arrived.

Trees also take drops *into* a node (`DropEdge::Into`): on branches, or on any node
when `.can_drop` is set, which then decides every move.

```rust,ignore
tree(folders, |f| f.id)
    .children(|f| &f.children)
    .label(|f| &f.name)
    .can_drop(move |moved| moved.edge != DropEdge::Into || is_folder(moved.target))
    .on_reorder(move |moved| move_folders(folders, moved))
```

A node never goes into itself or under itself. A selection moves as its topmost nodes,
since each takes what is under it. Just below an open folder is the first place inside
it. Keys: Alt+Up and Alt+Down among siblings, Alt+Right into the sibling above and
Alt+Left out, after the parent. After a move into a closed folder, it opens. A tree
does not move nodes while a filter hides some, or when its source is remote.
`Reorder::apply` is for flat lists: a tree's data is nested, so apply the move yourself.
Children fetched by `load_children` are not part of your data, and a move among them
that only the loader knows of is not announced until the tree is given new items.

Screen readers are told the new position, in the app's language, once the list shows
it. A move your code ignores says nothing.

## Moving tabs between strips

For split groups, as in a code editor, connect the strips. `examples/split_tabs.rs`
is a complete one.

```rust,ignore
let link = tab_link(move |m: TabMove<u32>| {
    groups.update(|groups| {
        m.apply(groups, |file| *file);
    })
});
hsplitter(
    ratio,
    pane(0).on_reorder(..).linked(&link, 0),
    pane(1).on_reorder(..).linked(&link, 1),
)
```

`TabMove` has the `key`, the strips it goes `from` and `to`, and `at`: the neighbour
and the side, or `None` for an empty strip. It is reported once and nothing changes
until your data does. `apply` works on one `Vec` for each strip, by position. If strips
can be removed, positions shift: name each strip by an id that stays with it, and use
`take_from` and `insert_into`. Neither loses or duplicates an item: `apply` returns
`false`, and `insert_into` gives the item back, when the target already has the key.

After a move your data shows, the other strip selects the tab and takes the focus. A
move you ignore changes nothing. Moves inside one strip are not reported to the link:
they are `on_reorder`'s, and without it a drop in the tab's own strip does nothing.
Only strips of the same link take each other's tabs. An empty strip keeps its height
and takes a tab.

| Way | How |
| --- | --- |
| Pointer | Drag a header onto the other strip |
| Finger | The same, after a long press |
| Keyboard | Ctrl+Alt+PageDown and PageUp (Cmd+Option on macOS) on the selected tab: to the end of the next or previous strip |
| Screen reader | "Move to the next tab group" and "Move to the previous tab group" on a tab |

Next and previous follow reading order on screen, top to bottom and then left to
right. A strip that is hidden or disabled is passed over. The actions are offered when
there is another strip in that direction, even a hidden one, and then do nothing if
none there is visible.

**Splitting.** A dragged tab carries a `TabDrag`, with its `key` and the strip it is
`from`, which your own drop targets read, on its own page too:

```rust,ignore
edge.on_drop(move |tab: TabDrag<u32>, info| split(tab.key, tab.from))
```

**State.** The page of a moved tab is built again in the other strip, so linked strips
need `keyed_tabs` or `tab_factory_item`; `tab_item` cannot rebuild its page. Your
signals are kept. What lives only in the page's widgets starts over, such as scroll
positions, undo history, a text cursor and which expanders are open. The other pages
of both strips are kept. Strips may be built again with a move, for instance when a
splitter comes or goes, as long as each keeps its id.

When the selected tab leaves a strip, or is closed, the tab that took its place is
selected, or the last one if it was at the end.

## Widgets that handle their own rows

A widget that draws many items itself uses events in place of the modifiers. Call
`tree.use_drag_and_drop()` when it is built, so that long presses reach it, and
`tree.use_file_drop()` for files.

1. On `Event::PointerDown`, call
   `cx.start_drag(DragSource::new(RowDrag { .. }).label("3 invoices"))`. The drag
   begins only if the pointer then moves. For touch, call it from `Event::LongPress`,
   where it begins at once. Keep the payload a type of your own that names the widget,
   so two lists do not take each other's rows by accident.
2. On `Event::DragOver`, look at `drag.data.get::<RowDrag>()`, find the row under
   `drag.pos` and the edge with `drop_edge(y, row, into)`, then call
   `cx.allow_drop(drag.effect)`. Return `Propagation::Stop` without allowing to refuse,
   for example a tree node dropped under itself.
3. Paint the mark with `paint_drop_mark(cx, row, edge)`, and clear it on
   `Event::DragLeave`.
4. On `Event::Drop`, `drag.data.take::<RowDrag>()` and move the rows.
5. On `Event::DragScroll`, scroll and return `Propagation::Stop`:
   `if let Some(next) = event.drag_scroll(viewport, offset, max_offset)`.

The source widget also gets `Event::DragStart` and `Event::DragEnd`. A virtualised row
that scrolls out of view does not end the drag.

## To and from other applications

Investigated for the desktop with winit 0.30 and `windows-sys`. Only files coming in work, as
above. Nothing else is shipped.

| Direction | What | State |
| --- | --- | --- |
| In | Files | Windows, macOS, X11 and browsers. Not Wayland |
| In | Text, HTML, images, links | Nowhere. winit ignores them; on Windows the cursor shows that they are refused |
| Out | Anything, files or text | Nowhere. winit has no way to start a system drag |

What it would cost, without new dependencies where possible:

- **Windows, in.** winit registers its own `IDropTarget`. It would have to be turned off
  (`with_drag_and_drop(false)`) and replaced by a COM object written by hand that reads
  `CF_UNICODETEXT` and `CF_HDROP` and reports the position it is given. About 300 lines
  of `unsafe` code, plus the `Win32_System_Com` and `Win32_System_Ole` features.
  This would also fix positions and cursor feedback for files.
- **Windows, out.** `DoDragDrop` with hand written `IDataObject` and `IDropSource`,
  about 400 more lines of `unsafe` code. It runs its own modal loop, so it must be
  started from outside event handling.
- **macOS.** `NSDraggingSource` and `NSDraggingDestination` on winit's view, through
  `objc2`: a new direct dependency and a comparable amount of code.
- **Linux.** The XDND protocol by hand for X11, and `wl_data_device` for Wayland on
  winit's connection. Two implementations, the largest of the three.

Copy and paste already carries text between applications everywhere.

## Testing

`ui.button("A").drag_to(point)` presses, moves in steps and releases.
`ui.by_test_id("target").center()` gives the point. `press_at`, `move_to` and
`release_at` hold a drag midway, `drag_with_modifiers` holds keys, and
`hover_files`, `drop_files` and `cancel_files` stand in for the file manager. They take
paths, or `PickedFile::from_bytes(..)` for contents without a file on disk.
