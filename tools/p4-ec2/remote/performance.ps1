# The Windows side of the checks of P5 (docs/p5/performance-test-procedure.md).
#   -Start: the graphics card has the only screen, the listeners show that one, and
#           there is a listener "overview" on 5904. Writes down what it changes.
#   -End:   puts all of that back.
#   -Show:  the content in the session of tester, who has to be signed in, for so many
#           seconds. Returns once it is there.
#   -Report: waits for its end, and says what it has to say.
param([switch]$Start, [switch]$End, [string]$Show, [switch]$Report, [int]$Seconds = 60,
    [string]$Size = '1920x1080')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$program = 'C:\Program Files\utsushi'
$config = 'C:\ProgramData\utsushi\utsushi.toml'
$kept = "$config.before-measure"
$out = 'C:\Users\Public\rfb-measure.txt'
$basic = { Get-PnpDevice -Class Display | Where-Object FriendlyName -eq 'Microsoft Basic Display Adapter' }

function Stop-Show {
    Stop-ScheduledTask rfb-measure -ErrorAction SilentlyContinue
    Get-Process rfb-measure -ErrorAction SilentlyContinue | Stop-Process -Force
}

if ($Start) {
    if (Test-Path $kept) { throw 'it is started already: "performance end" first' }
    $card = Get-PnpDevice -Class Display -Status OK | Where-Object FriendlyName -ne 'Microsoft Basic Display Adapter'
    if (-not $card) { throw 'no graphics card: "deploy gpu" first' }
    Copy-Item $config $kept
    # Windows PowerShell would put a mark in front of the file.
    $text = [IO.File]::ReadAllText($config)
    foreach ($name in 'console', 'exclusive', 'plain') {
        $text = $text.Replace("name = '$name'", "name = '$name'`nmonitor = 'primary'")
    }
    $text += @"

[[listener]]
name = 'overview'
monitor = 'primary'
bind = '0.0.0.0:5904'
password_file = 'C:\ProgramData\utsushi\password.txt'
select = ['console']
scale = 3
update = { mode = "interval", ms = 1000 }
view_only = true
"@
    [IO.File]::WriteAllText($config, $text)
    Set-NetFirewallRule -DisplayName 'utsushi test' -LocalPort 5900-5904
    & $basic | Disable-PnpDevice -Confirm:$false
    Restart-Service utsushi
    Start-Sleep 5
    Get-Content 'C:\ProgramData\utsushi\utsushi.log' -Tail 200 | Select-String 'listening' | Select-Object -Last 5 | ForEach-Object { $_.Line }
}

if ($End) {
    Stop-Show
    Unregister-ScheduledTask rfb-measure -Confirm:$false -ErrorAction SilentlyContinue
    Remove-Item $out -ErrorAction SilentlyContinue
    if (Test-Path $kept) { Move-Item -Force $kept $config }
    Set-NetFirewallRule -DisplayName 'utsushi test' -LocalPort 5900-5903
    Remove-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Services\utsushi -Name Environment -ErrorAction SilentlyContinue
    & $basic | Enable-PnpDevice -Confirm:$false
    Restart-Service utsushi
    Start-Sleep 3
    Get-PnpDevice -Class Display | Format-Table Status, FriendlyName | Out-String
    'service ' + (Get-Service utsushi).Status
}

if ($Show) {
    # Whoever is not signed in has no window, and the client would wait for changes.
    if (-not ((query user 2>$null) -match '\btester\b.*\bActive\b')) { throw 'tester is not signed in at the console' }
    Stop-Show
    Remove-Item $out -ErrorAction SilentlyContinue
    $run = "/c `"`"$program\rfb-measure.exe`" show --content $Show --size $Size --seconds $Seconds > $out 2>&1`""
    $action = New-ScheduledTaskAction -Execute cmd.exe -Argument $run
    $who = New-ScheduledTaskPrincipal -UserId tester -LogonType Interactive
    Register-ScheduledTask -TaskName rfb-measure -Action $action -Principal $who -Force | Out-Null
    Start-ScheduledTask rfb-measure
    Start-Sleep 4
    if (-not (Get-Process rfb-measure -ErrorAction SilentlyContinue)) { throw ('the content has ended: ' + (Get-Content $out -Raw)) }
}

if ($Report) {
    for ($i = 0; (Get-Process rfb-measure -ErrorAction SilentlyContinue) -and $i -lt 120; $i++) { Start-Sleep 1 }
    Get-Content $out
}
