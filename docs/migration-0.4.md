# Migrating from sagui 0.3.4 to 0.4.0

Update the facade and any direct sagui dependencies together. Rust 1.92 is the minimum. Start with the [updated counter](../crates/sagui/examples/counter.rs), run your behavioral tests, then review styling and snapshots. The build-once retained model and plain Rust component functions remain.

## Everyday changes

| 0.3.4 | Preferred 0.4 |
| --- | --- |
| `RwSignal::new(value)` | `signal(value)` |
| `vstack((a, b))`, `hstack((a, b))` | `col![a, b]`, `row![a, b]` |
| `label(title)`, `text_block(help)` | `text(title)`, `text(help).wrap()` |
| `text_box`, `password_box`, `numeric_up_down` | `text_input`, `password_input`, `number_input` |
| `tab_control`, `tab_item` | `tabs`, `tab` or `keyed_tabs` for dynamic pages |
| `scroll_viewer(view)` | `scroll(view)` is vertical. Use `.both_axes()` for the old behavior. |
| `.spacing(8.0)`, `.frame_width(100.0)` | `.gap(8)`, `.width(100)` |
| `.align(horizontal, vertical)` | `.align_self(horizontal, vertical)`. Stack child alignment still uses `.align(value)`. |
| `hseparator().margin(n)` for line inset | `.line_margin(n)`. `.margin(n)` applies to the outer box. |
| `.on_click(move |_| save())` | `.on_click(move || save())` |
| `.on_click(|cx| cx.close_window())` | `.on_click_with(|cx| cx.close_window())` |
| `button("Save")` with a filled accent | `button("Save").primary()`. A plain button is neutral. |
| String stylesheet rules | Typed variants, `theme_scope` and `.style(|theme, flags| ButtonStyle { … })` |
| `node_ref.set(id)` | `.bind_ref(reference.clone())` then `reference.resolve(&tree)` |
| Capture a signal in a worker task | Create `signal.sender(&dispatcher)` inside the owning scope and send values from the worker. |

Existing tuple functions and several older widget names remain for incremental migrations. The macro `sagui::column!` is exported as `col!` in the prelude to avoid Rust's built-in `column!`. Layout macros accept heterogeneous lists without the old flat tuple limit. Use `view.boxed()` only at a type boundary such as a match returning different builders.

Built-in modifiers retain the builder type. For instance, `button("Add").margin(4).on_click(add)` compiles. Place structural wrappers such as `capture_id`, grid placement and type erasure last. A later setting of the same common property takes precedence. Use `.enabled(condition)` or `.disabled(condition)` consistently. Prefer a visible label via `.label("Email")` over a placeholder for identifying a field.

## State and actions

Local signal, memo and effect handles cannot cross threads. Create state in the root factory, dynamic factory or an explicit `ReactiveScope::run`. Dropping an owner invalidates its handles. Allocate shared state above shorter-lived views. A standalone signal outside an owner has thread lifetime. `show` retains state, `when` mounts and disposes, and `switch` replaces a page on key change. See [reactivity](../crates/sagui/docs/reactivity.md).

```rust
use sagui::prelude::*;

fn editor(dirty: Signal<bool>) -> impl View {
    let save = action("Save")
        .shortcut(KeyChord::ctrl(Key::Char('s')))
        .enabled(dirty)
        .run(move || dirty.set(false));

    col![
        menu_bar(vec![("File", vec![menu_item(save)])]),
        row![spacer(), button(save).primary()].fill_width(),
    ]
}
```

A mounted action button registers its shortcut with its window. Explicit command bindings take priority, followed by eligible owners in the current focus scope. Use `action.tray_item()` in a tray menu builder. The native menu captures a snapshot when it opens. Use `UiDispatcher::request_shutdown` for clean tray shutdown. Console shutdown handling and the example benchmark protocol now require explicit opt-in.

## Data and layout

Replace positional selections with `Signal<Option<Key>>` and use stable unique keys. For instance, migrate `list_box(selected_index, names)` to `list(users, |u| u.id).label(|u| &u.name).selected(selected_id)`. Pass original records to [typed controls](../crates/sagui/docs/data-controls.md). Use [checkable trees](../crates/sagui/docs/tree.md) for nested selection. Checking and expanding no longer imply selection in the keyed API.

For model editing, replace separate value and error signals with `text_input(field!(user.email)).label("Email").required()`. The `derive` feature optionally generates `Store` and `Form` helpers. See [forms](../crates/sagui/docs/forms.md) for submission, validation and reset behavior.

In a bounded column use `scroll(content).flex(1)` between a toolbar and footer. Inputs, cards and data controls prefer filling width. Buttons hug their contents. Override locally with `fill_width` or `hug_width`. See [layout](../crates/sagui/docs/layout-contract.md).

## Appearance, rendering and tests

Use `Theme::light()` or `Theme::dark()` and update individual tokens with Rust struct update syntax. `Density::Compact`, `Comfortable` and `Touch` select control height, spacing and radius presets. Common controls still respect measured text height and padding. The default text size is 14 DIP. Use `.heading()`, `.title()`, `.caption()` and `.code()` for text variants. Tabs default to an underline. Set `.style(TabStyle::Pill)` or `TabStyle::Card` explicitly for alternative strips.

Remove `StyleSheet`, `StyleRule`, `VisualState`, `style_class` and stylesheet bindings. Replace them with typed style functions. The removed `PushTransform`, `PopTransform`, `with_transform` and transform decorators had no complete renderer implementation. Use layout for positioning and pre-transform vector geometry when appropriate. There is no interactive subtree transform replacement. Use `FrameRenderer::render` and handle `FrameError` before acknowledging damage. The wgpu frame and resize calls now return results. See [renderer contracts](../crates/sagui/docs/rendering.md).

For tests, replace `TestHarness::new(view()).with_size(w, h)` with `TestApp::builder().size(w, h).mount(view)`. Look up the default button using `ui.button("Save").click()`. Raw geometry APIs remain available. A complete [test and snapshot guide](../crates/sagui/docs/headless-testing.md) explains ambiguity, clipping, DPI and password redaction.
