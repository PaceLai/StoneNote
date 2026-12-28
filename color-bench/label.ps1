# Draw headings outside the unscaled GPU readback. Requires Windows and PowerShell 7.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$source = [Drawing.Bitmap]::FromFile((Join-Path $PSScriptRoot 'results/dx12/comparison.png'))
$sheet = [Drawing.Bitmap]::new(1016,820)
$g = [Drawing.Graphics]::FromImage($sheet)
$g.Clear([Drawing.Color]::White)
$g.TextRenderingHint = 'AntiAliasGridFit'
function Write-Label([string]$text,[int]$x,[int]$y,[int]$size,[string]$color,[bool]$bold=$false,[bool]$center=$false) {
    $weight = if ($bold) { 'Bold' } else { 'Regular' }
    $font = [Drawing.Font]::new('Microsoft YaHei UI',$size,$weight,'Pixel')
    $brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($color))
    if ($center) { $x -= $g.MeasureString($text,$font).Width/2 }
    $g.DrawString($text,$font,$brush,[float]$x,[float]$y)
    $brush.Dispose()
    $font.Dispose()
}
$dark='#162E39'
$grey='#516575'
$teal='#006C60'
$rule=[Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml('#DBE3E6'))
Write-Label 'StoneNote    /    01     颜色合成实验' 30 16 14 $teal $true
Write-Label '同一笔保持均匀，不同笔按顺序叠色' 29 44 26 $dark $true
Write-Label 'DX12   ·   RTX 5080' 810 52 15 $grey
$names='蓝压红','红压蓝','一笔自交','两笔相交','原地采样','黄色覆盖黑线'
$notes='后画蓝色','后画红色','30% 不透明度','每笔 30%','上 1 次 ／ 下 32 次','上普通 ／ 下荧光'
for ($i=0; $i -lt 6; $i++) {
    $cx=282+$i*128
    Write-Label $names[$i] $cx 100 15 $dark $true $true
    Write-Label $notes[$i] $cx 126 12 $grey $false $true
}
$g.DrawImageUnscaled($source,218,156)
$titles='逐通道最小值','逐段 Alpha 混合','逐笔覆盖率蒙版'
$lines='交叉处变黑','笔内重叠处变深','保留笔内浓度和叠放顺序'
for ($i=0; $i -lt 3; $i++) {
    $y=156+$i*192
    $g.DrawLine($rule,32,$y,986,$y)
    $color=if ($i -eq 2){$teal}else{$dark}
    Write-Label $titles[$i] 30 ($y+66) 18 $color $true
    Write-Label $lines[$i] 30 ($y+101) 14 $grey
}
$g.DrawLine($rule,32,732,986,732)
Write-Label '最后一列仅第三行启用正片叠底。上两行沿用各自的混合方式，作为对照。' 30 750 14 $grey
Write-Label '每行均为 GPU 离屏回读原图。第五列下方另绘制了亚像素细线和变宽笔迹。' 30 776 14 $grey
$sheet.Save((Join-Path $PSScriptRoot 'results/overview.png'),[Drawing.Imaging.ImageFormat]::Png)
$rule.Dispose()
$g.Dispose()
$sheet.Dispose()
$source.Dispose()
