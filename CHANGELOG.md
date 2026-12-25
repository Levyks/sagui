# Release notes

## 0.5.0

A new look and new data controls, with breaking changes. Read [Migrating from 0.4](crates/sagui/docs/migrating-to-0.5.md) before upgrading.

**Browser**

- Two fingers over the canvas now zoom the page, unless the application is already using the first one, or it is
  on something that takes a pinch, such as `zoomable`.
- Text fields copy to the system's clipboard and paste from it, also from the bar that a finger gets.
- wgpu loads only the graphics API it uses, DirectX 12 first on Windows. It starts faster, and AMD's OpenGL
  driver, which could hang or crash the process, is no longer loaded: OpenGL is not built on Windows, which
  also makes an application with wgpu about 540 KB smaller.
- In a multi-line text the caret, clicks and selections are where the letters are, also in fonts that move pairs of letters closer together.
- Multi-line text boxes, code boxes and trees measure their text again when the application moves to another renderer.
- On Windows a window which wgpu can no longer draw shows what the renderer after it draws, not the last
  picture of wgpu.
- Linux: text is drawn where the DejaVu fonts are not installed, Chinese and Korean have their own shapes, and
  files dropped on X11 reach the view under the pointer.
- Linux: the window follows the light or dark setting of the desktop, `sagui-webview` shows pages on X11, and the
  tray icon works, with a native menu. An application with a web view or a tray needs GTK 3 to start.
- `App::app_id("dev.example.notes")` names the application to the system: windows are grouped by it, and what the system keeps for the application goes by it.
- `App::remember_window()` opens the main window where and as large as it was closed, and so does
  `cx.open_window_remembered(name, ..)` for a secondary one. `App::single_instance(..)` hands a second
  start to the running copy, and `sagui::is_first_instance(..)` asks before a slow start. See
  [Desktop applications](crates/sagui/docs/desktop.md).
- A secondary window shows the pointer of what is under it, such as a text cursor over a field, and `App::on_file_drop` also hears of files dropped on it. In a browser `open_window` now does nothing but warn: it made a canvas that was not on the page.
- With GDI, a scaled image no longer fades at its edges.
- A damaged font file can no longer end the application by asking for gigabytes for one glyph.
- When the compositor or display server stops, `run` returns with a message instead of a panic on Wayland.
- Following a press while layout moves, closing tabs from the overflow menu, lining up controls and moving
  between renderers are linked only where they can be used or cost much less than before.
- A documentation site replaces the component catalog: the guides, a page with a live example for every control, and
  small applications, all built from `site/`.

**Default renderers**

- `cargo add sagui` gives the best setup of each platform, through the new default feature `native`: Direct2D with GDI behind it on Windows, Canvas 2D in the browser, software on Linux and macOS. A default Windows or browser build no longer compiles the software renderer.
- **Breaking:** a default Windows application moves from software drawing to Direct2D, so text looks different and it uses more memory. See [default renderers](crates/sagui/docs/migrating-to-0.5.md#default-renderers).
- **Breaking:** `winit` without any renderer feature is now a compile error which names them.

**Inspector**

- `sagui-inspect`, an inspector like the developer tools of a browser: pick a widget in the running application, see the line of code that made it and why it has its size, and find text that is cut off, controls that are covered and other problems. It has a window (Ctrl+Shift+I), commands, and an MCP server for AI agents. It also looks into pages in a browser, with `sagui-inspect web`, and applications on Android, with `sagui-inspect android`. Turn it on with the feature `inspect`; release builds contain none of it. See [Inspector](crates/sagui/docs/inspector.md).

**New controls**

- `select`: search that ignores case and accents, several choices as chips, groups, disabled items, items made from typed text, your own rows, and remote sources with paging, loading, errors and retry. `select_of` takes any type that implements `Choice`.
- `table`: typed `Column` values, horizontal scrolling, pinned columns, editing in cells, check boxes, sorting by several columns, resizing, reordering, hiding, groups, totals, expandable rows, search, copying to a spreadsheet, and rows that load from a server.
- `list` and `tree`: groups that close, check boxes, search, several selected rows, rows of different heights, connector lines, and drag to reorder with a keyboard equivalent.
- `text_input(..).suggestions(..)`, `date_range_picker`, `time_input`, `range_slider`, `segmented`, `radio_group`, `badge`, `breadcrumbs`, `empty_state`, `skeleton`, `virtual_list`, `virtual_grid`, `form_field` and `command_palette`.
- `dialog`, a card over the window with a title, default and cancel actions and a veto on closing, its buttons laid out by `dialog_buttons`. See [Popups and dialogs](crates/sagui/docs/popups.md).
- `toasts()`, the handle that shows notifications, with a kind, an action and a duration, and removes them.
- `icon_button`, a button with an icon and a name; `icon(..)`, an icon as a view; `count_pill` and `tooltip_view`.
- `breakpoints` and `responsive`, for another layout when there is less room.
- Popups opened from code, with `cx.popup(view)`, choose their side and alignment, where focus goes and what closes them.
- `scroll_handle` reads and moves a scroll position, `debounce` runs something after input pauses, and `system_dark` and `ui_dispatcher` are for code of your own.
- For widgets of your own: `Transition` moves a value over time, and `drop_edge` and `paint_drop_mark` show where a drop lands.
- Drag and drop between views, and files dropped on a view with `drop_zone`.
- `code_box` for code, JSON and XML, with highlighting, line numbers and a read-only form. Languages are values such as `syntax::JSON`, and you can define your own. Enter keeps the indentation, Tab and Shift+Tab indent, and Escape then Tab leaves the box.
- `text_handle` reads and sets the selection of a text box, inserts, replaces, scrolls and undoes. Undo stores changes instead of copies, and typing in long texts is many times faster.
- Tabs move between strips connected with `tab_link` and `.linked`, by dragging or with Ctrl+Alt+PageUp and PageDown.
- `row![..].align_controls()` and the same on `wrap_panel` line views up on their inputs, so that a button sits level with the fields beside it whatever labels and messages they have.
- `memo(..)`, short for `Memo::new(..)`.
- The package has the README and the guides, and docs.rs shows them as `sagui::guide`.
- `toast_host(..).placement(..)` and `.inset(..)`, `cx.clipboard_set_files(..)`, `wrap_panel(..).align(..)`, and readers such as `get_untracked` where `Memo`, `ReadSignal` and `Binding` lacked them.
- Italic text: `.italic()` on labels, text blocks and markup runs, in every renderer.
- `min_width`, `max_width`, `min_height` and `max_height` on every view, and `.padding` on forms and tab controls.
- `sagui-icons` (feature `icons`), an optional `chrono` conversion, and `sagui-webview`, which shows a web page inside a layout with the system's own engine on Windows, and in an `iframe` in the browser build. macOS is only compiled, never run. On Linux it offers to open the address in the system's browser.
- The browser build can draw with the browser itself: feature `canvas`.
- In the browser, input methods and on-screen keyboards type into text fields, with suggestions and correction, and the page around the application keeps the scrolling and the shortcuts the application does not use. Tried on Android, never on iPhone or Safari.

**Android and phones**

- Applications run on Android: feature `android`, `sagui::android_main!` and a Gradle template in `templates/android`. The system's own Canvas draws them. See [Running sagui on Android](crates/sagui/docs/android.md).
- `page_stack`, `bottom_sheet`, `pull_to_refresh`, `swipe_actions`, `zoomable` and `navigation_view(..).bottom_bar()`, on every platform. See [Views for phones](crates/sagui/docs/phone.md).
- In a narrow window with touch density, dialogs, selects and pickers open from the bottom edge.
- Holding a word on Android and in the browser selects it, with handles and a bar with Cut, Copy and Paste; holding anything else opens its context menu. `App::touch_screen` adds that to a desktop application.
- `.on_back(..)` on a view handles the Back gesture. `Event::Pinch`, `Event::PanEnd`, `Cx::capture_pan` and `Cx::haptic` are for widgets of your own.
- A finger moves a tab at once where all tabs fit. Before, it had to be held first. What it drags shows above the finger.
- A scroll view whose content is not a whole number of pixels tall lets go at its end, so what is around it scrolls on.

**System services**

- `sagui::system` opens links, shares text and files, picks and saves files, asks for permissions and shows notifications, on Android, on the desktop and in the browser. What a platform cannot do it says. The headless harness records the calls. See [system services](crates/sagui/docs/system.md).
- On the desktop, `system::pick_folder` chooses a folder, `system::open_path` opens a file or folder in its application, without starting programs, and `system::reveal_path` shows it in the file manager.
- Desktop notifications on Windows (with `App::app_id`) and Linux, and the share window on Windows.

**Look and behaviour**

- `Theme::sagui()` is the default and `Theme::windows()` the Windows look, each in light and dark, with accent, corner and density options. Every control reads its colours, corners, sizes and text from the theme. `App::theme_mode` switches between system, light and dark while the app runs.
- Hover, press, switches, tabs, expanders and tree branches move briefly. An idle window still does no work, and the reduced-motion setting is respected.
- Every control works from the keyboard and through accessibility actions, and a test keeps it that way. Focus scrolls into view, and stays in place when the focused control goes away.
- Dates, times and numbers follow the app's locale.
- The software and wgpu renderers draw Chinese, Japanese, Korean, Thai, symbols and emoji with system fonts, loaded when first needed. They showed empty boxes before. Arabic and Hebrew still need GDI, Direct2D or the browser canvas.
- Emoji are in colour in the software, wgpu and Direct2D renderers, and the first two join flags, skin tones and most other sequences. Text symbols such as ✔ and ❤ stay in the text colour unless U+FE0F follows. `Glyph` has a new `color` field. `COLR` version 1 fonts, as Fedora ships, are drawn on Linux and the BSDs.
- Bold monospace text is bold in the software and wgpu renderers.
- When a renderer fails for good while the window is open, the application moves to the next one and keeps its state. `App::on_backend` and `Cx::backend_name` tell which is in use. The feature `d2d-offscreen` draws with Direct2D without a window.
- Semibold Chinese, Japanese and Korean text looks semibold in GDI. Table headings stay inside their column.
- An application with only the `winit` and `canvas` features also compiles for desktop targets, so its tests and rust-analyzer work.
- Moving over the rows of a table, tree or list redraws two rows instead of the window, and in the software renderer a small redraw no longer costs more than a full one. `Cx::request_paint_in` does the same for your own widgets. Full redraws can differ from 0.4 by one-pixel rows or columns at clip edges.
- Sliders have `on_change`, called while the thumb is dragged.
- Whatever writes what it shows takes anything that binds it, such as a field of a struct, not only a signal: popups, expanders, tabs, `navigation_view`, the splitters, `CheckBox::indeterminate`, `MenuItem::checkable` and `App::maximized_signal`. `MenuItem::checked` marks an action of its own.
- The title of a `field` and `.accessible_label(..)` follow a language switch.
- `FormState`, `Toasts`, `MenuItem`, `UiAction`, `Column` and `App` implement `Debug`, without anything typed into a field.
- Sliders, switches, progress bars, badges, toasts and tooltips have theme tokens of their own: `theme.slider`, `toggle`, `progress`, `badge`, `toast` and `motion.tooltip_delay`.
- So have tab strips, scroll bars, table headers, the bars of a phone and the corner of a sheet: `theme.tabs`, `scrollbar`, `table`, `bars` and `floating.sheet_radius`.
- `.strip_style(…)` on tab controls, and `.style(…)` on text boxes, password boxes, multi line text boxes and number fields.
- `theme_scope_with(|theme| …, view)` makes the theme of one part of the window from the theme around it, so that it follows light and dark, accent, density and text size.
- Lists, menus, tooltips, popups and drag previews opened from inside a theme scope have its theme, not the window's.
- `.style(…)` on check boxes, radio buttons and groups, switches, sliders, range sliders, progress bars and badges changes the colours and shape of one control, as on buttons.
- A link of a `markup_text_block` is a Tab stop and a link to screen readers, with a focus ring, Enter and the screen reader's click. It is followed when the mouse is released over it, not when pressed. The block's text is read, which it was not before.
- A `selectable` text block can be copied from the keyboard with Ctrl+C and by a screen reader's Copy action.
- `radio_button` has `on_change` and `on_change_with`.
- In a browser the wheel scrolls what it is over, also when the pointer has not moved over the canvas since the page loaded or scrolled.
- Expanders have `on_change` and `on_change_with`, called for what the user opens or closes.
- `calendar` and the splitters have `on_change` and `on_change_with`: the day the user chooses, and the size of the first pane when a drag ends or a key or screen reader moves the divider.
- Check boxes, switches and radio buttons with a label are as tall as buttons and inputs, so they line up and are easier to hit. Row highlights stop before the scroll bar.
- Pressing empty space or plain text takes the focus from a field, as in a browser. Tab goes on from there.
- After a click, the first arrow key in a tree, list, table, slider or tab strip shows where the keyboard is.
- Outside a form, "required" shows only after the field was visited or changed.
- Left and Right move between the open menus of a menu bar. Right no longer activates an ordinary item. The bar lights the menu that is open, and pointing at another title opens that one.
- Closing the selected tab selects the one that took its place, not the first. A middle click closes a closable tab.
- Fixed and maximum sizes win over the minimum of a parent, and text is measured at the width it gets, so it no longer loses its last line.
- A click is no longer lost when the press itself moves the button, for example because leaving a field showed an error above it.
- Errors and hints under a check box, switch or other narrow control wrap in the width of the form instead of being cut.
- Toasts wait instead of covering an open dialog. `segmented`, a row of radio buttons and `breadcrumbs` shorten their texts when there is little room instead of drawing outside. Suggestions no longer open only to repeat the text, and a text box of one row is as tall as an input.
- Scroll views, `virtual_list` and `virtual_grid` lay their content out beside the scroll bar instead of under it. `.overlay_scrollbars(true)` is the old way.
- `h_align` places a child across its column, `v_align` across its row, and both within a grid cell. They had no effect there. `.centered(560.)` centres a view of limited width. `for_each` and `for_each_keyed` have `.gap(..)`.
- The menu of tabs that do not fit can close them, by the cross, a middle click or Delete.
- Toasts fade and slide in, and the others move over.
- In wrapped text, a word too long for a line is split wherever it stands, without leaving an empty line after it. Lines also break after hyphens, inside paths and web addresses, and between Chinese and Japanese characters.

**Fixes to what 0.4.1 did**

- One change of a signal no longer asks a view about data that its parent is about to remove it for: views are brought up to date ancestors first, a popup after its opener. This could panic, or not, depending on how many views came before. Memos and effects still run before any view is rebuilt; in a row of a list, read with `.get(i)`, see [Signals](crates/sagui/docs/reactivity.md).
- `cx.focus` in a `FocusLost` handler wins, instead of leaving two widgets focused.
- A focus scope goes with its root, instead of trapping Tab in a part of the window that is gone.
- A theme or a style closure that computes a size which is not a number no longer panics.

**Breaking**

- `combo_box`, `list_box`, `grid_view` and `tree_view` are gone: use `select`, `list`, `table` and `tree`. `segmented_control` is `segmented`.
- `multi_line_text_box` is a plain field: `.language` and `.line_numbers` moved to `code_box`, which also replaces `syntax_viewer`. `SyntaxLanguage` and `tokenize` are gone, and `{{name}}` is coloured only with `.highlight_placeholders(true)`.
- A plain `multi_line_text_box` wraps long lines. `.word_wrap(false)` scrolls them sideways, as before.
- `Theme::LIGHT` and `Theme::DARK` are gone: use `Theme::sagui().light()` and `.dark()`.
- `FontSpec` has a new field: build it with `FontSpec::new`.
- The theme, table column, popup, toast and drag APIs changed. `number_input` takes any number type and has no default range. Validators return any error that converts, so `Err("..".into())` becomes `Err("..")`.
- `date_picker` and the other date and time fields take `.read_only(..)`, and number fields take `.placeholder(..)`.
- `SimpleDate::try_new` and `SimpleTime::try_new` give `None` for a date or time that does not exist.
- The arrow keys of a slider or number field whose maximum lies between two steps lead back to the steps.
- A form reset also drops text a number field had rejected, which used to stay on screen and keep the form invalid.
- A splitter in a column or a scroll view is as tall as its panes; it took an endless height and hid what came after it.
- Tooltips wait 500 ms, required fields say so in words, and buttons inside fields act on release.
- `Run::on_click` is no longer a public field: make a link with `.link(..)`.
- `TreeRow`, `RenderPrimitiveStats` and the other structs that the library hands out are `#[non_exhaustive]`, as are `Query`, `Sort`, `Token`, `CLike` and `Quote`, which have constructors and methods.
- `ProgressBar::indeterminate_signal` is deprecated in favour of `indeterminate`.
- `DispatcherMergeKey` and `TrayClickDisambiguator` left the prelude; they are in `sagui::core::platform`.
- `MenuItem`, `LocaleFormats` and the enums that may grow are `#[non_exhaustive]`: match them with a `_` arm, and make them with their constructors or from `LocaleFormats::default()`.

**Tests**

- `ui.select(..)` drives a select by name. `ui.radio(..)` does it for radio groups and `segmented`. A locator has the role shortcuts of the application, such as `ui.row(..).checkbox(..)`, with `right_click` and `expect_error`, and `ui.cell(..).scroll_into_view()` finds a row that is not on screen. `expect_text` fails when text is only painted and no semantic node carries it. Reduced motion is on by default.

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
- See the [headless guide](crates/sagui/docs/headless-testing.md) and [0.3.4 documentation](https://github.com/Levyks/sagui/tree/v0.3.4).
