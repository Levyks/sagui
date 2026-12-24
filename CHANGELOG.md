# Release notes

## 0.3.4

- Layout diagnostics now follow the last committed layout, including forced headless frames. Hidden stack children leave no extra spacing. Cards reserve their themed border.
- Fixed side and bottom tabs, invisible dark slider tracks, stale scroll thumbs, and numeric/text sort cycles. Numeric cells sort before text in ascending order.
- Dismissing a blocking popup consumes the press. Disabled controls block click-through. Orphan pointer releases cannot activate a new target.
- Headless double clicks deliver both presses and releases. Use `dispatch` for individual raw events. Mixed checkboxes report mixed state and headless-only facade builds include widget semantics.
- RGBA comparisons reject mismatched lengths and incomplete pixels. Native surfaces validate extents, synchronize before readback and survive failed resize.
- See the [headless guide](docs/headless-testing.md) and [current limitations](README.md#feature-flags).
