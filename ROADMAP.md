# Sagui release checklist

**0.3.3 → 0.3.4 → 0.4.0.** Two releases. Complete the compatible fixes first, then deliver the entire breaking overhaul together. The sections within a release are implementation work, with no intermediate versions or prerelease packages.

## Resume here

| Field | Current value |
| --- | --- |
| Baseline | `ccc0b797f49abdec7749047e07867c4cd088a1ea` on `main`, workspace 0.3.3, Rust 1.92 minimum |
| Active release | Complete — 99/99 |
| Next action | Complete. Both milestones are local. No external publication or push. |
| Last verified task | V07 V08 |
| Verification limits | Native Windows rendering, hidden host windows and Chrome were exercised. Linux and macOS were cross-compiled. OS dialog results were simulated. No live system tray icon was installed. |

**After a context reset**, read this file, check `git status --short --branch` and `git log -3 --oneline`, and inspect the current diff before resuming. Preserve unrelated work. The initial checkout had untracked `design/`, `review/` and `framework-bench/`. The plan is self-contained. Older reviews describe earlier revisions. Recheck claims before acting. The optional `design/0.4/` renders and patches are experiments, never a patch queue to apply blindly.

**Progress rule.** Give each bug a failing test first. For each completed item, change `[ ]` to `[x]` only after verifying its acceptance criteria. Append a brief evidence entry below and update the resume table at every stopping point. For partial work, leave the box open and record the exact remaining step. If code already satisfies a task, record the verifying test. Preserve useful low-level tests as the API evolves. Keep any newly discovered work under its owning release.

### Execution log

| Date / revision | Task IDs | Files, tests or artifacts and result | Remaining work |
| --- | --- | --- | --- |
| Baseline 0.3.3 | Planning | Earlier isolated run passed 175 headless library tests. Probes exposed failures outside that coverage. | Reproduce on the working revision. |
| 0.3.4 | P01 P02 P03 | Windows x64 Rust/Cargo 1.98.0, wasm32 and cross targets installed. 175 tests passed. Original ignored lock mixed windows 0.58/0.62 in wgpu-hal. Updated resolution to 0.62.2 locally, Clippy and rustdoc passed. scripts/capture-examples.ps1 saved eight Segoe UI software baselines at 125% in target/verify-033. scripts/check-consumer.ps1 compiled default/sw/gdi/headless against 0.3.3 and reproduced P16 at runtime. API baseline in git v0.3.3 and target/doc. | P04–P09 and P19. Six regression tests reproduced failures. |
| 0.3.4 | P04 P05 P06 P07 P08 P09 P16 P19 | Six new failing regressions now pass. 181 headless tests green, standalone consumer sees the button, direct no-default harness checks. WASM baseline passed. | P10–P15 and P17–P18. Verify input, tabs and data widgets. |
| 0.3.4 | P10 P11 P12 P13 P14 P15 P17 P18 | Reproduced eight control failures and a mixed-sort cycle. 189 headless and 11 widget tests pass including all tab placements, disabled controls, hidden IME, mixed checkbox and thumb refresh. | P20. Validate bitmap boundaries and failed resize. |
| 0.3.4 | P20 | Malformed-image regression failed before validation. 25 tests passed across widgets, tiny-gdi, GDI, Direct2D and software. GDI readback survived rejected resize. | P21–P24. Finish guides, package checks and release verification. |
| 0.3.4 | P21 P22 | hello_world builds. The isolated guide counter passed under headless alone. Documented renderer selection, 0.3 limitations, wrapping and capture behavior. | P23–P24. Review final matrix, visual captures and packages. |
| 0.3.4 | P23 P24 | 231 workspace tests incl. wgpu passed. All matrix checks passed on Windows x64 and wasm32 build. Isolated consumer and guide passed. Compared eight 125% renders and corrected multiline detail and column widths. Assembled 10 archives offline without lockfile, inspected contents and dependency order. No publication. | 0.4.0 foundations. Implement ownership, composition and testable consumer examples. |
| 0.4.0 | R01 R02 R03 R06 | Local v0.3.4 at 4cb0c53. 17 core, 190 headless, two compile-fail doctests and examples passed. Auto ownership covers App, dynamic, keyed and page factories. Use ReactiveScope::run outside a mounted builder. Bounded and coalescing senders use an explicit UiDispatcher. | A02–A09. Composition, modifiers and public vocabulary. |
| 0.4.0 | A02 A03 A06 A08 | All-target workspace check, 190 headless and 3 facade composition tests passed. 33 heterogeneous children tested for grid, column and dock. Rust built-in column! causes ambiguity with a glob, so prelude exports col! and the full macro is sagui::column!. | A04, L01–L03. Flex, width policies and vertical scrolling. |
| 0.4.0 | L01 L02 L03 | 6 downstream composition and 190 headless tests passed. Flex respects minima, fixed footer and gaps. Tested explicit horizontal/two-axis modes and wrapping. Documented bounded and intrinsic behavior. | S01–S12. Semantics, headless driver and pixels. |
| 0.4.0 | S01 S02 S05 S08 S09 | 196 headless tests with pixels passed and direct no-default build passed. Logical semantics use AccessKit data types independently of the OS adapter. Verified first frame, masked actions, tabs, timeouts and PNG diffs. S06–S07, S10–S12 need remaining composite, text and matrix coverage. | S03, T01–T11. Complete interactive data semantics and tree. |
| 0.4.0 | T01 T02 T03 T04 T05 T06 T07 T08 T09 T10 T11 S11 | All eight typed tree tests including the 100k fixture passed. See docs/tree.md for measured work and memory. Four Inter-based snapshots passed using the isolated pixels consumer. Verified WASM catalog build and rendered permission example. | Wire typed controls and forms. Complete style and renderer contract. |
| 0.4.0 | R04 R05 R08 S04 L06 D01 D04 B05 B06 | Integration passed 200 headless tests, 8 composition, 7 forms and 7 data scenarios. Derived adapters and shared commands tested. All 17 renderer tests passed after fixes to alpha and glyph clipping. B03 removes unsupported transforms. | Cross-check semantic children, render damage and final style snapshots. |
| 0.4.0 | A07 A09 S03 S07 D02 D03 D05 B08 V01 | Typed tabs survive reordering and removal. Composite buttons, all editable callbacks, menu children, offscreen reveal, form and table examples passed targeted tests. Chrome reproduced a 125% backing size bug. Fixed it and verified typing, tree toggling, partial presentation and idle at 680×320 and 850×400. CI added e40e940. | S06, S10, S12 and L04–L11. Final semantic and visual integration. |
| 0.4.0 | S06 S10 B01 B02 B03 B07 B09 | Clip-aware text runs, nearest matches, shared overflow records, DevTools and structured locator diagnostics tested. Rendering contract and migration in docs/rendering.md. Four backend tests include incremental/full comparisons, explicit transform removal, glyph positioning and loss recovery. | S12 and layout acceptance. Review host, damage and final release fixtures. |
| 0.4.0 | A01 R07 R09 V03 V04 | Five example flows passed, including Portuguese permission cascade and secondary window from the tray panel. Hidden Win32 lifecycle and retry tests in 3c677c5 and 5e46dd2. Cancellable bounded timers and shared action dispatch. See docs/benchmarks.md for five paired headless and GDI runs including size and frame-time costs. | Complete layout, style, cross-scale and browser verification. |
| 0.4.0 | A04 A05 S12 L04 L05 L07 L08 L09 L10 L11 B04 B10 | 64 viewport, scale, locale and theme combinations plus 14 composition tests passed. A collapsed placeholder at an offset failed the sweep. Backported as 9f13086, verified 216 tests, advanced unpublished local v0.3.4 and merged. Inspected gallery and Portuguese form using SW and GDI. Four damage fixtures and hidden Win32 host tests passed. OS dialog responses injected. No live tray icon or Linux/macOS runtime. | V02 and V05–V08. Freeze 0.4.0 versions, migrate docs, re-run all checks and package. |
| 0.4.0 | V02 V05 V06 | 323 tests passed including opt-in large-tree cases and docs, plus five example flows and standalone guide, migration and PNG tests. Formatting and Clippy with denied warnings clean. Rust 1.92 Windows all-targets, Linux x64 and macOS arm64 cross-checks, WASM release and Chrome 1×/1.25× passed. Guides linked and links checked. Final paired GDI counter measured 1,008,128 bytes versus 850,432. | V07–V08. Verify the packaged release and final state, then tag locally. |
| Complete — 99/99 | V07 V08 | Verified 11 Cargo archives offline in dependency order, without lockfiles or the non-publishable demo. Checked internal versions, optional dependencies, test font attribution, staged diff and sample contents. Final identifiers are local annotated tags v0.3.4 and v0.4.0. See CHANGELOG.md, docs/benchmarks.md and docs/rendering.md for trade-offs. | Complete. Both milestones are local. No external publication or push. |

## 0.3.4 — Compatible corrections

**Contract.** Preserve existing public signatures, feature defaults, styling vocabulary and valid consumer builds. Correct observable defects and document intentional behavior changes. Reserve breaking type, naming and default-policy changes for 0.4.0.

### Baseline and regression fixtures

- [x] **P01** Record revision, working changes, Rust/Cargo versions, installed targets and feature sets. Run the baseline checks below and separate existing failures from new ones. The workspace ignores `Cargo.lock`, so verify dependency resolution before using `--locked`.
- [x] **P02** Capture reproducible baselines for the counter, form, data table and widget gallery. Record logical size, DPI, backend, font and theme. Keep before/after comparisons reproducible without depending on local scratch files.
- [x] **P03** Save the current public API and compile representative downstream consumers against 0.3.3. Include default, minimal software, Windows GDI and headless-only builds. Reuse them for patch compatibility and the 0.4 migration guide.

### Layout and frame diagnostics

Primary files include `sagui-core/src/tree/layout.rs`, `diagnostics.rs`, `sagui-headless/src/lib.rs` and `sagui-widgets/src/{stack,dynamic,border,tabs}.rs` under `crates/`.

- [x] **P04** Prune hidden subtrees before descending or counting overflow. Cover `show(false, …)`, `.visible(false)`, both branches of `either`, inactive tabs and collapsed expanders. A real visible escape still counts. Intentional scroll clipping stays exempt.
- [x] **P05** Calculate stack spacing between participating children only. Test first, middle, last, all hidden and repeated toggles on both axes. An 8 DIP gap stays 8 when the middle item collapses. Preserve intentional zero-size spacers.
- [x] **P06** Make forced and ordinary harness frames publish diagnostics consistently, including after resizing and replacing the text measurer. Three buttons in a 180 × 45 viewport should report two escaping children with the original test metrics. Resizing back should clear the warning.
- [x] **P07** Preserve the last layout's overflow result through paint-only frames. Hovering a button must leave an existing overflow visible. A subsequent layout that fixes it must clear it.
- [x] **P08** Correct the existing 320 × 240 toolbar regression test. With the original deterministic metrics, 92 + 150 reaches 242 and must fail the fit assertion. Keep that negative control and a fitting 92 + 148 case. Do not weaken tolerances.
- [x] **P09** Make card and border measurement, arrangement and painting agree on themed and explicit border widths, including zero and fractional widths. Check padding, child bounds and hit tests in nested cards.
- [x] **P10** Fix tab strip placement for top, bottom, left and right. Measure the correct axis and include close controls. Verify divider, active marker, focus, hit regions, disabled tabs and constrained sizes without introducing the new visual style yet.

### Input, accessibility and existing controls

- [x] **P11** Require a matching press and eligible release for pointer activation. Cover release-only, drag out, capture cancellation, removed target, popup dismissal over a button and overlays. An outside click that dismisses a blocking popup must not activate the underlying control.
- [x] **P12** Separate disabled hit occlusion from eligibility to activate. A disabled child must not trigger a clickable ancestor or sibling behind it. Verify scroll routing and tooltip behavior separately.
- [x] **P13** Check focus, keyboard routing, IME, capture and accessibility when a focused control becomes hidden, disabled or unmounted. Verify Escape and focus restoration across popup dismissal and tab changes.
- [x] **P14** Make the harness deliver a complete double-click sequence. Preserve a low-level way to test individual events. Verify actual click counts, text selection and single activation where appropriate.
- [x] **P15** Report an indeterminate checkbox as mixed through AccessKit. Check checked, unchecked, mixed and disabled transitions with keyboard, pointer and accessibility actions.
- [x] **P16** Fix facade feature forwarding so a minimal `sagui` consumer enabling only `headless` can see widget semantics, not just the synthetic window. Test in isolation to avoid workspace feature unification. Retain direct harness builds without accessibility.
- [x] **P17** Restore visible slider and progress tracks on dark cards. Compare inside and outside a card at empty, partial and full values, in light and dark themes.
- [x] **P18** Verify mixed numeric/text grid sorting has a consistent total order, including equal values and failed parses. Check selection after sort and scrollbar thumb updates when content changes at fixed bounds. Correct reproduced regressions without changing model types.

### Capture, native boundaries and patch release

- [x] **P19** Reject unequal RGBA buffer lengths and incomplete pixels in `diff_rgba` without changing its signature. Document the invalid-input behavior. Test tolerance boundaries, alpha-only differences, empty buffers and the old one-pixel versus two-pixel false pass.
- [x] **P20** Check bitmap dimensions, signed native conversions, row strides, buffer lengths and multiplication before native operations or slice creation. Preserve a valid GDI canvas on failed resize. Verify GDI and GDI+ synchronization before CPU readback. Test validation helpers without allocating oversized buffers.
- [x] **P21** Correct the Windows backend comment in `hello_world.rs` and audit quick starts. Distinguish the default `sw` feature from priority among multiple compiled backends. Document current scrolling and wrapping behavior, unsupported transforms and unused built-in style classes.
- [x] **P22** Correct `docs/headless-testing.md`. Describe the command-only smoke capture, potentially clipped recorded text, real constructor signatures and virtual-clock limits. Compile the examples and test their assertions.
- [x] **P23** Run the patch verification matrix below, repeat P03 consumers unchanged and inspect visual changes. Record regression tests, remaining limitations and any target that was unavailable.
- [x] **P24** Prepare 0.3.4 release notes. Update workspace and internal dependency versions, README, guides and catalog version references together. Check package contents, dependency order and a clean consumer build. Preserve a reproducible 0.3.4 revision before starting breaking work.

### 0.3.4 verification

Run from the workspace root. These are starting commands. Inspect failures and report unavailable platform coverage instead of counting skipped checks as passes.

```powershell
cargo fmt --all -- --check
cargo test -p sagui-core -p sagui-widgets -p sagui-headless
cargo test -p sagui-headless --lib
cargo check -p sagui-headless --no-default-features
cargo check -p sagui --no-default-features --features headless
cargo test -p sagui-sw
cargo check -p sagui --examples --features "locale-pt-br,tray"
cargo clippy --workspace --all-targets
cargo test --workspace
cargo build --release --target wasm32-unknown-unknown -p sagui-wasm-demo --examples
```

On Windows, check each of `winit,sw`, `winit,gdi`, `winit,d2d` and `winit,wgpu` separately with `cargo check -p sagui --lib --no-default-features --features <pair>`. Exercise native rendering on suitable hardware or a documented software adapter. Verify the headless-only consumer at runtime. A compile check alone misses P16.

## 0.4.0 — One breaking overhaul

**Contract.** Keep build-once retained views, plain Rust functions as components, fine-grained `Copy` signals, idle sleep, small binaries, localization, multiple backends, WASM and fast windowless tests. Keep the core usable without a procedural macro, graphics stack or async runtime. Deliver all work below in the same stable release.

**Working API decisions.** These spellings resolve the remaining review differences for implementation. Validate them in real examples and log any revisions here. Rust reserves `column!` in its prelude, so use `col!` with glob imports or `sagui::column!` explicitly. Favor `col!`, `row!`, `text`, `text_input`, `number_input`, `scroll`, `tabs`, `table`, `tree` and `.gap(8)`. Make neutral buttons the default. Prefer typed styles. Let controls declare intrinsic sizing preferences. Make shared semantics drive testing and accessibility. Keep domain-specific grants, presets and licensing rules in the application.

**Work order.** Establish API fixtures and ownership first. Build semantic queries and deterministic captures before the visual rewrite. Define stable data keys and virtual children together, then use them for the tree. Run renderer, input and performance checks throughout. Complete every section before final verification.

### Public API, composition and developer experience

- [x] **A01** Sketch and compile target consumer examples for the counter, validated form, sorted table, permission tree and multi-window tray app. Track imports, manual IDs, casts, boxing, clones and callback boilerplate. Preserve equivalent behavior and use these examples to evaluate every API change.
- [x] **A02** Split the application prelude from widget-author and renderer APIs. Keep common controls and signals discoverable. Expose low-level types through stable modules. Check for conflicts with Rust and common application names.
- [x] **A03** Replace universal modifiers that lose the concrete builder type. Share common properties across builders and provide a path for custom views. Both `button("Save").margin(4).on_click(save)` and the reverse order must compile and behave identically. Keep structural wrappers explicit.
- [x] **A04** Unify property names and precedence. Separate child alignment from alignment within a parent slot. Standardize `.width()`, `.height()`, `.size()`, `.gap()`, `.padding()`, `.margin()`, `.enabled()`, visibility, clipping, tooltips and focus. Accept integer and fractional DIP values and reactive equivalents without ambiguous inference.
- [x] **A05** Consolidate `label` and `text_block` into ergonomic `text` with wrapping, trimming, selection and typography. Preserve rich text, mnemonics and localization. Rename password, numeric, list, select, table, tab and navigation APIs consistently. Replace positional flag arguments such as tree expansion with named methods.
- [x] **A06** Add lightweight declarative `column!`, `row!`, `stack!` and `grid!` helpers plus normal function equivalents. Remove the current stack, grid and dock tuple ceilings. Test empty, single, trailing comma, heterogeneous and 32+ child examples, including downstream macro hygiene, error quality and compile cost.
- [x] **A07** Provide `AnyView` and `.boxed()` for heterogeneous return branches. Support optional and empty children without phantom nodes or gaps. Allow text and composed content such as icon plus label in buttons while retaining a single accessible action and name.
- [x] **A08** Specify `show` to preserve mounted state, `when` to create and dispose on visibility, and `switch` to replace on key changes. Preserve stable keyed rows and tab pages across reorder. Test state, focus, effects, animation and cleanup on hide, restore, reorder and removal.
- [x] **A09** Offer `.on_click(|| …)` and `.on_click_with(|cx| …)` consistently. Provide change and submit equivalents where meaningful. Document event ordering and eliminate mandatory unused context parameters.

### State, ownership, scheduling and application actions

- [x] **R01** Make every local handle, including reads, writes, memos, effects and projections, non-transferable across threads. Preserve cheap `Copy` handles where applicable. Add compile-fail tests for worker capture and positive tests for typed senders. Prevent the prior case where a worker read 22 from an unrelated local signal instead of the original 11.
- [x] **R02** Tie component-local state to mounted owners, with explicit app/window scopes for shared state. Dispose subscriptions, tasks, callbacks, timers and values on unmount or build failure. Verify stable live counts after repeated mount/unmount and correct rejection of stale handles, including node references from another tree.
- [x] **R03** Implement `signal()`, read-only handles, derived values and batching. Exercise nested reads, writes to unrelated signals, same-value updates, dependency changes, memo cycles and reentrant mutations. Define a clear diagnostic for conflicting accesses and bound effect stabilization.
- [x] **R04** Add a shared writable `Binding<T>` interface to editable controls. Accept signals, slices, validated values and application adapters. Keep read-only properties read-only. Preserve validation and avoid duplicating a model into a second signal.
- [x] **R05** Support shared and mutable field projections through explicit accessors and `field!(user.email)`. Provide optional `#[derive(Store)]` for named projections. Verify third-party models, nested fields and unrelated-field invalidation. Keep a plain Rust path.
- [x] **R06** Provide ordered bounded UI channels and an explicit latest-value channel for progress, with a convenient signal sender. Only sendable payloads cross threads. Test wakeup, backpressure, closure on unmount, stale messages and two windows with distinct owners.
- [x] **R07** Share frame scheduling and pending-action ordering across desktop, secondary windows, popups, headless and browser hosts. Keep measure, layout, paint and semantics on a coherent snapshot. Verify worker-triggered animation, paint-only changes, hidden spinners, cancellable timers and return to idle without polling.
- [x] **R08** Introduce reusable scoped `Action` values containing label, icon, shortcut, enabled state and handler. Integrate command routing, focus scope and shortcut conflicts. Bind one action to a button, menu, toolbar, tray and keyboard shortcut. Verify one invocation and consistent disabled state across all routes.
- [x] **R09** Add close-request handling with cancellation, clean shutdown, windowless tray recovery and actionable startup errors. Verify no benchmark flags, console behavior or forced exits leak into consumer applications.

### Shared semantics and headless testing

- [x] **S01** Define a lightweight, on-demand semantics contract in core. Include stable identity, parent, role, name, description, value, checked/mixed, selected, expanded, enabled, focus, supported actions, logical bounds and effective clip. Avoid retaining a redundant full tree per frame.
- [x] **S02** Use the same semantic descriptions for AccessKit, headless queries and DevTools. Keep queries available without the platform accessibility adapter. Convert logical to physical coordinates once at platform boundaries. Expose custom widget semantics and keep test IDs separate from spoken names.
- [x] **S03** Support virtual children for tabs, menus, lists, combos, trees, table rows and cells. Use stable keys across reorder and scrolling. Define how unrealized items are revealed. Filter hidden branches, expose focus and relationships accurately, and route actions back to the correct owner.
- [x] **S04** Associate labels, hints, validation errors and required state with inputs. Support localized names and icon-only controls. Redact password values from diagnostics and test artifacts. Ensure mixed checkboxes, disabled controls and selected tabs announce the same state users see.
- [x] **S05** Implement `TestApp::builder().size(…).scale(…).theme(…).locale(…).mount(view)`. Configure the clock, clipboard, font/text service and optional pixel backend before the first build and frame. Keep a fast graphics-free recording path and raw event APIs.
- [x] **S06** Add live `button`, `input`, `checkbox`, `tab`, `tree_item`, role/name, text and `by_test_id` locators with scoped and count queries. Re-resolve after mutation. Distinguish recorded text from visible text and return positions, owner and clip information. Reject ambiguous matches with candidates and paths.
- [x] **S07** Implement real routed click, double-click, fill, type, check, uncheck, select, expand, collapse, key, wheel, touch, drag and explicit scroll-into-view operations. Fail on disabled, hidden, covered or unreachable targets. Verify descendants inside composite controls and popups. Keep direct accessibility actions a separate test path.
- [x] **S08** Add state, text, focus, value, selection, visibility, count and geometry assertions. Include `expect_mixed`, `expect_right_of`, `expect_same_width_as`, `expect_no_overflow`, unexpected clipping and accessibility validation. Distinguish deliberate clipping from layout errors.
- [x] **S09** Provide a bounded virtual `run_until_idle` and explicit time advancement. Report owners of pending timers, effects, animations or redraws on timeout. Tests must finish deterministically without wall-clock sleeps, including when a spinner intentionally runs forever.
- [x] **S10** Emit a compact text tree and structured dump with paths, keys, roles, flags, bounds and nearest matches. Share overflow records with DevTools. Include parent and child rectangles, escape distance, axis and a relevant layout suggestion. Allow capture on failure.
- [x] **S11** Add optional software pixels, `save_png` and `assert_snapshot` with expected, actual and diff artifacts, explicit baseline updates, dimension checks and configurable tolerance. Pin licensed test fonts and fallback behavior for CI. Match measurement to rendering, scale, clear color and theme. Verify 320 × 160 at 125% becomes 400 × 200 physical pixels.
- [x] **S12** Port representative behavior tests to the public semantic API while keeping geometry, routing and low-level regressions. Run width sweeps at 320, 480, 800 and 1280 DIP, scales 1, 1.25, 1.5 and 2, light/dark and English/Portuguese. Include long labels, popups, hidden controls and duplicate names. Compare keyboard, pointer and accessibility completion of the same flow.

### Layout, theme and widget appearance

- [x] **L01** Specify per-axis hug, fill and fixed size behavior plus min/max, alignment and explicit overrides. Prefer natural buttons, labels and checkboxes, and filling inputs, cards, tracks and data views in bounded columns. Document behavior when offered infinite space. Keep intrinsic measurement and avoid full-width buttons by accident.
- [x] **L02** Implement `spacer()` and weighted `.flex(n)` on both axes. Allocate remaining bounded space after fixed content, padding and gaps. Handle hidden children, minimums, insufficient space and unbounded axes explicitly. Test a fixed toolbar, scrolling body and fixed footer without hard-coded heights.
- [x] **L03** Make `scroll(content)` vertical-only by default. Provide explicit horizontal and two-axis modes. Keep finite width for wrapped text, correct scrollbars, wheel/touch routing, keyboard reveal and physical pixel alignment. Test nested scrolling and size changes at fractional DPI.
- [x] **L04** Exercise grid auto/star tracks and spans, wrap panels, splitters, cards, long tab strips and narrow forms. Keep text and controls usable at small sizes. Verify paint, hit testing, clips and overflow diagnostics agree.
- [x] **L05** Replace unused string stylesheets with typed widget variants, reusable style functions, `.style(|theme, state| …)` and scoped theme overrides. Specify precedence and layout versus paint invalidation. Include migration examples for class-based code and custom widgets.
- [x] **L06** Separate accent fill, foreground, ink and tint from surfaces, borders, dividers, tracks, focus, disabled, active/inactive selection and status colors. Add spacing, radii, type scale, control height and compact/comfortable/touch density. Check text contrast across normal, hover, pressed, selected and custom seed states.
- [x] **L07** Adopt 14 DIP body/control text, semantic caption, heading, title and code presets, consistent baselines and focus rings. Align field, combo and button heights. Test font fallback, scaling and localized labels.
- [x] **L08** Default buttons to neutral. Provide primary, secondary, quiet and link emphasis with independent destructive intent. Support mixed icon/text content. Remove the heavy primary outline and accent border on disabled buttons. Verify all interaction states including keyboard focus.
- [x] **L09** Use transparent underline tabs with a 2 DIP text-width marker flush with the divider. Support separate card and pill variants. Handle all placements, closable tabs, focus, disabled items, keyboard orientation and narrow strips.
- [x] **L10** Draw vector ticks, mixed dashes, disclosure chevrons and centered number steppers. Give tree, list and table selections softer fills, an active indicator and a distinct unfocused state. Check disabled and mixed states in both themes.
- [x] **L11** Compare real widget galleries and the Portuguese permission form against the intended hierarchy in light and dark at 100% and 125% on software and GDI. Verify independent theme switching and focus visibility. Record approved snapshots and intentional visual differences.

### Forms and typed data controls

- [x] **D01** Provide `field` and `form!` with ordinary builder equivalents. Support validators, required fields, dirty/touched state, reset, submit guards and focus on the first invalid field. Wire validated bindings to errors automatically. Provide an optional `#[derive(Form)]` without requiring derives for hand-written forms.
- [x] **D02** Add submit/change hooks to single-line text, password and numeric inputs. Enter must commit or submit exactly once. Respect IME composition, validation, multiline newlines and disabled actions. Check paste, undo/redo, clear, programmatic changes and accessibility edits against documented callback semantics.
- [x] **D03** Accept typed items and stable keys in tables, lists, selects, trees and dynamic tabs. Separate model order from display order. Define duplicate, missing and removed key behavior. Keep selection by identity during sort, filter, insert, reorder and reload.
- [x] **D04** Provide typed table columns, formatting, sorting and interactive cell/row builders. Support single and multi-selection and preserve row state by key. Keep lists and tables virtualized. Instrument model clones and mounted rows so a selection change cannot copy an entire data set.
- [x] **D05** Rebuild the account form and data table examples around bindings, shared actions, typed models and semantic tests. Check field validation, submitting by Enter, save enabled state, unsaved changes on close and localized errors.

### Checkable tree — required for 0.4.0

Primary implementation lives in [treeview.rs](crates/sagui-widgets/src/treeview.rs). Reuse the checkbox visuals, semantic state, input routing and stable-key machinery. The separate checkbox column in the earlier mockup does not satisfy these requirements.

- [x] **T01** Support typed roots, stable keys, child and label accessors, named expansion settings and lazy loaders. Preserve a convenient simple-node constructor. Keep ordinary trees usable without checkboxes.
- [x] **T02** Separate checked keys, selected keys, expanded keys and keyboard focus. Support controlled bindings and local defaults. Checking must not implicitly select or expand. Selection, filtering and expansion must not erase checks.
- [x] **T03** Define one shared `CheckState` for unchecked, checked and mixed. Show empty box, tick and dash consistently. A mixed node activated by the user becomes checked by default. Specify behavior for disabled, non-checkable and empty branches.
- [x] **T04** Implement independent, cascade and application-defined behavior. In cascade mode, checking or unchecking a parent updates eligible descendants and recomputes all ancestors. Verify nested, collapsed and partially checked branches, and one coherent update per gesture.
- [x] **T05** Remember pending cascade intent when children are unloaded. Check before first expansion, then load grandchildren and verify inheritance. Test clearing before completion, explicit overrides, retries, collapse/reopen, stale completions, removed keys and replacement. Keep unknown/loading distinct from mixed. Leave grant persistence and future permission policy to the application.
- [x] **T06** Give the disclosure, checkbox, row label and embedded controls distinct hit targets. Support pointer and touch plus arrow navigation, Home/End, Space to check and Enter to activate. Preserve focus on collapse or removal and reveal keyboard targets as needed.
- [x] **T07** Replace the positional painter callback with a typed row context. Expose item, key, depth, child availability, expansion, selection, focus, check state, actions and reusable disclosure/checkbox parts. Support custom interactive icons, badges and buttons without double activation.
- [x] **T08** Expose tree and virtual tree-item semantics with names, hierarchy, expansion, selection, toggled/mixed state, disabled status and routed actions. Support `ui.tree_item("…")`, parent-scoped duplicate names and stable IDs. Verify keyboard, accessibility and pointer actions produce equivalent results.
- [x] **T09** Virtualize realized rows and reuse stable identities. Avoid cloning roots or rebuilding the full flattened tree on a simple selection change. Benchmark a large tree, including a 100,000-node fixture. Record realized rows, update work and memory on selection, scrolling, collapse and branch toggles.
- [x] **T10** Ship a runnable device-permissions example with two models, nested action groups, a lazy branch and custom row content. Test checking Configuration, observing a mixed Zeus NG, checking Zeus NG, verifying Diagnostics and subsequently loaded children, clearing one leaf, and leaving Odin F40 untouched.
- [x] **T11** Add light/dark and fractional-DPI snapshots of the actual integrated tree. Cover checked, mixed, unchecked, disabled, loading, focused, selected and unfocused states, long labels, scrolling and collapsed descendants. Include the example in the component catalog.

### Rendering, text and host reliability

- [x] **B01** Define one fallible frame and presentation contract for software, GDI, Direct2D and wgpu. Specify physical extent, DPI, clear color, damage, clips, alpha and ordering. Report chosen backend, strict selection failures, automatic fallback, unsupported capabilities and recoverable target loss.
- [x] **B02** Audit every public render command against all backends. Cover geometry, strokes, gradients, paths, text, images, opacity, nested clips and transforms. Implement or explicitly reject unsupported operations. Remove misleading APIs and docs if no correct implementation is available.
- [x] **B03** Implement nested translation, scale and rotation consistently through decorators, recording, replay, clipping, inverse hit tests, accessibility bounds and damage. Test a rotated interactive child and a singular transform. If full support cannot ship, remove the unsupported public surface and document the migration.
- [x] **B04** Track old and new ink including focus rings, shadows, moves, scroll damage and removed nodes. Preserve pending damage until a successful present. Verify retry after failed presentation and correct redraw after resize, DPI or theme changes.
- [x] **B05** Fix wgpu images above 32 pixels on either axis, atlas rollover within a frame, offscreen resize and surface recovery. Test 32 × 32, 33 × 32, 32 × 33, a large image, mixed text/images and atlas pressure.
- [x] **B06** Verify Direct2D retention before using dirty clips. Use full redraw whenever retention is uncertain. Exercise resize, loss and recreation. Recheck GDI readback, clip handling, alpha, font metrics and failed resize against the common contract.
- [x] **B07** Align text measurement, drawing, caret placement, selection, wrapping and hit testing through common text layout results where feasible. Verify fallback fonts, bold/monospace, long text, combining marks, emoji, localized input and IME. Document shaping limits. Bound caches and avoid quadratic work while editing.
- [x] **B08** Verify software glyph bounds, transparent blending and damage-aware presentation on desktop and in the browser. Keep test fonts out of ordinary application binaries. Check browser input, focus, clipboard availability, scale changes, idle scheduling and cleanup.
- [x] **B09** Run shared reference scenes on all four backends. Compare semantics and logical geometry across backends, use documented backend-specific pixel tolerances for rasterization differences, and require same-backend incremental and fresh full frames to agree after every scripted interaction. Save diffs and failing scene metadata.
- [x] **B10** Exercise multi-window state, secondary and popup scheduling, tray menus, native dialogs, close requests, keyboard shortcuts and localization changes. Verify consistent error behavior on unsupported targets and no work while idle.

### Integration, documentation and direct stable release

- [x] **V01** Add library CI alongside the existing Pages workflow. Cover the declared Rust minimum and stable, formatting, Clippy, documentation and doctests, core and headless with accessibility on/off, default and minimal consumer builds, optional derives, devtools, locales, tray and dialogs. Set example `required-features` accurately.
- [x] **V02** Repeat the 0.3.4 command matrix against the new API. Check individual Windows renderers and combined selection, Linux/macOS portable configurations, actual graphics jobs and the WASM catalog in a browser. Track platform, adapter and font details. Record any gaps and resolve them before claiming parity.
- [x] **V03** Run the five reference apps end to end. Make their ordinary flows testable without coordinates or captured node IDs. Include the permission tree in the automated suite. Exercise multiple windows and a keyboard-only form. Preserve low-level tests where exact geometry or event sequencing is the subject.
- [x] **V04** Repeat controlled release benchmarks against 0.3.4 using identical profiles, features and backends. Measure binary size, cold startup, idle CPU/redraws, memory after repeated mount/unmount, input latency, incremental redraw, long-text editing and large list/tree operations. Investigate regressions and publish the actual trade-offs.
- [x] **V05** Update the README, crate docs, getting-started, reactivity, layout, accessibility, headless testing, localization, WASM and benchmark guides. Migrate every shipped example and catalog snippet. Document custom widget semantics, styles, ownership, test IDs, query failures, snapshot updates and worker channels.
- [x] **V06** Publish a concise 0.3.4 → 0.4.0 migration guide with before/after examples for renamed widgets, modifiers, handlers, derives, sizing, scroll axes, signal lifetime/threading, keyed selection, checkable trees, removed stylesheets, renderer changes and the harness. Compile representative migrated consumer projects.
- [x] **V07** Verify the final asset and package inventory. Include license attribution for fonts and fixtures, keep local review files and temporary captures out of published crates, and check optional dependencies remain optional. Verify release notes, workspace versions, internal dependency constraints and documentation all say 0.4.0. Exclude the non-publishable WASM demo from the package list.
- [x] **V08** Review all outstanding boxes and recorded exceptions, inspect the final diff and run package checks in dependency order. Record final revision, test evidence, performance results and known limitations. Prepare the single stable 0.4.0 release. Treat external publication, pushes and tags separately from local verification.

**Scope boundary.** The merged plan includes typed worker delivery, semantic dumps and test diagnostics. A full JSX-like language, runtime-managed async resources, breakpoint DSL, live F12 editor and interaction-to-test recorder remain outside the two requested releases. They are not prerequisites for either release.
