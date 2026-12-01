# Builds sagui-wasm-demo for the browser into ./pkg
$ErrorActionPreference = "Stop"

cargo build --target wasm32-unknown-unknown --release -p sagui-wasm-demo
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$wasm = "..\..\target\wasm32-unknown-unknown\release\sagui_wasm_demo.wasm"
if (Get-Command wasm-bindgen -ErrorAction SilentlyContinue) {
    wasm-bindgen --target web --out-dir pkg $wasm
    Write-Host "Built ./pkg! Serve this folder with: python -m http.server 8080"
} else {
    Write-Host "Built $wasm! Install wasm-bindgen-cli (cargo install wasm-bindgen-cli) to generate ./pkg JS bindings."
}
