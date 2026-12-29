# Sample a single Windows desktop/test process and its own worker and WebView2
# descendants. Keep only numeric counters. No window titles or command lines.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateRange(1, 2147483647)][int]$ProcessId,
    [Parameter(Mandatory)][string]$OutputFile
)

$ErrorActionPreference = 'Stop'
$root = Get-Process -Id $ProcessId
$clock = [Diagnostics.Stopwatch]::StartNew()
$gpu = $true
$writer = [IO.StreamWriter]::new([IO.File]::Open($OutputFile, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::Read))
try {
    $writer.WriteLine('timestampMs,appBytes,workerBytes,webViewBytes,privateBytes,workers,webViews,dedicatedBytes,sharedBytes,peakEnginePercent,workerEnginePercent,webViewEnginePercent,webViewCpuTicks')
    while (!$root.HasExited) {
        $clock.Restart()
        $processes = Get-CimInstance -ClassName Win32_Process -Property Name, ProcessId, ParentProcessId, WorkingSetSize, PrivatePageCount, KernelModeTime, UserModeTime -Filter (
            "ProcessId=$ProcessId OR Name='amp-muscriptor.exe' OR Name='msedgewebview2.exe'"
        )
        $owned = @{ $ProcessId = 'app' }
        do {
            $count = $owned.Count
            foreach ($p in $processes) {
                if ($owned.ContainsKey([int]$p.ParentProcessId) -and $p.ProcessId -ne $ProcessId) {
                    $owned[[int]$p.ProcessId] = if ($p.Name -eq 'amp-muscriptor.exe') { 'worker' } else { 'webView' }
                }
            }
        } until ($count -eq $owned.Count)
        $time = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        $bytes = @{ app = 0L; worker = 0L; webView = 0L }
        $instances = @{ app = 0; worker = 0; webView = 0 }
        $privateBytes = $webViewCpuTicks = 0L
        foreach ($p in $processes) {
            $role = $owned[[int]$p.ProcessId]
            if ($role) {
                $bytes[$role] += [long]$p.WorkingSetSize
                $instances[$role]++
                $privateBytes += [long]$p.PrivatePageCount
                if ($role -eq 'webView') {
                    $webViewCpuTicks += [long]$p.KernelModeTime + [long]$p.UserModeTime
                }
            }
        }
        if (!$instances.app) { break }
        $dedicated = $shared = 0L
        $peak = $workerPeak = $webViewPeak = 0
        $invalid = @{}
        if ($gpu) {
            try {
                foreach ($row in Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory) {
                    if ($row.Name -match '^pid_(\d+)_' -and $owned.ContainsKey([int]$Matches[1])) {
                        $dedicated += [long]$row.DedicatedUsage
                        $shared += [long]$row.SharedUsage
                    }
                }
                foreach ($row in Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine) {
                    if ($row.Name -match '^pid_(\d+)_' -and $owned.ContainsKey([int]$Matches[1])) {
                        $use = [int]$row.UtilizationPercentage
                        $role = $owned[[int]$Matches[1]]
                        # WMI can report an impossible percentage on a counter
                        # reset. Leave that group's sample blank instead of clipping.
                        if ($use -lt 0 -or $use -gt 100) {
                            $invalid[$role] = $true
                            continue
                        }
                        $peak = [Math]::Max($use, $peak)
                        if ($role -eq 'worker') { $workerPeak = [Math]::Max($use, $workerPeak) }
                        if ($role -eq 'webView') { $webViewPeak = [Math]::Max($use, $webViewPeak) }
                    }
                }
            } catch {
                Write-Warning "GPU counters unavailable. Leaving GPU fields blank. $_"
                $gpu = $false
            }
        }
        if (!$gpu) { $dedicated = $shared = $peak = $workerPeak = $webViewPeak = $null }
        if ($invalid.Count) { $peak = $null }
        if ($invalid.worker) { $workerPeak = $null }
        if ($invalid.webView) { $webViewPeak = $null }
        $writer.WriteLine((@($time, $bytes.app, $bytes.worker, $bytes.webView, $privateBytes, $instances.worker,
                        $instances.webView, $dedicated, $shared, $peak, $workerPeak, $webViewPeak, $webViewCpuTicks) -join ','))
        $writer.Flush()
        Start-Sleep -Milliseconds ([Math]::Max(1, 1000 - [int]$clock.ElapsedMilliseconds))
    }
} finally {
    $writer.Dispose()
}
