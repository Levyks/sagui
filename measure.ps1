# Measures the programs in bin/. Run it only on an idle PC: windows open and close.
# -Smoke: one quick round, to see that everything starts. -NoWindows: only the part without visible windows.
param([int]$Runs = 3, [int]$ProbeRuns = 7, [switch]$Smoke, [switch]$NoWindows, [switch]$WindowsOnly)
$ErrorActionPreference = 'Stop'
$B = $PSScriptRoot; $bin = "$B/bin"
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$out = "$B/results/$stamp"; New-Item -ItemType Directory -Force $out | Out-Null
if ($Smoke) { $Runs = 1; $ProbeRuns = 1 }
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win { [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); }
'@
if (!(Test-Path "$env:SystemRoot/System32/vcruntime140.dll")) { throw 'The Microsoft Visual C++ runtime (x64) is missing. Ask the user to install it from Microsoft.' }
# Runs a program and keeps what it prints. Windows PowerShell must not stop at a line on stderr.
function Run($exe, $list, $log) {
    $ErrorActionPreference = 'Continue'
    & $exe @list 2>&1 | ForEach-Object { "$_" } | Add-Content $log
    if ($LASTEXITCODE) { throw "$exe failed with $LASTEXITCODE" }
}
function Median($v) { $s = @($v | Sort-Object); $n = $s.Count; if (!$n) { return $null }; $m = [math]::Floor($n / 2); if ($n % 2) { $s[$m] } else { ($s[$m - 1] + $s[$m]) / 2 } }
function Load { [math]::Round((Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average) }

# One start of a window: time until it is visible, memory and idle processor time.
function Measure-Window($exe, $vars) {
    $psi = [Diagnostics.ProcessStartInfo]::new($exe); $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true
    if ($vars) { foreach ($k in $vars.Keys) { $psi.Environment[$k] = $vars[$k] } }
    $w = [Diagnostics.Stopwatch]::StartNew(); $p = [Diagnostics.Process]::Start($psi)
    try {
        $start = $null
        while ($w.ElapsedMilliseconds -lt 15000 -and !$p.HasExited) {
            $p.Refresh()
            if ($p.MainWindowHandle -ne 0 -and [Win]::IsWindowVisible($p.MainWindowHandle)) { $start = $w.Elapsed.TotalMilliseconds; break }
            [Threading.Thread]::Sleep(1)
        }
        if ($null -eq $start) { return $null }
        Start-Sleep 3
        $p.Refresh(); $c = $p.TotalProcessorTime.TotalMilliseconds; $t = [Diagnostics.Stopwatch]::StartNew()
        $priv = @(); $work = @()
        foreach ($i in 1..8) { Start-Sleep -Milliseconds 250; $p.Refresh(); $priv += $p.PrivateMemorySize64; $work += $p.WorkingSet64 }
        if ($p.HasExited) { return $null }
        $cpu = ($p.TotalProcessorTime.TotalMilliseconds - $c) / $t.Elapsed.TotalMilliseconds * 100
        # What Task Manager shows, and the graphics libraries in the process.
        $own = (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)").WorkingSetPrivate / 1MB
        $gpu = @($p.Modules | ForEach-Object { $_.ModuleName.ToLower() } | Where-Object { $_ -match '^(d3d1[12](core)?|d2d1|opengl32|vulkan-1|dxgi|ati.*|amd.*|nv.*|ig.*|intel.*)\.dll$' } | Sort-Object -Unique)
        # The threads that worked while nothing happened, by the time they used.
        $busy = @(); if ($cpu -gt 5) { $t0 = @{}; $p.Threads | ForEach-Object { $t0[$_.Id] = $_.UserProcessorTime, $_.PrivilegedProcessorTime }; Start-Sleep 1; $p.Refresh(); $busy = @($p.Threads | Where-Object { $t0[$_.Id] } | ForEach-Object { [pscustomobject]@{ main = $_.Id -eq $p.Threads[0].Id; user = ($_.UserProcessorTime - $t0[$_.Id][0]).TotalMilliseconds; kernel = ($_.PrivilegedProcessorTime - $t0[$_.Id][1]).TotalMilliseconds } } | Where-Object { $_.user + $_.kernel -gt 20 }) }
        [pscustomobject]@{ start = $start; priv = (Median $priv) / 1MB; work = (Median $work) / 1MB; own = $own; cpu = $cpu; gpu = $gpu -join ' '; busy = $busy }
    } finally {
        if (!$p.HasExited) { [void]$p.CloseMainWindow(); if (!$p.WaitForExit(1500)) { $p.Kill(); [void]$p.WaitForExit(1500) } }
        $p.Dispose()
    }
}

# The probe waits for a line at each checkpoint while its memory is read.
function Invoke-Probe($exe, $log) {
    $psi = [Diagnostics.ProcessStartInfo]::new($exe); $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.RedirectStandardInput = $true; $psi.RedirectStandardOutput = $true
    $w = [Diagnostics.Stopwatch]::StartNew(); $p = [Diagnostics.Process]::Start($psi)
    $first = $p.StandardOutput.ReadLine(); $ms = $w.Elapsed.TotalMilliseconds
    $lines = @("process_start_ns=$([long]($ms * 1e6))", $first)
    while ($null -ne ($l = $p.StandardOutput.ReadLine())) {
        if ($l.StartsWith('checkpoint ')) { $p.Refresh(); $lines += "$l private_bytes=$($p.PrivateMemorySize64) working_set=$($p.WorkingSet64)"; $p.StandardInput.WriteLine('') } else { $lines += $l }
    }
    $p.WaitForExit(); if ($p.ExitCode) { throw "probe failed: $exe" }
    $lines | Add-Content $log
}

$report = "$out/summary.txt"
"gpu: $((Get-CimInstance Win32_VideoController | ForEach-Object { "$($_.Name) $($_.DriverVersion)" }) -join "; ")" | Tee-Object $report
$cs = Get-CimInstance Win32_ComputerSystem; $os = Get-CimInstance Win32_OperatingSystem
"cpu: $((Get-CimInstance Win32_Processor).Name)  memory: $([math]::Round($cs.TotalPhysicalMemory / 1GB)) GB  windows: $($os.Version)" | Tee-Object -Append $report
"screen: $((Get-CimInstance Win32_VideoController | ForEach-Object { "$($_.CurrentHorizontalResolution)x$($_.CurrentVerticalResolution) $($_.CurrentRefreshRate) Hz" }) -join '; ')" | Tee-Object -Append $report
$battery = Get-CimInstance Win32_Battery; "power: $(if (!$battery) { 'no battery' } elseif (@($battery.BatteryStatus) -contains 1) { 'ON BATTERY, plug it in' } else { 'plugged in' })  $((powercfg /getactivescheme) -replace '^.*\((.*)\).*$', '$1')" | Tee-Object -Append $report
"load before: $(Load)%  runs=$Runs probe runs=$ProbeRuns" | Tee-Object -Append $report

if (!$WindowsOnly) {
# 1. Without windows, versions one after the other.
foreach ($i in 1..$ProbeRuns) {
    foreach ($v in '040', '050') {
        Invoke-Probe "$bin/probe-$v.exe" "$out/probe-$v.txt"
        Run "$bin/bench-gdi-$v.exe" @() "$out/gdi-$v.txt"
        Run "$bin/list-$v.exe" @() "$out/list-$v.txt"
    }
    Run "$bin/list-050.exe" @('ids') "$out/list-050-ids.txt"
}
$frames = if ($Smoke) { 2 } else { 24 }
foreach ($i in 1..$(if ($Smoke) { 1 } else { 3 })) {
    foreach ($v in '041', '050') { foreach ($scene in 'tree', 'table', 'chart') { Run "$bin/render-$v.exe" @($scene, "$frames") "$out/render-$v.txt" } }
    Run "$bin/frames-050.exe" @() "$out/frames-050.txt"
}

}

if (!$NoWindows) {
# 2. Windows. Rounds go over every program, so that drift hits all alike.
$programs = @(Get-ChildItem $bin -Filter *.exe | Where-Object BaseName -Match '^(app|counter|data_table)-' | Sort-Object Name | ForEach-Object { [pscustomobject]@{ Name = $_.BaseName; Path = $_.FullName; Length = $_.Length; Vars = $null } })
# The same programs told to draw without the graphics card.
$cpuOnly = @{ iced = @{ ICED_BACKEND = 'tiny-skia' }; slint = @{ SLINT_BACKEND = 'winit-software' }; floem = @{ FLOEM_FORCE_TINY_SKIA = '1' } }
foreach ($kind in 'app', 'counter') { foreach ($f in 'iced', 'slint', 'floem') { $e = Get-Item "$bin/$kind-$f.exe"; $programs += [pscustomobject]@{ Name = "$kind-$f-nogpu"; Path = $e.FullName; Length = $e.Length; Vars = $cpuOnly[$f] } } }
$rows = @{}; $programs | ForEach-Object { $rows[$_.Name] = @() }
if (!$Smoke) { foreach ($p in $programs) { [void](Measure-Window $p.Path $p.Vars) } }
foreach ($i in 1..$Runs) { foreach ($p in $programs) { $r = Measure-Window $p.Path $p.Vars; if ($r) { $rows[$p.Name] += $r } else { "NO WINDOW: $($p.Name) run $i" | Tee-Object -Append $report } } }
$table = foreach ($p in $programs) {
    $r = $rows[$p.Name]; if (!$r) { continue }
    [pscustomobject]@{ Program = $p.Name; Runs = $r.Count; MiB = [math]::Round($p.Length / 1MB, 2); StartMs = [math]::Round((Median $r.start), 1); TaskManagerMiB = [math]::Round((Median $r.own), 1); PrivateMiB = [math]::Round((Median $r.priv), 1); WorkingMiB = [math]::Round((Median $r.work), 1); IdleCpu = [math]::Round((Median $r.cpu), 2); Gpu = $r[-1].gpu }
}
$table | Export-Csv "$out/windows.csv"
$rows | ConvertTo-Json -Depth 5 | Set-Content "$out/windows-raw.json"
$table | Format-Table -AutoSize | Out-String -Width 260 | Tee-Object -Append $report
}

# Everything in one text to hand back.
"load after: $(Load)%" | Tee-Object -Append $report
$all = "$out/report.txt"; Get-Content $report | Set-Content -Encoding utf8 $all
foreach ($f in Get-ChildItem $out -Filter *.txt | Where-Object { $_.Name -notin 'summary.txt', 'report.txt' } | Sort-Object Name) { "`n### $($f.BaseName)" | Add-Content -Encoding utf8 $all; Get-Content $f.FullName | Add-Content -Encoding utf8 $all }
"DONE results/$stamp/report.txt"
