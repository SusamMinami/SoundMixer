# Generates branded NSIS installer images (24-bit BMP) for 调音专家.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\make-installer-assets.ps1
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$iconPath = Join-Path $root 'src-tauri\icons\icon.png'
$outDir = Join-Path $root 'src-tauri\installer'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$bg = [System.Drawing.ColorTranslator]::FromHtml('#F2F2F0')
$ink = [System.Drawing.ColorTranslator]::FromHtml('#191919')
$muted = [System.Drawing.ColorTranslator]::FromHtml('#5C5C5C')
$accent = [System.Drawing.ColorTranslator]::FromHtml('#FFD84D')

function New-TextFont([float]$size, [bool]$bold) {
  $style = if ($bold) { [System.Drawing.FontStyle]::Bold } else { [System.Drawing.FontStyle]::Regular }
  return New-Object System.Drawing.Font('Microsoft YaHei', $size, $style, [System.Drawing.GraphicsUnit]::Pixel)
}

function New-Canvas([int]$w, [int]$h) {
  $bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
  $g.Clear($bg)
  return @{ Bitmap = $bmp; Graphics = $g }
}

function Draw-Icon($g, [string]$path, [int]$x, [int]$y, [int]$size) {
  $img = [System.Drawing.Image]::FromFile($path)
  try { $g.DrawImage($img, $x, $y, $size, $size) } finally { $img.Dispose() }
}

# Sidebar image: 164 x 314
$side = New-Canvas 164 314
$g = $side.Graphics
$bmp = $side.Bitmap
Draw-Icon $g $iconPath 20 26 64
$accentBrush = New-Object System.Drawing.SolidBrush($accent)
$inkBrush = New-Object System.Drawing.SolidBrush($ink)
$mutedBrush = New-Object System.Drawing.SolidBrush($muted)
$g.FillRectangle($accentBrush, 20, 160, 46, 4)
$fTitle = New-TextFont 26 $true
$fLatin = New-TextFont 9 $false
$fTag = New-TextFont 11 $false
$fFoot = New-TextFont 8 $false
$g.DrawString('调音专家', $fTitle, $inkBrush, 18, 104)
$g.DrawString('TUNING EXPERT', $fLatin, $mutedBrush, 20, 138)
$g.DrawString('空间布局 · 房间校正', $fTag, $inkBrush, 20, 182)
$g.DrawString('上混 · 高频修复', $fTag, $inkBrush, 20, 202)
$g.DrawString('SusamMinami', $fFoot, $mutedBrush, 20, 284)
$g.Dispose()
$bmp.Save((Join-Path $outDir 'sidebar.bmp'), [System.Drawing.Imaging.ImageFormat]::Bmp)
$bmp.Dispose()

# Header image: 150 x 57
$head = New-Canvas 150 57
$g = $head.Graphics
$bmp = $head.Bitmap
Draw-Icon $g $iconPath 8 7 42
$g.FillRectangle($accentBrush, 0, 52, 150, 3)
$fHead = New-TextFont 16 $true
$fHeadTag = New-TextFont 8 $false
$g.DrawString('调音专家', $fHead, $inkBrush, 58, 8)
$g.DrawString('空间校正 · 上混 · 高频修复', $fHeadTag, $mutedBrush, 59, 31)
$g.Dispose()
$bmp.Save((Join-Path $outDir 'header.bmp'), [System.Drawing.Imaging.ImageFormat]::Bmp)
$bmp.Dispose()

$accentBrush.Dispose(); $inkBrush.Dispose(); $mutedBrush.Dispose()
$fTitle.Dispose(); $fLatin.Dispose(); $fTag.Dispose(); $fFoot.Dispose(); $fHead.Dispose(); $fHeadTag.Dispose()

foreach ($name in 'sidebar.bmp', 'header.bmp') {
  $path = Join-Path $outDir $name
  $bytes = [System.IO.File]::ReadAllBytes($path)
  $bpp = [BitConverter]::ToInt32($bytes, 28)
  $w = [BitConverter]::ToInt32($bytes, 18)
  $h = [BitConverter]::ToInt32($bytes, 22)
  Write-Output "$name ${w}x${h} ${bpp}bpp $($bytes.Length) bytes"
}
