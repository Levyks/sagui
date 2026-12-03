# Accessibility

Sagui exposes its widget tree to assistive technology through **Windows UI
Automation (UIA)**, implemented via [accesskit](https://accesskit.dev) and
`accesskit-winit`. Enable it with the `a11y` feature (on by default):

```toml
sagui = { version = "0.2.1", features = ["a11y"] }
```

## What works today

- **Screen-reader tree** — every widget publishes an accesskit node with its
  role (button, checkbox, edit, list, …), name, and state (checked, expanded,
  selected, value). Narrator, NVDA, and JAWS can enumerate the UI.
- **State synchronization** — because sagui is reactive, the UIA tree is
  rebuilt from the same committed widget tree that paints each frame. When a
  signal updates a checkbox, the screen reader sees the new checked state on
  the next frame — no separate accessibility bookkeeping to keep in sync.
- **Assistive actions** — a screen reader can move focus into the UI through
  UIA (`Action::Focus` is wired end-to-end through `accesskit-winit` into the
  framework's focus manager).
- **Keyboard navigation** — `Tab`/`Shift+Tab` moves focus through focusable
  controls; activation keys (Space/Enter and widget-specific keys) work on the
  focused control. Focus is a first-class tree concept — `set_focus`,
  `focused()` — not bolted on.
- **Zero-cost when disabled** — the entire integration is behind the `a11y`
  feature. Minimal builds that strip it pay nothing.

## Current limitations (honest list)

This is a young integration — useful, but not yet a finished accessibility
story:

- **Windows-only.** `sagui-sw`/`wgpu`/`gdi` on other platforms, and the
  WebAssembly build, currently expose no accessibility tree. AccessKit has
  macOS/Unix adapters; wiring them is future work.
- **No live-region announcements yet.** Reactive changes update the UIA tree,
  but there is no API for raising announcement events ("5 items added").
- **Not all widget-specific actions are mapped.** Complex widgets expose role
  and state, but assistive activation beyond focus (e.g. expand/collapse
  through UIA) is only partially wired.
- **No high-contrast detection.** Windows high-contrast mode does not yet
  switch the theme automatically.
- **Narrator/NVDA validation is manual.** There is no automated screen-reader
  test suite; the headless harness tests focus logic, not UIA output.

If your application depends on any of these, treat them as open items rather
than shipped features — and contributions are welcome.

## Writing accessible apps

Even with a perfect integration, an inaccessible widget *hierarchy* makes an
inaccessible app. Sagui's side of the contract:

- **Text-bearing widgets expose their text as the UIA name automatically.**
  Icon-only buttons do not — if you build one, include text content or it will
  be unnamed in the tree.
- **Interactive widgets are focusable by default**; purely decorative ones are
  not. Prefer real widgets over hand-painted canvas content: a `canvas` is a
  single opaque node to a screen reader.
- **Prefer `label()` over `text()`** — labels participate in layout and
  accessibility semantics consistently.

## Testing focus logic

The [headless harness](headless-testing.md) can assert focus movement and
keyboard interaction without a screen reader — `Tab` traversal, activation,
and widget state — which catches most keyboard-accessibility regressions in
CI.
