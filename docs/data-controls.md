# Keyed data controls

Use one model for a list, table and dropdown. The source is a writable signal containing a `Vec<T>`. Items can be non-cloneable. The selection is a signal containing `Option<K>`, where `K` is the value returned by your key function. Keys implement `Clone + Eq + Hash + 'static`.

| 0.3 API | 0.4 keyed alternative |
| --- | --- |
| `grid_view(columns, rows, selected_index)` | `table(rows, key).column_text(…).selected(selected_key)` |
| `list_box(selected_index, labels)` | `list(rows, key).label(…).selected(selected_key)` |
| `combo_box(selected_index, labels)` | `select(rows, key).label(…).selected(selected_key)` |
| `SelectionSet` of indices | `signal(Vec::<K>::new())` with `.selected_many(…)` on `list` and `select`, or a `HashSet` with `.multi_selection(…)` on `table` |
| `tree_view(selected_id, roots)` | [Typed trees and checkboxes](tree.md) |

Use `select` instead of `combo_box` in new code: it searches, shows several choices and can create items. The legacy constructors remain for applications with index-based selection.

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
- A filter or a sort changes display order only. A filtered-out key remains selected, so clearing the filter restores its highlight. On a list or table, removing a key from the source clears its selection; a select keeps it. Reloading the source in a single update keeps matching keys.
- Click a header to cycle through ascending, descending and original order. The default comparator orders numeric values before text and compares text case-insensitively. Use `.sort_by` after a column to compare actual model values. Drag a header divider to resize a column.
- On a table, use a `HashSet` signal with `.multi_selection` for Ctrl toggles and Shift ranges. Ranges follow the visible order. If you also bind `.selected`, it tracks the last addressed key.
- Use `.label` and `.column_text` for borrowed strings. Use `.format_label` and `.column` for computed strings. A table's first column supplies its row name by default. Override the name with `.label`.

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

A `remote` source gets the search text in `Query::text` and answers through a `Reply`, from any thread. It waits `.debounce` after typing, asks nothing below `.min_chars`, ignores late answers and loads the next page as the end comes near. A dropped reply is a failure, shown with a Retry button (Enter presses it). Keys must be unique across pages.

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

With an async runtime, spawn on its handle instead. The reply is `Send`:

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

The [runnable example](../crates/sagui/examples/select.rs) has all four shapes and tests a slow source that fails.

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

Plain cells and headers that do not fit their column end in an ellipsis. Sorting, accessible names and `by_text` in tests keep the whole string, while `drawn_texts()` reports the shortened one that was painted. Custom cell content starts where plain text starts and is centred vertically in the row. A list or dropdown with nothing to show says "No items", in the current language. A custom locale can change it with `Message::NoItems`.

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
cargo run -p sagui --example select
cargo test -p sagui --features headless --example select
cargo test -p sagui --features headless --example data_table
cargo test -p sagui --no-default-features --features "headless,locale-en" --test typed_data
```
