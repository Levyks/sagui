# Migrating from 0.4 to 0.5

For an application on 0.4.0 or 0.4.1 (on 0.4.0, also read [what 0.4.1 changed](#coming-from-040)). Read the checklist, then search [the table](#compile-errors-by-old-name) for each name the compiler complains about. The [silent changes](#what-changes-without-a-compile-error) are the ones the compiler will not tell you about.

`text` blocks are 0.4 code, compiled once against 0.4.1. `rust` blocks are compiled and run by `crates/sagui/tests/migration_05.rs`.

## Checklist

1. Set `sagui` and any `sagui-*` dependency to `0.5`. The minimum Rust version is unchanged.
2. Fix the theme: `from_seed`, `Theme::LIGHT`, `Theme::DARK`, `Theme::dark()` and the flat colour fields are gone.
3. Replace `combo_box`, `list_box`, `grid_view`, `tree_view`, `segmented_control` and the `table` column methods.
4. Give `toast_host` a `toasts()` queue.
5. Annotate validation closures that return `Err("…".into())`.
6. Set `.range(…)` on every `number_input` that relied on 0 to 100.
7. Run your tests, then update pixel snapshots: sizes and colours changed throughout.
8. Try the app: tooltips, the required marker and Tab order changed.

## Compile errors by old name

| 0.4.1 | 0.5 |
| --- | --- |
| `accent`, `text`, `border`, … on `Theme` | [theme fields](#theme) |
| `AppConfig { … }` literal | add `..AppConfig::default()`; `theme` is a `ThemeSource` (`theme.into_theme_source()`), and the new `theme_mode` is an `Option` of a reactive `ThemeMode`: leave it to the default, or set it with `App::theme_mode`. `maximized_signal` holds a binding: `Some(signal.bind())`, or use `App::maximized_signal` |
| `BuiltInAccent` | `Accent`; `Terracotta` is `Accent::Custom(color)` |
| `Button::style(\|theme, flags\| …)` | `.style(\|style, theme, flags\| …)`; `style` is the finished one |
| `combo_box`, `ComboBox` | [`select`](#combo_box-to-select) |
| a column or label closure, such as `\|row\| &row.name`: E0282 or E0631 | name the item type: `\|row: &Package\| &row.name`, or name it on the column: `Column::<Package>::text(..)`; see [columns](#table-list-and-select) |
| `.capture_id(&mut id)`, `CaptureIdView` | `.bind_ref(reference.clone())` with `let reference = NodeRef::new()`, then `reference.id()` once the view is in the tree |
| a container with a type parameter, such as `StackPanel<C>`, `Border<C>` or `Splitter<A, B>`: E0107 | the plain name, `StackPanel`; its children no longer show in the type |
| a view that borrows, or your own `View` for a type that may: E0310, E0597 or E0521 | a view is `'static`: move what it needs into it, or clone it. A bound `+ 'static` beside `View` can go |
| `ViewTuple::build_all`, `GridTuple::build_grid`, `DockTuple::build_docked` | `sagui::core::tree::build_children(children.into_children(), tree)`, or the container itself |
| `Cx::open_popup` or `UiTree::open_popup_at` as the last expression of a closure: E0308, found `PopupHandle` | end it with `;`, or keep the handle. The view given to `open_popup_at` must be `'static` |
| `keyed_tabs` returned as `TabControl`, with a key that is not a `String` | `TabControl<K>`, from `sagui::widgets` |
| your own trait on views with a method such as `width`, `max_width` or `centered`: E0034 | `ViewExt` has these now; rename yours or name the trait in the call |
| `sagui::widgets::data`, `widgets::misc::segmented_control`, `widgets::syntax::tokenize` and the module of any removed control | the controls are at the root of `sagui::widgets` and in the prelude |
| `Run { … }` as a literal, `run.on_click` | `Run::new(..)` with its methods; `.link(..)` makes a link |
| `sagui::core::render::text_service`, `sagui::sw`, `RenderBackend::Software` | add the feature `sw` (`wgpu` also brings `text_service`), see [renderers](#default-renderers) |
| `Cx::open_child_popup`, `popup_depth`, `trim_popups`; `UiTree::open_popup_for`, `trim_popups` | `Cx::popup(…)` and the returned `PopupHandle`; see [popups](popups.md) |
| `DataObject` in `Event::DragOver`, `Drop` | `DragEvent`; see [drag and drop](drag-and-drop.md) |
| `Row<T>::with` with a type that is not `Default`, error E0277 | `row.try_with(f)`, which returns an `Option`; the item may be gone. Do not derive `Default` on your type, whatever rustc suggests. |
| `Err("…".into())` in `.validate` or `ValidatedSignal::new`, error E0283 | drop `.into()`: `Err("…")` |
| `Event`, `PendingAction`, `ExternalPopupRequest` exhaustive `match` | new variants; add a `_` arm. `ExternalPopupRequest::Open` lost `keep_depth`, `Trim` is gone |
| `FontSpec { … }` literal | `FontSpec::new(family, weight)`; there is a new `italic` field |
| `FontWeight` exhaustive `match` | new `Semibold` |
| `grid_view`, `GridView`, `GridColumn`, `SortDirection` | [`table`](#grid_view-to-table) |
| `ItemsSelectionMode`, `ItemsView`, `SelectionSet` | [signals you own](#shared-types) |
| `list(…).row(…)` | [`.item(…)`](#table-list-and-select) |
| `list(…).column…` | `table(…)`; `list` is no longer a table |
| `list_box`, `ListBox` | [`list`](#list_box-to-list) |
| `LocaleFormats { … }` literal | it is `#[non_exhaustive]`: take `LocaleFormats::default()` (US English) and assign the fields, the new `weekday_names`, `long_date`, `hour12` and `day_periods` among them |
| `MenuItem::Action { … }` or `Submenu { … }` pattern or literal | add `..` to a pattern. A literal no longer compiles: use `MenuItem::action` or `submenu` with `.shortcut`, `.icon`, `.checked`, `.enabled` and `.danger`. `icon` is an `ItemIcon` |
| `number_input(…).on_change` | the closure takes the value's own type |
| `PaneDisplayMode::Top` | removed, it did nothing; use `Auto` or `Left` |
| `multi_line_text_box(…).language(…)`, `.line_numbers(…)` | [`code_box`](#code) |
| `sagui_widgets::metrics` | `theme.metrics`, `theme.typography` |
| `segmented_control`, `SegmentedControl` | [`segmented`](#segmented) |
| `syntax_viewer`, `SyntaxViewer` | [`code_box`](#code) |
| `SyntaxLanguage` | the constants of [`syntax`](#code), such as `syntax::JSON` |
| `Token::len`, `Token::end()`, char positions | `Token` has `start` and `end`, in bytes within the line |
| `tokenize(language, text)` | `Language::highlight(line, state, &mut tokens)`, one line at a time |
| `Select::selection` | `.selected` |
| `Table::column(title, f)` | `.columns([Column::computed(title, f)])` |
| `Table::column_text(title, f)` | `.columns([Column::text(title, f)])` |
| `Table::column_view`, `cell_view` | [`Column::view(…).as_text(…)`](#table-list-and-select) |
| `Table::column_width`, `sort_by`, `row` | `.width`, `.sort_by` and `Column::view` on a [`Column`](#table-list-and-select) |
| `Table::multi_selection` | `.selected_many` |
| `Table::selection(signal(Option<K>))` | `.selected`; `.selection` now takes a `TableSelection<K>` |
| `Theme::DARK`, `Theme::LIGHT`, `Theme::dark()`, `Theme::light()` | `Theme::sagui().dark()`, `.light()`; see [theme](#theme) |
| `Theme { … }` literal, `Theme: Eq` | a preset with `.configure(…)`; `Theme` is only `PartialEq` |
| `Theme::from_seed`, `ThemeSeed`, `ThemeVariant` | [presets and modifiers](#theme) |
| `toast_host(signal(None::<String>), …)` | [`toast_host(toasts(), …)`](#toasts) |
| `tree_view`, `TreeView`, `TreeNode`, `TreeLoadCompletion` | [`tree`](#tree_view-to-tree) |
| `TreeLayoutCx::theme()` by value | returns `&Theme`; copy with `*cx.theme()` |
| `TreeRow { … }` literal | it is `#[non_exhaustive]`: `TreeRow::new(key, label)`, then assign the fields, `checked_count` and `leaf_count` among them |
| `ValidationError` pattern or literal | `#[non_exhaustive]`, no constant patterns |
| `tiny_gdi` `draw_text_styled`, `measure_text_styled` | the weight is a `u16` (400, 700), not a `bool` |
| default features on Windows draw with software | they draw with Direct2D; add `features = ["sw"]` and `run_with_backend(build, RenderBackend::Software)` for the old behaviour, see [renderers](#default-renderers) |
| `default-features = false, features = ["winit"]` | a compile error: add `native`, or name a renderer |
| exhaustive `match` on an enum of `sagui_core` that grows, such as `Event`, `Key`, `MouseButton` or `RenderCommand` | add a `_` arm; they are now `#[non_exhaustive]` |
| exhaustive `match` on `SendError`, `TrayMenuMode`, `WindowStartupLocation`, `MenuItem`, `ButtonVariant`, `CalendarMode`, `ContentTransitionKind`, `GlyphKind`, `PromptIconKind`, `MessageButtonRole`, `PaneDisplayMode`, `TokenKind`, `TabStyle`, `TabPlacement`, `RenderBackend`, `ItemIcon`, `Density`, `TableSelection`, `InputMapMatch`, `ReactiveInvalidation`, `ImageFit`, `PathOp`, `TextSource`, `ThemeSource`, `DispatcherPriority` or `TextTrimming` | add a `_` arm; they are now `#[non_exhaustive]` |
| `ProgressBar::indeterminate_signal`: a deprecation warning | `.indeterminate(signal)` |
| `RenderPrimitiveStats { … }` literal | `RenderPrimitiveStats::default()`, then assign the fields |
| `DispatcherMergeKey` or `TrayClickDisambiguator` not found | import it from `sagui::core::platform`; the prelude no longer has them |
| `field(title.into(), …)` or `.accessible_label(name.into())`: E0283 | drop `.into()`: both take a `&str`, a `String`, or a signal or closure that follows the language. `.accessible_label` no longer takes a `char`, `Box<str>` or `Cow` outside the widgets: pass `.to_string()` |

A widget of your own needs no new methods: every hook added to `Widget` has a default. For keyboard and assistive technology it can now use `blocks_children` (cover its children), `focus_to_scroll`, `decorates_content` with `decorate_content`, and `on_child_custom_action`. A text field of your own can say what it takes with `text_input_kind`, which the browser build uses to choose the on-screen keyboard. With `text_input_state` and `Event::ReplaceText` that keyboard can also suggest and correct in it. Drag events, `Event::LongPress` and file events reach it only after `tree.use_drag_and_drop()`, or once any view in the app uses drag and drop. A form field wrapper should forward the new hooks, such as `focus_left` and `child_paint_offset`, to the widget it wraps.

## Default renderers

The default features now pick the renderer by target, with the feature `native` in place of `sw`. On Linux and macOS nothing changes. In the browser a default build draws with Canvas 2D: its fonts and text shaping, and `App::font_bytes` is no longer needed.

A default Windows application goes from the software renderer to Direct2D, with GDI behind it:

- Text is drawn by DirectWrite with ClearType, so it looks different and wraps a little differently.
- With the `wgpu` feature, Windows uses DirectX 12 or Vulkan. OpenGL is no longer built there.
- It uses more memory: about 30 to 45 MB of private memory for a small window, against 4 to 6 MB with GDI or software. Choose `gdi` if that matters.
- The executable is smaller, about 1.7 MB against 3.3 MB for a counter, and `sagui::sw` needs the feature `sw`.

To keep software drawing, take `default-features = false, features = ["winit", "sw", "a11y", "dialogs", "locale-en", "devtools"]`.

## Theme

```text
let theme = signal(Theme::from_seed(
    ThemeVariant::Dark,
    ThemeSeed::from_accent(BuiltInAccent::Teal),
));
App::new().theme(theme);
theme.update(|t| {
    t.window_bg = t.surface_alt_bg;
    t.accent_text = t.accent;
    t.radius = 4;
    t.body_size = 16;
    t.control_height = 28;
});
button("Flat").style(|theme, _flags| ButtonStyle {
    background: theme.surface_bg,
    foreground: theme.danger,
    border: None,
    radius: 0.0,
});
```

```rust
fn theming() {
    let theme = signal(Theme::sagui().dark().accent(Accent::Teal));
    let _ = App::new().theme(theme);
    theme.update(|t| {
        t.colors.window = t.colors.hover;
        t.colors.on_accent = t.colors.accent;
        t.metrics.radius = 4.0;
        t.typography.body.size = 16.0;
        t.metrics.control_height = 28.0;
    });
    let _ = Theme::sagui().dark();
    let _ = Theme::sagui().light();
}

fn styled() -> impl View {
    button("Flat").style(|_, theme, _flags| ButtonStyle {
        background: theme.colors.surface,
        foreground: theme.colors.danger,
        border: None,
        radius: 0.0,
    })
}
```

The constants `Theme::LIGHT` and `Theme::DARK` are now built by calls. A theme made with `.light()` or `.dark()` carries its mode in `dark`, so ask that instead of comparing themes:

```text
button("Toggle").on_click(move || {
    theme.update(|t| {
        *t = if *t == Theme::LIGHT { Theme::DARK } else { Theme::LIGHT };
    });
});
```

```rust
fn toggle(theme: Signal<Theme>) -> impl View {
    button("Toggle").on_click(move || {
        theme.update(|t| {
            let next = Theme::sagui();
            *t = if t.dark { next.light() } else { next.dark() };
        });
    })
}
```

| 0.4.1 field | 0.5 |
| --- | --- |
| `window_bg`, `surface_bg`, `surface_alt_bg` | `colors.window`, `colors.surface`, `colors.hover` |
| `text`, `muted_text` | `colors.text`, `colors.muted` |
| `border` | `colors.field` (inputs, buttons), `colors.control` (checks), `colors.hairline` (containers) |
| `divider` | `colors.hairline` |
| `accent`, `accent_text`, `accent_ink` | `colors.accent`, `colors.on_accent`, `colors.accent_ink` |
| `accent_hover`, `accent_pressed` | `colors.primary_hover`, `colors.primary_pressed` (the main button is `colors.primary`) |
| `disabled_bg` | `colors.disabled_fill` |
| `scrollbar_thumb`, `scrollbar_track` | `colors.scrollbar` (the thumb; the track is not a token) |
| `selection`, `selection_inactive`, `track`, `focus_ring`, `danger`, `success`, `warning` | the same names under `colors` |
| `control_height`, `radius` | `metrics.control_height`, `metrics.radius` (`f32`); `.radius(…)` and `.density(…)` set the related sizes together |
| `spacing` | `metrics.gap_label`, `gap_field`, `gap_section` |
| `body_size` | `typography.body.size` |

See [theming](theming.md).

## Table, list and select

```text
table(fruits, |f| f.id)
    .column("Name", |f| f.name.clone())
    .column_width(60)
    .sort_by(|a, b| a.id.cmp(&b.id))
    .column_view("Size", |f| label(if f.big { "big" } else { "small" }))
    .multi_selection(many);
list(fruits, |f| f.id).row(|f| label(f.name.clone()));
select(fruits, |f| f.id).label(|f| &f.name).selection(chosen);
```

```rust
fn columns(many: Signal<HashSet<u32>>) -> impl View {
    table(fruits(), |f| f.id)
        .columns([
            Column::text("Name", |f: &Fruit| &f.name)
                .width(60)
                .sort_by(|a, b| a.id.cmp(&b.id)),
            Column::view("Size", |row: Row<Fruit>| {
                label(move || row.with(|f| f.big).to_string())
            }),
        ])
        .selected_many(many)
}

fn rows() -> impl View {
    list(fruits(), |f| f.id)
        .label(|f| &f.name)
        .item(|row| label(move || row.with(|f| f.name.clone())))
}

fn chosen(value: Signal<Option<u32>>) -> impl View {
    select(fruits(), |f| f.id)
        .label(|f| &f.name)
        .selected(value)
}
```

A column takes what was said about "the previous column" as its own methods. A closure that returns a borrow from the item, or compares two items, needs the item type written: `|f: &Fruit|`, or `Column::<Fruit>::text(..)`. Rust cannot take it from the table the column goes into.

`.column_text(..).cell_view(..)` kept the text for sorting and accessibility. A `Column::view` has none until you give it: add `.as_text(…)`, which is used to sort, copy, find the cell by text and name the row. Without it the column silently loses all four. Add `.sort_key(…)` or `.sort_by(…)` when the order of the text is not the order you want.

```text
table(fruits, |f| f.id)
    .column_text("Name", |f| &f.name)
    .cell_view(|f| label(f.name.clone()).bold())
```

```rust
fn with_text() -> impl View {
    table(fruits(), |f| f.id).columns([Column::view("Name", |row: Row<Fruit>| {
        label(move || row.with(|f| f.name.clone())).bold()
    })
    .as_text(|f| f.name.clone())])
}
```

In a list's `.item`, the closure runs once per row and reads the item through `Row<T>`, so read it inside a closure to follow edits. Keep `.label(…)`: it names the row.

## Toasts

```text
toast_host(
    message,
    button("Save").on_click(move || message.set(Some("Saved".into()))),
)
```

```rust
fn toast(messages: Toasts) -> impl View {
    toast_host(
        messages,
        button("Save").on_click(move || {
            messages.success("Saved");
        }),
    )
}
```

Create the queue once with `toasts()` and keep it in your application state: `Toasts` is `Copy`, so every handler can take it. Show a message with `show`, `success`, `warning` or `danger`.

Toasts queue up, three at a time, and leave after 5 seconds, or `.duration(…)`. `.persistent()` keeps one until closed. A test that needs one gone advances the clock past that, as in `ui.advance_time(Duration::from_secs(6))`, or calls `Toasts::clear()`.

`message.set(None)` becomes `messages.clear()`, or `messages.dismiss(toast)` for the one `show` or `success` returned.

## Segmented

```text
segmented_control(period, ["Day", "Week", "Month"])
```

```rust
fn view_switch(period: Signal<usize>) -> impl View {
    const NAMES: [&str; 3] = ["Day", "Week", "Month"];
    segmented([0, 1, 2], period).label(|i| NAMES[*i])
}
```

The value is any `Clone + PartialEq + Default` type, not only a position. Without `.label(…)` the segments show no text.

## Code

`multi_line_text_box` is now a plain text field. Code, edited or only shown, is a `code_box`.

A plain `multi_line_text_box` now wraps long lines; 0.4 scrolled them sideways. Say `.word_wrap(false)` for the old behaviour. A `code_box` does not wrap unless asked.

```text
multi_line_text_box(notes) // long lines scrolled sideways
```

```rust
fn notes(text: Signal<String>) -> impl View {
    multi_line_text_box(text).word_wrap(false)
}
```

```text
syntax_viewer(source)
```

```rust
fn viewer(source: Signal<String>) -> impl View {
    // Read-only, because what a closure returns cannot be written back. The default
    // language is now none, so name Rust.
    code_box(move || source.get()).language(syntax::RUST)
}
```

```text
multi_line_text_box(source)
    .language(SyntaxLanguage::Json)
    .line_numbers(true)
```

```rust
fn editor(source: Signal<String>) -> impl View {
    // Line numbers are on unless you turn them off.
    code_box(source).language(syntax::JSON)
}
```

```text
multi_line_text_box(source)
    .language(SyntaxLanguage::Xml)
    .read_only(true)
```

```rust
fn read_only(source: Signal<String>) -> impl View {
    code_box(source)
        .language(syntax::XML)
        .line_numbers(false)
        .highlight_placeholders(true)
        .read_only(true)
}
```

What differs:

- The default language is `syntax::PLAIN`. `syntax_viewer` defaulted to Rust.
- In what was the highlighting mode, Tab moved the focus. In an editable `code_box` it now indents, and Escape then Tab leaves. `.tab_indents(false)` keeps the old behaviour. Enter also keeps the indentation of the line.
- `{{name}}` is coloured only with `.highlight_placeholders(true)`.
- `.size(…)` and `.font_size(…)` take numbers. For a size that changes, use `.frame_width(…)` and `.frame_height(…)`.
- A language is a value, and an application can write [its own](forms.md#your-own-language).

## Number input and validation

```text
number_input(volume); // 0 to 100 unless said otherwise
text_input(name).validate(|s| {
    if s.is_empty() {
        Err("Enter a name".into())
    } else {
        Ok(())
    }
});
```

```rust
fn volume(value: Signal<f64>) -> impl View {
    number_input(value).range(0.0, 100.0)
}

fn name_field(name: Signal<String>) -> impl View {
    text_input(name).label("Name").validate(|s| {
        if s.is_empty() {
            Err("Enter a name")
        } else {
            Ok(())
        }
    })
}
```

A rule may return any error that converts into `ValidationError`: a `&str`, a `String` or a `Message`.

## What changes without a compile error

| Area | 0.4.1 | 0.5 |
| --- | --- | --- |
| Multi-line text box | a long line scrolled sideways | wraps; `.word_wrap(false)` for the old way. Its text size and padding come from the theme. |
| Press on empty space or plain text | a focused field kept the focus | the field loses it, so what happens when a field is left happens then |
| Fixed and maximum sizes | the minimum of a parent could win over them, and wrapped text could lose its last line | the fixed or maximum size wins, and text is measured at the width it gets, so a view may be narrower or taller |
| Look | blue accent | `Theme::sagui()`, with the indigo accent; `Theme::windows()` is the blue one. Sizes and fonts differ, so pixel snapshots fail. |
| Theme mode | | `.dark()` or `.light()` keeps that mode on any system; see [theming](theming.md#applying-it). Colour edits made with `configure` are lost when the mode changes. |
| Number input | range 0 to 100; a value outside was shown clamped | no range; a value outside a range you set is shown as it is, with an error. `.clamp(true)` clamps. Thousands are grouped. |
| Checkbox, radio, switch | as tall as the mark or its text | with a label, as tall as the other controls of the density (26, 32 or 44 DIPs), the text centred and the whole row clickable, so a column or form of them is taller. The options of a `radio_group`, stacked or side by side, are rows of the same height. A box without a label is unchanged. |
| Table cells | 8 DIP of padding on the left only | 8 on each side, so a column with a fixed width holds less text and may end in "…". Use `.auto_width()` or a wider `.width(…)`. |
| `.required()` outside a form | error from the first frame | waits until the field was touched: focus left it, the user changed it, or Enter on one with `.on_submit(..)`. Other errors still show at once. Tests that read the message right after mounting must leave the field first. |
| Right arrow in a popup menu | activated the highlighted item, like Enter | opens a submenu and does nothing on other items; in a menu of a menu bar it opens the next menu instead. Left goes to the previous one from the first level. Activate with Enter or Space. |
| Required fields | `Name *` | `Name (required)`, in the app's language. If you replace a validator of your own with `.required()`, the label gains the marker too (remove a ` *` you typed yourself) and the message becomes the locale's, so tests that expect your wording change. |
| Empty `table` and `list` | nothing was drawn | "No items", in the app's language. Remove an overlay of your own, or pass it to `.empty(..)`. Tests that look for your sentence need `.empty(..)`. |
| Tooltips | `.tooltip()` appeared at once as an inverted box | a card after 500 ms, at once on a neighbour; also the node's description |
| Field buttons, colour field, calendar days | acted on press | act on release, like other buttons |
| `select` | removing the chosen item cleared the selection | the key stays; check it still exists before using it. `list` and `table` still clear it. |
| Dialogs | closed with every other popup when the window lost focus | stay open |
| Menus | the bar could not be focused | the menu bar is a Tab stop; the menu key or Shift+F10 opens the context menu of what has the focus |
| Navigation pane | could not be focused | one Tab stop; arrows move inside it |
| `PaneDisplayMode::Auto`, `LeftMinimal`, `LeftCompact` | | `Auto` shows the pane beside the page when wide, icons when medium and only the pane button when narrow; then the pane opens over the page, as in `LeftMinimal`. The button of `LeftCompact` unfolds the pane. |
| Removed focus | Tab started again from the top | nothing is focused, and Tab goes on from where the control was |
| Scrolling | | a `scroll_viewer` with nothing focusable inside is a Tab stop; arrows, Page keys, Home and End scroll it |
| `.h_align(…)` on a child of a column, `.v_align(…)` on a child of a row | no effect unless the column or row stretched it | places the child across the column or row at its own size, also over the `.align(…)` of the column or row. The same for `.v_align(…)` in a `wrap_panel` line and both in a cell of a `grid` or `uniform_grid`, which did nothing without a size or maximum. Look for calls that were written and had no effect: they move things now. |
| Scroll bars | drawn over the content | while a bar is shown, `scroll_viewer`, `virtual_list` and `virtual_grid` give their content the width (or height) beside it, so it wraps and aligns there and a grid may show one column less; a view as large as its content grows by the bar. Remove room you left by hand. `.overlay_scrollbars(true)` keeps the old layout, for pictures and other content that runs to the edges. Lists, tables, trees and text boxes are unchanged. |
| Closable tabs | | Delete closes the selected one, and a middle click the one whose header is under the pointer. The menu of the tabs that do not fit closes them too: a cross on each entry, Delete and a middle click |
| Removing the selected tab | the first tab was selected | the tab that took its place is selected, or the last if it was at the end; a selection you set in the same update wins |
| `theme_scope` | popups, menus, lists and tooltips opened from inside had the window's theme | they have the scope's; dialogs, sheets and toasts keep the window's. Of two `theme_scope` directly on one view the inner one counts. |
| Popups | | Tab goes from the anchor into a popup that has something to focus; past its end the popup closes |
| Tooltips on focus | pointer only | also shown when the control gets focus from the keyboard; Escape hides it |
| Animation | | hover, switches, expanders and tree branches move. `App::reduced_motion(true)` stops it; Windows, macOS and the web follow the system. |
| Where lines break | at spaces, or at any letter in a long word | also after a hyphen between letters; in a long path or address after `/ \ _ . : ? & = ,`; between Chinese characters and kana, keeping punctuation with its word; never at a no-break space. A long word in a wrapped table cell or field message is broken instead of cut. Pictures with such text change. |

Each control has size tokens of its own. Setting one group does not resize another: `theme.check.size` sizes check boxes and radio buttons only. For a switch set `theme.toggle.width` and `height`; for a slider, `theme.slider.thumb` and `track`; for a progress bar, `theme.progress.height`. Badges take their padding from `theme.badge`, not from `theme.metrics.gap_label`, and toasts their width from `theme.toast.width`, not from the body text size. The same holds for the scroll bar, which follows `theme.scrollbar` and no longer `metrics.gap_label`; for tab strips, which follow `theme.tabs` and no longer `metrics.control_height`, `button.radius` or `row.padding_x`; and for table headers, set with `theme.table.header_height` and no longer `row.height`. `.radius(…)`, `.density(…)` and `.scale_text(…)` set them all. See [theming](theming.md#tokens).

In tests:

- Tab order has changed (see above), so tests that count Tab presses may land elsewhere.
- A checkable menu item has the role `MenuItemCheckBox`, so `ui.menu_item(…)` does not find it: use `ui.by_role(Role::MenuItemCheckBox)`.
- A tooltip needs `advance_time(Duration::from_millis(500))` before it is visible.
- `expect_text` fails for text that is only painted, as by `custom_paint`, and carried by no semantic node.
- Headless tests run with reduced motion; `TestApp::builder().reduced_motion(false)` to step through a transition.

**A custom `Localization` made for 0.4 still builds, and shows two languages.** `Message` has 72 more keys, all with an English default, so nothing fails: a new message is just in English among yours. See [localization](localization.md#custom-catalogs-and-overrides) for finding them. Translate them all; among them are the name of a splitter and the actions that move and resize (`SplitterName`, `MoveUp`, `MoveDown`, `MoveIntoAbove`, `MoveOut`, `MoveLeft`, `MoveRight`, `MoveToNextTabs`, `MoveToPreviousTabs`, `WidenColumn`, `NarrowColumn`).

## Coming from 0.4.0

0.4.1 removed and renamed nothing, but changed this without a compile error:

- `show`, `when`, `switch`, `for_each` and layout containers that paint no background no longer take input on their empty space. To block clicks with one, give it a background.
- Popups can hold popups. Escape and outside clicks close one level at a time, and `popup()` sets its signal to `false` however it is closed.
- Single-line inputs keep their height beside a taller grid cell or in a stretched stack.
- An app starts in the system's light or dark mode unless a signal is passed to `App::theme`.
- `.required()` messages follow the app's language.
- An empty `select` opens a "No items" row, and long table and list text ends in an ellipsis.

The [release notes](https://github.com/Levyks/sagui/blob/main/CHANGELOG.md#041) have the rest.

## Worth adopting

- `slider(..).on_change(..)`, which 0.4 did not have, is called for every step while the thumb is dragged.
- `splitter(…).label("Sidebar width")` names a divider for screen readers.
- `.centered(560.)` for a page of at most that width in the middle of the window.
- `App::theme_mode` takes a signal, so light, dark or the system's can be a setting that applies while running.
- While text suggestions are open, one click on another control, such as Save, both closes them and acts. A popup of your own can ask for the same in its options.
- `App::theme((light, dark))`, `Accent` and `.density(…)`: [theming](theming.md).
- `select` with `.search()`, chips and groups; `table` with footers, editors, grouping and copy; `list` sections; `tree` checkboxes and filter: [data controls](data-controls.md), [tree](tree.md).
- `remote(…)` sources with loading, empty and failed states.
- `table(…).filter_text(query)` for a search box over a table, and `sagui::search::matches_words` for a filter of your own that matches the way the built-in searches do.
- `dialog`, `toasts` with actions, `command_palette`: [popups](popups.md).
- `drop_zone` in place of `App::on_file_drop`: files land on one view, all of a drop together, and it works in a browser too.
- Drag and drop between views, and tabs that move between strips with `tab_link`: [drag and drop](drag-and-drop.md).
- `.italic()` on labels, text blocks and markup runs, and `.max_width(…)` and its relatives on every view.
- In the browser, the `canvas` feature in place of `sw`: a smaller download that uses the visitor's fonts. See [WebAssembly](wasm.md).
- `sagui-webview` for a web page inside a layout. Its crate documentation lists what each platform can do.
- `time_input`, `date_range_picker`, typed `date_picker` (optional `chrono` feature): [forms](forms.md).
- Icons (`icons` feature), `badge`, `breadcrumbs`, `empty_state`, `skeleton`: [icons](icons.md).
- `text_handle()` for the selection, edits and undo of a text box from your own buttons: [forms](forms.md#selection-edits-and-scrolling-from-the-application).
- `ui_dispatcher` and `debounce` for work off the UI thread and typing delays.

# The removed controls

`combo_box`, `list_box`, `grid_view` and `tree_view` held strings and positions. The new controls keep your items, each with a key, and select by key. Sources are signals or memos of a `Vec`, or a `remote` loader. A fixed list of strings becomes `signal(vec![…])`; `select_of(signal)` needs no key, and `list` takes `|s: &String| s.clone()` for one. Keys must be unique: if labels repeat, use `labels.into_iter().enumerate()` and `.0` as the key.

## `combo_box` to `select`

| Old | New |
| --- | --- |
| `combo_box(index, labels)` | `select(source, key).label(…).selected(key)`, or `select_of(strings).selected(value)` |
| `index: usize`, always chosen | `Option<K>`; start with `Some(key)` for the same look, or set `.placeholder(…)` |
| labels as `IntoReactive<Vec<String>>` | a signal or memo; a closure becomes `memo(…)` |
| `.width(w)` | `.width(w)` |
| `.editable(true)` | `.search()`: typing filters, Enter chooses the highlighted match. Leaving the field does not choose a fully typed name. |
| `.item_formatter(\|index, label\| …)` | `.format_label(\|item\| …)`; put a position in the item if the text needs it |

```text
combo_box(chosen, names) // chosen: a position, names: Vec<String>
    .editable(true)
    .item_formatter(|_, name| format!("Fruit: {name}"))
    .width(220.0)
```

```rust
fn after(chosen: Signal<Option<u32>>) -> impl View {
    select(fruits(), |f| f.id)
        .label(|f| &f.name)
        .format_label(|f| format!("Fruit: {}", f.name))
        .search()
        .selected(chosen)
        .width(220)
}
```

A list of strings, chosen by the string:

```text
combo_box(index, vec!["Apple".into(), "Banana".into()])
```

```rust
fn by_name(chosen: Signal<Option<String>>) -> impl View {
    select_of(signal(names())).selected(chosen)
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

```text
list_box(chosen, names)
    .row_heights(|i, _| if i == 1 { 48.0 } else { 28.0 })
    .size(240, 200);
list_box(chosen, names)
    .selection_mode(ItemsSelectionMode::Multiple)
    .multi_selection(many); // SelectionSet
```

```rust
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

```text
grid_view(
    vec![GridColumn::new("Name", 140.0), GridColumn::new("Count", 90.0)],
    rows, // Vec<Vec<String>>
    chosen,
)
.reorderable_columns(true)
.size(320, 200)
```

```rust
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

While `.filter(..)` or `.filter_text(..)` hides something, every branch above a match is open, however many matches there are. An app that opened branches itself only when the results were few has no equivalent. Replace your own empty text with `.empty(..)`. To open branches from their names use `.expand_on_click()`: writing `.expanded` from `.on_activate` does nothing while a filter is on.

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

```text
let roots = signal(vec![TreeNode::group(
    "root",
    "Root",
    vec![TreeNode::leaf("a", "A"), TreeNode::lazy("b", "B")],
)
.expanded(true)]);
tree_view(chosen, roots)
    .on_expand(|id| Some(vec![TreeNode::leaf(format!("{id}/leaf"), "Leaf")]))
    .size(260, 200)
```

Your own type replaces `TreeNode`. It needs a key, a label and, for branches, its children:

```rust
struct Folder {
    id: &'static str,
    name: &'static str,
    children: Vec<Folder>,
}
```

```rust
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

Lazy branches. What `TreeNode::lazy` marked is now a question you answer about the item, here with a field:

```rust
struct Node {
    id: String,
    branch: bool,
}
```

A tree may have both `.children` and `.lazy`: `.lazy` speaks for the items it answers `true` for.

```rust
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
- **`sagui_widgets::metrics`.** Its `CONTROL_FONT_SIZE` and `CONTROL_PADDING_Y` served the old controls. Take sizes from the theme: `theme.metrics.control_height` and `theme.typography`.
- **Tabs.** `tab_control` is not a data control and stays.
- **Toasts over dialogs.** While a modal popup is open, toasts that would lie over it now wait until there is room.
- **Suggestions.** `.suggestions(..)` no longer opens when the only suggestion is exactly the text.
- **Growing boxes.** A `.rows(..)` box has less room above and below its text; one row is as high as an input.
- **Too narrow.** `segmented`, a horizontal `radio_group`, `button_group` and `breadcrumbs` given less width than their texts cut them with an ellipsis; 0.4 drew past their edge. `expect_no_overflow()` now fails for one too narrow even for that.
