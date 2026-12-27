# Keyed data controls

Use one model for a list, table and dropdown. The source is a writable signal containing a `Vec<T>`. Items can be non-cloneable. The selection is a signal containing `Option<K>`, where `K` is the value returned by your key function. Keys implement `Clone + Eq + Hash + 'static`.

The controls of 0.4 that selected by position are gone; see [moving from the index controls](migrating-to-0.5.md). For trees, see [typed trees and checkboxes](tree.md).

## One source, three presentations

```rust
use sagui::prelude::*;

struct Product {
    id: u64,
    name: String,
    count: u32,
}

fn inventory(products: Signal<Vec<Product>>) -> impl View {
    let selected = signal(None::<u64>);
    let available = signal(false);
    col![
        select(products, |p| p.id)
            .label(|p| &p.name)
            .accessible_label("Product")
            .placeholder("Choose a product")
            .selected(selected),
        checkbox("In stock only", available),
        table(products, |p| p.id)
            .columns([
                Column::text("Product", |p: &Product| &p.name),
                Column::computed("Stock", |p: &Product| format!("{} units", p.count))
                    .width(120)
                    .sort_by(|a, b| a.count.cmp(&b.count)),
            ])
            .filter(move |p| !available.get() || p.count > 0)
            .selected(selected)
            .flex(1),
        list(products, |p| p.id)
            .format_label(|p| format!("{} ({})", p.name, p.count))
            .height(140)
            .selected(selected),
    ]
    .gap(12)
}
```

- Choose immutable unique keys, such as a database ID. With many thousands of rows a number is much faster than a text, because all keys are read again after a change of the rows. Display names may repeat.
- Rows with the same key are a mistake, but no row is hidden and nothing ends: each shows its own item. Selection counts for all of them, `scroll_to_key` takes the first, and neither they nor a row next to them can be reordered. A debug build says once for each control, on standard error, which rows and where the control was made, the inspector lists it, and a headless test fails unless it is built with `allow_repeated_keys()`. An item of a remote page with a key that is there already replaces that row.
- A filter or a sort changes display order only. A filtered-out key remains selected, so clearing the filter restores its highlight. On a list or table, removing a key from the source clears its selection; a select keeps it. Reloading the source in a single update keeps matching keys.
- Use `.label` for borrowed strings and `.format_label` for computed ones. A `select`, `segmented` or `radio_group` of strings needs neither. A table names a row after its first text column.

## Table

A table is a list of `Column` values. The same column works for reading, sorting, copying, tooltips and tests.

```rust
use sagui::prelude::*;

struct Order {
    id: u64,
    customer: String,
    total: f64,
    late: bool,
}

fn money(value: f64) -> String {
    format!("$ {value:.2}")
}

fn orders(rows: Signal<Vec<Order>>, open: Signal<Option<u64>>) -> impl View {
    let state = table_state();
    table(rows, |o| o.id)
        .columns([
            Column::check(),
            Column::text("Customer", |o: &Order| &o.customer)
                .id("customer")
                .flex(2),
            Column::number("Total", |o: &Order| o.total)
                .format(money)
                .footer(|rows| money(rows.map(|o| o.total).sum())),
            Column::view("Status", |row: Row<Order>| {
                text(move || row.with(|o| if o.late { "Late" } else { "On time" }.to_owned()))
            })
            .sort_key(|o| o.late)
            .as_text(|o| if o.late { "Late" } else { "On time" }.to_owned()),
        ])
        .state(state)
        .on_activate(move |id| open.set(Some(id)))
        .row_menu(move |o: &Order| {
            let id = o.id;
            vec![MenuItem::action("Open", move |_| open.set(Some(id)))]
        })
        .configurable_columns()
        .copy_headers()
        .flex(1)
}
```

**Columns.** `text` borrows from the item, `computed` takes a `String`, `number` aligns to the end, sorts by value and groups thousands the way the language does (use `.format` for years and ids), `date` takes a `SimpleDate` or `Option<SimpleDate>`, writes it in the short form of the language and sorts by the calendar (`.format_date` writes it your way), `view` builds any view and `check` is the selection box. A view cell has nothing to sort, copy or find by text until you give it `.sort_key`, `.sort_by` or `.as_text`. A view in a cell is as narrow as the cell: its texts are cut with an ellipsis or, with `.wrap()` on the column, wrap and make the row taller. Titles can be signals. Give a column an `.id` when its title can change, because saved widths, order and sort use it.

**Sizes.** Columns share the width (`.flex`), or take `.width`, or `.auto_width()` from the header and the rows on screen, within `.min_width` and `.max_width`. When they do not fit, the table scrolls sideways; `.pin(Side::Left)` and `.pin(Side::Right)` keep a column in place. Drag a divider to resize and double click it to fit the content. `.hide_below(width)` leaves a column out while the table is narrower than that. Such a column is also out of the keyboard order, of what is copied and of the column menu, but a sort by it stays, and one column always shows.

**Cells.** A `view` cell is built once and stays while its row does, so an input in it keeps the focus and the caret while data changes. It gets a `Row<T>`: read through `row.with(..)` inside a closure and the text follows the item. Cells scrolled out of view are dropped, so keep drafts in your model.

**Editing.** `.editor(..)` returns a `CellEditor`. Double click, Enter or F2 starts, Enter commits, Escape cancels and Tab goes to the next editable cell. `.validate` keeps the editor open with a message.

**State.** `table_state()` holds sort, widths, order and hidden columns. Read them to save them and set them to restore. A click on a header sorts, Shift adds a column. `.configurable_columns()` lets the user drag headers and hide columns from the header menu.

**Selection.** `.selected` for one key, `.selected_many` for a set, or `.selection` for a `TableSelection` that can say "everything that matches, except these", which is what Ctrl+A means on a remote source.

**Remote data.** Give `remote(..)` instead of a signal. The table asks for the rows on screen, shows placeholders and passes the sort in the query. `.sortable(true)` turns sorting on for a column the server sorts. `.loading`, `.empty` and `.failed` replace the built-in states. Column footers add up only the rows that are loaded.

**More.** `.row_heights` for rows of different heights, `.wrap()` for wrapped text, `.detail(..)` for a view that opens under a row, `.group_by(..)` for folding groups with totals, `.disabled_if`, `.row_lines()`, `.cell_navigation()` for a cell cursor, and `.scroll_handle(..)` to read or move the position and to reach a key.

**Keys.** Arrows, Home, End and Page Up and Down move; Shift extends and Ctrl moves without selecting. Space toggles, Ctrl+A selects all, Escape clears a multiple selection, Ctrl+C copies. Left and Right scroll, or open and close a detail or group. Up from the first row reaches the header: Enter sorts, Shift+Left and Right resize, Ctrl+Left and Right reorder, the menu key opens the column menu.

**Rows that open something.** `.on_activate` runs on a double click or Enter. Add `.activate_on_click()` to run it on one click or tap, with a hand cursor over the rows. The click also selects the row. A press on a button, link, check box or field inside a row does only that. A drag, a Ctrl or Shift click, the check and chevron columns and disabled rows do not activate, and a double click activates once.

**On a page.** `.max_rows(n)` makes the table as tall as its rows, up to `n` of them, and then it scrolls. The header, footer and sideways scroll bar are on top of that, a group header counts as a row, and an empty table is tall enough for what it says. `.frameless()` removes the border, background and corners, for a table inside a card. The highlight of a row fills it from edge to edge: `.edge_padding(8.0)` keeps the text away from the edges without a gap in the highlight, and `.corner_radii((0.0, 0.0, 11.0, 11.0))` rounds it where the table ends in the round corners of the card. A wheel turn over a table that cannot scroll that way moves the page around it.

**Looks of one table.** `.header_style(TextStyle { .. })` sets the text of the column titles and `.cell_padding(px)` the space left and right inside cells, without a theme change. `.row_tone(|item| ..)` tints single rows with a `BadgeTone`; selection and hover stay visible. Say the same in a cell too, since colour is not enough on its own.

```rust
use sagui::prelude::*;

fn consumers(rows: Signal<Vec<(u32, u32)>>, open: Signal<Option<u32>>) -> impl View {
    table(rows, |c| c.0)
        .columns([
            Column::number("Consumer", |c: &(u32, u32)| c.0),
            Column::number("Used", |c: &(u32, u32)| c.1),
        ])
        .on_activate(move |id| open.set(Some(id)))
        .activate_on_click()
        .row_tone(|c| (c.1 >= 100).then_some(BadgeTone::Warning))
        .max_rows(8)
        .frameless()
}
```

Coming from 0.4: `.column_text`, `.column`, `.column_view`, `.cell_view`, `.column_width` and `.sort_by` on the table are now `Column` values passed to `.columns`.

## Select

`select(rows, key)` is a field that opens the list. The value is a signal of `Option<K>`, or of `Vec<K>` with `.selected_many`.

```rust
use sagui::prelude::*;

struct Country {
    code: u32,
    name: String,
    region: String,
}

fn address(countries: Signal<Vec<Country>>, chosen: Signal<Option<u32>>) -> impl View {
    select(countries, |c| c.code)
        .label(|c| &c.name)
        .group_by(|c| c.region.clone())
        .field_label("Country")
        .placeholder("Choose a country")
        .search()
        .clearable()
        .required()
        .selected(chosen)
}
```

- `.label` names the items; `.field_label` is the caption of the control. `.hint`, `.required`, `.validate`, `.validate_async`, `.validation_error` and `.on_change` work as on text inputs, and the select joins a `form`.
- A chosen key stays when its item is filtered out, removed or not loaded yet. The field shows the label it had, or `.missing_label(|key| ..)`, or "…".
- `.search()` types in the field itself and ignores case and accents. `.search_by` replaces the rule for local items.
- `.clearable()` adds a button and the Delete key. `.disabled_if` lists items that cannot be chosen.
- `.allow_custom(|text| Some(key))` offers "Create “text”". Add the item to your source in `.on_change`.
- `.empty`, `.loading` and `.failed(|message, retry| ..)` replace the dropdown's default states.
- `.option(|row, state| ..)` draws the rows and `.value_view(|row| ..)` the closed field. Keep `.label` next to them: it is what typing, search and screen readers use.

### Keys

| Key | Closed | Open |
| --- | --- | --- |
| Enter, Space, Up, Down, Alt+Down, F4 | Opens | Enter chooses; Space chooses without `.search()` |
| Letters | Opens at the matching item, or starts a search | Moves to the match, or searches |
| Escape, Tab, Alt+Up, F4 | | Closes without choosing |
| Delete | Clears, with `.clearable()` | |
| Backspace | With chips: highlights the last, then removes it | The same while the search text is empty |

### Several choices

```rust
use sagui::prelude::*;

fn labels(tags: Signal<Vec<String>>, chosen: Signal<Vec<String>>) -> impl View {
    select_of(tags)
        .field_label("Tags")
        .search()
        .select_all()
        .max_selected(5)
        .selected_many(chosen)
        .validate(|tags| (!tags.is_empty()).then_some(()).ok_or("Add a tag"))
}
```

The choices are chips in the order chosen, on up to `.max_chip_rows(2)` rows, then "+3". Call `.selected_many` before `.validate`, `.required` and `.on_change`, which then receive the `Vec`. The dropdown stays open while choosing. `.select_all()` covers what the search shows.

### Items that describe themselves

`select_of(rows)` takes items implementing `Choice`: a key and a label, and optionally disabled, a group and a description. Strings and integers already do. An enum needs a few lines and no derive:

```rust
use sagui::prelude::*;
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Priority {
    Low,
    High,
}

impl Choice for Priority {
    type Key = Priority;

    fn key(&self) -> Priority {
        *self
    }

    fn label(&self) -> Cow<'_, str> {
        match self {
            Priority::Low => "Low".into(),
            Priority::High => "High".into(),
        }
    }
}

fn priority(value: Signal<Option<Priority>>) -> impl View {
    select_of(signal(vec![Priority::Low, Priority::High]))
        .field_label("Priority")
        .selected(value)
}
```

### Remote items

A `remote` source gets the search text in `Query::text` and answers through a `Reply`, from any thread. It waits `.debounce` after typing, asks nothing below `.min_chars`, ignores late answers and loads the next page as the end comes near. A dropped reply is a failure, shown with a Retry button (Enter presses it). A key that comes again on a later page updates the row it already has.

A `select` asks for nothing until it is first opened or typed in, so a form full of them sends no requests by being shown (`list`, `table` and `tree` load at once: their rows are on screen). Until then a chosen key shows `.missing_label`, or "…". For a short list whose labels should show from the start, `remote(..).preload()` asks at once.

Reopening shows what was loaded, without a request and with the same pages; a search is dropped when the list closes, so opening after one asks for the unfiltered list again. Nothing expires by itself: to reload, read a signal in the loader and change it. A failed load stays, with its Retry button, until retried.

```rust
use sagui::{
    prelude::*,
    widgets::{Query, Reply, remote},
};
use std::thread;

fn fetch(query: &Query) -> Result<Vec<String>, String> {
    Ok(vec![format!("{} {}", query.text, query.offset)])
}

fn people(value: Signal<Option<String>>) -> impl View {
    let source = remote(|query: Query, reply: Reply<String>| {
        thread::spawn(move || match fetch(&query) {
            Ok(found) => reply.page(found, false),
            Err(error) => reply.fail(error),
        });
    })
    .min_chars(2);
    select_of(source)
        .field_label("Owner")
        .search()
        .selected(value)
}
```

A test calls a loader with a `Query` of its own: `Query::default()` is the first page of 50 rows, and `.text("ad").sort(Sort::new("name").descending())` changes it.

With an async runtime, spawn on its handle instead. The reply is `Send`, and [this example](../examples/select_async.rs) does it with tokio:

```rust,ignore
let runtime = tokio::runtime::Handle::current();
let source = remote(move |query: Query, reply: Reply<Person>| {
    runtime.spawn(async move {
        match client.people(&query.text, query.offset).await {
            Ok(page) => reply.page(page.items, page.has_more),
            Err(error) => reply.fail(error.to_string()),
        }
    });
});
```

### Testing

In `sagui-headless`, `ui.select(..)` finds a select by its caption:

```rust,ignore
ui.select("Country").search("bra").choose("Brazil");
ui.select("Country").expect_value("Brazil");
ui.select("Tags").remove("design").expect_values(&["docs"]);
```

The [runnable example](../examples/select.rs) has all four shapes and tests a slow source that fails.

## Suggestions under a text input

`.suggestions(source)` on `text_input` lists matching items while the user types. The text stays free: the value is the text, not a key. The source is what `select_of` takes, so strings or a `Choice`, local or `remote`.

The list stays closed when all it could offer is the text exactly as typed; Down
opens it all the same. A text that differs only in case or accents is still
offered, since taking it changes the text.

```rust
use sagui::prelude::*;

fn address(city: Signal<String>) -> impl View {
    let cities = signal(vec!["Porto", "Recife", "Santos"]);
    text_input(city).label("City").suggestions(cities)
}
```

Arrow keys enter the list and Enter or a click takes the suggestion, which counts as the user's change and can be undone. With nothing highlighted, Enter submits as usual. Escape closes the list and keeps the text; Tab moves on without taking anything. Down opens a closed list. A remote source is asked once something is typed and typing pauses; empty text asks nothing unless Down opens the list.

## Interactive cells

```rust
use sagui::prelude::*;

fn editable_names(names: Signal<Vec<(u64, String)>>, editing: Signal<Option<u64>>) -> impl View {
    table(names, |item| item.0)
        .columns([
            Column::text("Name", |item: &(u64, String)| &item.1),
            Column::view("Action", move |row: Row<(u64, String)>| {
                button("Edit").on_click(move || editing.set(row.try_with(|item| item.0)))
            })
            .width(100),
        ])
        .row_height(42)
}
```

## Lists

A list shows one column. Lists, tables, trees and selects take a signal, a `remote` source, or a plain `Vec` or array that does not change. Rows are a line of text from `.label` or `.format_label`, or a view of their own from `.item`. An `.item` view gets a `Row<T>`, a handle that reads the current item, so editing an item updates its row without building it again.

```rust
use sagui::prelude::*;

struct Device {
    id: u64,
    name: String,
    site: String,
    retired: bool,
}

fn devices(rows: Signal<Vec<Device>>, picked: Signal<Vec<u64>>) -> impl View {
    list(rows, |d| d.id)
        .label(|d| &d.name)
        .item(|row| {
            col![
                label(move || row.with(|d| d.name.clone())),
                label(move || row.with(|d| d.site.clone())),
            ]
        })
        .group_by(|d| d.site.clone())
        .separators()
        .disabled_if(|d| d.retired)
        .selected_many(picked)
        .on_activate(|id| println!("open {id}"))
        .row_menu(|d| {
            let name = d.name.clone();
            vec![MenuItem::action("Print name", move |_| println!("{name}"))]
        })
}
```

- Keep `.label` next to `.item`: it is the row's accessible name and what typing searches.
- `.selected` takes one key. `.selected_many` takes a `Vec` in the order chosen.
- Up, Down, Page Up, Page Down, Home and End move the selection. Shift extends it, Ctrl moves without choosing, Space toggles, Ctrl+A selects all. Enter or a double click calls `.on_activate`. `.activate_on_click()` calls it on one click or tap, as in a table. The menu key or Shift+F10 opens `.row_menu`.
- Rows take the theme's row height, or the height of their view. `.row_height` sets it per item and is called for every item when the data changes.
- `.group_by` headings stay at the top while their group scrolls.
- `.group_by(..)` adds sticky headings. `.collapsible_groups()` lets them close their group: click a heading, or reach it with Up and Down and use Left, Right, Enter or Space. All start open, the list keeps which are closed by group name, and rows selected inside stay selected. A `.filter(..)` leaves closed groups closed.
- `.filter_text(query)` shows the labels that have every word of the query, in any order, ignoring case and accents, and marks a match; with a `remote` source the text is sent to the loader as `Query::text`. While there is text, closed groups show their matches, and they close again after. It applies together with `.filter`.
- `table(..).filter_text(query)` does the same over its text, computed, number, date and `as_text` columns. For a filter of your own, `sagui::search::matches_words(text, query)` matches the same way and `sagui::search::fold(text)` gives the compared form.
- A `remote` source loads the next page as the end comes near. `.empty`, `.loading` and `.failed` replace the localized defaults.
- `.scroll_handle` reads and moves the position, and `scroll_to_key` reveals an item.

## Virtual lists and grids

`virtual_list` and `virtual_grid` show any view for thousands of items and build only those in sight. The first argument is a count, and then the view gets an index, or a source (a `Vec` signal, a memo or a `remote`), and then it gets a `Row<T>`.

```rust
use sagui::prelude::*;

fn lines() -> impl View {
    virtual_list(100_000usize, |i| label(format!("Line {i}")))
}

fn photos(names: Signal<Vec<(u64, String)>>) -> impl View {
    virtual_grid(names, 120.0, 80.0, |photo| {
        label(move || photo.with(|p| p.1.clone()))
    })
    .key(|p| p.0)
}
```

A view that scrolls out of sight is dropped, and its state goes with it: focus, a half typed draft, an open section. Keep what must last in your model, by key. Without `.key`, views are told apart by position, so set it when items are inserted or removed. `.item_size` fixes the length of every item, which is cheaper than measuring, and `.horizontal()` lays them side by side.

## When there is nothing to show

`list`, `table`, `tree`, `virtual_list` and `virtual_grid` take a view to show in place of the rows. Without one, a list, table or tree says "No items".

```rust
use sagui::prelude::*;

fn tasks(tasks: Signal<Vec<String>>) -> impl View {
    virtual_list(tasks, |task: Row<String>| text(move || task.with(String::clone)))
        .key(String::clone)
        .empty(|| text("Nothing to do"))
}
```

## Live data

For rows that keep arriving, such as a log or a message stream. `list`, `table` and `virtual_list` work the same way.

**What is on screen stays.** Rows inserted above, or removed from the front, do not move what is being read. If the first row in sight is removed, the next one that is left stays where it was. A view at the very top stays at the top, so a feed with the newest rows first shows what came in. This needs keys: a `virtual_list` of a `Vec` signal or a count without `.key` tells rows apart by position and cannot hold them.

**Following the end.** `.follow_end(true)` starts at the end and stays there while rows arrive. Scrolling up, by wheel, finger, keyboard or scroll bar, stops it. Coming back to the end, or `scroll_to_bottom()`, starts it again. It also starts again when everything fits in the view.

**What is new.** A `ScrollHandle` tells whether the view is at its end with `at_end()`, and with `unseen()` how many rows arrived below what the user has seen.

```rust
use sagui::prelude::*;

fn log(lines: RwSignal<Vec<(u64, String)>>) -> impl View {
    let at = scroll_handle();
    col![
        list(lines, |line| line.0)
            .label(|line| &line.1)
            .follow_end(true)
            .scroll_handle(at)
            .flex(1),
        button(move || format!("{} new messages", at.unseen()))
            .on_click(move || at.scroll_to_bottom())
            .visible(move || at.unseen() > 0),
    ]
}
```

To keep the last 10,000 lines, push and drain in the same update:

```rust
use sagui::prelude::*;

fn add(lines: RwSignal<Vec<(u64, String)>>, more: Vec<(u64, String)>) {
    lines.update(|lines| {
        lines.extend(more);
        let extra = lines.len().saturating_sub(10_000);
        lines.drain(..extra);
    });
}
```

`unseen()` counts in the order of the source, so it means little in a sorted or grouped table.

**A short list on a page.** `.max_rows(n)` makes a list as tall as its rows, up to `n` of them, and `.frameless()` removes its border, background and corners, as on a table. A group header counts as a row.

## Text, empty lists and cell helpers

Plain cells and headers that do not fit their column end in an ellipsis. Sorting, accessible names and `by_text` in tests keep the whole string, while `drawn_texts()` reports the shortened one that was painted. Custom cell content starts where plain text starts and is centred vertically in the row. A list or dropdown with nothing to show says "No items", in the current language. A custom locale can change it with `Message::NoItems`.

A tree's `.row` builder borrows an item. In edition 2024 a returned `impl View` borrows from every reference argument unless it says otherwise, so a helper for it adds `+ use<>`:

```rust
use sagui::prelude::*;

// `+ use<>` says that the returned view borrows nothing from `name`.
fn name_row(name: &str) -> impl View + use<> {
    text(name.to_owned()).bold()
}
```

## Verification

The [runnable example](../examples/data_table.rs) exercises typed sorting, live filtering, insertion, removal and a detail pane. The [headless suite](../tests/typed_data.rs) includes a 100,000-row model and checks that selection alone does not evaluate all the keys or rebuild realized cells. [The table suite](../tests/table.rs) drives every table behaviour.

```powershell
cargo run -p sagui --example data_table
cargo run -p sagui --example select
cargo test -p sagui --features headless --example select
cargo test -p sagui --features headless --example data_table
cargo test -p sagui --no-default-features --features "headless,locale-en" --test typed_data
```
