using namespace System.Drawing
using namespace System.Drawing.Drawing2D
# The tab and aperture use the same geometry at every desktop scale.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
$frames = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
$dst = Join-Path $PSScriptRoot "../assets/AnovaFiles.ico"
$ico = [IO.BinaryWriter]::new([IO.File]::Create($dst))
$cursor = 6 + 16 * $frames.Count
try {
    $ico.Write([uint16]0)
    $ico.Write([uint16]1)
    $ico.Write([uint16]$frames.Count)
    foreach ($size in $frames) {
        $bitmap = [Bitmap]::new($size, $size)
        $g = [Graphics]::FromImage($bitmap)
        $g.SmoothingMode = [SmoothingMode]::AntiAlias
        $g.ScaleTransform($size/64, $size/64)
        $tab = [GraphicsPath]::new()
        $tab.AddArc(2, 8, 12, 12, 180, 90)
        $tab.AddLines([Point[]]@("8,8", "24,8", "30,14", "54,14"))
        $tab.AddArc(48, 14, 12, 12, 270, 90)
        $tab.AddArc(48, 43, 12, 12, 0, 90)
        $tab.AddArc(2, 43, 12, 12, 90, 90)
        $tab.CloseFigure()
        $back = [SolidBrush]::new([Color]::FromArgb(35,62,134))
        $g.FillPath($back, $tab)
        $g.FillRectangle([Brushes]::AliceBlue, 9, 18, 44, 13)
        $face = [GraphicsPath]::new()
        $face.AddArc(5, 22, 10, 10, 180, 90)
        $face.AddArc(52, 22, 10, 10, 270, 90)
        $face.AddArc(48, 45, 12, 12, 0, 90)
        $face.AddArc(5, 45, 12, 12, 90, 90)
        $face.CloseFigure()
        $front = [LinearGradientBrush]::new([Point]::new(30,22), [Point]::new(30,58),
            [Color]::FromArgb(54,192,237), [Color]::FromArgb(36,100,221))
        $g.FillPath($front, $face)
        $g.FillPolygon([Brushes]::White, [Point[]]@("19,49","32,28","37,28","48,49","41,49","34,36","26,49"))
        $stream = [IO.MemoryStream]::new()
        $bitmap.Save($stream, [Imaging.ImageFormat]::Png)
        $ico.Write([byte]($size % 256))
        $ico.Write([byte]($size % 256))
        $ico.Write([uint16]0)
        $ico.Write([uint16]1)
        $ico.Write([uint16]32)
        $ico.Write([int]$stream.Length)
        $ico.Write([int]$cursor)
        $header = $ico.BaseStream.Position
        $ico.BaseStream.Position = $cursor
        $ico.Write($stream.ToArray())
        $cursor += $stream.Length
        $ico.BaseStream.Position = $header
        foreach ($item in @($stream,$face,$front,$back,$tab,$g,$bitmap)) { $item.Dispose() }
    }
} finally {
    $ico.Dispose()
}
