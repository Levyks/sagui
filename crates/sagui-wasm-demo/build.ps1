# Builds sagui-wasm-demo for the browser into ./pkg and syncs docs/pkg.
# Location-independent: all paths resolve from the script's own directory.
$ErrorActionPreference = "Stop"

$demoDir = $PSScriptRoot
$rootDir = Resolve-Path (Join-Path $demoDir "..\..")
$pkgDir = Join-Path $demoDir "pkg"
$docsPkg = Join-Path $rootDir "docs\pkg"

cargo build --target wasm32-unknown-unknown --release -p sagui-wasm-demo
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$wasm = Join-Path $rootDir "target\wasm32-unknown-unknown\release\sagui_wasm_demo.wasm"
if (-not (Test-Path $wasm)) { Write-Error "wasm artifact not found: $wasm"; exit 1 }

if (Get-Command wasm-bindgen -ErrorAction SilentlyContinue) {
    wasm-bindgen --target web --out-dir $pkgDir $wasm
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    if (Test-Path $docsPkg) {
        Copy-Item (Join-Path $pkgDir "*") $docsPkg -Force
        Write-Host "Built ./pkg and synced docs/pkg! Serve docs/ with: python -m http.server 8080"
    } else {
        Write-Host "Built ./pkg! Serve this folder with: python -m http.server 8080"
    }
} else {
    Write-Host "Built $wasm! Install wasm-bindgen-cli (cargo install wasm-bindgen-cli) to generate ./pkg JS bindings."
}
