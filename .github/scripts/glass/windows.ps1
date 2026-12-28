# Shows the glass example in a real window on Windows and saves screenshots of it.
param([string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Drawing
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
        $rect = New-Object Native+Rect; [void][Native]::GetClientRect($window, [ref]$rect)
        $origin = New-Object Native+Point; [void][Native]::ClientToScreen($window, [ref]$origin)
        $bitmap = New-Object Drawing.Bitmap $rect.Right, $rect.Bottom
        [Drawing.Graphics]::FromImage($bitmap).CopyFromScreen($origin.X, $origin.Y, 0, 0, $bitmap.Size)
        $bitmap.Save("$((Resolve-Path $Out).Path)\$name.png")
    }
    function Send-Click([int]$x, [int]$y) {
        $position = [IntPtr](($y -shl 16) -bor $x)
        [void][Native]::PostMessage($window, 0x200, [IntPtr]0, $position)
        [void][Native]::PostMessage($window, 0x201, [IntPtr]1, $position)
        [void][Native]::PostMessage($window, 0x202, [IntPtr]0, $position)
        Start-Sleep -Seconds 2
    }
    Save-Window 'opaque'
    $rect = New-Object Native+Rect; [void][Native]::GetClientRect($window, [ref]$rect)
    $middle = [int]($rect.Right / 2); $row = $rect.Bottom - 38
    Send-Click $middle $row; Save-Window 'transparent'
    Send-Click ($middle + 150) $row; Save-Window 'blurred'
    if ($app.HasExited) { throw "The example exited with $($app.ExitCode)." }
} finally {
    if (-not $app.HasExited) { Stop-Process -Id $app.Id }
}
