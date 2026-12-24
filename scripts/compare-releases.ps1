# Run from PowerShell 7 on Windows with an installed Rust toolchain.
# Both worktrees should use comparable dependency resolution.
param(
    [Parameter(Mandatory)][string]$Baseline,
    [string]$Candidate=(Join-Path $PSScriptRoot ".."),
    [ValidateRange(1,100)][int]$Runs=5,
    [switch]$SummarizeOnly
)
$ErrorActionPreference="Stop"
$root=(Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$perf=Join-Path $root "target/perf"
$previous=$env:CARGO_TARGET_DIR
$env:CARGO_TARGET_DIR=$perf
function Get-SaguiSummary([string]$Name){
    $rows=@{}
    $memory=@{}
    foreach ($line in Get-Content "$perf/$Name.txt"){
        $values=@{}
        if($line -match '^([a-z0-9_]+)=([0-9.]+)$'){
            $values[$Matches[1]]=[double]$Matches[2]
        } elseif ($line -match '^(\w+) samples=\d+ p50_ns=(\d+) p95_ns=(\d+)$'){
            $values["$($Matches[1]) p50 us"]=[double]$Matches[2]/1000
            $values["$($Matches[1]) p95 us"]=[double]$Matches[3]/1000
        } elseif ($line -match '^(.+?)\s+\| avg:.*p50:\s*([0-9.]+) ms \| p95:\s*([0-9.]+)'){
            $values["$($Matches[1]) p50 ms"]=[double]$Matches[2]
            $values["$($Matches[1]) p95 ms"]=[double]$Matches[3]
        } elseif ($line -match '^checkpoint (before|after)_mount_loop private_bytes=(\d+) working_set=(\d+)$'){
            if($Matches[1] -eq "before"){
                $memory.private=[double]$Matches[2]
                $memory.working=[double]$Matches[3]
            }else{
                $values['private growth MiB']=([double]$Matches[2]-$memory.private)/1MB
                $values['working set growth MiB']=([double]$Matches[3]-$memory.working)/1MB
            }
        }
        foreach ($metric in $values.Keys) { $rows[$metric]=@($rows[$metric] | Where-Object { $null -ne $_ }) + $values[$metric] }
    }
    $summary=@{}
    foreach($metric in $rows.Keys){
        $sorted=@($rows[$metric] | Sort-Object)
        $middle=[int][math]::Floor($sorted.Count/2)
        $summary[$metric]=($sorted[$middle]+$sorted[$sorted.Count-1-$middle])/2
    }
    return $summary
}
function Invoke-ReleaseBuild {
    cargo build --offline --release -j 4 @args
    if ($LASTEXITCODE) { throw "cargo build failed" }
}
try {
    if (!$SummarizeOnly) {
        $targets=@{baseline=$Baseline;candidate=$Candidate}
        foreach($name in "baseline","candidate"){
            $source=(Resolve-Path $targets[$name]).Path
            $fixture=Join-Path $perf "$name-probe"
            New-Item -ItemType Directory -Path "$fixture/src" -Force | Out-Null
            Copy-Item "$PSScriptRoot/headless_probe.rs" "$fixture/src/main.rs"
            $path=$source.Replace("\","/")
            @"
[package]
name="sagui-$name-probe"
version="0.0.0"
edition="2024"
[workspace]
[features]
candidate=[]
[dependencies]
sagui={ path="$path/crates/sagui", default-features=false, features=["headless","locale-en"] }
[profile.release]
lto="fat"
codegen-units=1
strip=true
"@ | Set-Content -Encoding utf8NoBOM "$fixture/Cargo.toml"
            $features=if($name -eq "candidate"){@("--features","candidate")}else{@()}
            Invoke-ReleaseBuild --manifest-path "$fixture/Cargo.toml" @features
            Invoke-ReleaseBuild --manifest-path "$source/Cargo.toml" -p sagui --no-default-features --features "winit,gdi" --example counter --example bench
            $size=(Get-Item "$perf/release/examples/counter.exe").Length
            Copy-Item "$perf/release/examples/bench.exe" "$perf/bench-$name.exe"
            "counter_bytes=$size" | Set-Content "$perf/$name.txt"
        }
        # Alternate checked-out revisions in the same run to reduce load bias.
        foreach($i in 1..$Runs){
            foreach($name in "baseline","candidate"){
                $log="$perf/$name.txt"
                $exe="$perf/release/sagui-$name-probe.exe"
                $proc=[Diagnostics.Process]::new()
                $proc.StartInfo.FileName=$exe
                $proc.StartInfo.UseShellExecute=$false
                $proc.StartInfo.CreateNoWindow=$true
                $proc.StartInfo.RedirectStandardInput=$true
                $proc.StartInfo.RedirectStandardOutput=$true
                $watch=[Diagnostics.Stopwatch]::StartNew()
                if (!$proc.Start()) { throw "failed to start probe" }
                $first=$proc.StandardOutput.ReadLine()
                $watch.Stop()
                $results=@("process_start_ms=$($watch.Elapsed.TotalMilliseconds.ToString([Globalization.CultureInfo]::InvariantCulture))",$first)
                while($null -ne ($line=$proc.StandardOutput.ReadLine())){
                    if ($line.StartsWith("checkpoint ")) {
                        $proc.Refresh()
                        $results+="$line private_bytes=$($proc.PrivateMemorySize64) working_set=$($proc.WorkingSet64)"
                        $proc.StandardInput.WriteLine("")
                    } else {
                        $results+=$line
                    }
                }
                $proc.WaitForExit()
                if($proc.ExitCode){throw "probe failed"}
                $proc.Dispose()
                $results | Add-Content $log
                & "$perf/bench-$name.exe" | Add-Content $log
                if ($LASTEXITCODE) {throw "GDI bench failed"}
            }
        }
    }
    $a=Get-SaguiSummary baseline
    $b=Get-SaguiSummary candidate
    $a.Keys | Sort-Object | ForEach-Object {
        [pscustomobject]@{
            Metric=$_
            Baseline=$a[$_].ToString("0.####",[Globalization.CultureInfo]::InvariantCulture)
            Candidate=$b[$_].ToString("0.####",[Globalization.CultureInfo]::InvariantCulture)
        }
    }
} finally {
    $env:CARGO_TARGET_DIR=$previous
}
