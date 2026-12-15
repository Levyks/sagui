# Running sagui in the browser (WebAssembly)

Sagui compiles to `wasm32-unknown-unknown` and renders in the browser through
the software backend (`tiny-skia` + `swash`) onto a canvas pixel buffer. The
same reactive view tree, layout engine, and widgets run unchanged — the
interactive component catalog at the root of this documentation
(`docs/index.html`, deployed with the repository) is a live sagui application,
not a mock.

## Try the demo without building anything

The pre-built demo ships in `docs/`:

```powershell
cd docs
python -m http.server 8080
# open http://localhost:8080
```

Any static file server works; you only cannot open `index.html` via `file://`
because browsers refuse to instantiate wasm modules from the filesystem.

## Building the demo yourself

Requirements:

```powershell
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli
```

Then:

```powershell
cd crates/sagui-wasm-demo
./build.ps1
```

The script runs `cargo build --target wasm32-unknown-unknown --release` and
post-processes the module with `wasm-bindgen --target web` into
`crates/sagui-wasm-demo/pkg/`. That output, plus `index.html` and the font,
is everything a static host needs — there is no server-side component.

## Using wasm in your own project

1. Depend on `sagui` with the software renderer. GPU backends are desktop-only;
   `sw` is the portable path:

   ```toml
   sagui = { version = "0.3.2", default-features = false, features = ["sw"] }
   ```

2. Build for the wasm target and generate bindings:

   ```powershell
   cargo build --target wasm32-unknown-unknown --release
   wasm-bindgen --target web --out-dir pkg \
       target/wasm32-unknown-unknown/release/your_crate.wasm
   ```

3. In your HTML, instantiate with the generated glue and provide a canvas —
   `crates/sagui-wasm-demo/index.html` and `src/lib.rs` are the complete,
   minimal reference for canvas sizing, DPI scaling, input event wiring, and
   the requestAnimationFrame loop. Copy them as your starting point.

## What works and what does not (honest list)

Works:

- the full widget set, layout engine, reactivity, animations, theming
- text shaping and glyph rendering (the demo embeds a font file)
- mouse input, wheel scrolling, keyboard input
- touch input: tap to click, drag to scroll with momentum; sliders, splitters and
  scrollbar thumbs take their own drags (`Widget::claims_touch_drag`), and custom
  scrollable widgets handle `Event::PointerPan` next to `Event::PointerWheel`

Does not / not yet:

- native file dialogs, system trays, and window chrome — meaningless concepts
  inside a browser tab; use in-app dialogs instead
- `accesskit` accessibility integration is desktop-only at present
- the GDI/Direct2D/wgpu backends — Windows/desktop-only by design

## Size expectations

A release wasm module is larger than the native binary because the software
renderer and font engine compile in full — expect low single-digit megabytes
before compression, shrinking substantially with `wasm-opt -Oz` if you add it
to the pipeline. This is the same trade-off the desktop `sw` backend makes;
use the native backends on desktop for the tiny footprints quoted in the
README.
