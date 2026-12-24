# sagui-native

An implementation detail of [`sagui`](https://crates.io/crates/sagui). Depend on
`sagui` instead: its default `native` feature brings this crate in.

It names the renderers that are best on each target, which a Cargo feature cannot
do by itself: Direct2D and GDI on Windows, Canvas 2D in the browser, and the
software renderer elsewhere.
