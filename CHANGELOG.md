# Release notes

## 0.4.1

Fixes only. No public item was removed or renamed.

- **Clicks reach what you see.** `show`, `when`, `switch`, `for_each` and layout containers that paint no background no longer take input on their empty space. If you used a bare container to block clicks behind it, give it a background.
- **Popups can contain popups.** A select, date picker, menu or tooltip inside a popup no longer closes it. Escape and outside clicks close one level at a time. `popup()` sets its signal to false however it is dismissed. `Cx::close_popup` closes only the popup a widget is in.
- **Long menus scroll**, by wheel, touch, scrollbar and keyboard. This includes the dropdown of `combo_box`. Popups near the bottom of the window flip using the real height of what opened them.
- **Single-line inputs keep their height** beside a taller grid cell or in a stretched stack. The spare space stays below the message.
- **Apps start in the system's light or dark mode.** A signal passed to `App::theme` always wins over the system.
- `.required()` messages follow the app's language. The `Form` derive still reports English.
- An empty `select` opens a "No items" row. Long table and list text ends in an ellipsis, and custom cells line up with plain ones.
- `number_input` documents its default range of 0 to 100. Debug builds warn when a value starts outside the range.
- Tests: `by_text` treats a row and the text inside it as one match, failures list the nearest matches instead of the whole tree, and `sagui::headless::Role` is exported.

## 0.4.0

Read [Migrating from 0.3.4](docs/migration-0.4.md) before upgrading.

- Compose views with type-preserving modifiers, variadic layout macros, flex, type erasure and explicit branch lifetimes. Local signal handles stay on their owning thread. Use UI senders for workers.
- Reuse actions, bind editors directly to fields and validate forms. Select typed records by key. Check entire tree branches, including lazy descendants.
- Test real input by role and name. Inspect logical bounds, semantic children, clipping and overflow. Capture PNGs with an optional pinned software renderer.
- Neutral buttons and underline tabs are the defaults. Use typed variants and scoped themes. Scrolling defaults to vertical.
- Renderer submission reports errors. Updated GDI, software, Direct2D and wgpu paths include damage recovery, image rendering and cross-backend tests. Removed ineffective transform and string stylesheet APIs.
- See [performance measurements](docs/benchmarks.md) for improvements and trade-offs.

## 0.3.4

- Layout diagnostics now follow the last committed layout, including forced headless frames. Hidden stack children leave no extra spacing. Cards reserve their themed border.
- Fixed side and bottom tabs, invisible dark slider tracks, stale scroll thumbs, and numeric/text sort cycles. Numeric cells sort before text in ascending order.
- Dismissing a blocking popup consumes the press. Disabled controls block click-through. Orphan pointer releases cannot activate a new target.
- Headless double clicks deliver both presses and releases. Use `dispatch` for individual raw events. Mixed checkboxes report mixed state and headless-only facade builds include widget semantics.
- RGBA comparisons reject mismatched lengths and incomplete pixels. Native surfaces validate extents, synchronize before readback and survive failed resize.
- See the [headless guide](docs/headless-testing.md) and [0.3.4 documentation](https://github.com/Levyks/sagui/tree/v0.3.4).
