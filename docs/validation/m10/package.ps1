#requires -Version 5.1
# Runs from an extracted CI artifact using only Windows PowerShell and the OS.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Dist,
    [switch]$Install,
    [switch]$Gui
)
$ErrorActionPreference = "Stop"
if (![Environment]::Is64BitProcess) { throw "Use x64 PowerShell." }
$Dist = (Resolve-Path -LiteralPath $Dist).Path
$parent = Split-Path $Dist
$zips = @(Get-ChildItem -LiteralPath $Dist -Filter '*-portable.zip')
$installers = @(Get-ChildItem -LiteralPath $Dist -Filter '*.msi')
if ($zips.Count -ne 1 -or $installers.Count -ne 1) { throw "Expected one ZIP and one MSI" }
$msi = $installers[0]
$previous = Join-Path $parent 'previous-test-only.msi'
$hashes = Get-Content -LiteralPath "$Dist\SHA256SUMS.txt"
foreach ($file in @($msi, $zips[0])) {
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    if ("$hash  $($file.Name)" -notin $hashes) { throw "Bad SHA-256 for $($file.Name)" }
}
"PASS ZIP and MSI checksums"
$expected = @('AnovaFiles.exe','LICENSE','README.txt','COPYRIGHT-library.html','THIRD-PARTY-NOTICES.txt','unrar-rs.txt')
$scratch = Join-Path ([IO.Path]::GetTempPath()) "Anova package $([guid]::NewGuid())"
$profileDir = Join-Path $scratch "isolated"
$portable = Join-Path $scratch "portable"

function Test-AppImage([string]$Directory, [string]$Data) {
    $files = Get-ChildItem -LiteralPath $Directory -Force | ForEach-Object Name
    if (Compare-Object $files $expected) { throw "Unexpected payload at $Directory" }
    $exe = Join-Path $Directory 'AnovaFiles.exe'
    $version = (Get-Item -LiteralPath $exe).VersionInfo
    if ($version.ProductName -ne 'AnovaFiles' -or $version.FileVersion -ne $version.ProductVersion -or
        $version.ProductVersion -notmatch '^\d+\.\d+\.\d+\.0$') { throw "Invalid application version metadata" }
    $pi = New-Object Diagnostics.ProcessStartInfo
    $pi.UseShellExecute = $false
    $pi.CreateNoWindow = $true
    $pi.WindowStyle = "Hidden"
    $pi.RedirectStandardOutput = $true
    $pi.RedirectStandardError = $true
    $pi.StandardOutputEncoding = [Text.Encoding]::UTF8
    $pi.WorkingDirectory = $scratch
    $pi.FileName = $exe
    $pi.EnvironmentVariables['PATH'] = "$env:WINDIR\System32;$env:WINDIR"
    $pi.EnvironmentVariables['ANOVA_DATA_DIR'] = $profileDir
    $pi.EnvironmentVariables.Remove('ANOVA_RAR_EXE')
    $pi.EnvironmentVariables.Remove('ANOVA_EVERYTHING')
    $pi.Arguments = '--check-runtime sample.7z sample.rar'
    $app = [Diagnostics.Process]::Start($pi)
    try {
        if (!$app.WaitForExit(30000)) { $app.Kill(); throw 'Runtime check timeout' }
        $lines = $app.StandardOutput.ReadToEnd().Trim() -split '\r?\n'
        if ($app.ExitCode -ne 0 -or $lines.Count -ne 4 -or
            $lines[0] -notmatch '^SQLite \d+\.\d+\.\d+ FTS5$' -or
            $lines[1] -ne "Index $Data\Index\files.db" -or
            $lines[2] -ne 'SevenZip 60 bytes CRC32 0fde1daa' -or
            $lines[3] -ne 'Rar5 29 bytes CRC32 95a043b4') {
            throw "Runtime check failed ($($app.ExitCode)) $lines $($app.StandardError.ReadToEnd())"
        }
        "PASS $($version.ProductVersion) $($lines[0]), isolated profile, $($lines[2]), $($lines[3])"
    } finally { $app.Dispose() }
    if (!$Gui) { return }
    # A new zero-byte SQLite file opts this disposable profile into startup
    # schema creation without enrolling any drives or entering the manager.
    $null = New-Item -ItemType Directory -Path "$Data\Index"
    $database = Join-Path $Data "Index\files.db"
    $null = New-Item -ItemType File -Path $database
    $pi.Arguments = ''
    $pi.WindowStyle = 'Normal'
    $pi.RedirectStandardOutput = $false
    $pi.RedirectStandardError = $false
    $pi.StandardOutputEncoding = $null
    $app = [Diagnostics.Process]::Start($pi)
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(30)
        do {
            if ($app.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw "No native window" }
            Start-Sleep -Milliseconds 200
            $app.Refresh()
        } while ($app.MainWindowHandle -eq 0 -or !$app.Responding -or $app.MainWindowTitle -notlike '*AnovaFiles*')
        Start-Sleep -Seconds 2
        if (!$app.CloseMainWindow() -or !$app.WaitForExit(60000) -or $app.ExitCode -ne 0) {
            throw "Native window failed to shut down"
        }
        $session = Get-Content -LiteralPath "$Data\session.json" -Raw | ConvertFrom-Json
        if (!$session.tabs.Count) { throw "Missing saved tabs" }
        $bytes = [IO.File]::ReadAllBytes($database)
        if ($bytes.Length -lt 4096 -or [Text.Encoding]::ASCII.GetString($bytes,0,15) -ne 'SQLite format 3') {
            throw "Missing SQLite schema in isolated profile"
        }
        "PASS native window startup, responsiveness, shutdown, session and SQLite profile"
    } finally {
        if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
        $app.Dispose()
    }
}

function Invoke-WindowsInstaller([string]$Package, [string]$Action, [string]$Phase) {
    $log = Join-Path $scratch "$Phase.log"
    $argsList = "$Action `"$Package`" /qn /norestart /L*v `"$log`""
    $proc = Start-Process -FilePath "$env:WINDIR\System32\msiexec.exe" -ArgumentList $argsList -WindowStyle Hidden -Wait -PassThru
    if ($proc.ExitCode -ne 0) { throw "$Phase failed with MSI $($proc.ExitCode). See $log" }
    "PASS $Phase"
}

function Test-Installer {
    $installed = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) "Programs\AnovaFiles"
    $upgradeCode = '{93F907A1-5978-4E2A-B6FE-BA43F815ED42}'
    $registry = "HKCU:\Software\AnovaFiles\Installer"
    $shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'AnovaFiles.lnk'
    $installer = New-Object -ComObject WindowsInstaller.Installer
    if (@($installer.RelatedProducts($upgradeCode)).Count -ne 0 -or (Test-Path -LiteralPath $registry) -or
        (Test-Path -LiteralPath $shortcut) -or (Test-Path -LiteralPath $installed)) {
        throw "Refusing to replace an existing installation, registry value or shortcut."
    }
    if (!(Test-Path -LiteralPath $previous -PathType Leaf)) { throw "Build with -UpgradeFixture" }
    $current = $null
    try {
        Invoke-WindowsInstaller $previous /i "clean-install"
        $current = $previous
        if ((Get-ItemProperty $registry).Version -ne '0.0.1' -or !(Test-Path -LiteralPath $shortcut)) {
            throw "Missing initial installation"
        }
        $sentinel = Join-Path $profileDir 'preserve.txt'
        $token = [guid]::NewGuid().ToString()
        [IO.File]::WriteAllText($sentinel, $token)
        Invoke-WindowsInstaller $msi.FullName /i "major-upgrade"
        $current = $msi.FullName
        $version = (Get-Item -LiteralPath "$installed\AnovaFiles.exe").VersionInfo.ProductVersion
        if ((Get-ItemProperty $registry).Version -ne ($version -replace '\.0$','') -or
            @($installer.RelatedProducts($upgradeCode)).Count -ne 1 -or
            [IO.File]::ReadAllText($sentinel) -ne $token) { throw "Upgrade state mismatch" }
        Test-AppImage $installed $profileDir
        $preserved = @(Get-ChildItem -LiteralPath $profileDir -Recurse -File | Get-FileHash)
    } finally {
        if ($current) { Invoke-WindowsInstaller $current /x "uninstall" }
    }
    if ((Test-Path -LiteralPath $installed) -or
        (Test-Path -LiteralPath $shortcut) -or (Test-Path -LiteralPath $registry) -or
        @($installer.RelatedProducts($upgradeCode)).Count -ne 0) { throw "Unexpected installer residue" }
    foreach ($entry in $preserved) {
        if ((Get-FileHash -LiteralPath $entry.Path).Hash -ne $entry.Hash) { throw "Settings changed" }
    }
    "PASS settings preserved and installer registration removed"
}

# Test-only stored members from libarchive/libarchive/test, decoded from
# test_read_format_7zip_copy.7z.uu and test_read_format_rar5_stored.rar.uu.
# The BSD terms in fixture-license.txt accompany this script. Neither
# samples nor any third-party executable are included in the app payload.
$examples = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'archives.json') -Raw | ConvertFrom-Json
$null = New-Item -ItemType Directory -Path $scratch
try {
    $null = New-Item -ItemType Directory -Path $profileDir
    [IO.File]::WriteAllBytes("$scratch\sample.7z", [Convert]::FromBase64String($examples.'7zip_copy'))
    [IO.File]::WriteAllBytes("$scratch\sample.rar", [Convert]::FromBase64String($examples.rar5_stored))
    Expand-Archive -LiteralPath $zips[0].FullName -DestinationPath $portable
    Test-AppImage $portable "$portable\Data"
    if (Get-ChildItem -LiteralPath $profileDir -Force) { throw "Portable launch modified the regular profile" }
    if ($Install) { Test-Installer }
} catch {
    Write-Warning "Preserving diagnostics in $scratch"
    throw
}
$safe = (Resolve-Path -LiteralPath $scratch).Path
if ($safe -ne $scratch -or (Get-Item -LiteralPath $safe).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw "Unexpected scratch directory"
}
Remove-Item -LiteralPath $safe -Recurse -Force
if (Test-Path -LiteralPath $scratch) { throw "Cleanup failed" }
"PASS private test cleanup"
