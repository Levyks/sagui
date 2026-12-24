# Running sagui in a browser

The browser host mounts one canvas in `#sagui-root` and draws it with one of two renderers: the software renderer (`sw`) or the browser's Canvas 2D context (`canvas`). The [component catalog](../crates/sagui-wasm-demo/src/catalog.rs) uses the same controls and retained layout as desktop apps. Generated JavaScript bindings and the WASM module are build products.

## Build and serve the catalog

Run from the repository root in PowerShell 7. Match the wasm-bindgen CLI version to the dependency Cargo resolves.

```powershell
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown -p sagui-wasm-demo
$packages = (cargo metadata --format-version 1 | ConvertFrom-Json).packages
$version = ($packages | Where-Object name -eq wasm-bindgen | Select-Object -First 1).version
cargo install wasm-bindgen-cli --version $version --locked
./crates/sagui-wasm-demo/build.ps1
python -m http.server 8080 --bind 127.0.0.1 --directory docs
```

Visit [the local catalog](http://127.0.0.1:8080/). The script stages the pinned Inter face and its [license](../tests/consumer/fonts/Inter-LICENSE) with the generated bindings. The Pages workflow uses the same assets.

## Choose a renderer

| | `canvas` | `sw` |
| --- | --- | --- |
| Draws | The browser's Canvas 2D context | tiny-skia and swash in WebAssembly, shown with `putImageData` |
| Text | Browser shaping, per-character fallback, emoji, CJK | One font, one glyph per character; anything it lacks is a box |
| Font | The system UI font; `App::font_bytes` is optional | `App::font_bytes` is required |
| Pixels | Differ between browsers and machines | The same everywhere, for pixel tests |

Choose `canvas` unless the page must look the same on every machine or you compare pixels. With both features enabled, `canvas` is used. The demo builds with it through `--no-default-features --features canvas`.

Release builds of this repository's catalog and of the small [counter](../crates/sagui-wasm-demo/examples/web_counter.rs), in bytes, before and after gzip. JavaScript glue (about 50 KB, 10 KB gzipped) is not included.

| | `canvas` | `sw` |
| --- | --- | --- |
| Catalog | 2,435,226 / 844,606 | 3,629,383 / 1,261,078 |
| Counter and text field | 964,599 / 356,637 | 2,081,546 / 732,933 |
| Font the page must also load | none | 310,252 / 146,635 (Inter Regular) |

## Build your own application

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
sagui = { version = "0.4.1", default-features = false, features = ["winit", "canvas", "locale-en"] }
wasm-bindgen = "0.2"
```

Export a startup function with `#[wasm_bindgen]`. With `sw`, supply font bytes to `App::font_bytes` before starting the application; see [fonts](#fonts) for `canvas`. See [the demo bridge](../crates/sagui-wasm-demo/src/lib.rs) and [its JavaScript caller](app.js). Set the CSS dimensions of the canvas explicitly. The backing bitmap follows the CSS size and device scale. A 680 × 320 canvas needs 850 × 400 physical pixels at 125% scaling.

## Fonts

With `canvas`, text uses the system UI font and `FontFamily::Monospace` the system's monospace font. To bring your own:

- `App::font_bytes` takes one file (TTF, OTF or WOFF) and uses it for every weight. A variable font gives its real weights. A single static face is drawn as it is, so semibold and bold look like regular text. The window shows only its background until the browser has read the bytes.
- For separate regular and bold files, declare the faces in the page and name the family with `App::font_family`:

```css
@font-face { font-family: Mine; src: url(regular.woff2); font-weight: 400; }
@font-face { font-family: Mine; src: url(bold.woff2); font-weight: 600 700; }
```

  A face that loads after the first frame replaces the fallback text when it arrives. To avoid that change, wait for `document.fonts.load("14px Mine")` and `document.fonts.load("700 14px Mine")` before calling your startup function.
- The monospace font cannot be replaced for the whole application. A widget can name another family with `FontFamily::named`.

Caret and selection positions come from measuring the text before them, so accents, emoji and CJK line up. sagui has no bidirectional layout: the browser draws Arabic and Hebrew correctly, but the caret and the selection inside a right-to-left run are in the wrong place.

Mouse, wheel, keyboard and touch events use the shared tree. Browser clipboard permissions and input behavior may differ from desktop. Native OS dialogs, tray integration, desktop backends and a screen-reader DOM mirror are unavailable in this host. See [rendering](rendering.md) for text support and limitations.

## Check the browser integration

With Chrome installed, use the generated catalog for a headless browser smoke test.

```powershell
npm install --prefix target/web-tools --ignore-scripts --no-audit --no-fund playwright-core
New-Item -ItemType Directory -Force target/web-tools/demo | Out-Null
Copy-Item docs/*.html,docs/*.js,docs/*.css,docs/font.ttf -Destination target/web-tools/demo
Copy-Item docs/pkg -Destination target/web-tools/demo -Recurse -Force
node scripts/browser-smoke.mjs
```

The script starts an ephemeral loopback server, tests focus, typing, tree interaction, theme changes, idle behavior and partial presentation at 100% and 125%, compares partial redraws with full ones, then closes its browser and server. Pass `--renderer=canvas` when the staged build uses it, and `--browser=firefox` to run in an installed Firefox, which gets a temporary profile under `target/`. Set `FIREFOX` if it is not in the default Windows location.

Both renderers pass it in Chrome 159 and Firefox 162 on Windows. Safari has not been tried.
