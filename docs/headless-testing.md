# Headless testing with sagui

Sagui ships a deterministic, windowless test harness — `sagui-headless` —
that runs real layout, real input routing, real popup/menu logic, real
accessibility trees, and real paint command streams in milliseconds under
`cargo test`. No display server, no screenshots-in-CI flakiness, no sleeps.

This is one of sagui's differentiators: treat UI tests as unit tests.

## Setup

```toml
[dev-dependencies]
sagui-headless = { version = "0.2.0" }
```

## The five-minute version

```rust
use sagui::prelude::*;
use sagui_headless::TestHarness;

#[test]
fn counter_increments() {
    let count = RwSignal::new(0);
    let mut harness = TestHarness::new(
        vstack((
            label(move || format!("Count: {}", count.get())),
            button("Increment").on_click(move |_| count.update(|c| *c += 1)),
        ))
        .padding(20.0),
    );

    // `click_at` routes a real pointer event through the real input pipeline.
    // hit_test + center_of locate the button by geometry.
    let button_id = harness.hit_test(Point::new(60.0, 60.0)).unwrap();
    harness.click_at(harness.center_of(button_id));
    harness.pump_frame();

    // Assertions read the actual recorded paint commands —
    // the text that would really be on screen.
    assert!(harness.drawn_texts().iter().any(|t| t.contains("Count: 1")));
}
```

Everything in that test is real: the layout pass, the hit test, the pointer
capture logic, the reactive invalidation, and the final command stream. Only
the rasterizer is replaced — by a recorder.

## The toolkit

| API | What it simulates / verifies |
| --- | --- |
| `TestHarness::new(view_fn)` / `with_size(w, h)` | window + viewport |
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
| `smoke_capture()` | rgba snapshot + `diff_rgba` for pixel-level regression gates |
| `set_clipboard_text` / `clipboard_text` | copy/paste round-trips |

## Patterns that work well

### Deterministic animation testing

Time never passes unless you say so:

```rust
harness.advance_time(Duration::from_millis(100));
harness.pump_frame();
// assert intermediate state
harness.advance_time(Duration::from_millis(500));
harness.pump_frame();
// assert final state
```

No flakes, ever. Animations, transitions, and `RepeatButton` auto-repeat are
all driven by the same `VirtualClock`.

### Overflow regression tests

The diagnostics counter makes layout bugs assertable:

```rust
let mut harness = TestHarness::new(my_narrow_ui()).with_size(320.0, 480.0);
harness.pump_frame();
assert_eq!(harness.performance_stats().overflow_count, 0,
    "UI must not overflow at 320px wide");
```

### Accessibility as a first-class test surface

```rust
let tree = harness.accessibility_tree();
// assert roles, names, states — the same tree Inspect.exe would show
```

### Pixel diffs when you truly need them

`smoke_capture()` + `diff_rgba(a, b, tolerance)` compare rgba buffers with a
per-channel tolerance. Use sparingly — command-stream assertions are stabler —
but irreplaceable for rendering regressions.

## The workflow contract

The project itself follows this rule, and it is recommended for applications:

**Fixing a UI bug means first writing a headless test that fails, then making
it pass.** Every widget behavioral test in sagui's own suite
(`crates/sagui-headless/src/tests.rs`, 100+ tests) is a worked example —
input focus, popup dismissal, menu navigation, splitter clamping, clip
hit-testing, virtualization, localization switching.
