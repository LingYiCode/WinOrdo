# Package a square master for GPUI and Windows without modifying the original.
param(
    [Parameter(Mandatory = $true)][string]$Source,
    [Parameter(Mandatory = $true)][string]$Icon,
    [string]$WindowImage
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$inputPath = (Resolve-Path -LiteralPath $Source).Path
$iconPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Icon)
if ($WindowImage) {
    $pngPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($WindowImage)
    if ($inputPath -eq $pngPath -or $iconPath -eq $pngPath) { throw 'Choose distinct files.' }
}
if ($inputPath -eq $iconPath) { throw 'Choose a separate output path.' }

$image = [Drawing.Image]::FromFile($inputPath)
$stream = [IO.MemoryStream]::new()
$writer = [IO.BinaryWriter]::new($stream)
$attributes = [Drawing.Imaging.ImageAttributes]::new()
try {
    if ($image.Width -ne $image.Height -or $image.Width -lt 256) {
        throw 'The source must be square and at least 256 x 256.'
    }
    $attributes.SetWrapMode([Drawing.Drawing2D.WrapMode]::TileFlipXY)
    $sizes = @(16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 192, 256)
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    $offset = 6 + $sizes.Count * 16
    $images = @{}
    foreach ($width in $sizes) {
        $bitmap = [Drawing.Bitmap]::new($width, $width, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [Drawing.Graphics]::FromImage($bitmap)
        $png = [IO.MemoryStream]::new()
        try {
            $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $g.CompositingMode = [Drawing.Drawing2D.CompositingMode]::SourceCopy
            $area = [Drawing.Rectangle]::new(0, 0, $width, $width)
            $g.DrawImage($image, $area, 0, 0, $image.Width, $image.Height, [Drawing.GraphicsUnit]::Pixel, $attributes)
            $bitmap.Save($png, [Drawing.Imaging.ImageFormat]::Png)
            $images[$width] = $png.ToArray()
        } finally {
            $g.Dispose()
            $bitmap.Dispose()
            $png.Dispose()
        }
        # In ICO directory entries a zero width/height denotes 256.
        $writer.Write([byte]($width % 256))
        $writer.Write([byte]($width % 256))
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$images[$width].Length)
        $writer.Write([uint32]$offset)
        $offset += $images[$width].Length
    }
    foreach ($width in $sizes) { $writer.Write([byte[]]$images[$width]) }
    $writer.Flush()
    [IO.File]::WriteAllBytes($iconPath, $stream.ToArray())
    if ($WindowImage) { [IO.File]::WriteAllBytes($pngPath, $images[192]) }
} finally {
    $attributes.Dispose()
    $writer.Dispose()
    $stream.Dispose()
    $image.Dispose()
}
