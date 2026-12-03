# Sagui reactivity API matrix

Sagui builders run once. Public state, content, layout, and appearance inputs should use the same reactive conversion rules wherever practical:

| Input form | Runtime behavior | Typical use |
| --- | --- | --- |
| literal / owned value | creation-time static value, still stored in the retained widget | constant labels, fixed geometry |
| `RwSignal<T>` / `ReadSignal<T>` | direct source binding; writable controls write back only through their documented value signal | application state |
| `Memo<T>` | derived read-only binding | projection/formatting |
| tracked closure | fine-grained derived binding; reads are replaced as branches change | computed text, conditional state |

Reactive updates are classified by widgets as layout-affecting or paint-only. Universal frame dimensions, margins, alignment, visibility, enabled state, tooltip text, cursor, and style class are handled centrally by `NodeBindings`/`NodeProps`. Paint callbacks are tracked independently from widget/property subscriptions.

## Matrix by area

| Area | Binding status | Creation-only / platform notes |
| --- | --- | --- |
| Core graph, scopes, effects, memos | reactive, tested | stale scoped handles panic by design |
| Universal layout/state props | reactive | native window creation size/decorations/backend are creation-time |
| Labels, buttons, toggles, expander/group headers, tab/nav labels | reactive text and principal appearance inputs | callbacks are behavior identity, not reactive values |
| Text input placeholders, validation/read-only/masking presentation | reactive | user text remains two-way through the value signal |
| TextBlock/AccessText typography and wrapping | reactive | inline `Run` callback identity is creation-time |
| Image and SyntaxViewer | reactive source/display properties | asynchronous platform image decoding, when used, must discard stale source results |
| Stack/wrap/dock/grid/uniform-grid/viewbox layout inputs | reactive, including grid track definitions | child placement descriptors are structural and normally use dynamic composition for identity changes |
| Slider/stepper/progress ranges and values | reactive range configuration; value is two-way where editable | external out-of-range values are clamped before write-back |
| List/Grid/Tree/ItemsControl data | signal-backed keyed collection state | item renderer/callback identity is creation-time; keyed reconciliation preserves row identity |
| ComboBox/menu text and enabled state | reactive, shared with already-open cloned menu surfaces | adding/removing menu items is structural; use dynamic composition or recreate the menu anchor |
| Tooltips/popups/dialogs/toasts | owner lifetime and platform routing are managed centrally | native file/window/dialog creation options are platform-surface configuration |
| Theme, stylesheet, locale, DPI | live tree-level invalidation | initial backend/window surface configuration is creation-time |
| DevTools | English-only diagnostic UI | intentionally not localized |

## Invalidation and drawing contracts

- `ReactiveInvalidation::Layout` marks the node path for measure/arrange, paint, dirty-region, and accessibility updates.
- `ReactiveInvalidation::PaintOnly` re-records only the affected node's paint cache.
- Reads made while recording a node's paint commands become that node's paint-phase dependencies.
- Custom painting that depends on clocks or external non-signal mutable data must request explicit invalidation; reactive state should be read through signals so invalidation is automatic.
- Paint callbacks must not mutate reactive state. Mutations belong in events, effects, or host dispatch work.
- Fractional group-composited opacity is intentionally out of scope; visibility itself remains reactive.
- One coherent state snapshot covers measure, arrange, paint, hit-testing, and accessibility within a frame: a frame never combines newly painted geometry with stale hit targets.
- Reads made from an inactive conditional branch are fully unsubscribed — writing a source that is no longer tracked causes zero reevaluations.
- Duplicate keys in `for_each_keyed` panic immediately; reconciliation depends on unique, stable keys.
- The dependency graph is bidirectional: subscriptions are replaced as a set when tracked reads change, so widget bindings, node properties, and paint-callback dependencies cannot erase one another.

## Collection identity

Use keyed `for_each`/`ItemsControl` rows when row state must survive insertion, removal, sorting, filtering, or replacement. Duplicate keys are rejected before mounting. Unkeyed rows are positional and may be rebuilt. Selection should be based on stable keys/indices exposed by the concrete collection widget; empty or missing selections clamp to the documented widget behavior.

## One-way, two-way, validation, and commit contracts

- Display-only properties are one-way inputs. They accept constants, read signals, writable signals used as readers, memos, and tracked closures through `IntoReactive<T>` or `IntoTextSource`.
- Editable values have exactly one writable model signal. User gestures write that signal; programmatic writes flow back through the same value. Controls clamp or coerce according to their range/type contract before committing.
- `SignalSlice` projects a writable field inside a larger model without creating a second source of truth.
- `ValidatedSignal` pairs a writable value with a live `Option<ValidationError>`. `set` updates the value and validation state together; `validate()` re-evaluates the current value and returns whether it is valid. Text inputs can display that error through `validation_error` without taking ownership of the model.
- Keyboard input, pointer gestures, and accessibility actions commit through the same control-specific write path. Programmatic writes do not synthesize duplicate user-change notifications.
- Reactive range bounds are effective on the next user increment/decrement or programmatic reconciliation. Changing bounds does not destroy editor focus, selection, undo history, scroll state, or IME composition.

## Collection, descriptor, and virtualization contracts

- `TabItem`, `NavItem`, `TreeNode`, and `GridColumn` have explicit stable keys/ids. Their labels, badges, titles, and enabled state may be reactive and are independent from identity. Surviving keys preserve mounted content, selection, expansion, sort, resized widths, and user column ordering across insertion, removal, reordering, and relabeling. Removed tab/navigation pages unmount; re-adding the same key rebuilds through `tab_factory_item`/`nav_factory_item`.
- Simple `String` collections (`ListBox`, `ComboBox`, `SegmentedControl`) use unique item text as a compatibility key. Insertion, removal, sorting, and reordering remap unique selections. Duplicate text intentionally keeps positional behavior; missing keys clear nullable selection or clamp non-nullable selection. Apps needing translation-independent identity in grids should use `GridView::row_key`; translated tab/navigation/tree labels retain identity through their explicit keys.
- `SelectionSet::primary` is the range anchor. Multi-selection remapping preserves unique keys and drops missing rows; duplicate keys remain positional.
- Open combo and menu popups evaluate their item source live. Item replacement, filtering, enabled/check state, labels, anchors, and keyboard highlighting update without closing the popup. Menus currently do not synthesize a separate scroll model; large-menu scrolling is a documented platform/layout limitation rather than hidden state.
- `TreeNode::lazy` plus `TreeView::on_expand_async` provides generation-checked asynchronous loading. Removal, replacement, collapse, or a newer expansion invalidates older `TreeLoadCompletion`s. Expansion overrides and selection use stable node ids, not localized labels.
- `ListBox` virtualizes painted rows rather than mounting row widgets. Consequently there is no hidden row editor or row recycle pool: large offscreen collections have no per-row nodes, and a focused editor should be represented with keyed `for_each` inside a scroll viewer when real retained editors are required. Variable heights are supplied through `row_heights`; scroll anchoring follows the first visible unique item independently of its label position.

## Behavior-builder lifetime contracts

Live reactive inputs include checkbox indeterminate state, numeric ranges, validation errors, labels/placeholders, popup menu content, tray rendered-menu models, scroll positions, and the widget properties explicitly listed in the matrix above. Creation-time behavior configuration includes calendar mode, editor word-wrap/line-number layout modes, scroll-bar visibility policy, popup placement/delay, repeat-button delay/interval, busy-animation geometry, row painter/cell painter callback identity, and selection-mode transitions. Changing those after mount requires replacing the small builder subtree (normally through keyed dynamic composition); they are deliberate structural configuration rather than hidden mutable state.

## Tray and native-surface contract

`TrayIconConfig::tooltip_signal` is applied on reactive host wakeups where the OS tray implementation supports tooltip mutation. `TrayIconConfig::menu_builder` is an explicit live model: rendered tray menus re-evaluate it while open, so labels, enabled state, structure, and callbacks stay current. OS-native tray menus are created as a snapshot because the platform owns their menu objects; rebuild the tray/menu surface to change them. Native file dialogs, message boxes, and OS-owned menus are platform-managed snapshots and do not expose a cross-platform live mutation contract.

## Platform verification notes

The headless suite covers graph correctness, incremental layout, cached paint, focus/capture repair, overlays, live locale/theme behavior, keyed collections, accessibility, DPI behavior, input transitions, and widget bindings. Winit's idle wake path uses a coalesced write observer and is covered by the same reactive redraw path in popup, secondary-window, tray, and main-window trees.

Current verification performed on this workspace:

- `cargo test --workspace --all-features` passes, including 91 headless regression tests.
- `cargo check -p sagui --all-features --examples` passes.
- Feature-matrix checks pass for no default features and for the `winit` host with the `sw`, `gdi`, `d2d`, and `wgpu` backends individually.
- `cargo check -p sagui-wasm-demo --target wasm32-unknown-unknown` passes.
- The wasm demo builds with `wasm-bindgen`, renders in a real browser, and exposes the live counter demo.
- The `reactivity` desktop example was launched through the real winit host and remained running without startup/render panics.

Native OS behavior still has inherent platform differences (especially OS-owned menus/trays, IME, and dialogs), so those surfaces use the explicit snapshot/platform-managed contracts documented above rather than pretending to be uniformly mutable.
