# Menus, groups, colour and pictures

One example for each control, and what may surprise you about it. All are in the
prelude.

For a window that asks a question, see [popups](popups.md). For rows, see
[data controls](data-controls.md).

## Labels and text

`button` and `toggle_button` take `.icon(..)`, drawn before the label.

```rust
fn topic(name: RwSignal<String>, notes: RwSignal<String>) -> impl View {
    col![
        label(name)
            .trimming(TextTrimming::MiddleEllipsis)
            .tooltip_when_cut(),
        text_block(notes).wrap().line_height(24.0),
    ]
}
```

`label` is one line. `text_block` can also wrap, align and be copied.

Text that does not fit is clipped. `.trimming(..)` ends it in an ellipsis after
any character (`CharacterEllipsis`) or after a word (`WordEllipsis`), or takes
out the middle (`MiddleEllipsis`): `devices.pr...request`. An emoji or an
accented letter is never split. Screen readers are always told the whole text.
A `text_block` cuts each of its lines on its own.

`.tooltip_when_cut()` shows the whole text on hover, and only while it is cut.
A `.tooltip(..)` of your own wins over it.

`.line_height(..)` sets the height of each line of one `text_block`. Without it
the theme decides.

A text column of a table has `.trimming(..)` too. Its cut cells have a tooltip
without asking.

## Context menu

```rust
fn note(title: RwSignal<String>, pinned: RwSignal<bool>) -> impl View {
    context_menu(
        button(move || title.get()),
        vec![
            MenuItem::checkable("Pinned", pinned),
            MenuItem::separator(),
            MenuItem::action("Delete", move |_| title.set("Deleted".into())).danger(),
        ],
    )
}
```

It opens on a right click, on a long press with a finger, and with the menu key or
Shift+F10 while something inside has the focus. Wrap something that can take the
focus, or the keyboard has no way in.

A text field has a menu of its own (cut, copy, paste), which wins over yours.

For the rows of a table or a list use `.row_menu(..)`, not one `context_menu` in
each cell: it is told which row it opened on.

A `MenuItem` has `.icon(..)`, `.shortcut(..)`, `.enabled(..)`, `.danger()` and
`MenuItem::submenu(label, items)`. `.shortcut(..)` only writes the keys beside the
label, it does not bind them. To bind them, make an `action(..)` with a
`KeyChord`, give it to a `button` that stays in the view, and put
`menu_item(it)` in the menu.

## Menu bar

```rust
fn bar(saved: RwSignal<bool>) -> impl View {
    menu_bar(vec![
        (
            "File",
            vec![MenuItem::action("Save", move |_| saved.set(true))],
        ),
        ("Help", vec![MenuItem::disabled("About")]),
    ])
}
```

The menus are given once as a `Vec`. It is one Tab stop: Left and Right choose a
menu, and Enter or Down opens it. There are no Alt letters. It does not move to
the system menu bar on macOS.

## Split and drop-down buttons

```rust
fn export(format: RwSignal<&'static str>) -> impl View {
    let choose = move |name: &'static str| MenuItem::action(name, move |_| format.set(name));
    row![
        split_button("Export", move |_| format.set("PDF"), vec![choose("CSV")]),
        drop_down_button("Export as", vec![choose("HTML"), choose("Text")]),
    ]
    .gap(8)
}
```

`split_button` runs its own handler on the main part and opens the menu from the
arrow. `drop_down_button` only opens the menu. Neither shows which item was
chosen last: for a choice that stays on screen use `select` or `segmented`.

## Expander

```rust
fn advanced(open: RwSignal<bool>, proxy: RwSignal<String>) -> impl View {
    expander("Advanced", open, text_input(proxy).label("Proxy"))
}
```

The signal, or anything else that binds a `bool`, says whether it is open, and
`.on_change(..)` hears what the user opens or closes. The content is built with the view, open or
not, so what was typed stays. While it is closed it is out of the Tab order and
out of the accessibility tree.

## Group box

```rust
fn address(city: RwSignal<String>, street: RwSignal<String>) -> impl View {
    group_box(
        "Address",
        col![
            text_input(street).label("Street"),
            text_input(city).label("City"),
        ]
        .gap(8),
    )
}
```

A card with a title, around one view. Put several controls in a `col!`. Use
`card(..)` for one without a title.

## Details

```rust,ignore
details()
    .item(detail("Serial number", "HX-10421").copyable())
    .item(detail_view("State", badge("Online").success()))
    .section("Network")
    .item(detail("Address", move || address.get()).monospace().copyable())
    .lines()
```

Names on the left and values on the right. The names share the width of the
longest, up to `name_width`. Below `stack_below` each name goes over its value.

`detail` shows a text, which can be selected with the pointer or with Ctrl+A and
Ctrl+C; long text wraps. `trimming(TextTrimming::MiddleEllipsis)` keeps it on one
line instead, with the whole text in a tooltip when it is cut; a click, or Ctrl+C
after Tab has reached it, then copies all of it. `detail_view` shows any view. `copyable()` adds a button
to a text that shows while the pointer is over the row and is always a Tab stop;
`copy_text(..)` copies another text than the one shown, and is how a view value
gets a button. Screen readers read each value with its name.

## Metric card

```rust,ignore
metric_card("Devices online", move || online.get().to_string())
    .icon(icons::WIFI)
    .line(move || format!("of {}", total.get()))
    .chart(sparkline)
    .on_click(open_devices)
```

A name, a large value and lines under it, all of which can be closures. The
value and the lines are one line each, cut short when the card is too narrow.
The card fills the width it is given. `chart` puts a view of your own at its
foot. `chart_beside` puts it at the end side of the value, and at the foot where the
card is too narrow. `line_tone(BadgeTone::Warning)` colours the line below the value. With `on_click` the whole card is a button.

## Dock panel

```rust
fn window(bar: impl View, side: impl View, page: impl View) -> impl View {
    dock_panel((bar.dock_top(), side.dock_left(), page)).spacing(8.0)
}
```

Each child takes one side of what the ones before it left, so the order decides who
gets the corners. The last one fills the rest. `last_child_fill(false)` leaves the
rest empty.

## Shapes and separators

```rust
fn marks() -> impl View {
    let violet = Color::from_hex(0x674ACD);
    col![
        shape_rect(80.0, 60.0).radius(10.0).fill(violet),
        shape_ellipse(60.0, 60.0).stroke(violet, StrokeStyle::solid(2.0)),
        shape_line(Point::new(0.0, 0.0), Point::new(80.0, 0.0))
            .stroke(violet, StrokeStyle::dashed(1.0, [4.0, 4.0])),
        hseparator(),
    ]
}
```

`path_shape` draws a `PathGeometry`. Shapes have no meaning to a screen reader and
take no input. `hseparator` and `vseparator` are lines in the colour of the theme,
for a column and for a row. They have a margin along the line's sides;
`line_margin(0.0)` takes it away.

## Repeat button

```rust
fn louder(volume: RwSignal<i32>) -> impl View {
    repeat_button("Louder").on_click(move || volume.update(|v| *v += 1))
}
```

Runs its handler when it is pressed, and again and again while it is held.

## Tool bar

```rust
fn tools(count: RwSignal<u32>) -> impl View {
    tool_bar((
        button("New").on_click(move || count.update(|n| *n += 1)),
        button("Reset").on_click(move || count.set(0)),
    ))
}
```

It takes a tuple. A press on it leaves the focus where it was, so a button can act
on the selection in a text field. It has no overflow menu: what does not fit is
cut off. Each button is its own Tab stop.

## Colour picker

```rust
fn ink(color: RwSignal<Color>) -> impl View {
    color_picker(color)
        .label("Ink")
        .alpha()
        .swatches([Color::rgb(236, 72, 153), Color::rgb(15, 23, 42)])
}
```

Without `.alpha()` there is no opacity slider, and the alpha the value already has
is kept. `.swatches(..)` replaces the presets; give none to hide them.

## Code box marks and quiet look

[Forms](forms.md#code) says what `code_box` does. `.marks(..)` takes a list, or
a signal or closure that returns one, and marks ranges of the text.

```rust
fn checked(source: RwSignal<String>) -> impl View {
    code_box(source).language(syntax::JSON).marks(move || {
        let found = source.with(|text| text.find("ture"));
        found
            .map(|at| CodeMark::new(at..at + 4, MarkTone::Error).tooltip("Unknown word"))
            .into_iter()
            .collect::<Vec<_>>()
    })
}

fn payload(body: String) -> impl View {
    card(code_box(body).language(syntax::JSON).quiet().rows(1, 12))
}
```

A `CodeMark` is a range of bytes and a `MarkTone`: `Error`, `Warning`,
`Information` or `Highlight`. It underlines the range, or puts a background behind
it for `Highlight`; `.underline()` and `.background()` choose. With line numbers,
the line also gets a sign: a dot, a square, a ring or a bar. `.tooltip(..)` shows
over the marked text and over the line number. Screen readers hear the tone and
the tooltip of each mark on the line of the caret.

The ranges are those of the text as the application has it, `"\r\n"` in a shown
text included. While the user types, the marks move with their text, and a mark
whose text is deleted goes. They are placed as given again when the application
writes the text, or gives a list that differs from its last one. An equal list is
not a new one. A range that does not fit the text is cut to it, and an empty one
marks a position.

`.quiet()` is for a box that is only shown, inside a card: a soft tint with no
border and no strip behind the line numbers. A box that can be typed in keeps its
frame.

## Custom paint

```rust
fn meter(level: RwSignal<f64>) -> impl View {
    custom_paint(120.0, 8.0, move |cx, bounds| {
        let theme = cx.theme();
        cx.fill_rect(bounds, theme.colors.hairline);
        let filled = bounds.width() * level.get().clamp(0.0, 1.0);
        let bar = Rect::new(bounds.x0, bounds.y0, bounds.x0 + filled, bounds.y1);
        cx.fill_rect(bar, theme.colors.accent);
    })
    .accessible_label("Disk usage")
}
```

A signal read while painting repaints it when it changes. Draw inside `bounds`,
which is in window coordinates, and take colours from the theme so that the dark
one works. Painting outside is clipped.

It takes no focus and no input, and assistive technology knows only the label you
give it. Say the value somewhere too, or [write a widget](custom-widgets.md).

## Image view

```rust
fn swatch() -> impl View {
    let pixels = [220, 40, 40, 255].repeat(16 * 16);
    image_view(ImageData::from_rgba(16, 16, pixels))
        .size(64.0, 64.0)
        .fit(ImageFit::Cover)
        .accessible_label("Red square")
}
```

It takes pixels, RGBA with 4 bytes each. Sagui reads BMP with `decode_bmp`; for
PNG or JPEG decode with a crate such as `image` and pass the bytes. `ImageFit`
is `Contain` (default), `Cover` or `Fill`. A picture that means something needs
an `accessible_label`.
