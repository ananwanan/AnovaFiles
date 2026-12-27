# Run on an unlocked test desktop with a single 2560 x 1440 or larger display.
param([int[]]$Percent = @(100,125,150,200))
. "$PSScriptRoot/../m9/matrix.ps1" -Scales @() -OutputDirectory target/m10-desktop
$startDpi = Get-TrialDpi
$errorsAtScale = @()
try {
    foreach ($percentValue in $Percent) {
        Set-TrialScale $percentValue
        $dpi = [int]($percentValue * 96 / 100)
        foreach ($theme in 'dark','light') {
            $options = @('--dpi', $dpi)
            if ($theme -eq 'light') { $options += '--light' }
            python -X utf8 -B -u docs/validation/m10/desktop.py @options
            if ($LASTEXITCODE) { $errorsAtScale += "$dpi $theme" }
        }
    }
} finally {
    Set-TrialScale ([int]($startDpi * 100 / 96))
    $restored = Get-TrialDpi
    if ($restored -ne $startDpi) { throw "Expected $startDpi DPI after restore, observed $restored" }
    Write-Output "Restored DPI $restored"
}
if ($errorsAtScale.Count) { throw "Failed desktop trials $errorsAtScale" }
