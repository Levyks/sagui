# Run the facade like a downstream crate, isolated from workspace dev-dependencies.
$ErrorActionPreference = "Stop"
$manifest = Join-Path $PSScriptRoot "../tests/consumer/Cargo.toml"
cargo check --manifest-path $manifest
if ($LASTEXITCODE) { exit $LASTEXITCODE }
foreach ($feature in @("sw", "gdi")) {
    if ($feature -eq "gdi" -and $env:OS -ne "Windows_NT") { continue }
    cargo check --manifest-path $manifest --no-default-features --features $feature
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
cargo run --manifest-path $manifest --no-default-features --features headless
exit $LASTEXITCODE
