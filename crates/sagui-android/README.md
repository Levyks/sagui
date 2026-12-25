# `sagui-android`

Runs sagui on Android: a small Java view draws with the system's Canvas, and this crate gives it the frames, the text input and the accessibility tree.

This crate is a part of [sagui](https://github.com/Levyks/sagui), a retained and reactive GUI library for desktop, Android and the web. Applications depend on [`sagui`](https://crates.io/crates/sagui), which has it as the `android` feature and in its default features. Its version always matches that of `sagui`, and its API may change more often.

The Java half is in the `java` folder of this package. The [project template](https://github.com/Levyks/sagui/tree/main/templates/android) compiles it from there.

Documentation: [docs.rs/sagui-android](https://docs.rs/sagui-android). Licence: MIT.
