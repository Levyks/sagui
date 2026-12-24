# Headless testing with sagui

Sagui ships a deterministic, windowless test harness — `sagui-headless` —
that runs real layout, real input routing, real popup/menu logic, real
accessibility trees, and real paint command streams in milliseconds under
`cargo test`. No display server, no screenshots-in-CI flakiness, no sleeps.

This is one of sagui's differentiators: treat UI tests as unit tests.

## Setup

```toml
[dev-dependencies]
sagui-headless = { version = "0.3.4" }
```

## The five-minute version

```rust
use sagui::prelude::*;
use sagui_headless::TestHarness;

#[test]
fn counter_increments() {
    let count = RwSignal::new(0);
    let mut increment = NodeId::default();
    let mut harness = TestHarness::new(
        vstack((
            label(move || format!("Count: {}", count.get())),
            button("Increment")
                .on_click(move |_| count.update(|c| *c += 1))
                .capture_id(&mut increment),
        ))
        .padding(20.0),
    ).with_size(320.0, 240.0);

    harness.click(increment);
    assert_eq!(count.get(), 1);
    assert!(harness.drawn_texts().contains(&"Count: 1"));
    assert_eq!(harness.performance_stats().overflow_count, 0);
}
```

`TestHarness::new` accepts a view, so pass `my_view()` when using a function.
It builds an initial 400 × 300 viewport. Changing the size or measurer
renders another frame. The default text metrics are approximate.

## The toolkit

| API | What it simulates / verifies |
| --- | --- |
| `TestHarness::new(view)` / `with_size(w, h)` | window + viewport |
| `click_at` / `right_click_at` / `double_click_at` | real pointer routing, capture, hover |
| `click_at_with_modifiers` | ctrl/shift-click selection |
| `type_text` / `press_key` | keyboard input, focus traversal, accelerators |
| `drag(from, to)` | splitter dragging, slider drags, scrollbar thumbs |
| `wheel_at` | scroll viewer scrolling |
| `move_to` | hover state, tooltips, menu-aim |
| `advance_time(delta)` | `VirtualClock` — animations, repeat buttons, busy indicators |
| `pump_frame()` | settle one frame of reactive updates + layout + paint |
| `drawn_texts()` | every text string in the paint stream |
| `commands()` | the full recorded `RenderCommand` stream |
| `bounds_of` / `hit_test` / `focused` | layout and input state queries |
| `accessibility_tree()` | the real `accesskit` tree — test what screen readers see |
| `performance_stats()` | frame diagnostics incl. the overflow counter |
| `smoke_capture()` | command snapshot, viewport, node and primitive counts |
| `set_clipboard_text` / `clipboard_text` | copy/paste round-trips |

## Interpreting results

- Input helpers route events and pump a frame. For external signal writes call
  `pump_frame()` explicitly. For precise sequences use `dispatch(event)`.
- `advance_time(delta)` advances virtual touch and animation time and pumps a
  frame. It does not advance OS timers, background threads or wall clocks.
- `drawn_texts()` includes recorded strings that may be offscreen or clipped.
  Inspect command positions and clips or render pixels when visibility matters.
- `overflow_count` reports escaping children of unclipped parents from the most
  recent layout. It cannot detect every instance of clipped ink or overlap.
- With `a11y`, `accessibility_tree()` returns the exposed AccessKit nodes.
  Some composite widgets only expose their container in this version.
- `smoke_capture()` records commands, not pixels. See
  [the software example](../crates/sagui/examples/snapshot.rs) for PNG output.
  To compare two rendered RGBA8 images, check dimensions first and call
  `SmokeSnapshot::diff_rgba(a, b, tolerance)`. This counts pixels whose
  difference exceeds the tolerance in any channel. Unequal byte lengths
  or partial pixels panic.

For a bug fix, start with a failing headless test. Keep raw low-level input
tests alongside application scenarios. See [the suite](../crates/sagui-headless/src/tests.rs).
