# Run in 64-bit PowerShell from the repository root on a Windows test desktop.
# Only pass CLSIDs of trusted, independently installed classic Shell handlers.
param([Guid[]]$Handler = @(
    "23170F69-40C1-278A-1000-000100020000", # 7-Zip
    "B41DB860-64E4-11D2-9906-E49FADC173CA", # WinRAR
    "18A3E590-F219-4105-9079-93DAFA51B9D6", # HRShell
    "9F012318-CAA5-402C-9BF6-28EB36F61496", # HRShredShell
    "2E7A2C6C-B938-40a4-BA1C-C7EC982DC202", # Autodesk
    "85212CFD-77ED-4ADD-8E24-A0A39E3DBFC3", # sgshellext
    "2A118EB5-5797-4F5E-8B3D-F4ECBA3C98E4", # CoreSync
    "CB3D0F55-BC2C-4C1A-85ED-23ED75B5106B"  # FileSyncEx
))
$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess) { throw 'Run in 64-bit PowerShell.' }
$build = cargo test --locked --release -p anova-fs --lib --no-run --message-format=json
if ($LASTEXITCODE) { throw "Could not compile Shell probes" }
$binary = $build | ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object { $_.target.name -eq 'anova_fs' -and $_.executable } |
    Select-Object -ExpandProperty executable -Last 1
if (-not $binary) { throw 'Missing test binary' }

function Invoke-AnovaMenuInventory {
    $log = New-TemporaryFile
    try {
        $test = Start-Process -FilePath $binary -WindowStyle Hidden -PassThru -RedirectStandardOutput $log.FullName -ArgumentList @(
            'installed_shell_inventory', '--ignored', '--nocapture', '--test-threads=1'
        )
        if (-not $test.WaitForExit(60000)) {
            $test.Kill()
            $test.WaitForExit()
            throw 'Menu inspection exceeded one minute'
        }
        Get-Content -LiteralPath $log.FullName | Where-Object { $_ -match 'CHECK |OWNERDRAW |BLOCKED |TOTAL ' } |
            ForEach-Object { $_ -replace '^test .+ \.\.\. ', '' }
        if ($test.ExitCode) { throw "Menu inspection failed ($($test.ExitCode))" }
    } finally {
        Remove-Item -LiteralPath $log.FullName
    }
}

$original = $env:ANOVA_SHELL_PROBE_CLSID
try {
    $env:ANOVA_SHELL_PROBE_CLSID = $null
    'Aggregate Shell bindings on x64'
    Invoke-AnovaMenuInventory
    foreach ($id in $Handler) {
        $key = "Registry::HKEY_CLASSES_ROOT\CLSID\{$id}\InprocServer32"
        if (-not (Test-Path -LiteralPath $key)) {
            "BLOCKED $id has no x64 in-process registration"
            continue
        }
        $library = Get-Item -LiteralPath ((Get-Item -LiteralPath $key).GetValue('').Trim('"'))
        "x64 $($library.Name) $($library.VersionInfo.FileVersion) {$id}"
        $env:ANOVA_SHELL_PROBE_CLSID = $id.ToString()
        Invoke-AnovaMenuInventory
    }
} finally {
    $env:ANOVA_SHELL_PROBE_CLSID = $original
}
