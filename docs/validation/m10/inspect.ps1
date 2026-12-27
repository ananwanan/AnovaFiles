# Read the child window over Windows UI Automation from a separate process.
param([Parameter(Mandatory)][long]$Window)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
$root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$Window)
while (($line = [Console]::ReadLine()) -eq "read") {
    $items = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition)
    $output = @(
        foreach ($item in $items) {
            $info = $item.Current
            if ($info.AutomationId -like 'AnovaRegion*') {
                [ordered]@{
                    id = $info.AutomationId
                    role = $info.ControlType.ProgrammaticName
                    name = $info.Name
                    status = $info.ItemStatus
                    focused = $info.HasKeyboardFocus
                    enabled = $info.IsEnabled
                }
            }
        }
    )
    [Console]::WriteLine((ConvertTo-Json -Compress -InputObject $output))
}
