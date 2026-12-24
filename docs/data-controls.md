# Keyed data controls

Use one model for a list, table and dropdown. The source is a writable signal containing a `Vec<T>`. Items can be non-cloneable. The selection is a signal containing `Option<K>`, where `K` is the value returned by your key function. Keys implement `Clone + Eq + Hash + 'static`.

| 0.3 API | 0.4 keyed alternative |
| --- | --- |
| `grid_view(columns, rows, selected_index)` | `table(rows, key).column_text(…).selected(selected_key)` |
| `list_box(selected_index, labels)` | `list(rows, key).label(…).selected(selected_key)` |
| `combo_box(selected_index, labels)` | `select(rows, key).label(…).selected(selected_key)` |
| `SelectionSet` of indices | `signal(Vec::<K>::new())` with `.selected_many(…)` on `list` and `select`, or a `HashSet` with `.multi_selection(…)` on `table` |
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
            .column_text("Product", |p| &p.name)
            .column("Stock", |p| format!("{} units", p.count))
            .column_width(120)
            .sort_by(|a, b| a.count.cmp(&b.count))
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
- Click a header to cycle through ascending, descending and original order. The default comparator orders numeric values before text and compares text case-insensitively. Use `.sort_by` after a column to compare actual model values. Drag a header divider to resize a column.
- On a table, use a `HashSet` signal with `.multi_selection` for Ctrl toggles and Shift ranges. Ranges follow the visible order. If you also bind `.selected`, it tracks the last addressed key.
- Use `.label` and `.column_text` for borrowed strings. Use `.format_label` and `.column` for computed strings. A table's first column supplies its row name by default. Override the name with `.label`.

## Interactive cells

```rust
use sagui::prelude::*;

fn editable_names(names: Signal<Vec<(u64, String)>>, editing: Signal<Option<u64>>) -> impl View {
    table(names, |item| item.0)
        .column_text("Name", |item| &item.1)
        .column_view("Action", move |item| {
            let id = item.0;
            button("Edit").on_click(move || editing.set(Some(id)))
        })
        .column_width(100)
        .row_height(42)
}
```

Use `.cell_view` after a text column to keep the formatted text for sorting and semantic queries while rendering a custom view. Cell builders borrow an item during construction. Capture its key for callbacks and look up the current model entry when the callback runs. Lists work differently: see [Lists](#lists).

Only visible custom cells are mounted. A source revision or scrolling an item out of view can unmount its content. Keep drafts and persistent state in a model keyed by identity. Selection and scrolling reuse the model index. A source change, header sort or filter dependency change rebuilds it.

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
- `.selected` takes one key. `.selected_many` takes a `Vec` in the order chosen.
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

In edition 2024 a returned `impl View` borrows from every reference argument unless it says otherwise. A cell or row helper takes the item by reference and its view must not borrow it, so add `+ use<>`:

```rust
use sagui::prelude::*;

struct Order {
    id: u64,
    customer: String,
    late: bool,
}

fn status(order: &Order) -> &'static str {
    if order.late { "Late" } else { "On time" }
}

// `+ use<>` says that the returned view borrows nothing from `order`.
fn status_cell(order: &Order) -> impl View + use<> {
    text(status(order)).bold()
}

fn orders(rows: Signal<Vec<Order>>) -> impl View {
    table(rows, |order| order.id)
        .column_text("Customer", |order| &order.customer)
        .column("Status", |order| status(order).to_owned())
        .cell_view(status_cell)
}
```

Without it, passing the helper to `cell_view` does not compile, with a mismatched types error about opaque types. A closure written directly in `cell_view` needs nothing extra.

## Verification

The [runnable example](../crates/sagui/examples/data_table.rs) exercises typed sorting, live filtering, insertion, removal and a detail pane. The [headless suite](../crates/sagui/tests/typed_data.rs) includes a 100,000-row model and checks that selection alone does not evaluate all the keys or rebuild realized cells.

```powershell
cargo run -p sagui --example data_table
cargo test -p sagui --features headless --example data_table
cargo test -p sagui --no-default-features --features "headless,locale-en" --test typed_data
```
