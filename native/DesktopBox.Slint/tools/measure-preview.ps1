param([Parameter(Mandatory=$true)][string]$PreviewExe, [string]$OutputDirectory = 'runtime-menu')
$ErrorActionPreference = 'Stop'
$taskExe = (Resolve-Path -LiteralPath $PreviewExe).Path
$taskWork = Split-Path -Parent $PSScriptRoot
$taskOutput = Join-Path $taskWork $OutputDirectory
New-Item -ItemType Directory -Path $taskOutput -Force | Out-Null
$taskResults = @()
foreach ($taskMode in @('solid','acrylic')) {
    $taskArgs = if ($taskMode -eq 'solid') { @('--close-after-ms','20000') } else { @('--menu-test','--test-hold-ms','22000') }
    $taskStdout = Join-Path $taskOutput "sample-$taskMode.out"
    $taskStderr = Join-Path $taskOutput "sample-$taskMode.err"
    $taskProcess = Start-Process -FilePath $taskExe -ArgumentList $taskArgs -WorkingDirectory $taskWork -WindowStyle Hidden -PassThru -RedirectStandardOutput $taskStdout -RedirectStandardError $taskStderr
    # Own-process sample only. Acrylic waits for the explicit callback suite and
    # returns both boxes to their original expanded dimensions before the hold.
    Start-Sleep -Seconds $(if ($taskMode -eq 'solid') { 3 } else { 8 })
    $taskProcess.Refresh()
    if ($taskProcess.HasExited) { throw "Own preview exited before sample: $taskMode" }
    $taskStartCpu = $taskProcess.TotalProcessorTime.TotalSeconds
    $taskStartHandles = $taskProcess.HandleCount
    $taskStopwatch = [Diagnostics.Stopwatch]::StartNew()
    for ($taskSample = 0; $taskSample -lt 6; $taskSample++) {
        Start-Sleep -Seconds 2
        $taskProcess.Refresh()
        if ($taskProcess.HasExited) { throw "Own preview exited during sample: $taskMode" }
    }
    $taskStopwatch.Stop()
    $taskResults += [pscustomobject]@{
        mode = $taskMode
        seconds = [Math]::Round($taskStopwatch.Elapsed.TotalSeconds, 3)
        working_mib = [Math]::Round($taskProcess.WorkingSet64 / 1MB, 2)
        private_mib = [Math]::Round($taskProcess.PrivateMemorySize64 / 1MB, 2)
        cpu_seconds = $taskProcess.TotalProcessorTime.TotalSeconds - $taskStartCpu
        handles_start = $taskStartHandles
        handles_end = $taskProcess.HandleCount
    }
    $taskResults[-1] | ConvertTo-Json -Compress
    if (-not $taskProcess.WaitForExit(15000)) {
        $taskProcess.Kill()
        throw "Own timed test did not exit; only this spawned test process was stopped."
    }
    if ($taskProcess.ExitCode -ne 0) { throw "Own preview check failed: $taskMode, $(Get-Content -Raw -LiteralPath $taskStderr)" }
}
