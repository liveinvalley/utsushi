# Check 6 of the P5 tests (docs/p5/performance-test-procedure.md), on Windows 11.
# Run by check.cmd, signed in as utsushitest at the machine itself, not as administrator.
#
# A client on this machine sends keys to utsushi, as a viewer on another machine
# would: it unlocks the screen, answers a UAC prompt, types into an elevated window
# and types Japanese with the input method of Windows. Then the content runs over the
# whole screen, and the client compares every pixel.
#
# Only ASCII in this file: Windows PowerShell reads a script without a mark in the
# code page of the machine.
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$measure = "$here\rfb-measure.exe"
$vnc = "$here\vncpw"
$result = "$here\result.txt"

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Native {
    [DllImport("user32.dll", SetLastError = true)] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetUserObjectInformationW(IntPtr handle, int index, StringBuilder text, int bytes, out int needed);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr handle);
    [DllImport("user32.dll")] public static extern bool LockWorkStation();
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
    // The desktop that gets the input: "Default" for the user's own, "none" if this
    // process may not open it, as with the lock screen and the prompt of UAC.
    public static string InputDesktop() {
        IntPtr handle = OpenInputDesktop(0, false, 0x0001);
        if (handle == IntPtr.Zero) return "none";
        StringBuilder text = new StringBuilder(256);
        int needed;
        GetUserObjectInformationW(handle, 2, text, 512, out needed);
        CloseDesktop(handle);
        return text.ToString();
    }
}
"@

function Say([string]$text) {
    Write-Host $text
    Add-Content -Path $result -Value $text -Encoding UTF8
}

function Verdict([bool]$good) { if ($good) { 'PASS' } else { 'FAIL' } }

# Sends the steps through utsushi and returns when the last one is done.
function Play([string[]]$steps) {
    $file = "$here\steps.txt"
    Set-Content -Path $file -Value $steps -Encoding ASCII
    & $measure client --address 127.0.0.1:5900 --password-file $vnc --encoding tight --play $file | Out-Null
    Remove-Item $file
}

if (-not (Test-Path $measure) -or -not (Test-Path $vnc)) { throw 'run install.cmd first' }
Remove-Item $result -ErrorAction SilentlyContinue
$os = Get-CimInstance Win32_OperatingSystem
Say "check 6 on $($os.Caption) build $($os.BuildNumber), $($env:PROCESSOR_ARCHITECTURE), as $(whoami), $(Get-Date -Format u)"
Say ('graphics: ' + ((Get-CimInstance Win32_VideoController | ForEach-Object {
    "$($_.Name) $($_.CurrentHorizontalResolution)x$($_.CurrentVerticalResolution)" }) -join '; '))
if ([Native]::InputDesktop() -ne 'Default') { throw 'the desktop is not the one that gets the input' }
$secret = Read-Host 'The password of utsushitest (it is typed into the lock screen)'
Write-Host 'Do not touch the keyboard or the mouse until this window says that it is done.'
Start-Sleep 3

# a: the lock screen takes the keys.
[Native]::LockWorkStation() | Out-Null
Start-Sleep 4
$locked = [Native]::InputDesktop()
Play @('key space', 'wait 2500', "text $secret", 'key Return', 'wait 6000')
$after = [Native]::InputDesktop()
$unlocked = ($locked -ne 'Default') -and ($after -eq 'Default')
Say "a $(Verdict $unlocked): input desktop while locked: $locked; after the password was typed: $after"
if ($after -ne 'Default') {
    Say 'The screen is still locked. Unlock it by hand; the other steps were not run.'
    exit 1
}

# b: the prompt of UAC takes Alt+Y. The elevated window then waits for a line.
$elevated = "$here\elevated.txt"
$typed = "$here\typed.txt"
Remove-Item $elevated, $typed -ErrorAction SilentlyContinue
$inside = "Set-Content '$elevated' (whoami /groups | Select-String 'S-1-16-12288').Count; " +
    "`$line = Read-Host 'utsushi types here'; Set-Content '$typed' `$line"
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($inside))
# From a process of its own: the request returns only when the prompt is answered.
Start-Process powershell.exe -WindowStyle Hidden -ArgumentList `
    "-NoProfile -Command Start-Process powershell.exe -Verb RunAs -ArgumentList '-NoProfile -EncodedCommand $encoded'"
Start-Sleep 5
$prompt = [Native]::InputDesktop()
Play @('key Alt+y', 'wait 5000')
$after = [Native]::InputDesktop()
# The group of the high integrity level: the process is elevated.
$ran = (Test-Path $elevated) -and ((Get-Content $elevated) -eq '1')
Say "b $(Verdict $ran): input desktop at the prompt: $prompt; after Alt+Y: $after; an elevated process ran: $ran"
if ($prompt -eq 'Default') { Say '  The prompt was on the desktop of the user: UAC does not dim the screen on this machine.' }

# c: input reaches the elevated window.
if ($ran) {
    Play @('text abc', 'key Return', 'wait 2500')
    $line = if (Test-Path $typed) { Get-Content $typed } else { '(nothing)' }
    Say "c $(Verdict ($line -eq 'abc')): the elevated window got: $line"
} else {
    Say 'c FAIL: not run, there is no elevated window. If the prompt is still there, answer No by hand.'
}
Get-Process powershell -ErrorAction SilentlyContinue | Where-Object Id -ne $PID | Stop-Process -Force -ErrorAction SilentlyContinue

# d, e: Japanese by the input method of Windows, switched on and off again.
$text = "$here\ime.txt"
Set-Content -Path $text -Value '' -NoNewline
Start-Process notepad.exe $text
Start-Sleep 5
Play @('key Zenkaku_Hankaku', 'wait 800', 'text nihongo', 'wait 400', 'key space', 'wait 600',
    'key Return', 'wait 400', 'key Return', 'wait 400',
    'key Zenkaku_Hankaku', 'wait 800', 'text abc', 'key Return', 'wait 400',
    'key Control+s', 'wait 2500')
Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
$lines = @([IO.File]::ReadAllLines($text, [Text.Encoding]::UTF8))
$japanese = -join [char[]](0x65E5, 0x672C, 0x8A9E)
$first = if ($lines.Count -gt 0) { $lines[0].TrimStart([char]0xFEFF) } else { '' }
$second = if ($lines.Count -gt 1) { $lines[1] } else { '' }
Say "d $(Verdict ($first -eq $japanese)): Notepad got: $first"
Say "e $(Verdict ($second -eq 'abc')): with the input method off again: $second"

# Nothing stays pressed: Shift, Control, Alt and the Windows keys.
$down = @(0x10, 0x11, 0x12, 0x5B, 0x5C | Where-Object { [Native]::GetAsyncKeyState($_) -band 0x8000 })
Say "keys $(Verdict ($down.Count -eq 0)): modifier keys still down: $($down.Count)"

# g: the content over the whole screen at the resolution that is set. The client draws
# and compares every pixel; the third run only receives, so that it does not limit
# the rate. Both programs share this machine, so the server's own numbers in the log
# count.
foreach ($run in @('zrle', ''), @('tight', ''), @('tight', '--no-draw')) {
    $show = Start-Process $measure -NoNewWindow -PassThru -RedirectStandardOutput "$here\show.txt" `
        -ArgumentList 'show --content text --size screen --seconds 18'
    Start-Sleep 3
    $draws = if ($run[1]) { 'only received' } else { 'drawn and compared' }
    Say "g, $($run[0]), ${draws}:"
    $arguments = @('client', '--address', '127.0.0.1:5900', '--password-file', $vnc,
        '--encoding', $run[0], '--seconds', '10')
    if ($run[1]) { $arguments += $run[1] } else { $arguments += @('--content', 'text') }
    & $measure @arguments | Where-Object { $_ -notmatch '^frame ' } | ForEach-Object { Say "  $_" }
    $show.WaitForExit()
    Get-Content "$here\show.txt" | ForEach-Object { Say "  $_" }
}
Remove-Item "$here\show.txt", $elevated, $typed, $text -ErrorAction SilentlyContinue

Say 'done'
Write-Host ''
Write-Host "The result is in $result. Now step f: from the other machine, with TigerVNC."
