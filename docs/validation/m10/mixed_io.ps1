#requires -Version 7.2
# Run in Developer PowerShell from the workspace root. No UI input.
[CmdletBinding()]
param(
    [ValidateRange(1, 28800)][int]$Seconds = 300,
    [ValidateRange(1, 2147483647)][int]$Seed = 2701226
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Requires Windows x64 and a local NTFS temporary directory.' }
$records = cargo test --locked --release -p anova-fs --test index_workflows --no-run --message-format=json-render-diagnostics
if ($LASTEXITCODE) { throw 'Release build failed.' }
$exe = @($records | ForEach-Object {
    $row = $_ | ConvertFrom-Json
    if ($row.target.name -eq 'index_workflows' -and $row.executable) { $row.executable }
})
if ($exe.Count -ne 1) { throw 'Expected one release integration test binary.' }
$base = [IO.Path]::GetTempPath()
if ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($base)).DriveFormat -ne 'NTFS') {
    throw 'Use a local NTFS TEMP directory.'
}
$dir = (New-Item -ItemType Directory -Path (Join-Path $base "anova-mixed-$([guid]::NewGuid())")).FullName
$rar = Join-Path $dir 'sample.rar'
$binary = Join-Path $dir 'trials.exe'
$fixture = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'archives.json') -Raw | ConvertFrom-Json
[IO.File]::WriteAllBytes($rar, [Convert]::FromBase64String($fixture.rar5_stored))
if ((Get-FileHash -LiteralPath $rar).Hash -ne '35D75E315D164D2E329AFC28F7D844F013271B4FCFFD4DDD78EFCdd114A383A7') {
    throw 'Unexpected libarchive RAR5 sample.'
}
Copy-Item -LiteralPath $exe[0] -Destination $binary
"revision=$(git rev-parse HEAD) seed=$Seed requested_s=$Seconds binary_sha256=$((Get-FileHash -LiteralPath $binary).Hash)"
$info = [Diagnostics.ProcessStartInfo]::new($binary)
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.WindowStyle = 'Hidden'
$info.RedirectStandardOutput = $true
$info.RedirectStandardError = $true
$info.Arguments = '--ignored --exact mixed::mixed_io --nocapture'
$info.EnvironmentVariables['ANOVA_MIXED_ROOT'] = $dir
$info.EnvironmentVariables['ANOVA_MIXED_SECONDS'] = "$Seconds"
$info.EnvironmentVariables['ANOVA_MIXED_SEED'] = "$Seed"
$info.EnvironmentVariables.Remove('ANOVA_EVERYTHING')
$trial = [Diagnostics.Process]::Start($info)
$clock = [Diagnostics.Stopwatch]::StartNew()
$maxHandles = $maxThreads = $maxPrivate = $maxWorking = 0
$count = 0
try {
    $report = $trial.StandardOutput.ReadToEndAsync()
    $errors = $trial.StandardError.ReadToEndAsync()
    while (!$trial.WaitForExit(1000)) {
        if ($clock.Elapsed.TotalSeconds -gt $Seconds + 90) { throw 'Mixed I/O watchdog timeout' }
        $trial.Refresh()
        if ($trial.HasExited) { break }
        $maxHandles = [Math]::Max($maxHandles, $trial.HandleCount)
        $maxThreads = [Math]::Max($maxThreads, $trial.Threads.Count)
        $maxPrivate = [Math]::Max([long]$maxPrivate, $trial.PrivateMemorySize64)
        $maxWorking = [Math]::Max([long]$maxWorking, $trial.WorkingSet64)
        $count++
        if ($count -eq 1 -or $count % 60 -eq 0) {
            "sample=$count private=$($trial.PrivateMemorySize64) working=$($trial.WorkingSet64) handles=$($trial.HandleCount) threads=$($trial.Threads.Count)"
        }
        if ($maxPrivate -gt 512MB -or $maxHandles -gt 1024 -or $maxThreads -gt 64) {
            throw 'Resource ceiling exceeded by the headless workload'
        }
    }
    $text = $report.GetAwaiter().GetResult()
    $text.Trim()
    $stderr = $errors.GetAwaiter().GetResult()
    if ($trial.ExitCode -ne 0 -or $text -notmatch 'PASS [1-9]\d* mixed cycles' -or
        $text -notmatch '1 passed; 0 failed' -or $stderr -match 'panicked') {
        throw "Mixed I/O failed ($($trial.ExitCode)). $stderr"
    }
    "samples=$count peak_private=$maxPrivate peak_working=$maxWorking peak_handles=$maxHandles peak_threads=$maxThreads"
} finally {
    if (!$trial.HasExited) { $trial.Kill(); $trial.WaitForExit() }
    $trial.Dispose()
}
if ((Get-Item -LiteralPath $dir).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'Unexpected scratch directory reparse point'
}
Remove-Item -LiteralPath $binary, $rar
if (Get-ChildItem -LiteralPath $dir -Force) { throw "Unexpected leftover in $dir" }
Remove-Item -LiteralPath $dir
if (Test-Path -LiteralPath $dir) { throw 'Scratch folder still exists' }
'PASS private fixture cleanup'

