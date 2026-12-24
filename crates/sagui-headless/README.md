# `sagui-headless`

Tests for sagui applications without a window: `TestApp` finds controls by role and name, clicks and types, moves a clock of its own and can compare pictures.

This crate is a part of [sagui](https://github.com/Levyks/sagui), a retained and reactive GUI library for desktop and the web. Applications depend on [`sagui`](https://crates.io/crates/sagui), which has it as the `headless` feature, with pictures as `pixels`: put them in your `[dev-dependencies]`. Its version always matches that of `sagui`, and its API may change more often.

Documentation: [docs.rs/sagui-headless](https://docs.rs/sagui-headless). Licence: MIT.
