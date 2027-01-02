# Check 4 of the P5 tests, in the session of tester: a Notepad window at a known
# place, and what pointer Windows shows, whenever that changes.
#   pointer.ps1 <seconds> <file for the lines>
param([int]$Seconds = 40, [string]$Out = 'C:\Users\Public\rfb-measure.txt')
$ErrorActionPreference = 'Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Native {
    [StructLayout(LayoutKind.Sequential)]
    public struct CursorInfo { public int size; public int flags; public IntPtr cursor; public int x; public int y; }
    [DllImport("user32.dll")] public static extern bool GetCursorInfo(ref CursorInfo info);
    [DllImport("user32.dll")] public static extern IntPtr LoadCursor(IntPtr instance, int name);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr window, int x, int y, int w, int h, bool repaint);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[Native]::SetProcessDPIAware() | Out-Null
$text = 'C:\Users\Public\pointer.txt'
1..12 | ForEach-Object { 'The quick brown fox jumps over the lazy dog. ' * 3 } | Set-Content $text
Start-Process notepad.exe $text
$window = $null
for ($i = 0; -not $window -and $i -lt 40; $i++) {
    Start-Sleep -Milliseconds 250
    $window = Get-Process notepad -ErrorAction SilentlyContinue |
        Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
}
if (-not $window) { 'no Notepad window' | Set-Content $Out; exit 1 }
# The script of the client knows this place.
[Native]::MoveWindow($window.MainWindowHandle, 400, 200, 800, 500, $true) | Out-Null
$names = @{ 32512 = 'arrow'; 32513 = 'text beam'; 32644 = 'double arrow, left and right' }
$known = @{}
foreach ($n in $names.Keys) { $known[[Native]::LoadCursor([IntPtr]::Zero, $n)] = $names[$n] }
'Notepad at 400,200, 800x500' | Set-Content $Out
$before = ''
$until = (Get-Date).AddSeconds($Seconds)
while ((Get-Date) -lt $until) {
    $info = New-Object Native+CursorInfo
    $info.size = [Runtime.InteropServices.Marshal]::SizeOf($info)
    [Native]::GetCursorInfo([ref]$info) | Out-Null
    $name = $known[$info.cursor]
    if (-not $name) { $name = 'another' }
    $now = "Windows shows at $($info.x),$($info.y): $name"
    if ($now -ne $before) { $now | Add-Content $Out; $before = $now }
    Start-Sleep -Milliseconds 200
}
Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-Item $text -ErrorAction SilentlyContinue
