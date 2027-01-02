# Measures utsushi with the content of tools/rfb-measure on the console (P5).
#   -Install: puts in the programs of the bucket, and sets the log to debug.
# Otherwise shows the content in the session of -User, who has to be signed in, and
# measures with a client on this machine for 10 s. Then the
# content stays for another 30 s, for a client on another machine.
param([string]$Bucket, [switch]$Install, [string]$Content = 'text', [string]$Encoding = 'raw',
    [string]$Size = '1920x1080', [string]$User = 'tester')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$program = 'C:\Program Files\utsushi'
$data = 'C:\ProgramData\utsushi'
# The listeners of windows2.ps1.
$port = if ($User -eq 'rdptester') { 5901 } else { 5903 }
$measure = "$program\rfb-measure.exe"

if ($Install) {
    $key = 'HKLM:\SYSTEM\CurrentControlSet\Services\utsushi'
    # Content that is still shown would keep its program in use.
    Stop-ScheduledTask rfb-measure -ErrorAction SilentlyContinue
    Get-Process rfb-measure -ErrorAction SilentlyContinue | Stop-Process -Force
    Stop-Service utsushi
    foreach ($exe in 'utsushi.exe', 'utsushi-helper.exe', 'rfb-measure.exe') {
        for ($i = 0; (Test-Path "$program\$exe") -and $i -lt 20; $i++) {
            Remove-Item "$program\$exe" -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 500
        }
        if (Test-Path "$program\$exe") { throw "$exe is still in use" }
        Read-S3Object -BucketName $Bucket -Key "measure/$exe" -File "$program\$exe" | Out-Null
    }
    Set-ItemProperty $key -Name Environment -Value @('UTSUSHI_LOG=debug') -Type MultiString
    Start-Service utsushi
    Start-Sleep 5
    Get-FileHash "$program\*.exe" | ForEach-Object { $_.Hash.Substring(0, 16) + ' ' + (Split-Path $_.Path -Leaf) }
    query user
    exit 0
}

# The log is open in the service, and too long to be read whole.
function Read-LogFrom([long]$from) {
    $f = [IO.File]::Open("$data\utsushi.log", 'Open', 'Read', 'ReadWrite, Delete')
    if ($from -gt $f.Length) { $from = 0 }
    $f.Position = $from
    $text = (New-Object IO.StreamReader $f).ReadToEnd()
    $f.Close()
    $text -split "`n"
}
function Get-Cpu {
    $sum = @{}
    foreach ($p in Get-Process) { if ($p.CPU) { $sum[$p.ProcessName] += $p.CPU } }
    $sum
}

# That of the last run may still be there.
Stop-ScheduledTask rfb-measure -ErrorAction SilentlyContinue
Get-Process rfb-measure -ErrorAction SilentlyContinue | Stop-Process -Force
$action = New-ScheduledTaskAction -Execute $measure -Argument "show --content $Content --size $Size --seconds 50"
$who = New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive
Register-ScheduledTask -TaskName rfb-measure -Action $action -Principal $who -Force | Out-Null
Start-ScheduledTask rfb-measure
Start-Sleep 5
$from = (Get-Item "$data\utsushi.log").Length
# Its length in the folder is old while the file is open.
$f = [IO.File]::Open("$data\utsushi.log", 'Open', 'Read', 'ReadWrite, Delete'); $from = $f.Length; $f.Close()
$before = Get-Cpu
$start = Get-Date
& $measure client --address "127.0.0.1:$port" --password-file "$data\password.txt" --encoding $Encoding --content $Content --seconds 10
$passed = ((Get-Date) - $start).TotalSeconds
$after = Get-Cpu
$lines = Read-LogFrom $from
"processors: $env:NUMBER_OF_PROCESSORS; busy, in processors:"
$after.Keys | ForEach-Object { [pscustomobject]@{ n = $_; c = ($after[$_] - $before[$_]) / $passed } } |
    Where-Object c -gt 0.03 | Sort-Object c -Descending | ForEach-Object { '  {0} {1:n2}' -f $_.n, $_.c }
'microseconds, from the log: number, median, 95 %, most'
foreach ($kind in 'section read', 'frame .*held=false', 'frame .*held=true', 'update ') {
    $us = @($lines | Where-Object { $_ -match "DEBUG.*: $kind" -and $_ -match '\bus=(\d+)' } | ForEach-Object { [int]([regex]::Match($_, '\bus=(\d+)').Groups[1].Value) } | Sort-Object)
    if ($us.Count) { '  {0}: {1} {2} {3} {4}' -f $kind, $us.Count, $us[[int](($us.Count - 1) / 2)], $us[[int](($us.Count - 1) * 0.95)], $us[-1] }
}
$lines | Select-String 'capture summary' | ForEach-Object { '  ' + ($_ -replace '.*capture summary', 'helper, mean/most:').Trim() }
