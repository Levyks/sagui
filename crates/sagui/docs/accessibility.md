# Accessibility and semantic controls

Sagui describes controls in **logical coordinates**. The desktop host translates this information into AccessKit updates in physical coordinates. Headless tests inspect the same descriptions, including virtual items such as tabs and tree rows. A test can therefore reveal missing control names and stale state before the application runs on a desktop.

## Choose the features you need

- The default desktop build includes `a11y`, which describes the controls with the types of AccessKit. On Windows sagui gives them to UI Automation itself; on Linux, macOS and Android AccessKit does.
- The facade's `headless` feature includes semantic descriptions and queries without requiring a native window or the OS adapter. For a test-only application, use `default-features = false` and enable `headless` and `locale-en`.
- For downstream custom widget code, import `sagui::widget_prelude::*`. AccessKit data types are available under `sagui::core::accesskit` when semantic support is enabled.

## Give controls useful names

```rust
use sagui::prelude::*;

fn notification_settings() -> impl View {
    let email = signal(String::new());
    let enabled = signal(false);

    col![
        text("Notifications").heading(),
        text_input(email)
            .label("Email")
            .hint("Used for notifications")
            .required()
            .test_id("notification-email"),
        checkbox("Send notifications", enabled),
        button("Save")
            .primary()
            .enabled(move || enabled.get() && email.with(|s| s.contains('@'))),
    ]
    .gap(12)
    .padding(16)
}
```

Use a visible `.label(...)` for editable controls. It can be a reactive string. A placeholder disappears during editing, so the name must stand on its own. A required field exposes its required state. A visible error becomes the control description and marks the field invalid. Password values are omitted from semantic inspection and hidden from headless captures by default.

Use `field("Start date", date_picker(date))` for a separate label and control. For an icon-only button provide `.accessible_label("Refresh")`. Keep `.test_id(...)` stable across languages and separate from the spoken name. A bare layout panel can remain transparent in the semantic tree.

## Exercise the keyboard and assistive actions

With `headless` enabled, add this test to the same module.

```rust
#[test]
fn notification_controls_are_reachable() {
    use sagui::{core::accesskit::Action, headless::TestApp};

    let mut ui = TestApp::builder().size(400, 300).scale(1.25)
        .mount(notification_settings);

    ui.button("Save").expect_disabled();
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.input("Email").expect_focused();
    ui.type_text("ada@example.com");
    ui.checkbox("Send notifications").perform(Action::Click);
    ui.checkbox("Send notifications").expect_checked();
    ui.button("Save").expect_enabled();
    ui.assert_accessible();
}
```

`.perform(Action::Click)` sends an accessibility request. Use `.click()` in another test to exercise hit testing, pointer capture and occlusion. The [headless guide](headless-testing.md) covers both paths. `assert_accessible()` checks structural invariants, including duplicate semantic identities, parent links, missing names on common controls and inaccessible focus. It does not simulate screen-reader speech.

## Implement a custom widget

1. Implement `Widget::accessibility(bounds, flags)` to return a node with its role, label, current state and supported actions. Only advertise operations that you implement. Return `None` for a transparent layout container.
2. Handle the supported requests in `Widget::on_accessibility_action`. Use the same update logic as pointer and keyboard input. Respect disabled, hidden and read-only states.
3. For composite widgets, implement `semantic_children` and `on_child_action`. Give each `SemanticChild` a stable key within its owner and an accurate logical rectangle. Use parent keys for hierarchy. The adapter scales the bounds.
4. For virtualized widgets that can expose offscreen results, supply `find_virtual_items` and `reveal_virtual_item`. The test API can then request `.scroll_into_view()`. Collapsed descendants must be expanded before they can be addressed.
5. Check keyboard behavior, focus restoration, names and assistive activation using [the tree example](tree.md) and [the AccessKit adapter](https://github.com/Levyks/sagui/blob/main/crates/sagui-core/src/tree/a11y.rs) as references.

## Where Tab does not move the focus

An editable `code_box` uses Tab and Shift+Tab to indent. It keeps the keyboard from being trapped in two ways: Escape makes the next Tab or Shift+Tab move the focus, and so does Tab right after the focus came in by Tab. That Escape goes no further, so in a dialog a second one closes it. A screen reader reads "Press Escape, then Tab to leave" with the field, in the language of the app. A read-only or disabled box never takes Tab, and `.tab_indents(false)` turns indenting off.

## Links and text to copy

Each `Run::link` of a `markup_text_block` is a Tab stop of its own and a link to a
screen reader, named by its text, also where it wraps over lines. Enter follows it;
so does releasing the mouse over the link that was pressed. A
`text_block(..).selectable(true)` is a Tab stop where Ctrl+C (Cmd+C) copies the whole
text, and offers a Copy action.

## When the focused control goes away

If the focused control is removed, nothing is focused: a second Enter does not reach
its neighbour. The next Tab goes to the first control after the place it had, and
Shift+Tab to the one before. A popup still gives focus back to its opener. What a
busy indicator covers cannot be focused or operated, and gets the focus back when the
work ends.

## Actions for drags and key chords

With the `a11y` feature, rows that can be reordered, columns that can be moved or
resized and tabs that can be moved or closed offer these as custom actions, named in
the app's language.

## In a browser

With the `a11y` feature, invisible elements over the canvas have the role, name, state
and place of each control, and pass on what a screen reader does with them. A page cannot
find out that a screen reader is running, and keeping the elements takes time in every
frame, so they start with a button before the canvas, "Enable accessibility". Only
assistive technology sees it, and Tab does not stop there. It has to be pressed again
after the page is loaded again. Custom actions are not offered, as ARIA has none.

Checked in Chrome and Firefox by looking at the elements and at Chrome's own tree, not
yet with a real screen reader and not in Safari.

## Coverage limits

Platform adapters depend on the host, OS and installed assistive technology. Native dialogs and tray surfaces have their own accessibility behavior. An application has something said with `cx.announce("..")` from an event handler; it keeps no live region of its own on screen. Automatic high-contrast theme switching is outside the current API. Validate screen-reader announcements, keyboard order, contrast and scaling on the actual target platform.
