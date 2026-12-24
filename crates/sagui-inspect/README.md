# `sagui-inspect`

The connection between a running [sagui](https://crates.io/crates/sagui) application and its inspector: the protocol, the reading and using of a window, and the search for problems.

Do not depend on it. Applications enable the feature `inspect` of `sagui`, and the program is in [`sagui-inspector`](https://crates.io/crates/sagui-inspector). It is only part of builds with debug assertions, listens on this computer alone, and answers only who knows a token. [What it exposes](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/inspector.md#safety).

This crate is a part of [sagui](https://github.com/Levyks/sagui), a retained and reactive GUI library for desktop and the web. Its version always matches that of `sagui`, and its API may change more often.

Documentation: [docs.rs/sagui-inspect](https://docs.rs/sagui-inspect). Licence: MIT.
