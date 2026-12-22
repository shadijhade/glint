# Saves a copy of each picture it is given beside it, half as wide and half as high: "photo.jpg" gets a "photo (half).jpg".
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

# Beyond its edges the picture goes on as in a mirror. With nothing there, the copy's edges would be half transparent.
$edges = New-Object Drawing.Imaging.ImageAttributes
$edges.SetWrapMode('TileFlipXY')

$failed = $false
foreach ($path in $args) {
    try {
        $folder = [IO.Path]::GetDirectoryName($path)
        $name = [IO.Path]::GetFileNameWithoutExtension($path)
        $extension = [IO.Path]::GetExtension($path)
        # Never over a file that is there.
        $to = [IO.Path]::Combine($folder, "$name (half)$extension")
        for ($n = 2; [IO.File]::Exists($to); $n++) {
            $to = [IO.Path]::Combine($folder, "$name (half $n)$extension")
        }

        $picture = [Drawing.Image]::FromFile($path)
        try {
            $width = [Math]::Max(1, [int]($picture.Width / 2))
            $height = [Math]::Max(1, [int]($picture.Height / 2))
            $half = New-Object Drawing.Bitmap $width, $height
            try {
                # When and which way up it was taken.
                foreach ($fact in $picture.PropertyItems) { $half.SetPropertyItem($fact) }
                $canvas = [Drawing.Graphics]::FromImage($half)
                $canvas.InterpolationMode = 'HighQualityBicubic'
                $all = New-Object Drawing.Rectangle 0, 0, $width, $height
                $canvas.DrawImage($picture, $all, 0, 0, $picture.Width, $picture.Height, 'Pixel', $edges)
                $canvas.Dispose()
                $half.Save($to, $picture.RawFormat)
            }
            finally { $half.Dispose() }
        }
        finally { $picture.Dispose() }
    }
    catch {
        Write-Host "${path}: $_"
        $failed = $true
    }
}

# The window closes with the script.
if ($failed) { Read-Host 'Press Enter to close' }
