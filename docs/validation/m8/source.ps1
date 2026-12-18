param($file)
Add-Type -AssemblyName System.Windows.Forms
$form=New-Object System.Windows.Forms.Form
$form.Text="M8 OLE source"
$form.StartPosition="Manual"
$form.Location=New-Object System.Drawing.Point(70,250)
$form.Size=New-Object System.Drawing.Size(240,180)
$form.Add_MouseDown({
    $obj=New-Object System.Windows.Forms.DataObject
    $obj.SetData([System.Windows.Forms.DataFormats]::FileDrop,[string[]]@($file))
    $result=$form.DoDragDrop($obj,[System.Windows.Forms.DragDropEffects]::Copy)
    [Console]::WriteLine($result)
    $form.Close()
})
$form.Add_Shown({$form.Activate()})
[void]$form.ShowDialog()
