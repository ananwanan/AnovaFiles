# Run on an unlocked single-display Windows desktop, 2560 x 1440 or larger.
# Settings is changed temporarily. The original scale is restored in finally.
param(
    [int[]]$Scales = @(100, 125, 150, 200),
    [string[]]$Trials = @("matrix", "keyboard", "navigation"),
    [string]$OutputDirectory = (Join-Path $env:TEMP "anova-m9-matrix")
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
function Get-TrialDpi {
    $value = python -c "import ctypes as c; u=c.windll.user32; u.SetThreadDpiAwarenessContext(c.c_void_p(-4)); print(u.GetDpiForSystem())"
    if ($LASTEXITCODE) { throw "DPI query failed" }
    return [int]$value
}
function Set-TrialScale([int]$percent) {
    $expected = [int]($percent * 96 / 100)
    for ($attempt = 0; $attempt -lt 4; $attempt++) {
        if ((Get-TrialDpi) -eq $expected) { return }
        try {
            Start-Process 'ms-settings:display' -WindowStyle Hidden
            Start-Sleep -Seconds 2
            $root = [System.Windows.Automation.AutomationElement]::RootElement
            $any = [System.Windows.Automation.Condition]::TrueCondition
            $window = $root.FindAll('Children', $any) | Where-Object {
                $_.Current.Name -in 'Settings', ([string][char]0x8bbe + [char]0x7f6e)
            } | Select-Object -First 1
            $box = $window.FindAll('Descendants', $any) | Where-Object {
                $_.Current.AutomationId -eq 'SystemSettings_Display_Scaling_ItemSizeOverride_ComboBox'
            } | Select-Object -First 1
            $expand = $box.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
            if ($expand.Current.ExpandCollapseState -ne 'Expanded') { $expand.Expand() }
            Start-Sleep -Seconds 1
            $item = $box.FindAll('Descendants', $any) | Where-Object {
                $_.Current.Name -like "$percent%*"
            } | Select-Object -First 1
            if (!$item) { throw "Scale not available" }
            $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
            Start-Sleep -Seconds 3
            if ($expand.Current.ExpandCollapseState -eq 'Expanded') { $expand.Collapse() }
        } catch {
            Write-Warning $_
            Start-Sleep -Seconds 1
        }
    }
    if ((Get-TrialDpi) -ne $expected) { throw "Could not set $percent%" }
}
$original = Get-TrialDpi
$failures = @()
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
$env:M9_OUT = (Resolve-Path $OutputDirectory).Path
try {
    foreach ($scale in $Scales) {
        Set-TrialScale $scale
        $env:M9_DPI = [int]($scale*96/100)
        foreach ($env:M9_LIGHT in "0","1") {
            foreach ($env:M9_EXTRA in $Trials) {
                $trial = "$scale-$env:M9_LIGHT-$env:M9_EXTRA"
                python -X utf8 docs/validation/m9/desktop.py 2>&1 |
                    Where-Object { $_ -notmatch 'libpng' } |
                    Tee-Object -FilePath (Join-Path $env:M9_OUT "$trial.log")
                if ($LASTEXITCODE) { $failures += $trial }
            }
        }
    }
} finally {
    Set-TrialScale ([int]($original*100/96))
    Write-Output "Restored DPI $(Get-TrialDpi)"
}
if ($failures.Count) { throw "Failed trials $failures" }
