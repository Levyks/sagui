<#
.SYNOPSIS
Builds the size-tracked release examples and fails when one is over its limit.
.DESCRIPTION
Limits live in benchmarks/size-limits.json. "baseline" is the size in 0.4.0 and
is only printed for comparison. The default sizes are for the Windows GDI build.
A limits file may name a "package" (else sagui) and a "target". With the target
wasm32-unknown-unknown, the size is that of the .wasm cargo writes, before
wasm-bindgen (benchmarks/size-limits-wasm.json).
.PARAMETER Limits
Another limits file, in the same format.
#>
param([string]$Limits)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Limits) { $Limits = Join-Path $root 'benchmarks/size-limits.json' }
$table = Get-Content -Raw $Limits | ConvertFrom-Json
$names = @($table.examples.PSObject.Properties.Name)
$package = if ($table.package) { $table.package } else { 'sagui' }
$extension = if ($table.target -like 'wasm32-*') { '.wasm' } else { '.exe' }

Push-Location $root
try {
    $build = @('build', '--release', '-p', $package, '--no-default-features', '--features', $table.features)
    if ($table.target) { $build += @('--target', $table.target) }
    foreach ($name in $names) { $build += @('--example', $name) }
    cargo @build
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    $target = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).target_directory
}
finally { Pop-Location }

$over = @()
$rows = foreach ($name in $names) {
    $entry = $table.examples.$name
    $size = (Get-Item (Join-Path $target "$($table.target)/release/examples/$name$extension")).Length
    if ($size -gt $entry.limit) { $over += $name }
    [pscustomobject]@{
        Example     = $name
        Bytes       = $size
        'vs 0.4.0'  = if ($entry.baseline) { '{0:+#;-#;0}' -f ($size - $entry.baseline) } else { '-' }
        Limit       = $entry.limit
        'vs limit'  = '{0:+#;-#;0}' -f ($size - $entry.limit)
        Status      = if ($size -gt $entry.limit) { 'OVER' } else { 'ok' }
    }
}
$rows | Format-Table -AutoSize | Out-String | Write-Host

if ($over) {
    Write-Host "Over the size limit: $($over -join ', ')"
    exit 1
}
