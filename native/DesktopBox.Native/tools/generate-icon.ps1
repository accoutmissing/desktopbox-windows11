param(
    [Parameter(Mandatory = $true)]
    [string]$OutputIco,
    [string]$PreviewPng = ""
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

function New-RoundedRectanglePath {
    param(
        [double]$X,
        [double]$Y,
        [double]$Width,
        [double]$Height,
        [double]$Radius
    )

    $path = New-Object Drawing.Drawing2D.GraphicsPath
    $diameter = [Math]::Min([Math]::Max(0.0, $Radius * 2.0), [Math]::Min($Width, $Height))
    if ($diameter -le 0.0) {
        $path.AddRectangle((New-Object Drawing.RectangleF($X, $Y, $Width, $Height)))
        return $path
    }

    $path.AddArc([single]$X, [single]$Y, [single]$diameter, [single]$diameter, 180, 90)
    $path.AddArc([single]($X + $Width - $diameter), [single]$Y, [single]$diameter, [single]$diameter, 270, 90)
    $path.AddArc([single]($X + $Width - $diameter), [single]($Y + $Height - $diameter), [single]$diameter, [single]$diameter, 0, 90)
    $path.AddArc([single]$X, [single]($Y + $Height - $diameter), [single]$diameter, [single]$diameter, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-DesktopBoxIconBitmap {
    param([int]$Size)

    $scale = $Size / 2069.0
    $bitmap = New-Object Drawing.Bitmap($Size, $Size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CompositingQuality = [Drawing.Drawing2D.CompositingQuality]::HighQuality
        $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $graphics.Clear([Drawing.Color]::FromArgb(255, 25, 129, 226))

        $white = New-Object Drawing.SolidBrush([Drawing.Color]::FromArgb(255, 248, 244, 237))
        $stroke = New-Object Drawing.Pen(
            [Drawing.Color]::FromArgb(255, 248, 244, 237),
            [single][Math]::Max(1.0, 20.0 * $scale)
        )
        try {
            foreach ($rect in @(
                @(125, -38, 1084, 1084, 43),
                @(1334, -341, 606, 606, 43),
                @(1334, 979, 606, 606, 43)
            )) {
                $path = New-RoundedRectanglePath `
                    ($rect[0] * $scale) ($rect[1] * $scale) `
                    ($rect[2] * $scale) ($rect[3] * $scale) ($rect[4] * $scale)
                try { $graphics.FillPath($white, $path) } finally { $path.Dispose() }
            }

            foreach ($rect in @(
                @(135, 1128, 1064, 1064, 33),
                @(1344, 329, 586, 586, 33),
                @(1344, 1649, 586, 586, 33)
            )) {
                $path = New-RoundedRectanglePath `
                    ($rect[0] * $scale) ($rect[1] * $scale) `
                    ($rect[2] * $scale) ($rect[3] * $scale) ($rect[4] * $scale)
                try { $graphics.DrawPath($stroke, $path) } finally { $path.Dispose() }
            }
        }
        finally {
            $stroke.Dispose()
            $white.Dispose()
        }
    }
    finally {
        $graphics.Dispose()
    }
    return $bitmap
}

$sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
$images = @()
foreach ($size in $sizes) {
    $bitmap = New-DesktopBoxIconBitmap $size
    try {
        if ($size -eq 256 -and $PreviewPng) {
            $previewDirectory = Split-Path -Parent $PreviewPng
            if ($previewDirectory) {
                New-Item -ItemType Directory -Path $previewDirectory -Force | Out-Null
            }
            $bitmap.Save($PreviewPng, [Drawing.Imaging.ImageFormat]::Png)
        }
        $stream = New-Object IO.MemoryStream
        try {
            $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
            $images += ,$stream.ToArray()
        }
        finally {
            $stream.Dispose()
        }
    }
    finally {
        $bitmap.Dispose()
    }
}

$outputDirectory = Split-Path -Parent $OutputIco
if ($outputDirectory) {
    New-Item -ItemType Directory -Path $outputDirectory -Force | Out-Null
}
$file = [IO.File]::Open($OutputIco, [IO.FileMode]::Create, [IO.FileAccess]::Write)
$writer = New-Object IO.BinaryWriter($file)
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$images.Count)
    $offset = 6 + 16 * $images.Count
    for ($index = 0; $index -lt $images.Count; $index++) {
        $size = $sizes[$index]
        $writer.Write([byte]$(if ($size -eq 256) { 0 } else { $size }))
        $writer.Write([byte]$(if ($size -eq 256) { 0 } else { $size }))
        $writer.Write([byte]0)
        $writer.Write([byte]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$images[$index].Length)
        $writer.Write([uint32]$offset)
        $offset += $images[$index].Length
    }
    foreach ($image in $images) {
        $writer.Write($image)
    }
}
finally {
    $writer.Dispose()
    $file.Dispose()
}
