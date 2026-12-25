# `sagui-inspect`

Developer tools for running [sagui](https://crates.io/crates/sagui) applications, for people and AI agents: pick a widget and see the line of code that made it, why it has its size, and what is wrong with it. As a window, as commands, and as an MCP server. For applications on the desktop, in a browser and on Android.

```sh
cargo install sagui-inspector
sagui-inspect run -- cargo run --features sagui/inspect
sagui-inspect
```

[The guide](https://github.com/Levyks/sagui/blob/main/crates/sagui/docs/inspector.md) has the rest. Use the version of the `sagui` in your application.

This crate is a part of [sagui](https://github.com/Levyks/sagui), a retained and reactive GUI library for desktop and the web. Licence: MIT.
