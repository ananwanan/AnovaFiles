#requires -Version 7.4
[CmdletBinding()]
param(
    [string]$Wix = "wix",
    [string]$CertificateThumbprint,
    [uri]$TimestampServer,
    [switch]$UpgradeFixture
)
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path $PSScriptRoot
$target = "x86_64-pc-windows-msvc"
$kits = (Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots').KitsRoot10
$sdk = Get-ChildItem "$kits\bin\*\x64\fxc.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending |
    Select-Object -First 1 -ExpandProperty DirectoryName
$vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
$dumpbin = & $vswhere -latest -products '*' -find 'VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe' |
    Sort-Object -Descending | Select-Object -First 1
if (!$sdk -or !$dumpbin) { throw "Install the Windows SDK and MSVC x64 tools." }
if ((& $Wix --version) -notmatch '^4\.0\.4(\+|$)') { throw "Use WiX Toolset 4.0.4." }
if ($CertificateThumbprint -and ($CertificateThumbprint -notmatch '^[a-fA-F0-9]{40}$' -or
    $TimestampServer.Scheme -ne 'https')) { throw "Specify a certificate thumbprint and HTTPS timestamp URL." }

function Invoke-ArtifactSigning([string]$File) {
    if ($CertificateThumbprint) {
        & "$sdk\signtool.exe" sign /sha1 $CertificateThumbprint /fd SHA256 /tr $TimestampServer.AbsoluteUri /td SHA256 $File
        & "$sdk\signtool.exe" verify /pa $File
    }
}

function Test-ImageImports([string]$File) {
    $windows = @(
        'kernel32','bcryptprimitives','advapi32','mfplat','ole32','user32','mfreadwrite',
        'ntdll','shell32','gdi32','comctl32','dwmapi','imm32','dcomp','dwrite','dxgi',
        'd3d11','icuuc','oleaut32','combase','uiautomationcore'
    )
    $imports = & $dumpbin /nologo /dependents $File |
        Where-Object { $_ -match '^\s*(\S+)\.dll\s*$' } |
        ForEach-Object { $_.Trim().ToLowerInvariant() }
    if (!$imports -or $imports -notcontains 'kernel32.dll') { throw "Cannot inspect PE imports" }
    foreach ($dll in $imports) {
        if ($dll -notlike 'api-ms-win-*' -and
            [IO.Path]::GetFileNameWithoutExtension($dll) -notin $windows) {
            throw "Unexpected dependency $dll. Review redistribution before packaging."
        }
    }
    "PE imports $($imports -join ', ')"
}

function New-AppImage([string]$Payload, [switch]$Portable) {
    $features = if ($Portable) { @('--features','portable') } else { @() }
    cargo build --release --locked --target $target -p anova-app @features
    $file = Join-Path $Payload "AnovaFiles.exe"
    Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\$target\release\anova-app.exe" -Destination $file
    if ((Get-Item $file).VersionInfo.ProductVersion -ne "$version.0") { throw "Incorrect version resource" }
    # Retain GPUI's Common Controls v6 dependency and per-monitor awareness.
    & "$sdk\mt.exe" -nologo "-inputresource:$file;#1" "-out:$stage\gpui.xml"
    & "$sdk\mt.exe" -nologo -manifest "$stage\gpui.xml" packaging/windows.manifest "-outputresource:$file;#1"
    & "$sdk\mt.exe" -nologo "-inputresource:$file;#1" "-out:$stage\final.xml"
    $manifest = Get-Content "$stage\final.xml" -Raw
    foreach ($required in 'PerMonitorV2','Common-Controls','asInvoker','longPathAware') {
        if (!$manifest.Contains($required)) { throw "Missing manifest entry $required" }
    }
    Test-ImageImports $file
    Invoke-ArtifactSigning $file
}

function New-Installer([string]$VersionNumber, [string]$File) {
    & $Wix build -arch x64 -d "Version=$VersionNumber" -d "Payload=$installed" -out $File -pdbtype none packaging/AnovaFiles.wxs
}

function New-PortableArchive([string]$Folder, [string]$File) {
    $zip = [IO.Compression.ZipFile]::Open($File, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($item in Get-ChildItem $Folder -File | Sort-Object Name) {
            $entry = $zip.CreateEntry($item.Name)
            $entry.LastWriteTime = [DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
            $source = $item.OpenRead()
            try {
                $destination = $entry.Open()
                try { $source.CopyTo($destination) } finally { $destination.Dispose() }
            } finally { $source.Dispose() }
        }
    } finally {
        $zip.Dispose()
    }
}

Push-Location $root
$old = $env:GPUI_FXC_PATH, $env:CARGO_TARGET_DIR, $env:RUSTFLAGS, $env:CARGO_ENCODED_RUSTFLAGS
try {
    $env:GPUI_FXC_PATH = "$sdk\fxc.exe"
    $env:CARGO_TARGET_DIR = Join-Path $root "target\package-build"
    $env:RUSTFLAGS = '-C target-feature=+crt-static -C link-arg=/Brepro'
    $env:CARGO_ENCODED_RUSTFLAGS = $null
    $metadata = cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -EQ anova-app).version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Need a numeric MSI version." }
    $stem = "AnovaFiles-$version-windows-x64"
    $stage = Join-Path $root "target\packaging\$([guid]::NewGuid())"
    $installed = Join-Path $stage "installed"
    $portable = Join-Path $stage "portable"
    $out = Join-Path $stage "dist"
    $null = New-Item -ItemType Directory -Path $installed,$portable,$out
    $sysroot = rustc --print sysroot
    Copy-Item LICENSE,docs/licenses/unrar-rs.txt,packaging/README.txt,"$sysroot\share\doc\rust\COPYRIGHT-library.html" $installed
    python -X utf8 packaging/notices.py "$installed\THIRD-PARTY-NOTICES.txt"
    Copy-Item "$installed\*" $portable
    New-AppImage $installed
    New-AppImage $portable -Portable
    $msi = Join-Path $out "$stem.msi"
    $zip = Join-Path $out "$stem-portable.zip"
    New-Installer $version $msi
    Invoke-ArtifactSigning $msi
    New-PortableArchive $portable $zip
    if ($UpgradeFixture) {
        # Installer-only downgrade of ProductVersion for isolated major upgrade validation.
        New-Installer '0.0.1' "$stage\previous-test-only.msi"
    }
    Get-FileHash -Algorithm SHA256 -LiteralPath $msi,$zip |
        ForEach-Object { "$($_.Hash.ToLowerInvariant())  $(Split-Path -Leaf $_.Path)" } |
        Set-Content -Encoding ascii "$out\SHA256SUMS.txt"
    Get-Content "$out\SHA256SUMS.txt"
    "Artifacts $out"
} finally {
    $env:GPUI_FXC_PATH, $env:CARGO_TARGET_DIR, $env:RUSTFLAGS, $env:CARGO_ENCODED_RUSTFLAGS = $old
    Pop-Location
}
