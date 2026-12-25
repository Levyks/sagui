# Sagui release checklist: 0.4.1 → 0.5.0

Continues [ROADMAP.md](ROADMAP.md), which is complete for 0.3.4 and 0.4.0 and stays unchanged as a record.

| Release | Goal | Breaking |
| --- | --- | --- |
| **0.4.1** | Fix the bugs found by the first real application and by the widget audit | No |
| **0.5.0** | Everything else, together: the new look, a theme every widget obeys, a real popup layer, one data engine for `select`, table, list and tree, better inputs, drag and drop, and removal of the old index-based controls | Yes |

The sections inside 0.5.0 are an order of work, not separate releases. There are no intermediate versions.

## Resume here

| Field | Current value |
| --- | --- |
| Baseline | `0a1853f` on `main`, tag `v0.4.0`, not pushed or published |
| Active release | 0.5.0. Integrated on branch `release/0.5` in the worktree `.claude/worktrees/int`. The main checkout stays on `main` at 0.4.1, because the license generator uses it by path |
| Progress | 152/152 tasks. 0.4.1: 16/16, 0.5.0: 136/136 |
| Next action | The author pushes and publishes |
| Last verified task | E08 |
| Waiting on the author | Pushing and publishing 0.5.0. A push to `main` also publishes the documentation site |

**After a context reset:** read this file, run `git status --short --branch` and `git log -3 --oneline`, and look at the current diff before resuming. Leave the untracked `design/`, `review/` and `framework-bench/` folders alone.

**Progress rule.** Give each bug a failing test first. Change `[ ]` to `[x]` only after checking the task's acceptance criteria. For partial work leave the box open and write the exact remaining step in the log. Add an evidence line and update the table above at every stopping point. Put newly found work under the release that owns it, with a new ID. Never renumber.

**Trust rule.** Line numbers and claims below describe `0a1853f`. Check them again before acting. Each finding is marked:

- **Ran**: reproduced by a test, by the license generator session.
- **Read**: seen in the source, not run. Its first step is a failing test. If the test passes, record that and close the task.

### Execution log

| Date / revision | Task IDs | Files, tests or artifacts and result | Remaining work |
| --- | --- | --- | --- |
| 2026-12-24 / `0a1853f` | Planning | Read the license generator report and its repros, all widget sources' public APIs, and the popup, input, table, select, form and theme code. Nothing was built or run. | F01 |
| 2026-12-24 / 0.4.1 | F01 F02 F05 | hit_testing.rs (4 of 10 seen failing first), hidden_windows.rs startup theme. The signal half of F05 did not reproduce on 0.4.0 and stays as a regression test. | Native title bar follows the OS; N04 changes that. |
| 2026-12-24 / 0.4.1 | F03 F04 F10 | input_layout.rs, required_message_follows_the_active_locale, range_warning unit test. The Form derive stays English because ValidationError cannot grow a field compatibly. | I14 localizes the derive. I05 changes the range. |
| 2026-12-24 / 0.4.1 | F06 F07 F08 F09 | popup_tests.rs, 19 tests, 18 seen failing first. All four claims were real. | PopupPlacement::Top covers its anchor, initially open popups use empty bounds: C02. |
| 2026-12-24 / 0.4.1 | F11 F12 F13 F14 | data_tests.rs, 10 of 11 seen failing first. guides.rs compiles the documentation examples. | None |
| 2026-12-24 / 0.4.1 | F15 F16 | 370 tests in the merge gate. Matrix: four backends, all features, winit hidden windows, Direct2D conformance, tray, 100k tree, WASM release, isolated consumer, rustdoc. License generator repros: 9 pass, the 2 left are L02 and L04. Sizes with winit,gdi,locale-en: counter 1,022,464 (+5,632), permissions 1,290,752, form 1,702,400, data_table 1,453,056. Local tag v0.4.1. Removable in the license generator: registry theme read, .visible in place of show, row! in place of grid!, Portuguese required validators. | Not run: Linux and macOS, a real tray icon. Not published. |
| 2026-12-24 / 0.5.0 | B01 B03 B04 N01 | 0.4.0 pictures: 32 PNGs in target/base-040/shots of the main checkout (light, dark, 100%, 125%, software, GDI). scripts/check-size.ps1 with benchmarks/size-limits.json, also in CI. The kurbo stroker (110,080 bytes) is replaced by a built-in one (about 32 KiB), checked against tiny-skia at four scales. Counter 946,688 bytes, 70,144 below 0.4.0. Semibold uses the real Segoe UI Semibold face in GDI, DirectWrite, software and wgpu, else Bold. | B02: build times are measured with E05. macOS Bold may load a variable font as Regular (read, not run): check in E04. |
| 2026-12-24 / 0.5.0 | C10 | responsive.rs and scroll_handle.rs. breakpoints() and responsive() are right on the first painted frame through one bounded second layout pass. ScrollHandle works on scroll, and its horizontal bar can be dragged. | C09 stays open until table, list and tree accept a ScrollHandle (ScrollLink in scroll.rs). |
| 2026-12-24 / 0.5.0 | C01 C02 C03 C04 C05 C06 C07 | tree/overlay.rs, dialog.rs. popup_tests, popup_layer_tests, popup_placement_tests, dialog_tests. examples/custom_picker.rs uses only the prelude. docs/popups.md. Popups stay inside the window (C06 decision); tray menus keep their own windows. | Dialog scrim takes its theme token with the theme merge. Not tried in a real window yet: E03. |
| 2026-12-24 / 0.5.0 | N02 N03 N04 N06 N07 N08 N09 | style/theme.rs, style/source_tests.rs, docs/theming.md. The contrast sweep covers both presets, both modes, 10 named and 200+ custom accents, and was seen failing with a broken derivation. Full gallery repaint unchanged: 12.7/6.5/10.8 µs before, 12.5/6.7/10.5 µs after. | N05: widgets still hold literal sizes. Following the Windows accent colour (optional in N04) not done. |
| 2026-12-24 / 0.5.0 | V10 | crates/sagui-icons, 165 Lucide icons, 10 KB of data, optional feature. All 165 byte patterns searched in release binaries: only the icons used are present. Checked by eye at 100, 125, 150 and 200% (software). | GDI, Direct2D and wgpu pictures: E01. sagui-icons joins the publish order after sagui-core. |
| 2026-12-24 / 0.5.0 | C08 D01 D02 D03 D04 D05 | crates/sagui-widgets/src/engine with 26 tests, driver_tests, hidden_windows. 100,000 rows, release: one changed item in a sorted view 8.6 ms (0.4 table 374 ms), re-sort 14 ms (217 ms), filter 2 ms (6 ms), select ~0. Two bugs found by its own tests and fixed. | Rough size of the engine is 100 KB before the old table code goes. Watch it as widgets move over. |
| 2026-12-24 / 0.5.0 | L05 L07 | virtual_rows.rs, list.rs, virtual_list.rs, tests/list.rs (17 tests). 100,000 custom rows build only what is in sight and an idle list does no work. Pictures checked in both modes. | L06: tables and trees. V05: table and tree rows. C09: table and tree. |
| 2026-12-24 / 0.5.0 | V03 V04 V07 V09 I01 I02 I03 I05 I06 I13 I14 M06 | tests/surfaces.rs (16), tests/inputs.rs, form::forwarding. Pictures checked against the mockups in Indigo light and dark and Windows. One merge (surfaces) was committed while its gate had failed; 4ad5d59 fixed it and the gate script now returns an error. | Corrections in progress: menu highlight in dark, one tooltip in core, navigation keyboard, invalid focus ring, wrapping by default. V06: calendar. |
| 2026-12-24 / 0.5.0 | V01 V02 V08 I11 I12 | tests/controls.rs. Segments and latched buttons are neutral after review; purple marks state only. Invalid choice controls colour their own box. | I10: colour picker, with the date work. |
| 2026-12-24 / 0.5.0 | L01 L02 L03 L04 L06 T01 T03 T04 T05 T06 T07 T08 T09 T11 T12 T14 T15 T16 | tests/checkable_tree.rs, tests/list.rs, tests/table.rs. 649 tests pass on be4f269. | Held open: T02 touch scrolling test and last row under the scrollbar, T10 auto_width test, T13 thousands separators, T17 custom failed view test, T18 timings, V05 tree line gap before the checkbox. |
| 2026-12-24 / 0.5.0 | V11 M01 M04 | tests/surfaces.rs, tests/controls.rs, drag_tests.rs (22), docs/drag-and-drop.md. 684 tests pass on b4f6979. A panic in the navigation keyboard after destinations went away was found in review and fixed with a test (d407539). | M03 stays open until a real file drop is tried in a window. V06 waits for the calendar merge. Drag adds about 20 KB to apps that never drag: with the size work. |
| 2026-12-24 / 0.5.0 | O01 O02 O03 O04 O06 O07 O08 O09 O12 O13 E02 | tests/select.rs, guides.rs selects module, examples/select.rs. 719 tests pass on 3386bd1. Most tests were written after the code. | Held open: O05 paste test, O10 compiled async example, O11 unique keys across pages, O14 keystroke time and guides still using combo_box. Opening a select must highlight the chosen item. |
| 2026-12-24 / 0.5.0 | T02 T10 T17 T18 | tests/table.rs, 728 tests pass on 91c2107. 100,000 rows x 50 columns, release, headless without real text: open 2.2-2.4 ms, sort 8.1-8.6 ms, scroll frame 0.12 ms, select 0.09 ms, change one item 2.7-3.8 ms. | T13 stays open for a date column, once the date types are merged. A first commit of this merge (c8720aa) held conflict markers; it was removed before anyone used it. |
| 2026-12-24 / 0.5.0 | C09 V05 | tests/checkable_tree.rs, tests/list.rs, tests/table.rs, tests/scroll_handle.rs. 731 tests pass on 410c9be. Connector lines end 4 DIP before the check box, icon or label, tested. | A second tree over another type adds 142 KB (was 263). The new tree is slower than the old one at 100,000 rows (build 21.3 -> 28.7 ms, check 3.9 -> 6.1 ms): being profiled. |
| 2026-12-24 / 0.5.0 | V12 | tests/motion.rs (8, seen failing against broken versions). 739 tests pass on a65916e. About 4.6 KB; a test proves an idle window does no work. | Reduced motion is read on Windows and web; macOS in progress; Linux needs the app to set it. Not yet watched in a real window. |
| 2026-12-24 / 0.5.0 | V06 I07 I08 I10 | tests/dates.rs, tests/field_focus.rs, tests/controls.rs, tests/inputs.rs. 770 tests pass on 533163f. | I09 stays open: the conversion for a common date crate is only a recipe in the docs. V13 (animated opening) added at the author's request. |
| 2026-12-24 / 0.5.0 | I04 O05 O10 O11 | tests/inputs.rs suggestions, tests/select.rs, popup_layer_tests.rs, examples/select_async.rs. 786 tests pass on dd1b1ce. 100,000 items, repo release profile: 19.2 -> 4.2 ms per keystroke, first one still a full pass; open 3.7 ms. | Remote sources still load when the page appears; loading only on first open is in progress. O14 waits for the guides to leave combo_box. M02: tabs reorder (dc6285a, 805 tests); table, list and tree next. |
| 2026-12-24 / 0.5.0 | T13 | tests/table.rs (a_date_column_follows_the_language_and_sorts_by_the_calendar). passed: 839 on 6e39fb9. | M07 stays open until multi-select lists work by touch and columns can be fixed; M08 follows it. V13: expander and navigation pane merged, tree and list next. Tree at 100,000 rows after profiling: build 17.2 ms (old 16.0), check 4.1 (2.6), 1000 selections 4.24 (3.72). |
| 2026-12-24 / 0.5.0 | M02 M05 I09 N05 | tests/reorder_table.rs, reorder_list.rs, reorder_tree.rs, reorder_tabs.rs; tests/command_palette.rs; chrono feature tests; tests/theme_tokens.rs and theme_literals.rs. passed: 893 on 62fd8d5. | Reordering: grouped, remote and sliding cases are being tested. N05: exceptions listed in the test, plus the four old controls until M08. A resting pointer could make Enter run another command; fixed with tests. |
| 2026-12-24 / 0.5.0 | M07 M08 M09 O14 | docs/migrating-to-0.5.md with tests/migration_05.rs; examples/orders (10 tests); guides use select. test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s on 31ec827. | Q02 answered by the default: the old controls are removed. The orders example found bugs and API gaps that are being fixed. M10 and M11 (native view slot, web view) added at the author's request; the proof is running. V13 waits for list groups. |
| 2026-12-24 / 0.5.0 | V13 | tests/motion.rs, checkable_tree.rs, list.rs (sliding, folding, searching). passed: 1048 on 52e95c1. | List groups close only with .collapsible_groups(). A list without groups still pays about 7.5 KB for it: with the size work. |
| 2026-12-24 / 0.5.0 | E03 | tests/access.rs (every exported control has a row or a stated reason), tests/focus_rules.rs. 1000 tests pass on 9464035. | Headless only: no real screen reader was tried. The tab overflow menu does not say which tab is current. |
| 2026-12-24 / 0.5.0 | E06 | A copy of the license generator runs on 0.5: 12 files, +225 -304. Its tests pass except one that needs the real development key. | Its search matcher, registry theme, required validators and tree rebuilds are gone; one setting on search fields stays by design. Not tried by hand in a real window. |
| 2026-12-24, be663aa | M10 M11 | native view slot and sagui-webview: 18 crate tests, 33 browser checks in Chrome and Firefox by the agent, real window on Direct2D and GDI after the merge | macOS compiled only, never run; Linux shows no pages |
| 2026-12-24, ed19f96 | M12 | full check green with 1,706 tests; catalog checks pass in Chrome and Firefox with canvas and software after the merge | Safari not tried |
| 2026-12-24, f8a23f2 | M16 | 26 new tests, full check green after the merge, key delivery checked in a real window | a tab drag in a real window, in the final round |
| 2026-12-24, afc9798 | M14 M15 M17 | full check green after the merge; typing in 50,000 lines 48 ms to 1.1 ms; no highlighter symbols in a plain text box (link map) | monospace bold in software and wgpu, and glyph fallback, are being looked at |
| 2026-12-24, b4c0abf | E01 | permissions, form and gallery against the mockups in light and dark at 100% and 125%; approved by the author on 2026-12-24, on condition that the theme is not named after a colour (now Theme::sagui) | radio groups to the same row height, highlight clear of the scroll bar in select and list popups |
| 2026-12-24, b75c1ae | M13 M18 | 11 alternating runs: GDI full frames equal to 0.4.1 (median difference -0.74 to +0.21 ms), Direct2D at parity, row hover 4 to 7 times cheaper; Japanese and Chinese forms drawn in software beside GDI | semibold CJK text in GDI is measured too narrow, being fixed; macOS and Linux font lists never run |
| 2026-12-24, f408f3b | M20 | 20 new tests; Tab, typing and Escape tried in a real window; full check, size limits and unused features green | indentation on Enter and the middle click not tried with a real keyboard in the browser |
| 2026-12-24, 09a5e1c | M03 | tried by the author in a real window on Windows: outline while hovering, one file and two files at once with their names | macOS and X11 report no pointer position, never run |
| 2026-12-24, 2e1b782 | M19 M21 M22 B02 E05 | full check with 2,096 tests; phone typing and scrolling tried by the author on Android; Direct2D failing in a real window moves to GDI and software; comparison in docs/benchmarks.md and docs/binary-size.md | iPhone and Safari never tried; wgpu driver hang and binary size of the last merges being worked on |
| 2026-12-24, 938db5d | M23 M24 M25 | full check with 2,151 tests; random tests for presses, layout and line breaks; pictures looked at | press tracking and the permissions example are being made smaller |
| 2026-12-24, d9e75b3 | M27 M28 | package holds README, LICENSE and 18 guides, link check over 23 files and 19 docs.rs pages; fresh project with default features opens a Direct2D window and draws in the browser; default counter 3.3 to 1.7 MB | docs.rs for Linux with all features not built yet |
| 2026-12-24, 008e402 | M26 | 2,164 tests on Debian 13; X11 with openbox, Wayland with headless weston; web pages, tray over D-Bus, light and dark, custom title bar and Alt+Tab tried | a real Linux desktop, a drawn tray icon, input on Wayland, other window managers; a stopped X server still ends the application inside winit |
| 2026-12-24, 6034054 | E03 I10 M12 | full check with 2,225 tests; 8 tests of links that failed before; frame times in Chrome and Firefox in wasm.md | no real screen reader was used; Safari never tried |
| 2026-12-24, 02a1083 | M33 | 2,251 tests on Windows, 2,259 on Debian; 1,236 glyphs equal to an independent reader; 100,000 damaged fonts | Fedora's own font and desktop never tried |
| 2026-12-24, 1b7da9c | N06 | 2,397 tests; draw commands equal to before over 33,800 and 10,224 frames; all sizes within limits | none |
| 2026-12-25, 2ced037 | M30 | three independent reviews with attacks; tried by the author with an AI agent; an application without the feature is byte for byte the same | a real phone, macOS and Linux windows; browser other than Chrome and Firefox |
| 2026-12-25, d324e98 | M29 M32 | two reviews with some 30 findings fixed; the author on an Android 17 phone: pinch, vibration, swipes, text selection, accents, TalkBack; Android 8 on an emulator | Android 9 to 16, an iPhone, camera and location prompts on a phone, the CI job |
| 2026-12-25 / 32f3711 | M31 M34 E04 E07 E08 | Final review by five fresh readers (core, data, controls, hosts, public API and newcomer); everything they proved is fixed with tests. On 32f3711 with the newest dependencies: 2,731 tests on Windows, 2,727 on Debian, all renderers, consumers, size limits, Rust 1.92, Android clippy, macOS check, doctests, 18 packages built from their archives. On a68b86c, one unused import earlier: ten browser runs (canvas and sw, Chrome and Firefox, touch) and the site's 82 pages. Desktop services tried on Windows and X11. | macOS is compiled only, its web view not even that; iPhone and Safari never tried. Left out on purpose, compatible later: required on check boxes, .style on date, colour and select fields, type-ahead in trees, tree state from bindings. |

## Decisions already made

1. **Default theme: Indigo.** Near-black main button. Purple only marks what is checked, selected or focused.
2. **Built-in themes: Indigo and Windows.** Any accent can replace the purple in one line, and Blue ships as a named accent.
3. **Sage is dropped.** The author does not like it. Anyone can get a soft look with an accent and a larger radius. Carbon is not included either, because its amber reads as a warning.
4. **Semibold (600) is the only new font weight.** Segoe UI has no Medium face, so a 500 weight would silently draw as Regular on Windows.
5. **No gradients or blur on controls.** Only floating surfaces get a shadow, made of offset rounded rectangles.
6. **Closures stay the main way to describe items** (`key`, `label`). A small optional trait is added for convenience. See O02.
7. **No async runtime in the core.** Remote loading hands the application a request and a reply object that can cross threads.
8. **One release.** The author chose to ship all of this as 0.5.0. Time is not a constraint, so nothing is cut to meet a date.
9. **Licensing rules, presets and grants stay in the application.**

### Open questions

- [x] **Q01** Ship 0.4.1 publicly, or keep it local and let 0.5.0 be the first public release after 0.3.3? Taken as the default: 0.5.0 is the first public release after 0.3.3, and 0.4.1 stays a local tag. The author can still publish 0.4.1 first.
- [x] **Q02** Remove the old index-based controls in 0.5.0 as planned (M08), or keep them behind a `legacy` feature for one release? Removed (M08), with a row for each in the migration guide.

## Design specification

Mockups: [Merged indigo](https://claude.ai/artifact/GBqRqVyyg33hmMFVvsN3uN#page-merge), private to the author. The values below are the source of truth, so the plan works without the link. Sage still appears in the mockup but is not part of this plan.

### Colours

| Token | Indigo light | Indigo dark | Windows light | Windows dark |
| --- | --- | --- | --- | --- |
| `window` | `#FCFCFD` | `#18181D` | `#F3F3F3` | `#202020` |
| `surface` | `#FFFFFF` | `#1F1F25` | `#FBFBFB` | `#2B2B2B` |
| `text` | `#17171B` | `#F6F6FA` | `#1A1A1A` | `#FFFFFF` |
| `muted` | `#60616B` | `#B1B0BD` | `#5C5C5C` | `#C0C0C0` |
| `hairline` | `#E3E3E8` | `#33333A` | `#E1E1E1` | `#3D3D3D` |
| `control` | `#82838F` | `#868694` | `#828282` | `#9A9A9A` |
| `field` | `#C3C4CE` | `#4A4A56` | `#DADADA` | `#454545` |
| `field_bottom` | `#C3C4CE` | `#4A4A56` | `#858585` | `#9A9A9A` |
| `accent` | `#674ACD` | `#B5A2FF` | `#005FB8` | `#60CDFF` |
| `on_accent` | `#FFFFFF` | `#221844` | `#FFFFFF` | `#000000` |
| `selection` | `#F0EDFF` | `#34304B` | `#EAEAEA` | `#383838` |
| `pill` | `#E2DBFC` | `#423B64` | `#DADADA` | `#484848` |
| `primary` | `#202024` | `#F3F3FA` | `#005FB8` | `#60CDFF` |
| `on_primary` | `#FFFFFF` | `#19191F` | `#FFFFFF` | `#000000` |
| `tree_line` | `#D9D9E1` | `#45454F` | `#D6D6D6` | `#4A4A4A` |

`control` is the outline of checkboxes, radios and switches and must reach 3:1 against `surface`. `field` is the outline of inputs and neutral buttons. `hairline` separates containers and is deliberately faint. In the Windows theme, inputs have a stronger bottom edge (`field_bottom`) and the selected row has a 3 DIP accent bar.

The Blue accent changes only `accent`, `on_accent`, `selection` and `pill`: light `#2C5CC5`, `#FFFFFF`, `#EAF0FD`, `#D6E2FA`. Dark `#9DBBFF`, `#0F1D3D`, `#2A3450`, `#384669`.

### Sizes

| Element | Value in DIP |
| --- | --- |
| Title | 20 text, 28 line, Semibold |
| Body and controls | 14 text, 20 line, Regular |
| Field label, group label | 13 text, 18 line, Semibold |
| Description | 13 text, 20 line, muted |
| Caption, badge, count | 12 text |
| Control and row height | Compact 26, comfortable 32, touch 44 |
| Checkbox and icon | 16, checkbox corner 4 (Windows 3) |
| Corners, control / container | Indigo 7 / 9, Windows 4 / 6 |
| Gaps | 2 title to description, 4 label to field, 16 field to field, 16 between sections, 20 window padding |
| Focus | Buttons: 2 accent ring with a 2 gap. Inputs: accent border plus a 2 soft ring |
| Menu row | 28, inside 4 padding |

## Widget audit

What each widget lacks, and whether an application could add it with today's public API. "No" means only sagui can fix it.

| Widget | State in 0.4.0 | Main gaps | Possible in an app? | Tasks |
| --- | --- | --- | --- | --- |
| `select` | Takes your own structs with a stable key. Picks one item | No search, multiple choice, disabled items, groups, custom rows, remote loading or form support. Clears the choice when its item leaves the source | **No** | D01–D05, O01–O14 |
| `combo_box` | Strings by index. Can filter while typing | Drops down a menu that cannot scroll | **No** | F06, M08 |
| `table` | Typed, keyed, virtual rows, sorting, custom cells, multiple selection | No horizontal scroll. Editing a cell drops focus. Sort and widths are private. Headers are fixed text. No row activation or remote rows | **Mostly no** | D01–D05, T01–T18 |
| `list` | Same engine as the table | Fixed row height, no groups, no reordering | **No** | L05–L07 |
| `tree` | The strongest data widget | Filtering loses checks. Custom checks cannot be mixed. No row activation or multiple selection | **No** | L01–L04 |
| `text_input` | Undo, IME, clear button, validation | No icon, prefix or button inside. No length limit, character filter, read-only mode or suggestions | **No** | I01–I04 |
| `number_input` | Typing, stepping, wheel, validation | Only `f64`. Allows only 0 to 100 unless told otherwise. Cannot be empty | Partly | F10, I05 |
| `multiline` | Wrap, line numbers, highlighting | Does not grow with its text. No length limit | **No** | I06 |
| `date_picker`, `calendar` | Localized month grid | No keyboard navigation in the calendar. No empty value, limits, typing, ranges or form support | **No** | I07–I09 |
| `radio`, `toggle`, `segmented`, `slider`, `color_picker` | Work with a signal | Do not accept field bindings or join a form. Radios ignore arrow keys. Segments are strings by index | Partly | I10–I12 |
| `checkbox` | Accepts bindings, joins forms, mixed state | Nothing important | n/a | None |
| `popup`, `tooltip`, menus | Work alone | Opening one closes all others, so a select cannot live inside a popup. Long menus cannot scroll | **No** | F06–F08, C01–C06 |
| Dialogs | Native dialogs and themed content | No modal layer inside a window. Focus trapping exists in the core and nothing uses it | **No** | C07 |
| `toast_host` | Shows one text | No queue, level, action or timeout | Partly | V09 |
| `scroll` | One or both axes | Position cannot be read, set or kept | **No** | C09 |
| Drag and drop | Events are defined and routed | Nothing ever sends them. File drops have no position | **No** | M01–M03 |
| Size-aware layout | `wrap_panel` only | A view cannot react to its available width | Only with a custom widget | C10 |
| `tabs`, `nav_view` | Keyed, closable, strip scrolls | No icons or badges in headers | **No** | V07 |
| `splitter`, `progress`, `expander`, `context_menu` | Good | Only the new look | n/a | N05 |

## 0.4.1: Compatible fixes

**Contract.** Same public API. Only wrong behaviour changes.

### From the license generator

- [x] **F01** *(Ran)* Stop a hidden `show` inside `stack!` from taking clicks. `ShowWidget` never overrides `hit_test_visible`, which defaults to true. Test the report's repro, `either`, and a hidden layer with an explicit size over a tree.
- [x] **F02** *(Read)* Check the same flaw in other containers. Only `Layers`, the tooltip and DevTools opt out of hit testing, so a `col!` or `row!` with no background on an upper layer may block what is under it. Decide the rule, write it in `docs/layout-contract.md`, and test clicks, scrolling and clickable parents.
- [x] **F03** *(Ran)* Keep the height of an input when its grid neighbour is taller. `InputControl` gives all spare height to the editor. Label, box and message keep their sizes and the spare space goes below. A validation error must not resize the neighbour.
- [x] **F04** *(Ran)* Translate the `.required()` message, both in `form.rs:355` and in the `Form` derive (`sagui-derive/src/lib.rs:87`). Add it to every locale pack. Switching language updates a visible message.
- [x] **F05** *(Ran for the startup theme, Read for the signal)* Read the Windows light/dark setting at startup, not only when it changes. When the app passes its own theme signal, decide who wins and keep the signal and window in agreement. Cover the main window, secondary windows and popups.

### From the widget audit

- [x] **F06** *(Read)* Make long menus usable. `PopupMenu` is cut to the window height and has no scrolling, so the last items cannot be reached. This also affects `combo_box`. Test 200 items with wheel, touch, arrows, Home and End.
- [x] **F07** *(Read)* Keep a popup open when something inside it opens another. `open_popup` closes every popup first, so a `select`, date picker or tooltip inside a popup closes its container. Fix the common cases here. C01 does the full redesign.
- [x] **F08** *(Read)* Set the `is_open` signal of `popup` back to false when it is dismissed by Escape or an outside click. Today it looks as if it stays true, so the next open does nothing. Also stop one `popup` from closing unrelated ones.
- [x] **F09** *(Read)* Place popups using the real anchor height. The upward flip subtracts a fixed 38 DIP, which is wrong for touch density and tall inputs.
- [x] **F10** *(Read)* Document that `number_input` allows only 0 to 100 by default and add a diagnostic when a bound value starts outside its range. I05 changes the default.
- [x] **F11** *(Read)* Show a "no items" row when a `select` has nothing to list. Today the click does nothing.
- [x] **F12** *(Read)* Shorten long `column_text` values with an ellipsis, and align custom cells with plain cells and headers. The offsets are 6 and 8 DIP today.
- [x] **F13** *(Reported)* Make `by_text` in tests treat a row or cell and the label inside it as one match. Shorten failed-locator output to the nearest matches, with the full tree on request.
- [x] **F14** Add documentation for: `cell_view` helpers that need `+ use<>` in edition 2024, a search field inside `form!` that must not submit it, and the `show` and `stack!` behaviour. Compile the examples. Re-export `Role` from the headless module.

### Release

- [x] **F15** Run the 0.4.0 verification matrix from [ROADMAP.md](ROADMAP.md), and the repros from the license generator as permanent tests. Compare binary size with 0.4.0.
- [x] **F16** Update versions, changelog and guides. Tag locally. Tell the license generator session which workarounds it can remove: the registry read, `.visible` in place of `show`, `row!` in place of `grid!`, and the Portuguese "required" validators.

## 0.5.0: One complete release

**Contract.** Keep build-once views, plain functions as components, fine-grained signals, zero work while idle, small binaries, all four backends, WASM and windowless tests. Table, list, tree and select share one data engine: the same keys, selection, remote loading and keyboard rules.

**Work order.** Baselines (B), theme and text (N), popup layer and core services (C), the data engine (D), the widgets' look (V), `select` (O), inputs (I), table (T), tree and list (L), drag and drop and commands (M01–M06), consolidation (M07–M09), then verification (E). C and D come before O because a searchable, remote select cannot be done well without them. Run the relevant E03 and E04 checks and the B03 size check at the end of every section, not only at the end of the release.

### Baselines and size budget

- [x] **B01** Capture the gallery, form, data table and permissions examples in light and dark, at 100% and 125%, on software and GDI. These are the "before" pictures.
- [x] **B02** Record sizes for the minimal GDI counter (1,008,128 bytes in 0.4.0), the permissions example and the license generator. Record clean and incremental build times. The license generator is a private application, so its size is measured but not written here (2026-12-24).
- [x] **B03** Add a size check to CI with a limit per example. **The author wants size kept in mind and optimised, but 1 MiB is a guide, not a hard limit: a feature that is worth it may cross it.** The CI limits catch accidental growth and are raised on purpose, with a reason in the log. An app that does not use `select` search, icons or remote loading must not pay for them.
- [x] **B04** Study the GDI path fallback, about 106 KiB. Icons, ticks and tree lines need paths, so test whether a smaller routine for short strokes can replace it in apps that use nothing else.

### Theme and text

- [x] **N01** Add `FontWeight::Semibold` to all four backends, text measurement and the headless font. Test that it is measured with the same face it is drawn with. Fall back to Bold when a system has no Semibold face.
- [x] **N02** Rebuild `Theme` around the tokens in the design specification. Separate the main button colour from the accent, and split the current `border` into `hairline`, `field` and `control`.
- [x] **N03** Ship `Theme::sagui()` as the default and `Theme::windows()`, both in light and dark, with `.accent(…)`, `.radius(…)` and `.density(…)`. Changing the accent must recompute its text, selection and pill colours and keep them readable.
- [x] **N04** Follow the system light/dark setting by default, with a clear way to force one. Following the Windows accent colour is optional.
- [x] **N05** Make every widget read corners, heights, gaps and text sizes from the theme. In 0.4.0 only the button reads `radius`, nothing reads `spacing`, and 71 corner sizes are written in the code. Finish with a test that sets extreme values and finds no widget ignoring them.
- [x] **N06** Give each widget its own small set of overridable tokens, for example `theme.button.radius`. A `.style(…)` closure receives the finished default style, so an app can change one value. Finished after an audit on 2026-12-24: tokens for every main control, `.style` where one control alone is worth changing.
- [x] **N07** Add text presets for title, heading, label, description, caption and code, plus `.danger()`, `.warning()` and `.success()` that follow the theme. Give text blocks `.padding(…)`, which they lack.
- [x] **N08** Test contrast for both themes, both modes, every built-in accent and a range of custom accents: 4.5:1 for text and 3:1 for control outlines, including on selected rows.
- [x] **N09** Measure the cost of passing the larger theme to paint calls. Share it instead of copying it if that matters.

### Popup layer and core services

- [x] **C01** Give popups a parent and child relationship. Opening one keeps its ancestors and closes only its siblings. Cover a select inside a popup, a tooltip inside a menu, a date picker inside a dialog, and nested submenus.
- [x] **C02** Attach a popup to an anchor, not a point: preferred side, alignment, gap, flip, shift, match the anchor's width, and maximum height. Follow the anchor when it scrolls, moves or resizes. Close when it leaves the view.
- [x] **C03** Define focus for popups: keep focus on the anchor (select search) or move it inside (dialogs, pickers). Restore it on close. Tab must behave predictably in both.
- [x] **C04** Define dismissal: Escape closes only the top popup, outside clicks close the right ones, and every popup reports why it closed.
- [x] **C05** Expose all of this publicly so an application can build its own picker. Rewrite `popup` on top of it and prove it with an example that uses only the public API.
- [x] **C06** Decide whether popups may leave the window. Today they are limited to it, except in the tray. If separate popup windows are too risky for 0.5.0, record the limit and make small windows work well.
- [x] **C07** Add `dialog(open, || view)`: dimmed background, trapped focus, default and cancel buttons, a close guard for unsaved changes, and correct semantics. Use the core's existing focus scopes.
- [x] **C08** Add a debounce helper based on the app clock, so tests control time and an idle app does no work.
- [x] **C09** Give `scroll` and the data widgets a scroll handle: read, set, scroll to a key or view, and go to the top. Restore the position when a view comes back.
- [x] **C10** Let a view choose its layout from its available width, for example `responsive(|size| …)`. Prevent layout loops and test sizes around the switching point.

### Data engine

Build this once, before `select` and the table. Prove it with one small list before any widget depends on it.

- [x] **D01** Extract one engine from the 0.4.0 table: keyed items, visible order, filter, sort, and single or multiple selection. `select`, table, list and tree must not keep private copies of these rules.
- [x] **D02** Define item sources: a local signal, or a remote loader that receives the query, sort, filter and page. O10 and T06 are the two users and must fit the same contract. Write both as compile tests before fixing the API.
- [x] **D03** Define selection for items that are filtered out, not loaded, or deleted. The three cases differ. Today a key missing from the source is always dropped.
- [x] **D04** Update by key when the data changes: keep mounted views, focus and scroll position, and rebuild only what changed.
- [x] **D05** Test the engine alone at 100,000 items: change one item, select, filter, sort and load a page. Record the cost and the binary size it adds.

### Look of the widgets

- [x] **V01** Buttons: near-black main button, neutral, quiet, link and danger, in rest, hover, pressed, focus and disabled. Support a leading icon and a shortcut hint.
- [x] **V02** Checkbox, radio, switch and slider with the new sizes, `control` outline and accent fill. Keep tick and dash crisp at 100%, 125%, 150% and 200%.
- [x] **V03** Inputs: `field` border, soft focus ring, error state, Semibold label and the new gaps. Windows gets the stronger bottom edge.
- [x] **V04** Cards, group boxes, separators, splitters, expanders and scrollbars with the quiet `hairline`.
- [x] **V05** Tree, list and table rows: soft selection with rounded corners, a separate look when unfocused, optional tree lines, and dividers between top-level groups.
- [x] **V06** Menus, tooltips, popups, calendar and dialogs with the shared floating surface and shadow.
- [x] **V07** Tabs and navigation: underline, optional icon and badge, and the pill and card variants.
- [x] **V08** Add `badge` with neutral, accent, success, warning and danger. Add the count pill used in the tree mockup.
- [x] **V09** Rebuild toasts: a queue, levels, an action button, a timeout that pauses on hover, and announcements for screen readers.
- [x] **V10** Add an optional `sagui-icons` crate: constants with 16 DIP stroke paths from a permissively licensed set, no SVG parser and no lookup table by name. Prove that unused icons are not in the binary. Icons follow text colour.
- [x] **V11** Accept vector icons where only text is accepted today: buttons, menu items, navigation, tabs and actions.
- [x] **V12** Add short transitions for hover, press, switch and tab changes through one shared helper. Respect the system's reduced-motion setting. Record that an idle window still does no work.
- [x] **V13** Slide sections open and closed in the expander, navigation pane, tree and list groups, in about 150 ms with the arrow turning. Table groups and details turn the arrow only. The final layout applies at once, only visible rows are drawn, and it is skipped for expand all, search, fast keyboard use, restored state and reduced motion. Asked for by the author on 2026-12-24.

### Select

Target API, to be tested in real examples before it is fixed:

```rust
// Your own type, as today, now with search and disabled items
select(countries, |c| c.code)
    .label(|c| &c.name)
    .disabled_if(|c| !c.available)
    .search()
    .clearable()
    .selected(country)

// Several choices, shown as removable chips, in the order they were picked
select(tags, |t| t.id).label(|t| &t.name).search().selected_many(chosen)

// Remote search. The closure runs on the UI thread. `reply` can move to a worker
select_remote(|c: &Customer| c.id, |query, reply| {
    std::thread::spawn(move || match api::find(query.text(), query.page()) {
        Ok(page) => reply.page(page.items, page.has_more),
        Err(e) => reply.fail(e.to_string()),
    });
})
.label(|c| &c.name)
.selected(customer)
```

- [x] **O01** Write the examples above, plus an enum select and a grouped one, as compile tests. Adjust names before building the widget.
- [x] **O02** Add an optional trait for types that describe themselves, so `select_of(items)` needs no closures: key and label required, disabled, group and description optional. Name it `Choice`, because `Option` would clash with Rust's own. Implement it for strings and integers. Closures remain the main API, because Rust does not allow implementing the trait for a type from another crate.
- [x] **O03** Accept any `Bind`, not only a signal, for the selected key. Add `.on_change`, `.required`, `.validate`, hint and error, and join forms: dirty state, reset and focus on the first error.
- [x] **O04** Keep the choice when its item is missing from the current items. Today the widget clears it, which would break remote search. Remember the chosen item's label, and accept `.missing_label(|key| …)` for a value loaded from a database.
- [x] **O05** Add `.search()`: type in the field or in the popup, ignore case and accents, highlight the match. Add `.search_by(|item, text| …)` for custom matching. Handle IME and pasted text.
- [x] **O06** Add typing to jump to an item when search is off.
- [x] **O07** Add `.disabled_if(…)`. Disabled items are skipped by the keyboard, cannot be chosen by any route and are announced as disabled.
- [x] **O08** Add `.selected_many(…)` keeping the order of choice, with chips, removal by click and Backspace, a "+3" summary when space runs out, a maximum, and optional select-all for the filtered items.
- [x] **O09** Add `.group_by(…)` with headers that stay visible while scrolling, and `.option(|item, state| view)` for custom rows with an icon or second line. Add a custom view for the closed field.
- [x] **O10** Apply the remote contract from D02 to `select_remote`: query text, page or cursor, debounce, minimum characters, stale replies ignored, loading, error with retry, and empty states. Dropping `reply` unanswered counts as a failure. The core gets no async runtime. Show one example with threads and one with an async runtime.
- [x] **O11** Load the next page near the end of the list without moving the scroll position. Keep items unique by key across pages. Keep the popup steady while results change.
- [x] **O12** Add `.allow_custom(…)` to create an item from typed text, and `.clearable()`.
- [x] **O13** Expose the full state to accessibility and tests: expanded, active item, position, count, busy, several selected. Add `ui.select("Country").search("bra").choose("Brazil")`. Drive remote loading with the virtual clock.
- [x] **O14** Test 100,000 local items: opening, typing and arrow keys stay responsive, and only visible rows are built. Move `combo_box` users to `select` in the guides.

### Inputs and forms

- [x] **I01** Let inputs hold views at the start and end: icon, prefix such as "R$", suffix such as "kg", or a button such as "show password". Clicks, focus, padding and accessible names must be right.
- [x] **I02** Add `.read_only`, `.max_length` with an optional counter, and `.accept(|c| …)` to filter characters. The filter exists inside the editor and is not public.
- [x] **I03** Add input masks for fixed formats such as CPF, phone and date. Keep caret movement, paste, deletion and undo natural. Bind the raw value.
- [x] **I04** Add `.suggestions(…)` to `text_input`, using the same engine and remote contract as `select`. The text stays free.
- [x] **I05** Make `number_input` accept integers and an empty value, with no limits by default. Add prefix, suffix and thousands separators from the locale.
- [x] **I06** Let the multiline input grow between a minimum and maximum number of lines, and add `.max_length`.
- [x] **I07** Make the calendar work with the keyboard: arrows, Page Up and Down, Home, End, Enter and Escape. It has no key handling today.
- [x] **I08** Make `date_picker` accept a binding, an empty value, limits and disabled dates. Let the user type a date in the locale's format. Join forms.
- [x] **I09** Add date ranges and a time input. Keep the date type free of dependencies, with an optional conversion for a common date crate.
- [x] **I10** Make every value control accept `Bind`, `.on_change`, label, hint and error, and join forms: radio, switch, toggle button, segmented, slider and color picker. Finished after an audit on 2026-12-24.
- [x] **I11** Add a typed `radio_group` and typed segments, built from items like `select`. Arrow keys move the choice and Tab enters the group once.
- [x] **I12** Add a slider with two handles, and value labels.
- [x] **I13** Open the form contract so custom controls can join a form with public API only. Let a form find controls that are mounted later.
- [x] **I14** Translate all built-in validation. Validators may return a translatable message instead of plain text. Support a check that needs the network, such as "name already taken".

### Table

Target API, to be tested first:

```rust
table(orders, |o| o.id)
    .columns([
        Column::check(),                                   // select-all in the header
        Column::text("Customer", |o| &o.customer).id("customer").flex(2),
        Column::number("Total", |o| o.total).format(brl).align(End).footer(sum_total),
        Column::view("Status", |o| badge(o.status.name())).sort_key(|o| o.status),
    ])
    .state(table_state)          // sort, widths, order, hidden columns. Can be saved
    .on_activate(move |id| open(id))
    .row_menu(|o| order_menu(o))
    .flex(1)
```

- [x] **T01** Replace the chain of methods that change "the previous column", and panic when there is none, with a `Column` value. Test the API on the data table example and one real screen. Column titles accept translated and changing text. Today they are fixed.
- [x] **T02** Scroll horizontally when columns do not fit, with wheel, touch, keyboard and scrollbar. Today extra columns are cut off and unreachable. Keep header and body aligned.
- [x] **T03** Keep cell views alive when the data changes, using D04. Today any change to the items rebuilds every visible custom cell, so an input inside a cell loses its focus and caret. Update cells in place, by key.
- [x] **T04** Make editing a cell a real feature: start with Enter, F2 or a double click, commit, cancel, validate, and move with Tab. Any input widget can be the editor.
- [x] **T05** Expose sort, column widths, order and visibility as state the app can read, set and save. Sorting by several columns uses Shift.
- [x] **T06** On top of D02, support data that is sorted, filtered and paged elsewhere. The table asks for a range with the current sort and filter. Rows not loaded yet show a placeholder. The total may be unknown.
- [x] **T07** On top of D03, keep selection for rows that are not loaded. Today a key missing from the items is removed from the selection. Define "all matching rows" separately from "all loaded rows".
- [x] **T08** Add the checkbox column with a mixed state in the header, Ctrl+A, clear, and ranges.
- [x] **T09** Add `.on_activate` for double click and Enter, a context menu per row that knows its key, and disabled rows.
- [x] **T10** Column sizing: fixed, flexible, minimum, maximum and fit to content by double-clicking the divider.
- [x] **T11** Drag to reorder columns, which the old `grid_view` has and `table` lost, and hide them from a header menu. Provide keyboard equivalents.
- [x] **T12** Pin columns to the left or right, and keep the header visible.
- [x] **T13** Alignment, number and date formatting, ellipsis with the full text in a tooltip, and wrapped text.
- [x] **T14** Rows of different heights and expandable detail rows, still building only visible rows and keeping the scroll position steady.
- [x] **T15** Group rows with collapsible headers and totals, and add a footer with column totals.
- [x] **T16** Move by cell with the arrow keys, enter interactive cells with Enter, and copy the selection as text that spreadsheets accept.
- [x] **T17** Add slots for empty, loading and error states.
- [x] **T18** Report sort direction, row and column positions and totals to accessibility. Test 100,000 rows and 50 columns for scrolling, sorting, selecting and changing one item. A one-item change must not rebuild the whole order without need.

### Tree and list

- [x] **L01** Add `Tree::filter(…)`. Checks outside the filter survive, parents show their true state, and matching branches open temporarily. Today checks whose keys leave the source are dropped.
- [x] **L02** Let the application supply check states, including mixed, when it controls the rules.
- [x] **L03** Add `.on_activate(key)`, and an option for a click on the label to toggle the check.
- [x] **L04** Choose what happens to the scroll position when the source is replaced: keep it for live updates or go to the top for a new search. Add multiple selection.
- [x] **L05** Give `list` rows of different heights, sticky groups and separators.
- [x] **L06** Use the shared remote loading, empty and error states from D02 in lists and trees.
- [x] **L07** Offer the virtual scrolling engine publicly, for vertical, horizontal and grid layouts of any view. Today `for_each` builds every item, however many there are.

### Drag, drop and commands

- [x] **M01** Make drag and drop work between widgets. The core defines and routes the events, but nothing sends them. Add drag sources, drop targets, a preview, allowed effects, Escape to cancel, and scrolling near the edges.
- [x] **M02** Use it to reorder lists, tables, trees and tabs. A tree can refuse a drop. Every reorder has a keyboard equivalent.
- [x] **M03** Give file drops a position and a target widget, several files at once, and a hover state. Add a `drop_zone`.
- [x] **M04** Investigate dragging to and from other applications. Ship it only if it works on all supported systems. Otherwise document the limit.
- [x] **M05** Add a command palette built from existing `Action` values and the select's search.
- [x] **M06** Add breadcrumbs, a skeleton placeholder and an empty-state view.

### Consolidation

- [x] **M07** Prove that the new controls cover everything the old ones did, including column reordering, painters and row heights, with a table of old to new.
- [x] **M08** Remove `combo_box`, `list_box`, `grid_view` and `tree_view`, subject to Q02. Two sets of data controls cost size, documentation and maintenance.
- [x] **M09** Add an example that looks like a real product: remote table, filters, details, dialogs, saved layout. Test it without a window.
- [x] **M10** Add a general native view slot to the core: a widget that reserves a rectangle and reports its position, visible area, visibility and focus to the platform host, following layout, scrolling, DPI, hidden tabs, closed sections, resize and removal. Apps without one pay next to nothing. Asked for by the author on 2026-12-24.
- [x] **M11** Add an optional `sagui-webview` crate with `web_view(url)`, `.on_navigate` and `.on_message`, on the system engine and never a shipped one: Windows, macOS and the web build; on Linux it offers to open the page in the system's browser. (Changed on 2026-12-24: showing pages on Linux X11 needs GTK running inside the window's event loop and cannot be tried on the author's machine. The author wants nothing deferred, so this moved to M26.) Overlapping popups stay usable, Tab goes in and out, and tests run without an engine. Start with a proof in a real Windows window on GDI and Direct2D and stop if it does not feel right. Say what was only compiled.
- [x] **M12** Add a Canvas 2D renderer for the browser build behind its own feature: the browser draws shapes, curves, gradients and text, with text measured in the same font. The software renderer stays as fallback and for pixel tests. Report download size and frame times against it, and which browsers were not tried. Asked for by the author on 2026-12-24. Finished after an audit on 2026-12-24.
- [x] **M13** Bring ordinary pages in GDI and Direct2D back to the drawing cost of 0.4.1. Icons, arrows and tree lines became paths in 0.5 and are rasterized on the CPU every frame: up to 17 ms more per frame for a tree with lines at 4K. Found by measurement on 2026-12-24.
- [x] **M14** Improve `MultiLineTextBox` (added by the author): right columns for tabs, CJK and emoji in code mode; undo that stores changes instead of copies of the text; work per edit in proportion to the edit; a handle to read and set the selection, insert, scroll to a line and make undoable changes; Redo in the menu. It stays a form field on a plain `String`.
- [x] **M15** Italic text (added by the author), in every renderer and text measurer, the browser included.
- [x] **M16** Move a tab from one tab strip to another (added by the author), for split groups, by dragging and with a keyboard equivalent.
- [x] **M17** Split a `code_box` out of `MultiLineTextBox` (hard requirement of the author, 2026-12-24). The text box becomes a plain field without languages or line numbers; `code_box` has highlighting, line numbers and `.read_only(true)`, and replaces `SyntaxViewer`. Both share one engine, and a plain text box does not link the highlighter. Languages are values (`.language(syntax::JSON)`), can change at runtime and can be defined by the app; `SyntaxLanguage` goes away and a language nobody names is not in the binary. `{{placeholder}}` colouring is opt-in. A full code editor stays out of 0.5.0.
- [x] **M18** Draw Chinese, Japanese, Korean, Thai and emoji in the software and wgpu renderers. They show empty boxes today, also for the zh-CN and ja-JP texts sagui ships, because only one font is loaded. Load a system font for missing characters on first need, at no cost to other text. Arabic and complex shaping stay out and are documented. Found on 2026-12-24.
- [x] **M19** Typing on phones and with input methods in the browser build (asked for by the author on 2026-12-24). A hidden text field opens the on-screen keyboard and takes composed text, since winit does not. Not done until the author has tried it on a real phone.
- [x] **M20** `code_box` keeps the indentation on Enter and indents with Tab, with a keyboard way out, and a middle click closes a closable tab (reported by the author on 2026-12-24 from the documentation demo).
- [x] **M21** Fix what a real application found while moving to 0.5 (reported by the author on 2026-12-24): toasts that can be placed and inset, `segmented` that stays inside its bounds and reports overflow, suggestions that stay closed for a text that is already the suggestion, a one-row text area as tall as an input, files on the clipboard, `wrap_panel` alignment, `Memo::get_untracked` and `TestApp::radio`.
- [x] **M22** Move to the next renderer when Direct2D fails for good while the window is open, not only when it is created, with a way to test it and for the application to know which renderer is in use.
- [x] **M23** Fix what AI agents ran into while building with 0.5 (reported by the author on 2026-12-24): a click lost when leaving a field moves the button under the pointer, error text cut off under a checkbox, toasts over the buttons of a dialog in a small window. The empty line after a split word is fixed.
- [x] **M24** Scroll views leave room for their bar, a documented (or one step) way to centre a page of limited width, and names people look for: `memo(..)` is added.
- [x] **M25** Break long words after `/`, `-`, `.` and the like before splitting them at a letter, and Chinese, Japanese and Korean between characters.
- [x] **M26** Leftovers taken back in, since the author wants nothing deferred: a middle click and the selected tab in the overflow menu of tabs, less code for each new row type in the engine, table, list and select, and Linux: run sagui there, and show web pages on X11.
- [x] **M27** Ship the documentation with the crate (asked for by the author on 2026-12-24): today the package has no README and no guides. Plan: a `README.md` in `crates/sagui` that is also the front page of the repository; the guides move to `crates/sagui/docs` and appear on docs.rs as a `guide` module from the same files; links that work on GitHub, in the package and on docs.rs; fragments marked so that they are not doctests while the compiled examples stay tested; the web catalog, 0.4 migration and benchmark notes stay outside; a README line for every other published crate; a CI check of the package contents. Done last, since every other task edits these files.
- [x] **M28** `cargo add sagui` gives the best setup for each platform without choosing features (asked for by the author on 2026-12-24): Direct2D falling back to GDI on Windows, Canvas 2D in the browser, software on Linux and macOS, through one default feature resolved by target. Software and every other renderer stay selectable, a default Windows or browser build neither links nor compiles what it does not use, and README and guides start from `cargo add sagui`.
- [x] **M29** Android (the author wants it in 0.5.0, 2026-12-24; built in another session on `wip/android`): the system's own Canvas in a view, text input, accessibility and a Gradle template; Android becomes the `native` renderer of its target. Say what was tried on which phone and what is missing.
- [x] **M30** The inspector (the author wants it in 0.5.0; built in another session on `wip/inspector`): `sagui-inspect` as a window, a command line and an MCP server for running applications. An application without the `inspect` feature carries none of it, and the connection is safe by default.
- [x] **M31** The documentation site (the author wants it in 0.5.0; built in another session on `wip/w-site`) replaces the web catalog, updated to the final state of everything else. Publishing it needs the author's yes.
- [x] **M32** The best experience on touch screens (the author: "all of it, I want it to be the best possible experience", 2026-12-24; built in the Android session, in pieces): selecting text by touch with handles and a Cut, Copy, Paste bar, the user's font size; a page stack tied to Back, a bottom bar and a side pane that becomes one; sheets that dialogs and dropdowns use on small screens, pull to refresh, swipe actions; vibration, stretch at the end of a scroll, pinch to zoom; links, sharing, files and photos, permissions, notifications. In core and widgets for every touch screen, and not linked where unused. iOS is not part of 0.5.0 (the author, 2026-12-24).
- [x] **M33** Emoji in colour: Direct2D, and the software renderer and wgpu with bitmap and COLR fonts, joined sequences, text symbols unchanged (found while running on Linux, 2026-12-24).
- [x] **M34** What a desktop application needs of the system (the author: "Yes, all six", 2026-12-25): notifications on Windows and Linux, sharing through Windows, opening a file in its application and showing it in its folder, choosing a folder without stopping the window, the window's size and place remembered, and one running copy. On one identity, `App::app_id`. macOS compiled only.

### Verification and release

- [x] **E01** Rebuild the permissions, form and gallery examples to match the mockups. Compare against B01 at 100% and 125%, in light and dark, and have the author approve the pictures.
- [x] **E02** Add a `select` example with local, multiple, grouped and slow remote sources, including failures. Test it without a window or a network.
- [x] **E03** Run every control by keyboard only and by accessibility actions only. Finished after an audit on 2026-12-24.
- [x] **E04** Run the full matrix: four backends, WASM in a browser, minimum Rust version, Linux and macOS builds, minimal and headless-only consumers.
- [x] **E05** Compare size, build time, idle work, memory (also after long scrolling) and input delay with 0.4.0. Explain any growth and meet the B03 limits.
- [x] **E06** Migrate the license generator, or a copy, to 0.5.0. Record every workaround still needed and fix or schedule each one.
- [x] **E07** Write the 0.4 → 0.5 migration guide with compiled before and after examples, including every removed control. Update all guides and the web catalog.
- [x] **E08** Review open boxes and exceptions, check the packages in dependency order, set versions and tag locally. Pushing and publishing need the author's yes.

## Where each report item went

| License generator report | Task |
| --- | --- |
| Hidden `show` takes clicks | F01, F02 |
| Input grows beside a taller cell | F03 |
| "Required" in English | F04, I14 |
| Starts light on a dark Windows | F05, N04 |
| Tree keeps its scroll | L04, C09 |
| Custom checks cannot be mixed | L02 |
| Filtering drops checks | L01 |
| Clicking a label only selects | L03 |
| Text status colours | N07 |
| Enter in a search field submits the form | F14 |
| Date picker outside form validation | I08 |
| `text_block` has no padding | N07 |
| Long table text, misaligned cells | F12, T13 |
| `cell_view` and edition 2024 | F14 |
| Ambiguous `by_text`, long failure output | F13 |
| `Role` hard to reach | F14 |
| Layout by available width | C10 |
| Base size grew by about 100 KB | B02, B03, B04 |

## Out of scope

A CSS or JSX-like language, a built-in async runtime, charts, a rich text editor, a docking layout, a live theme editor and an interaction recorder. None is needed by 0.5.0.
