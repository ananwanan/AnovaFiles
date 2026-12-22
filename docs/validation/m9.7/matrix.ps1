# Run only on a disposable single-monitor Windows desktop at 2560x1440 or larger.
# Use the M9 Settings automation and always request the initial scale on exit.
param([int[]]$Percent = @(100, 125, 150, 200))
. "$PSScriptRoot/../m9/matrix.ps1" -Scales @() -OutputDirectory target/phase-a-dpi
$startDpi = Get-TrialDpi
$errorsAtScale = @()
try {
    foreach ($percentValue in $Percent) {
        Set-TrialScale $percentValue
        $env:M7_DPI = [int]($percentValue * 96 / 100)
        python -X utf8 -u docs/validation/m9.7/desktop.py
        if ($LASTEXITCODE) { $errorsAtScale += "Shell $percentValue" }
        foreach ($env:ANOVA_LIGHT in '0','1') {
            python -X utf8 -u docs/validation/m9.6/desktop.py
            if ($LASTEXITCODE) { $errorsAtScale += "Index $percentValue $env:ANOVA_LIGHT" }
            else {
                $dst = "target/phase-a-dpi/$percentValue-$env:ANOVA_LIGHT"
                New-Item -ItemType Directory -Force -Path $dst | Out-Null
                Copy-Item -Path "target/index-desktop/$env:M7_DPI-*.png" -Destination $dst
            }
        }
    }
} finally {
    Set-TrialScale ([int]($startDpi * 100 / 96))
    Write-Output "Restored DPI $(Get-TrialDpi)"
}
if ($errorsAtScale.Count) { throw "Failed trials $errorsAtScale" }
