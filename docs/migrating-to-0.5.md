# Moving from the index controls to 0.5

`combo_box`, `list_box`, `grid_view` and `tree_view` are replaced by `select`, `list`, `table` and `tree`. The new controls share one idea: your items stay yours, each has a key, and selections are keys rather than positions. Sources are signals or memos of a `Vec`, or a `remote` loader. A fixed list of strings becomes `signal(vec![…])`.

Keys must be unique. If labels repeat, give each item an id: `labels.into_iter().enumerate()` and use `.0` as the key.

The code here is compiled and run by `crates/sagui/tests/migration_05.rs`. The few things that work differently are listed [at the end](#what-is-not-the-same).

## `combo_box` to `select`

| Old | New |
| --- | --- |
| `combo_box(index, labels)` | `select(source, key).label(…).selected(key)`, or `select_of(strings).selected(value)` |
| `index: usize`, always chosen | `Option<K>`; start with `Some(key)` for the same look, or set `.placeholder(…)` |
| labels as `IntoReactive<Vec<String>>` | a signal or memo; a closure becomes `Memo::new(…)` |
| `.width(w)` | `.width(w)` |
| `.editable(true)` | `.search()`: typing filters, Enter chooses the highlighted match. Leaving the field does not choose a fully typed name. |
| `.item_formatter(\|index, label\| …)` | `.format_label(\|item\| …)`; put a position in the item if the text needs it |

```rust
// 0.4
fn before(chosen: Signal<usize>) -> impl View {
    combo_box(chosen, names())
        .item_formatter(|_, name| format!("Fruit: {name}"))
        .editable(true)
        .width(220)
}

// 0.5
fn after(chosen: Signal<Option<u32>>) -> impl View {
    select(fruits(), |f| f.id)
        .label(|f| &f.name)
        .format_label(|f| format!("Fruit: {}", f.name))
        .search()
        .selected(chosen)
        .width(220)
}
```

## `list_box` to `list`

| Old | New |
| --- | --- |
| `list_box(index, labels)` | `list(source, key).label(…).selected(key)` |
| `.row_height(h)` | `.row_height(move \|_\| h)`; without it, rows follow the theme |
| `.row_heights(\|index, label\| …)` | `.row_height(\|item\| …)` |
| `.size(w, h)` | `.size(w, h)` |
| `ItemsSelectionMode::None` | bind neither `.selected` nor `.selected_many` |
| `ItemsSelectionMode::Single` | `.selected(…)` |
| `ItemsSelectionMode::Extended` | `.selected_many(…)`: Ctrl toggles, Shift takes a range |
| `ItemsSelectionMode::Multiple` (a click toggles) | `.selected_many(…)` with `.checkboxes()`: a click, tap or Space ticks a row, Shift takes a range |
| `.multi_selection(SelectionSet)` | `.selected_many(HashSet)` or `.selected_many(Vec)`; `.selected(…)` beside it follows the last chosen key, the old `primary` |
| `.row_painter(\|cx, index, label, rect, selected, hovered\| …)` | `.item(\|row\| …)` with any view, such as `custom_paint`. The list paints selection and hover behind it. The view is not told about hover; for selection, read your own signal. |

```rust
// 0.4
fn before(chosen: Signal<Option<usize>>) -> impl View {
    list_box(chosen, signal(names()))
        .row_heights(|index, _| if index == 1 { 48.0 } else { 28.0 })
        .size(240, 200)
}

// 0.5
fn after(chosen: Signal<Option<u32>>) -> impl View {
    list(fruits(), |f| f.id)
        .label(|f| &f.name)
        .row_height(|f| if f.big { 48.0 } else { 28.0 })
        .selected(chosen)
        .size(240, 200)
}
```

Several rows:

```rust
// 0.4
fn multi_before(chosen: Signal<SelectionSet>) -> impl View {
    list_box(signal(None), signal(names())).multi_selection(chosen)
}

// 0.5
fn multi_after(chosen: Signal<HashSet<u32>>) -> impl View {
    list(fruits(), |f| f.id)
        .label(|f| &f.name)
        .selected_many(chosen)
        .checkboxes()
}
```

Without `.checkboxes()` the list selects as `Extended` did.

Own painting:

```rust
// 0.4
fn painted_before() -> impl View {
    list_box(signal(None), signal(names())).row_painter(
        |cx: &mut PaintCx<'_>, index, text, row, _selected, _hovered| {
            let color = cx.theme().colors.accent;
            cx.draw_text(
                format!("{}. {text}", index + 1),
                Point::new(row.x0 + 8.0, row.y0 + 6.0),
                14.0,
                color,
            );
        },
    )
}

// 0.5
/// The list paints selection and hover; the view paints the rest.
fn painted_after() -> impl View {
    list(fruits(), |f| f.id).label(|f| &f.name).item(|row| {
        custom_paint(200, 28, move |cx, area| {
            let color = cx.theme().colors.accent;
            cx.draw_text(
                row.with(|f| format!("{}. {}", f.id + 1, f.name)),
                Point::new(area.x0 + 8.0, area.y0 + 6.0),
                14.0,
                color,
            );
        })
    })
}
```

## `grid_view` to `table`

| Old | New |
| --- | --- |
| `grid_view(columns, rows, index)` | `table(rows, key).columns([…]).selected(key)` |
| `GridColumn::new(title, width)` | `Column::text(title, \|item\| …).width(width)`, or `computed`, `number`, `view` |
| `.key(k)`, `.stable_key()` | `.id(k)`; the id is the one you gave, else the title |
| `.data_index(i)` | the column's closure reads the field it wants |
| `title`, `width`, `min_width` fields | the constructor, `.width(…)`, `.min_width(…)` |
| `.enabled(false)` | `.sortable(false)`, `.resizable(false)`, `.movable(false)`. They are set when the table is built. A column that does not move cannot be dragged across either. |
| reactive `columns` | titles may be reactive, `TableState::set_hidden` shows and hides. To add or remove columns, rebuild with `dyn_view` (below). |
| `.row_key(\|row\| …)` | the `key` argument. The old default was the first cell: `\|row\| row[0].clone()` |
| `.size(w, h)` | `.size(w, h)` |
| `.selection_mode(…)`, `.multi_selection(…)` | `.selected(…)`, `.selected_many(…)`; add `Column::check()` to tick rows without Ctrl, which is `Multiple` |
| `.reorderable_columns(true)` | `.configurable_columns()`, which also lets the user hide columns from the header menu |
| `.cell_painter(\|cx, row, column, text, rect, selected\| …)` | `Column::view(title, \|row\| …)` per column, with `.sort_key(…)` and `.as_text(…)`. The table paints the row behind it; the view is not told about selection or hover. |
| `SortDirection` | `TableState::sort()` and `set_sort(…)` |
| numbers sort as numbers in text cells | the same for `Column::text` |
| striped rows | `.row_lines()` draws lines between rows; there are no stripes |

```rust
// 0.4
fn before(chosen: Signal<Option<usize>>) -> impl View {
    grid_view(
        vec![
            GridColumn::new("Name", 140.0).key("name"),
            GridColumn::new("Count", 90.0).key("count"),
        ],
        signal(rows()),
        chosen,
    )
    .row_key(|row| row[0].clone())
    .reorderable_columns(true)
    .cell_painter(|cx, _row, column, text, cell, _selected| {
        let colors = cx.theme().colors;
        let color = if column == 1 {
            colors.accent
        } else {
            colors.text
        };
        cx.draw_text(
            text.to_owned(),
            Point::new(cell.x0 + 8.0, cell.y0 + 5.0),
            13.0,
            color,
        );
    })
    .size(320, 200)
}

// 0.5
fn after(chosen: Signal<Option<String>>) -> impl View {
    table(signal(rows()), |row| row[0].clone())
        .columns([
            Column::text("Name", |row: &Vec<String>| &row[0])
                .id("name")
                .width(140),
            Column::view("Count", |row: Row<Vec<String>>| {
                custom_paint(60, 20, move |cx, area| {
                    let color = cx.theme().colors.accent;
                    cx.draw_text(
                        row.with(|r| r[1].clone()),
                        Point::new(area.x0, area.y0),
                        13.0,
                        color,
                    );
                })
            })
            .id("count")
            .width(90)
            .sort_key(|row| row[1].parse::<u32>().unwrap_or(0))
            .as_text(|row| row[1].clone()),
        ])
        .configurable_columns()
        .selected(chosen)
        .size(320, 200)
}
```

Changing the set of columns:

```rust
// 0.5
/// Columns are fixed when a table is built. To change the set, build the
/// table again. The state keeps sort, widths and order, the scroll handle
/// keeps the position, and the selection is your own signal.
fn changing_columns(
    headers: Signal<Vec<String>>,
    state: TableState,
    scroll: ScrollHandle,
) -> impl View {
    let rows = signal(
        (0..100)
            .map(|n| vec![format!("row {n:02}"), n.to_string()])
            .collect::<Vec<_>>(),
    );
    dyn_view(
        move || headers.get(),
        move |headers| {
            let columns = headers.iter().enumerate().map(|(at, title)| {
                Column::computed(title.clone(), move |row: &Vec<String>| row[at].clone())
                    .id(title.clone())
            });
            table(rows, |row| row[0].clone())
                .columns(columns)
                .state(state)
                .scroll_handle(scroll)
                .size(320, 200)
        },
    )
}
```

## `tree_view` to `tree`

See [tree.md](tree.md) for checkboxes, filtering and icons.

| Old | New |
| --- | --- |
| `TreeNode` (`id`, `label`, `children`) | your own type, with `tree(source, key).label(…).children(…)` |
| `TreeNode::leaf`, `group`, `branch` | build your type |
| `.expanded(true)`, the `expanded` field | `.expanded(signal(HashSet<K>))` |
| `TreeNode::lazy`, `.on_expand(…)` | `.lazy(has, \|key, load\| load.complete(children))` |
| `.on_expand_async(…)` | the same `.lazy`, completing later, or `.load_children` to answer from a thread |
| `TreeLoadCompletion::complete` | `TreeLoad::complete`, also `fail`; it returns `false` when stale |
| `node_id()` | the `key` passed beside the `TreeLoad` |
| `generation()`, `is_current()` | none. A stale answer is refused by `complete`, but you cannot ask before doing the work. |
| expanding any branch calls `on_expand` | only lazy branches load; watch the `.expanded` signal to be told about the others |
| `tree_view(selected_id, roots)` | `.selected(signal(Option<K>))` |
| `.multi_selection(FxHashSet<String>)` | `.selected_many(HashSet<K>)` or a `Vec` |
| `.size(w, h)` | `.size(w, h)` |
| `.node_painter(\|cx, id, label, depth, rect, selected\| …)` | `.row(\|row: TreeRow<K>\| …)` replaces the label and gets depth and selection; `.trailing(…)` adds to the end. The tree keeps drawing indent, chevron and background. |

```rust
// 0.4
fn before(chosen: Signal<Option<String>>) -> impl View {
    let roots = signal(vec![
        TreeNode::group("src", "src", vec![TreeNode::leaf("main", "main.rs")]).expanded(true),
    ]);
    tree_view(chosen, roots)
        .node_painter(|cx, _id, label, depth, row, _selected| {
            let color = cx.theme().colors.text;
            let x = row.x0 + 8.0 + depth as f64 * 18.0;
            cx.draw_text(
                format!("[{label}]"),
                Point::new(x, row.y0 + 5.0),
                13.0,
                color,
            );
        })
        .size(260, 200)
}

// 0.5
fn after(
    chosen: Signal<Option<&'static str>>,
    open: Signal<HashSet<&'static str>>,
) -> impl View {
    tree(folders(), |f: &Folder| f.id)
        .label(|f| f.name)
        .children(|f| &f.children)
        .expanded(open)
        .selected(chosen)
        .row(|row| text(format!("[{}]", row.label)))
        .size(260, 200)
}
```

Lazy branches:

```rust
// 0.5
/// `on_expand`: answer at once. `on_expand_async`: keep the [`TreeLoad`] and
/// complete it later, or use `load_children` to answer from a thread.
fn lazy() -> impl View {
    tree(signal(vec![node("root", true)]), |n: &Node| n.id.clone())
        .label(|n| &n.id)
        .lazy(
            |n| n.branch,
            |id, load| {
                load.complete(vec![node(&format!("{id}/leaf"), false)]);
            },
        )
        .size(260, 200)
}
```

## Shared types

`ItemsSelectionMode`, `SelectionSet` and `ItemsView` served only the old controls. A selection is now a signal you own: `Option<K>`, `Vec<K>` or `HashSet<K>`, and `ItemsView` is the signal itself. `items_control`, `for_each` and `tab_control` are not data controls and stay.

## What is not the same

- **Painters.** `row_painter`, `cell_painter` and `node_painter` were given the text, rectangle and state of each row. The new controls take views; `custom_paint` draws your own. Such a view is not told about hover, and a list or table view is not told about selection: the control paints both behind it.
- **Stale loads.** `TreeLoadCompletion::generation` and `is_current` have no equivalent. `TreeLoad::complete` returns `false` for a stale answer, but you cannot ask before doing the work.
- **Editable combo box.** `.editable(true)` chose an item whose name was typed in full when the field lost focus. `select(…).search()` chooses only on Enter or a click.
- **Tabs.** `tab_control` is not a data control and is unchanged.
