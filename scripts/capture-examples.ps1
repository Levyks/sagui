# Capture at 125% using the software backend and OS default font (Segoe UI on Windows).
param([string]$OutputDir = "target/snapshots")
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
foreach ($name in @("counter", "form", "data_table", "gallery")) {
    foreach ($mode in @("light", "dark")) {
        $options = @("--snapshot", (Join-Path $OutputDir "$name-$mode.png"))
        if ($mode -eq "dark") { $options += "--dark" }
        cargo run -q -p sagui --features "icons,sw" --example $name -- @options
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    }
}
Get-ChildItem -Path $OutputDir -Filter "*.png" | Get-FileHash | Select-Object Hash, Path
