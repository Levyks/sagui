# `sagui-sw`

Draws sagui on the processor, with [tiny-skia](https://crates.io/crates/tiny-skia) for shapes and [swash](https://crates.io/crates/swash) for text. The same picture on every system, which makes it the renderer for picture tests.

This crate is a part of [sagui](https://github.com/Levyks/sagui), a retained and reactive GUI library for desktop and the web. Applications depend on [`sagui`](https://crates.io/crates/sagui), which has it as the `sw` feature. Its version always matches that of `sagui`, and its API may change more often.

Documentation: [docs.rs/sagui-sw](https://docs.rs/sagui-sw). Licence: MIT.
