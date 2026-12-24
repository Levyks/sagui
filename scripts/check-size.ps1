<#
.SYNOPSIS
Builds the size-tracked release examples and fails when one is over its limit.
.DESCRIPTION
Limits live in benchmarks/size-limits.json. "baseline" is the size in 0.4.0 and
is only printed for comparison. Windows only: the sizes are for the GDI build.
.PARAMETER Limits
Another limits file, in the same format.
#>
param([string]$Limits)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Limits) { $Limits = Join-Path $root 'benchmarks/size-limits.json' }
$table = Get-Content -Raw $Limits | ConvertFrom-Json
$names = @($table.examples.PSObject.Properties.Name)

Push-Location $root
try {
    $build = @('build', '--release', '-p', 'sagui', '--no-default-features', '--features', $table.features)
    foreach ($name in $names) { $build += @('--example', $name) }
    cargo @build
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    $target = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).target_directory
}
finally { Pop-Location }

$over = @()
$rows = foreach ($name in $names) {
    $entry = $table.examples.$name
    $size = (Get-Item (Join-Path $target "release/examples/$name.exe")).Length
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
