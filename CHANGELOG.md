# Release notes

## Unreleased

- `sagui_i18n::load!` says which language the text beside a missing message is from: `` `status.delivered` is missing; in pt-BR it is "Entregue" ``.

## 0.6.3

- The highlight and the focus ring of the pane button of a `navigation_view` with `.header_beside_button()` stay on the button. They were as wide as the pane, and the highlight hid the header.

## 0.6.2

- Copy and cut in a browser reach the system's clipboard on a page that is not served over HTTPS, from a button, a menu and the keyboard. The text stayed inside the application there, and nothing said so. See the [browser guide](crates/sagui/docs/wasm.md).
- The titles of `nav_section` in a `navigation_view` are semibold and stand near the rows they name, with more room above. They stood halfway between two groups. A pane with sections is a little taller for it, by 12 DIP for each.

## 0.6.1

- A window on Windows shows the icon of its program file, as Explorer does, in the sizes for its monitor. It had the plain icon of Windows, unless `App::icon_rgba` gave another.
- `App::icon_rgba` is the big icon too, in the taskbar and Alt+Tab.
- A guide to [the application's icon](crates/sagui/docs/app-icon.md) on Windows and Linux.

## 0.6.0

What people write before reading the guides now does what they meant, and programs are smaller. Some changes affect the layout of an application.

**Smaller**

- sagui has its own windows and its own link to screen readers on Windows, and its own page in browsers, in place of `winit` and AccessKit. Linux and macOS keep both. A counter for Windows went from 1.04 to 0.69 MB, a client with ten tables from 6.24 to 4.04 MB, and a web application is about 250 KB smaller.
- Two lines in `main.rs`, with `sagui::Allocator`, make a program another tenth smaller, on Windows and in browsers, and no slower. It goes over the allocator of the system or another, such as mimalloc. See [binary size](crates/sagui/docs/binary-size.md#the-allocator).
- One more table or list of a new item type costs about 9 KB and 6 KB where it took 49 and 32, one with keys of another type hardly more, and the modifiers of a view are no longer copied into every page.
- Sorting a table of 200,000 rows by a number takes half the time. A change of one of them takes a millisecond more.
- A small Windows program needs less memory and about half the processor time to start.

**Screen readers**

- They work in browsers, with the feature `a11y`: a button that only they see turns it on, since a page cannot know that one is running. See the [accessibility guide](crates/sagui/docs/accessibility.md#in-a-browser).
- On Windows a row of a list says its own place and how many there are; the first said it was the second. A link to the open page can be pressed, and text in another language is told when the language changes.

**Changed layout**

- A view that only wraps another keeps its width: a list, field or card in `stack!`, `show`, `when`, `either`, `switch`, `for_each`, `border`, `drop_zone`, `toast_host`, `context_menu`, `busy_indicator` and the like fills a column as it does on its own. It shrank to its content before. `.hug_width()` on the wrapper brings that back.
- In a row, a button, text or field without a label stands beside the box of a labelled field, not beside its label. `.align(Alignment::Start)` on the row brings everything back to the top.
- `.h_align(..)` and `.v_align(..)` work wherever a view gets more room than it needs: in a `dock!`, a `border`, a splitter pane, the window and with `.flex(..)`. Outside of a stack, grid, column or row they did nothing without a size or maximum. Look for calls that had no effect: they move things now.
- The label of a checkbox, radio button or switch wraps in the width it gets, with the mark beside its first line. It was cut off before. In a row it stays on one line, as the row gives each view its own width.
- A `GridLength::Auto` row is as tall as the text that wraps in its cells. It had room for one line only.

**Changed**

- Two rows with the same key no longer end the program. Lists, tables, selects, trees, virtual lists and `for_each_keyed` show both, each with its own item; choosing one chooses both. Debug builds say on standard error which rows and where, the inspector lists it as `same_key`, and a headless test fails unless it asks for `TestBuilder::allow_repeated_keys`. See [data controls](crates/sagui/docs/data-controls.md).
- The type of a window that `sagui_winit` hands out on Windows and in browsers is its own, `sagui_winit::sys::window::Window`, with the names of `winit`.
- The `wgpu` renderer is not offered in browsers, where it never worked.
- A Windows shortcut that starts a program minimized or maximized is followed.
- `segmented`, `radio_group` and `select` show strings without a `.label(..)`. Options of another type without one still show nothing, which debug builds now say on standard error.
- The line and the dots under the pointer in a `line_chart` glide from one time to the next, the values follow the pointer, and all of them fade in and out. They jumped before.
- `navigation_view(..).header_beside_button()` puts the header in the row of the pane button.
- `LinearGradient` and `RadialGradient` turn into a `Brush`, so `cx.fill_rect(bounds, gradient)` works.
- `ReactiveProp::Dynamic` holds an `RcFn` and not an `Rc`: make one with `ReactiveProp::dynamic(|| ..)`.
- In a release build, a value that panics while a closure that sagui holds is dropped ends the program after its message. Debug builds unwind as before.
- `PaintCx::faded` paints something at a part of its strength, for a widget of your own in which something comes or goes.
- `router.set_current(route)` changes the address of the page on show, which stays: for a tab, a filter or a selected row.
- `sagui::utc_offset(at)` says how far the user's clock is from UTC at a moment, on every platform. Calendars on Android mark the day of the user, not that of UTC.
- `load.error_as::<E>()` and the same of a `task` give the error itself, to tell errors apart. The text of an error is made when it is read, so one worded by the messages of the application changes with the language while it is on screen.
- A `line_chart` writes the times of the user's clock with `.local_time()`, and those of any other with `.clock(..)`, also across a change to or from daylight saving time.
- `.await_children(has, |key| async { .. })` loads the children of a tree's branch with a future.
- `expect_no_overflow` and the overflow count of the developer tools notice text that is cut off without an ellipsis or a tooltip to say so, in a label, text block, button, badge, checkbox, radio button or switch. A test that passed may fail for it.
- `assert_accessible` in headless tests fails for a radio button or segment without a name.
- A widget of your own that wraps a view measures it with `TreeLayoutCx::measure_wrapped`, or calls `wraps` after measuring, to keep its width too. One that draws a label above its control returns `NodeFlags::CAPTIONED` from `initial_flags`. `NodeFlags` has 16 bits.

**Fixed**

- Text that wraps keeps the spaces at the start of a line and those between words, in `text_block`, wrapped table cells, `details` and messages of fields, so JSON and code stay indented. Only the spaces where a line was wrapped go. Text written with spaces that did not show before shows them now. A tab is four spaces.
- A multi-line field no longer splits a word that fits when several spaces follow it at the edge.
- A hidden view takes no gap and no cell in `wrap_panel`, `uniform_grid`, `tool_bar`, `dock!` and `for_each`, as in a row or column, and leaves no line in a `button_group`.
- The browser host and `sagui-webview` work on a page whose Content Security Policy has `style-src 'self'`. The [browser guide](crates/sagui/docs/wasm.md#put-it-on-a-page) has a whole policy that is enough.

## 0.5.2

- What is dragged by holding it with a finger, such as a card or a row, comes along sooner in a browser: after 0.4 seconds, counted from the touch. It took half a second from the next frame, and who moved before that scrolled the page. On Android it also counts from the touch now.

## 0.5.1

- In a browser on an iPhone, a list or table at its start or end no longer keeps a finger that could scroll the page. Safari decides at the first movement, before sagui had. `TouchInfo::at` lets a widget of your own that scrolls say which way it can.
- A slider is easier to drag with a finger: on the thumb it keeps every movement, and beside it also a slanted one.
- The guide on [writing a widget](crates/sagui/docs/custom-widgets.md#dragging-with-a-finger) says how a widget that is dragged keeps the finger.

## 0.5.0

A new look, new data controls, Android and an inspector, with breaking changes. Read [Migrating from 0.4](crates/sagui/docs/migrating-to-0.5.md) before upgrading.

**Breaking**

- `combo_box`, `list_box`, `grid_view` and `tree_view` are gone: use `select`, `list`, `table` and `tree`. `segmented_control` is `segmented`.
- `multi_line_text_box` is a plain field: `.language` and `.line_numbers` moved to `code_box`, which also replaces `syntax_viewer`. `SyntaxLanguage` and `tokenize` are gone, and `{{name}}` is coloured only with `.highlight_placeholders(true)`. It wraps long lines; `.word_wrap(false)` scrolls them sideways, as before.
- `Theme::LIGHT` and `Theme::DARK` are gone: use `Theme::sagui().light()` and `.dark()`.
- The theme, table column, popup, toast and drag APIs changed.
- Containers such as `StackPanel`, `Border` and `Splitter` have no type parameters, so a function can name what it returns, and a deeply nested page no longer needs `.boxed()` to fit on the stack of a debug build. A view can no longer borrow: `View` is `'static`, and `.capture_id(..)` is gone in favour of `.bind_ref(..)`.
- `number_input` takes any number type and has no default range. Validators return any error that converts, so `Err("..".into())` becomes `Err("..")`.
- `field(..)` titles and `.accessible_label(..)` take text or a signal or closure that follows the language, so `name.into()` no longer compiles there.
- `FontSpec` has new fields and is `#[non_exhaustive]`: build it with `FontSpec::new`. `Run::on_click` is no longer a public field: make a link with `.link(..)`.
- `MenuItem`, `LocaleFormats`, `TreeRow`, `RenderPrimitiveStats`, other structs the library hands out and the enums that may grow are `#[non_exhaustive]`: match with a `_` arm, and make them with their constructors or from `LocaleFormats::default()`.
- `DispatcherMergeKey` and `TrayClickDisambiguator` left the prelude; they are in `sagui::core::platform`. `ProgressBar::indeterminate_signal` is deprecated in favour of `indeterminate`.
- Tooltips wait 500 ms, required fields say so in words, and buttons inside fields act on release.
- A default Windows application draws with Direct2D instead of in software: text looks different and it uses more memory. See [default renderers](crates/sagui/docs/migrating-to-0.5.md#default-renderers).
- `winit` without any renderer feature is a compile error which names them.
- `TrayIconConfig` has a new field, `tooltip_source`, for a tooltip that follows a signal or the language.

- The highlight of a table row or header is square and fills it, and a header lights up only if a click on it sorts or selects. A focusable widget stays `HOVERED` while the pointer is over a view inside it, so a clickable card no longer goes dark over its chart.

**New controls**

- `select`: search that ignores case and accents, several choices as chips, groups, disabled items, items made from typed text, your own rows, and remote sources with paging, loading, errors and retry. `select_of` takes any type that implements `Choice`.
- `table`: typed `Column` values, horizontal scrolling, pinned columns, editing in cells, check boxes, sorting by several columns, resizing, reordering, hiding, groups, totals, expandable rows, search, copying to a spreadsheet, and rows that load from a server. Rows may have heights of their own, asked when the data changes rather than on each frame.
- `list` and `tree`: groups that close, check boxes, search, several selected rows, rows of different heights, connector lines, and drag to reorder, also from the keyboard.
- A tree with `selected_many` has the keys of a list: arrows move and select nothing, Space adds or removes the row when there is no check box, Enter keeps a selection that holds the row, and Ctrl or Cmd with A selects every row on screen. What is selected or checked among children it got from `load_children` stays so when the items are written again.
- `dialog` with `dialog_buttons`, and `toasts()` for notifications with a kind, an action and a duration.
- `text_input(..).suggestions(..)`, `date_range_picker`, `time_input`, `range_slider`, `segmented`, `radio_group`, `badge`, `count_pill`, `breadcrumbs`, `empty_state`, `skeleton`, `virtual_list`, `virtual_grid`, `form_field`, `command_palette`, `icon_button`, `icon(..)` and `tooltip_view`.
- `code_box` for code, JSON and XML, with highlighting, line numbers and a read-only form. Languages are values such as `syntax::JSON`, and you can define your own.
- Drag and drop between views, and files dropped on a view with `drop_zone`, in a browser too: it gives a `PickedFile` for each, with a name and contents, and a path on a desktop. Tabs can be reordered and moved between strips; those that do not fit are listed in a menu, which can also close them.
- `breakpoints` and `responsive`, for another layout when there is less room.
- Popups opened from code, with `cx.popup(view)`, choose their side and alignment, where focus goes and what closes them.
- `text_handle` reads and sets the selection of a text box, inserts, replaces, scrolls and undoes. Undo stores changes instead of copies, and typing in long texts is many times faster.
- Number, date and time fields take `.read_only(..)`, number fields take `.placeholder(..)`, and `SimpleDate::try_new` and `SimpleTime::try_new` refuse what does not exist.
- `row![..].align_controls()`, also on `wrap_panel`, lines views up on their inputs, so that a button sits level with the fields beside it.
- `min_width`, `max_width`, `min_height` and `max_height` on every view, `.padding` on forms and tab controls, `.centered(560.)`, and `.gap(..)` on `for_each`.
- Italic text: `.italic()` on labels, text blocks and markup runs.
- `sagui-icons` (feature `icons`), an optional `chrono` conversion, and `sagui-webview`, a web page inside a layout: the system's engine on Windows and Linux (X11), an `iframe` in the browser. macOS is only compiled, never run.
- Also: `scroll_handle`, `debounce`, `memo`, `system_dark`, `ui_dispatcher`, `toast_host(..).placement(..)` and `.inset(..)`, `cx.clipboard_set_files(..)`, `wrap_panel(..).align(..)`, and `get_untracked` where it was missing.
- For widgets of your own: `Transition` moves a value over time, `drop_edge` and `paint_drop_mark` show where a drop lands, and `Cx::request_paint_in` redraws a part.
- The package has the README and the guides, and docs.rs shows them as `sagui::guide`. A documentation site with a live example of every control replaces the component catalog.
- `info_bar`, `details`, `status_dot`, `metric_card` and `master_detail`.
- `metric_card` takes `.line_tone(..)` and `.chart_beside(..)`, `toggle_button` an `.icon(..)`, table columns `.hide_below(..)` and lists `.activate_on_click()`.
- `uniform_grid` has `.min_column_width(..)`: as many equal columns as fit, below each other in a narrow window.
- `interval`, chart legends, `LocaleFormats::integer` and `number`, `sagui_i18n::grouped`, and lists that take a `Vec` or an array.
- `table`: `.activate_on_click()` opens a row with one click, `.max_rows(n)` makes it as tall as its rows, `.frameless()` fits it in a card, `.row_tone(..)` tints rows, and `.header_style(..)` and `.cell_padding(..)` restyle one table.
- Lists and tables keep what is on screen in place when rows arrive or are removed. `.follow_end(true)` follows new rows, `ScrollHandle::at_end()` and `unseen()` tell where the user is, and `list` has `.max_rows(n)` and `.frameless()` too.
- Text can be shortened in the middle (`TextTrimming::MiddleEllipsis`), in labels, text blocks and table text columns. `.tooltip_when_cut()` shows the whole text only when it is cut, and `text_block(..).line_height(..)` sets the line height of one block.
- `code_box` marks ranges of its text as errors, warnings, information or highlights, with tooltips and signs beside the line numbers. `.quiet()` gives a read-only box a soft look for use inside a card. Added `syntax::PROTOBUF`.
- Command palette: results from your data (`results`) and from slow searches (`remote_results`), a second line and trailing text (`palette_item`), best matches first across groups, a limit for each group (`group_limit`), and the number of results spoken to screen readers.
- `navigation_view`: titled sections (`nav_section`), a header, a footer and footer items, badge tones and `compact_width`. Items scroll when they do not fit, and a folded item shows its name.
- `.style(..)` on `select` and on date, date range, time, colour and code fields. `border` and `card` take a line width for each edge and a radius for each corner. The placeholder of a `select`, its busy message, window titles and the tray tooltip can follow signals.
- `list` and `table`: `.immutable_rows()` promises that a row with the same key never changes, so that a filter or search asks only about new rows, as in a log with thousands of messages a second. `.shown_into(signal)` gives the number of rows a filter leaves.
- For widgets of your own: `PaintCx::measure_text_styled`, `Cx::autoscroll_while_held`, `ScrollHandle::viewport` and `BadgeTone::colors`.

**Data from outside**

- `load` shows data fetched by a future, with loading and error views, retry, refresh and `every`.
- `task` and `button(..).action(..)` run actions that are busy while they run, run once at a time and report errors.
- `App::spawner` runs these futures on tokio or another executor. `UiDispatcher::batches` takes streams of messages: each `Batch` holds what arrived and says how many were dropped since the one before.
- Tests answer, fail or hold requests with `headless::Replies`. See [Work that takes time](crates/sagui/docs/async-work.md).

**Pages and routes**

- `router` keeps a history with back and forward, pages that keep their state, leave guards and `link`. `nav_routes` puts a `navigation_view` beside its pages.
- `App::routes` ties it to the browser's address and history, Android links, and a path on the command line or from a second instance.
- Alt+Left and the back button of a mouse reach any view with `on_back`, also without focus.

**Languages**

- New crates `sagui-charts`, with line charts and sparklines, and `sagui-extras`, with a hex view. See [Charts, bytes and web pages](crates/sagui/docs/more-crates.md).
- New crate `sagui-i18n`: the texts of your application in every language, as typed fields (`t.greetings.hello`) from one TOML file for each. Missing messages and wrong parameters or plural forms stop the build, and texts, plurals and decimals follow the language live. See [Translations](crates/sagui/docs/translations.md).
- `sagui::system::languages()` gives the languages the user chose, and `localization::for_user([..])` starts in the closest one the application has: pt-PT gets pt-BR before the user's next language. `sagui-i18n` has `locale_for_user([..])`.
- `host::localization()` is the live locale of a window, for crates that translate text. A window title or tray tooltip that depends on the language is right from the first frame.

**Inspector**

- `sagui-inspect`, like the developer tools of a browser: pick a widget in the running application, see the line of code that made it and why it has its size, and find cut off text, covered controls and other problems. It has a window (Ctrl+Shift+I), commands, and an MCP server for AI agents, and looks into browser pages and Android applications too. Turn it on with the feature `inspect`; release builds contain none of it. See [Inspector](crates/sagui/docs/inspector.md).

**Android and phones**

- Applications run on Android: feature `android`, `sagui::android_main!` and a Gradle template in `templates/android`. See [Running sagui on Android](crates/sagui/docs/android.md).
- `page_stack`, `bottom_sheet`, `pull_to_refresh`, `swipe_actions`, `zoomable` and `navigation_view(..).bottom_bar()`, on every platform. See [Views for phones](crates/sagui/docs/phone.md).
- In a narrow window with touch density, dialogs, selects and pickers open from the bottom edge.
- Holding a word on Android and in the browser selects it, with handles and a bar with Cut, Copy and Paste; holding anything else opens its context menu. `App::touch_screen` adds that to a desktop application.
- `.on_back(..)` handles the Back gesture. `Event::Pinch`, `Event::PanEnd`, `Cx::capture_pan` and `Cx::haptic` are for widgets of your own.
- A scroll view whose content is not a whole number of pixels tall lets go at its end, so what is around it scrolls on.

**Desktop and system**

- `sagui::system` opens links and files, shares, picks and saves files and folders, asks for permissions and shows notifications, on Android, the desktop and the browser. What a platform cannot do it says, and the headless harness records the calls. See [system services](crates/sagui/docs/system.md).
- `App::app_id(..)` names the application to the system. `App::remember_window()` and `cx.open_window_remembered(..)` open windows where they were closed, and `App::single_instance(..)` hands a second start to the running copy. See [Desktop applications](crates/sagui/docs/desktop.md).
- A secondary window shows the pointer of what is under it, and `App::on_file_drop` also hears of files dropped on it.
- Linux: text is drawn where the DejaVu fonts are not installed, Chinese and Korean have their own shapes, the window follows the desktop's light or dark setting, and the tray icon works, with a native menu. A tray or a web view needs GTK 3.
- When the compositor or display server stops, `run` returns with a message instead of a panic on Wayland.
- On Windows, animations, timers and batched updates no longer stop while a window is moved or resized by its frame, or while a menu is open.

**Browser**

- Input methods and on-screen keyboards type into text fields, and the page keeps the scrolling and the shortcuts the application does not use. Tried on Android, never on iPhone or Safari.
- Text fields copy to the system's clipboard and paste from it.
- Two fingers over the canvas zoom the page, unless the application is using the first one or what is there takes a pinch.
- The wheel scrolls what it is over, also before the pointer has moved over the canvas.
- `open_window` does nothing but warn: it made a canvas that was not on the page.
- The new feature `canvas` draws with the browser itself.
- An application that panics in a browser writes the message and the line to the console, where there was only "unreachable". A panic hook set before `App::run` is kept.

**Rendering and text**

- Text of the software and wgpu renderers in fonts with a line gap, such as Consolas, sat higher than in GDI and Direct2D.
- In a row with `align_controls`, text of another font stands on the same line as the text beside it.
- The new default feature `native` picks the renderers: Direct2D with GDI behind it on Windows, Canvas 2D in the browser, software elsewhere. A default Windows or browser build no longer compiles the software renderer.
- When a renderer fails for good, the application moves to the next one and keeps its state. `App::on_backend` and `Cx::backend_name` tell which is in use. `d2d-offscreen` draws with Direct2D without a window.
- The software and wgpu renderers draw Chinese, Japanese, Korean, Thai, symbols and emoji with system fonts. They showed empty boxes before. Arabic and Hebrew still need GDI, Direct2D or the browser.
- Emoji are in colour in the software, wgpu and Direct2D renderers.
- wgpu loads only the graphics API it uses, so it starts faster. OpenGL is no longer built on Windows, where AMD's driver could hang or crash the process.
- Bold monospace text is bold in software and wgpu, semibold Chinese, Japanese and Korean looks semibold in GDI, and GDI no longer fades the edges of a scaled image.
- In multi-line text the caret and selections are where the letters are, also in fonts that move pairs of letters closer.
- In wrapped text a word too long for a line is split where it stands. Lines also break after hyphens, inside paths and web addresses, and between Chinese and Japanese characters.
- A damaged font file can no longer end the application by asking for gigabytes.
- Fonts can be bundled by name with `App::font`, in every renderer, and chosen with `App::ui_font` and `App::mono_font`. Weights by number and variable fonts.
- `label`, `text_block` and table columns take `.tabular_digits()` and `.letter_spacing()`. Number columns and `metric_card` values have digits of equal width.
- `sagui-icons` has every icon of Lucide 1.96.0, under their current names; the earlier constants remain. `icon_svg!` (feature `derive`) makes an `Icon` of your own SVG file, checked while compiling, and `Icon` data can change the stroke width and fill shapes.
- Ending a text in an ellipsis no longer splits an emoji or an accented letter.
- GDI draws text as wide as it measures it. It kerned what it drew but not what it measured, so carets and selections drifted from the letters in long texts.
- A window with only a pulsing status dot uses almost no processor: slow movements ask for few frames, only what changed is drawn, and a minimised window or a hidden page asks for no frames.
- Searching lists, tables, trees and selects allocates less, and tabular digits cost less in GDI.

**Look and behaviour**

- Views in table cells shrink to the cell, and `wrap_panel` no longer wraps a line because of a rounding error.
- `Theme::sagui()` is the default and `Theme::windows()` the Windows look, each light and dark, with accent, corner and density options. `App::theme_mode` switches while the app runs.
- Every control takes its colours, corners, sizes and text from the theme, with tokens of their own for sliders, switches, progress bars, badges, toasts, tooltips, tabs, scroll bars, table headers, the bars of a phone and sheets.
- `.style(..)` changes one check box, radio button, switch, slider, progress bar, badge or text field, and `.strip_style(..)` a tab strip.
- `theme_scope_with` makes the theme of a part of the window from the one around it. Popups, lists, menus and tooltips opened inside a theme scope have its theme.
- Hover, switches, tabs, expanders, tree branches and toasts move briefly, unless the system asks for reduced motion.
- Every control works from the keyboard and through accessibility actions. Focus scrolls into view, and stays in place when the focused control goes away.
- Whatever writes what it shows takes anything that binds it, not only a signal: popups, expanders, tabs, `navigation_view`, the splitters, `CheckBox::indeterminate`, `MenuItem::checkable` and `App::maximized_signal`. `MenuItem::checked` marks an action of your own.
- Sliders, expanders, `radio_button`, `calendar` and the splitters have `on_change`.
- Dates, times and numbers follow the app's locale.
- Links in a `markup_text_block` work from the keyboard and screen readers and are followed on release. The block's text is read. A `selectable` text can be copied with Ctrl+C.
- Check boxes, switches and radio buttons with a label are as tall as buttons, so they line up and are easier to hit.
- Pressing empty space or plain text takes the focus from a field, and the first arrow key after a click shows where the keyboard is.
- Outside a form, "required" shows only after the field was visited or changed.
- Left and Right move between the open menus of a menu bar, and pointing at another title opens it. Right no longer activates an ordinary item.
- Closing the selected tab selects the one that took its place, and a middle click closes a closable tab.
- The arrow keys of a slider whose maximum lies between two steps lead back to the steps.
- Fixed and maximum sizes win over the minimum of a parent, and text is measured at the width it gets, so it keeps its last line.
- `h_align` places a child across its column and `v_align` across its row, also in grid cells. They had no effect there.
- Scroll views lay their content out beside the scroll bar instead of under it. `.overlay_scrollbars(true)` is the old way.
- A splitter in a column or a scroll view is as tall as its panes, instead of endless.
- A click is no longer lost when the press itself moves the button. Errors under a narrow control wrap in the width of the form, and toasts wait instead of covering a dialog.
- Moving over the rows of a table, tree or list redraws two rows instead of the window, and in the software renderer a small redraw is cheaper than a full one.
- A view is no longer asked about data that its parent is about to remove it for, which could panic or not, depending on what came before it. Memos and effects still run before any view is rebuilt: in a row, read with `.get(i)`, see [Signals](crates/sagui/docs/reactivity.md).
- `cx.focus` in a `FocusLost` handler wins instead of leaving two widgets focused, a focus scope goes with its root, and a theme that computes a size which is not a number no longer panics.
- Keyboard focus on a widget taller than its scroll view no longer scrolls it back to the top.

**Tests**

- `assert_accessible` reports tables, lists and trees without a name.
- `ui.select(..)` drives a select, and `ui.radio(..)` radio groups and `segmented`. A locator has the role shortcuts, such as `ui.row(..).checkbox(..)`, with `right_click` and `expect_error`, and `ui.cell(..).scroll_into_view()` reaches a row that is not on screen.
- `expect_text` fails when text is only painted. Reduced motion is on by default.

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
- Tests: text fields take PC shortcuts such as Ctrl+A on a Mac too, so a test does the same on every system.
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
