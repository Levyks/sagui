# Running sagui in a browser

The browser host mounts one canvas in `#sagui-root` and presents software-rendered frames. The [component catalog](../crates/sagui-wasm-demo/src/catalog.rs) uses the same controls and retained layout as desktop apps. Generated JavaScript bindings and the WASM module are build products.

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

## Build your own application

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
sagui = { version = "0.4.1", default-features = false, features = ["winit", "sw", "locale-en"] }
wasm-bindgen = "0.2"
```

Export a startup function with `#[wasm_bindgen]`. Supply font bytes to `App::font_bytes` before starting the application. See [the demo bridge](../crates/sagui-wasm-demo/src/lib.rs) and [its JavaScript caller](app.js). Set the CSS dimensions of the canvas explicitly. The backing bitmap follows the CSS size and device scale. A 680 × 320 canvas needs 850 × 400 physical pixels at 125% scaling.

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

The script starts an ephemeral loopback server, tests focus, typing, tree interaction, theme changes, idle behavior and partial presentation at 100% and 125%, then closes its browser and server.
