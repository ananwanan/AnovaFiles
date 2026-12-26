# From the repository root in x64 VS Developer PowerShell. No installation,
# registration or writes to Explorer configuration. Never run as administrator.
param([int[]]$Percent = @(100,125,150,200), [ValidateRange(16,256)][int]$Cycles = 16)
$ErrorActionPreference = 'Stop'
$commit = '2f1f5136a442fb9dc021f1e3d6101e197c13f491'
$pins = @{
    'shellext.cpp' = '4EFDA3A0147218A15C1C2E7ECBD321C247D2D7D560CFAF80F8F45357902D5EA0'
    'shellext.def' = '00ED2B8A498431A0E4BD5CCEC2A91E9BC455EE80BA1F61F1E1E6DA742B7583E6'
    'shellext.h' = 'F601F26E7F687BC3E533B1076A7E8AEFE537E5D2F0E6A8455476CC9DB3037932'
}
$dir = (New-Item -ItemType Directory -Path "target/menu-$([guid]::NewGuid())").FullName
New-Item -ItemType Directory -Path "$dir/shellext" | Out-Null
Write-Output "ContextMenuMaster v0.7 $commit x64"
foreach ($name in $pins.Keys) {
    $encoded = gh api "repos/Henglie/ContextMenuMaster/contents/src/shellext/${name}?ref=$commit" --jq .content
    if ($LASTEXITCODE) { throw "Cannot read $name" }
    $file = Join-Path $dir "shellext/$name"
    [IO.File]::WriteAllBytes($file, [Convert]::FromBase64String(($encoded -join '')))
    if ((Get-FileHash -LiteralPath $file).Hash -ne $pins[$name]) { throw "Unexpected $name" }
    Write-Output "Verified $name $($pins[$name])"
}
Push-Location $dir
try {
    cl.exe /nologo /O2 /LD /EHsc /std:c++17 /utf-8 /DUNICODE /D_UNICODE /I. shellext/shellext.cpp /link /def:shellext/shellext.def /out:CmmShellExt.dll shell32.lib uuid.lib msimg32.lib
    if ($LASTEXITCODE) { throw 'Failed to compile the unmodified provider' }
    Write-Output "Built DLL SHA256 $((Get-FileHash CmmShellExt.dll).Hash)"
} finally { Pop-Location }
$build = cargo test --locked --release -p anova-fs --lib --no-run --message-format=json
if ($LASTEXITCODE) {
    $build | ForEach-Object { ($_ | ConvertFrom-Json).message.rendered }
    throw 'Failed to build menu tests'
}
$exe = $build | ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object { $_.target.name -eq 'anova_fs' -and $_.executable } |
    Select-Object -ExpandProperty executable -Last 1
$probe = Join-Path $dir 'probe.exe'
Copy-Item -LiteralPath $exe -Destination $probe
mt.exe -nologo -manifest "$PSScriptRoot/provider.manifest" "-outputresource:$probe;#1"
if ($LASTEXITCODE) { throw 'Test activation manifest failed' }
. "$PSScriptRoot/../m9/matrix.ps1" -Scales @() -OutputDirectory target/phase-a-dpi
$startDpi = Get-TrialDpi
try {
    foreach ($value in $Percent) {
        Set-TrialScale $value
        python -X utf8 -B -u "$PSScriptRoot/provider.py" $probe (Get-TrialDpi) $Cycles
        if ($LASTEXITCODE) { throw "Provider failed at $value%" }
    }
} finally {
    Set-TrialScale ([int]($startDpi * 100 / 96))
    Write-Output "Restored DPI $(Get-TrialDpi)"
}
