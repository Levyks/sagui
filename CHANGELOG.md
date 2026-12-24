# Release notes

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
