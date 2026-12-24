# Keyed data controls

Use one model for a list, table and dropdown. The source is a writable signal containing a `Vec<T>`. Items can be non-cloneable. The selection is a signal containing `Option<K>`, where `K` is the value returned by your key function. Keys implement `Clone + Eq + Hash + 'static`.

| 0.3 API | 0.4 keyed alternative |
| --- | --- |
| `grid_view(columns, rows, selected_index)` | `table(rows, key).columns([…]).selected(selected_key)` |
| `list_box(selected_index, labels)` | `list(rows, key).label(…).selected(selected_key)` |
| `combo_box(selected_index, labels)` | `select(rows, key).label(…).selected(selected_key)` |
| `SelectionSet` of indices | `signal(HashSet::<K>::new())` with `.multi_selection(…)` |
| `tree_view(selected_id, roots)` | [Typed trees and checkboxes](tree.md) |

The legacy constructors remain available for applications with index-based selection and for editable combo boxes.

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

- Choose immutable unique keys, such as a database ID. Duplicate keys panic with both source positions, even for filtered items. Display names may repeat.
- A filter or a sort changes display order only. A filtered-out key remains selected, so clearing the filter restores its highlight. Removing a key from the source clears its selection. Reloading the source in a single update keeps matching keys.
- Use `.label` for borrowed strings and `.format_label` for computed ones. A table names a row after its first text column.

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

**Columns.** `text` borrows from the item, `computed` takes a `String`, `number` aligns to the end, sorts by value and groups thousands the way the language does (use `.format` for years and ids), `view` builds any view and `check` is the selection box. A view cell has nothing to sort, copy or find by text until you give it `.sort_key`, `.sort_by` or `.as_text`. Titles can be signals. Give a column an `.id` when its title can change, because saved widths, order and sort use it.

**Sizes.** Columns share the width (`.flex`), or take `.width`, or `.auto_width()` from the header and the rows on screen, within `.min_width` and `.max_width`. When they do not fit, the table scrolls sideways; `.pin(Side::Left)` and `.pin(Side::Right)` keep a column in place. Drag a divider to resize and double click it to fit the content.

**Cells.** A `view` cell is built once and stays while its row does, so an input in it keeps the focus and the caret while data changes. It gets a `Row<T>`: read through `row.with(..)` inside a closure and the text follows the item. Cells scrolled out of view are dropped, so keep drafts in your model.

**Editing.** `.editor(..)` returns a `CellEditor`. Double click, Enter or F2 starts, Enter commits, Escape cancels and Tab goes to the next editable cell. `.validate` keeps the editor open with a message.

**State.** `table_state()` holds sort, widths, order and hidden columns. Read them to save them and set them to restore. A click on a header sorts, Shift adds a column. `.configurable_columns()` lets the user drag headers and hide columns from the header menu.

**Selection.** `.selected` for one key, `.selected_many` for a set, or `.selection` for a `TableSelection` that can say "everything that matches, except these", which is what Ctrl+A means on a remote source.

**Remote data.** Give `remote(..)` instead of a signal. The table asks for the rows on screen, shows placeholders and passes the sort in the query. `.sortable(true)` turns sorting on for a column the server sorts. `.loading`, `.empty` and `.failed` replace the built-in states. Column footers add up only the rows that are loaded.

**More.** `.row_heights` for rows of different heights, `.wrap()` for wrapped text, `.detail(..)` for a view that opens under a row, `.group_by(..)` for folding groups with totals, `.disabled_if`, `.row_lines()`, `.cell_navigation()` for a cell cursor, and `.scroll_handle(..)` to read or move the position and to reach a key.

**Keys.** Arrows, Home, End and Page Up and Down move; Shift extends and Ctrl moves without selecting. Space toggles, Ctrl+A selects all, Escape clears a multiple selection, Ctrl+C copies. Left and Right scroll, or open and close a detail or group. Up from the first row reaches the header: Enter sorts, Shift+Left and Right resize, Ctrl+Left and Right reorder, the menu key opens the column menu.

Coming from 0.4: `.column_text`, `.column`, `.column_view`, `.cell_view`, `.column_width` and `.sort_by` on the table are now `Column` values passed to `.columns`.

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

A list shows one column. Rows are a line of text from `.label` or `.format_label`, or a view of their own from `.item`. An `.item` view gets a `Row<T>`, a handle that reads the current item, so editing an item updates its row without building it again.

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
- `.selected` takes one key. `.selected_many` takes a `Vec` in the order chosen, and `.multi_selection` a `HashSet`.
- Up, Down, Page Up, Page Down, Home and End move the selection. Shift extends it, Ctrl moves without choosing, Space toggles, Ctrl+A selects all. Enter or a double click calls `.on_activate`. The menu key or Shift+F10 opens `.row_menu`.
- Rows take the theme's row height, or the height of their view. `.row_height` sets it per item and is called for every item when the data changes.
- `.group_by` headings stay at the top while their group scrolls.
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

## Text, empty lists and cell helpers

Plain cells and headers that do not fit their column end in an ellipsis. Sorting, accessible names and `by_text` in tests keep the whole string, while `drawn_texts()` reports the shortened one that was painted. Custom cell content starts where plain text starts and is centred vertically in the row. A dropdown with nothing to list opens one disabled "No items" row, in the current language. A custom locale can change it with `Message::NoItems`.

A list's `.row` builder borrows an item. In edition 2024 a returned `impl View` borrows from every reference argument unless it says otherwise, so a helper for it adds `+ use<>`:

```rust
use sagui::prelude::*;

// `+ use<>` says that the returned view borrows nothing from `name`.
fn name_row(name: &str) -> impl View + use<> {
    text(name.to_owned()).bold()
}
```

## Verification

The [runnable example](../crates/sagui/examples/data_table.rs) exercises typed sorting, live filtering, insertion, removal and a detail pane. The [headless suite](../crates/sagui/tests/typed_data.rs) includes a 100,000-row model and checks that selection alone does not evaluate all the keys or rebuild realized cells. [The table suite](../crates/sagui/tests/table.rs) drives every table behaviour.

```powershell
cargo run -p sagui --example data_table
cargo test -p sagui --features headless --example data_table
cargo test -p sagui --no-default-features --features "headless,locale-en" --test typed_data
```
