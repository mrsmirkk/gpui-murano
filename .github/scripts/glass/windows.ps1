# Shows the glass example in a real window on Windows, saves screenshots of it, and checks that
# a blurred window blurs what is behind it.
param([string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Native {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(IntPtr windowClass, string title);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
}
"@
[void][Native]::SetProcessDPIAware()
# Stripes behind the example, whose edges only blur can soften.
$stripes = New-Object Drawing.Bitmap 80, 80
$brush = [Drawing.Graphics]::FromImage($stripes)
$brush.Clear([Drawing.Color]::White)
$brush.FillRectangle([Drawing.Brushes]::Orange, 0, 0, 40, 80)
$behind = New-Object Windows.Forms.Form -Property @{
    FormBorderStyle = 'None'; StartPosition = 'Manual'; ShowInTaskbar = $false; TopMost = $true
    Bounds = [Drawing.Rectangle]::new(0, 0, 1000, 740); BackgroundImage = $stripes
}
$behind.Show()
[Windows.Forms.Application]::DoEvents()
$app = Start-Process -FilePath 'target/debug/examples/glass.exe' -PassThru -RedirectStandardError "$Out/example.log"
try {
    # The process also has a console, which `MainWindowHandle` may name.
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 120 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 250
        $window = [Native]::FindWindow([IntPtr]::Zero, 'Glass')
    }
    if ($window -eq [IntPtr]::Zero) { throw 'The example opened no window.' }
    [void][Native]::SetWindowPos($window, [IntPtr](-1), 20, 20, 0, 0, 0x11)
    Start-Sleep -Seconds 4
    function Save-Window([string]$name) {
        [Windows.Forms.Application]::DoEvents()
        $rect = New-Object Native+Rect; [void][Native]::GetClientRect($window, [ref]$rect)
        $origin = New-Object Native+Point; [void][Native]::ClientToScreen($window, [ref]$origin)
        $bitmap = New-Object Drawing.Bitmap $rect.Right, $rect.Bottom
        [Drawing.Graphics]::FromImage($bitmap).CopyFromScreen($origin.X, $origin.Y, 0, 0, $bitmap.Size)
        $bitmap.Save("$((Resolve-Path $Out).Path)\$name.png")
        # Above the title, nothing covers the background.
        $edge = 0; $orange = 0
        for ($x = 20; $x -lt $bitmap.Width - 20; $x++) {
            $pixel = $bitmap.GetPixel($x, 8)
            $edge = [Math]::Max($edge, [Math]::Abs($pixel.B - $bitmap.GetPixel($x + 4, 8).B))
            $orange += ($pixel.R - $pixel.B) / ($bitmap.Width - 40)
        }
        Write-Host "${name}: sharpest edge $edge, orange $([int]$orange)"
        @{ Edge = $edge; Orange = $orange }
    }
    function Send-Click([int]$x, [int]$y) {
        $position = [IntPtr](($y -shl 16) -bor $x)
        [void][Native]::PostMessage($window, 0x200, [IntPtr]0, $position)
        [void][Native]::PostMessage($window, 0x201, [IntPtr]1, $position)
        [void][Native]::PostMessage($window, 0x202, [IntPtr]0, $position)
        Start-Sleep -Seconds 2
    }
    [void](Save-Window 'opaque')
    $rect = New-Object Native+Rect; [void][Native]::GetClientRect($window, [ref]$rect)
    $middle = [int]($rect.Right / 2); $row = $rect.Bottom - 38
    Send-Click $middle $row; $transparent = Save-Window 'transparent'
    Send-Click ($middle + 150) $row; $blurred = Save-Window 'blurred'
    if ($transparent.Edge -lt 50) { throw 'The transparent window does not show what is behind it.' }
    if ($blurred.Edge -gt $transparent.Edge / 4) { throw 'The blurred window shows what is behind it sharply.' }
    if ($blurred.Orange -lt 10) { throw 'The blurred window hides what is behind it.' }
    if ($app.HasExited) { throw "The example exited with $($app.ExitCode)." }
} finally {
    if (-not $app.HasExited) { Stop-Process -Id $app.Id }
    $behind.Close()
}
