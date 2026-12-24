# Builds sagui-wasm-demo for the browser into ./pkg and syncs docs/pkg.
# Location-independent: all paths resolve from the script's own directory.
# -Software builds the software renderer instead of Canvas 2D, and stages its font.
param([switch]$Software)
$ErrorActionPreference = "Stop"

$demoDir = $PSScriptRoot
$rootDir = Resolve-Path (Join-Path $demoDir "..\..")
$pkgDir = Join-Path $demoDir "pkg"
$docsPkg = Join-Path $rootDir "docs\pkg"
$renderer = if ($Software) { "--no-default-features", "--features", "sw" } else { @() }

cargo build --manifest-path (Join-Path $rootDir "Cargo.toml") --target wasm32-unknown-unknown --release -p sagui-wasm-demo @renderer
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$wasm = Join-Path $rootDir "target\wasm32-unknown-unknown\release\sagui_wasm_demo.wasm"
if (-not (Test-Path $wasm)) { Write-Error "wasm artifact not found: $wasm"; exit 1 }

if (Get-Command wasm-bindgen -ErrorAction SilentlyContinue) {
    wasm-bindgen --target web --out-dir $pkgDir $wasm
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    New-Item -ItemType Directory -Force $docsPkg | Out-Null
    Copy-Item (Join-Path $pkgDir "*") $docsPkg -Force
    if ($Software) { Copy-Item (Join-Path $rootDir "tests/consumer/fonts/Inter-Regular.ttf") (Join-Path $rootDir "docs/font.ttf") -Force }
    if ($Software) { Copy-Item (Join-Path $rootDir "tests/consumer/fonts/Inter-LICENSE") (Join-Path $docsPkg "Inter-LICENSE") -Force }
    Write-Host "Built the catalog. Serve docs/ with python -m http.server 8080 --directory docs"
} else {
    throw "Install wasm-bindgen-cli matching Cargo.lock before generating the web package."
}
