# Testing without a window

A test mounts the same retained views as the application. The harness routes actual pointer and keyboard events, measures and arranges the tree, and records paint commands. Enable the **headless** feature for tests. A standalone test consumer can omit windowing and the native accessibility adapter.

```toml
[dev-dependencies]
sagui = { version = "0.5", default-features = false, features = ["headless", "locale-en"] }
```

## A complete test

```rust
use sagui::{headless::TestApp, prelude::*};

#[test]
fn save_a_contact() {
    let mut ui = TestApp::builder()
        .size(400, 240)
        .scale(1.25)
        .theme(Theme::sagui().dark())
        .mount(|| {
            let name = signal(String::new());
            let saved = signal(false);
            col![
                text_input(name).label("Name"),
                button("Save")
                    .primary()
                    .enabled(move || !name.get().trim().is_empty())
                    .on_click(move || saved.set(true)),
                show(saved, text("Saved")),
            ].gap(12).padding(16)
        });

    ui.button("Save").expect_disabled();
    ui.input("Name").fill("Ada");
    ui.button("Save").click();
    ui.expect_text("Saved");
    ui.expect_no_overflow();
    ui.assert_accessible();
}
```

The [isolated consumer](https://github.com/Levyks/sagui/blob/main/tests/consumer/tests/guide.rs) runs this example. The builder establishes the size, scale, locale, theme, clipboard, virtual clock and text service before the first mount. Set any subset. The default viewport is 400 × 300 logical units at scale 1. Recording uses approximate text metrics by default. For raster comparisons use the same renderer for measurement and drawing.

Calendars and date fields mark today, which by default is the system date in UTC. Fix it with `.today(2026, 12, 24)` on the builder so that a test reads the same on any day.

## Find the control a user sees

Use `button`, `input`, `checkbox`, `radio` (also a segment of `segmented`), `tab`, `tree_item`, `row`, `cell`, `option`, `dialog` or `menu_item` with an exact accessible name. Use `by_role(role).name("…")` for other roles. A locator resolves the current tree at each operation. A single-target operation fails on zero or multiple matches, such as `expected one Button "Save", found 2`, and includes a tree dump.

- For repeating names, ask inside another: `ui.tree_item("Odin F40").tree_item("Read")` or `ui.row("Ada").checkbox("Ada")`. A locator has the same role shortcuts as `ui`.
- Use `ui.by_test_id("account").button("Save").click()` with a matching `.test_id("account")` on a container. Keep the ID independent of translations.
- Use `ui.expect_text("Saved")` for content. The accessible label can contain multiple wrapped lines. It fails for text that is painted but carried by no node of the semantic tree, since assistive technology does not get it.
- `ui.by_text("Saved")` also finds such painted text, command by command, to look at it or click it.
- Use `ui.text_runs()` for command-level text, owner node, measured line box and effective clip. `drawn_texts()` includes clipped commands. Neither a command nor an accessible name by itself proves that a pixel was visible.

Text fields take PC shortcuts such as Ctrl+A in a test on every system, also on a Mac, where the Mac ones work as well. In an application on a Mac only the Mac ones do.

`ui.clipboard_text()` reads the clipboard, and `ui.clipboard_files()` what `Cx::clipboard_set_files` last put there.

A click targets a point inside the visible bounds and checks hit testing. A covered, disabled or offscreen target fails. Call `scroll_into_view()` explicitly to reveal a descendant, or a uniquely named item of an expanded tree, a table or a list, such as `ui.cell("Customer 400")` for a row that is not shown. Expand collapsed ancestors first. For accessibility-specific tests, `perform(action)` routes an AccessKit request directly.

A row, cell or option often repeats the text of what is inside it. `by_text` counts them as one match and returns the most specific interactive one: the control inside a cell, else the cell, else the option or row. The same text in two rows or two columns is still two matches.

Two rows of a list, table, select or tree with the same key fail a test in a debug build, and the message names the rows and the line that made the control. A test about just that starts with `TestApp::builder().allow_repeated_keys()`.

A failed locator prints up to ten nearby or matching nodes with their path from the root, such as `Grid > Row "Ada" > GridCell "Ada"`. Print `ui.dump()` before the call to see the whole tree. `Role` is re-exported as `sagui::headless::Role`:

```rust
use sagui::{
    headless::{Role, TestApp},
    prelude::*,
};

#[test]
fn pick_a_person() {
    let selected = signal(None::<u32>);
    let mut ui = TestApp::builder().mount(|| {
        let people = signal(vec![(1u32, "Ada")]);
        table(people, |person| person.0)
            .columns([Column::text("Name", |person: &(u32, &str)| person.1)])
            .selected(selected)
    });

    // The row, its cell and the painted name are one match.
    ui.by_text("Ada").click();
    assert_eq!(selected.get(), Some(1));
    ui.by_role(Role::GridCell).name("Ada").expect_visible();
}
```

## Row menus, form errors and repeated text

```rust
use sagui::{headless::TestApp, prelude::*};

#[test]
fn a_row_menu_and_a_form_error() {
    let name = signal(String::new());
    let rows = signal(vec![(1u32, "Ada")]);
    let mut ui = TestApp::builder().size(400, 400).mount(move || {
        col![
            text_input(name).label("Name").required(),
            button("Go"),
            table(rows, |r| r.0)
                .columns([
                    Column::check(),
                    Column::text("Name", |r: &(u32, &str)| r.1),
                ])
                .row_menu(move |r| {
                    let id = r.0;
                    vec![MenuItem::action("Delete", move |_| {
                        rows.update(|rows| rows.retain(|r| r.0 != id))
                    })]
                }),
        ]
    });

    // A required field says so once it was visited.
    ui.input("Name").click();
    ui.button("Go").click();
    ui.input("Name").expect_error("required");

    // The check box of the row has its name too, so ask for the cell.
    ui.by_text("Ada").expect_count(2);
    ui.row("Ada").checkbox("Ada").click();
    ui.cell("Ada").right_click();
    ui.menu_item("Delete").click();
    assert!(rows.get_untracked().is_empty());
}
```

- **A row menu** opens with `right_click()` on a cell. Then choose with
  `menu_item`. A row that is not on screen is reached with
  `ui.cell("..").scroll_into_view()` first.
- **A field's error** is its description for assistive technology, not a label, so
  `expect_text` does not find it. `expect_error("..")` on the field checks that it
  is marked invalid and that the description contains the text.
- **`expect_text` needs one match**, and says `expected one .., found 2` otherwise. With a `Column::check()` the check box of a
  row is named like the row, so the text is there twice. Ask for the `cell`, the
  `row` or the `checkbox`, or count with `expect_count(2)`.

## Assertions and time

Use `expect_checked()`, `expect_mixed()`, `expect_value("…")`, `expect_count(n)` and the other state assertions. To compare geometry, first save a rectangle with `let left = ui.button("Back").bounds();`, then call `ui.button("Next").expect_right_of(left)`. Use `expect_unclipped()` to compare a control with its clip. `expect_no_overflow()` checks the latest layout for children that leave their parent and for text cut off without an ellipsis or a tooltip. Intentional scroll clips and text truncation need their own assertions. `assert_accessible()` checks names on common controls, parent links, duplicate identities and invalid focus. It is a starting point for [accessibility testing](accessibility.md).

Input helpers pump updates. Call `pump_frame()` for direct model writes. `run_until_idle()` advances up to two seconds of virtual animation time and reports the active owners on timeout. Use `run_until_idle_for(budget)` to choose another limit. Sample continuous animations with `advance_time(duration)`. Tests run with reduced motion, so every frame shows where a transition ends; `TestApp::builder().reduced_motion(false)` lets `advance_time` step through it. Virtual time does not advance OS timers, background workers or external executors. `take_windows()` mounts pending secondary window requests as independent harnesses. For raw routing tests, use `dispatch`, `click_at`, `touch`, `drag`, `press_key`, `take_window_commands` and `accessibility_tree`.

## Pixel snapshots

Enable `pixels` on the facade. Use `TestApp::builder().pixels().mount(my_view)` for a local software capture, then `ui.save_png("screen.png").unwrap()`. For CI, provide a fixed face to `SoftwareRenderer::pinned` through `.software(renderer)`. See the [runnable tree fixtures](https://github.com/Levyks/sagui/blob/main/tests/consumer/tests/tree_pixels.rs) and [font license](https://github.com/Levyks/sagui/blob/main/tests/consumer/fonts/Inter-LICENSE).

```powershell
cargo test --manifest-path tests/consumer/Cargo.toml --no-default-features --features pixels
```

`assert_snapshot(path)` checks physical dimensions and each channel of the premultiplied image. `assert_snapshot_with_tolerance(path, n)` allows a per-channel difference of n. A mismatch writes an actual PNG and, for equal sizes, a red difference mask. A missing baseline writes only the actual image. Set `SAGUI_UPDATE_SNAPSHOTS=1` for an intentional update, unset it and run again. Inspect the diff before committing.

`smoke_capture()` records commands, primitive statistics, node count and logical viewport. `SmokeSnapshot::diff_rgba` compares separate equal-length buffers of whole pixels. Check their dimensions first.

Headless password fields redact revealed content by default. Only use `.redact_secrets(false)` for synthetic reveal tests. An application can still display sensitive values elsewhere. Use synthetic data for all snapshots and diagnostics.
