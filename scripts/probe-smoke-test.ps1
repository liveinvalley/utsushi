# Runs every utsushi-probe subcommand briefly, also as LocalSystem through the
# service. Fails if the probe crashes or an expected log record is missing; what
# the capture calls return is recorded, not judged. Needs an administrator, and
# types "utsushi" into the active window. Locks the screen at the end. Meant only
# for CI machines.
param([Parameter(Mandatory)][string]$Probe)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$Probe = (Resolve-Path $Probe).Path
$logs = Join-Path $env:ProgramData 'utsushi-probe'

function Invoke-Probe {
    & $Probe @args | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "utsushi-probe $args failed: $LASTEXITCODE" }
}

function Invoke-Service([string]$Expect, [string[]]$Arguments, [scriptblock]$During = {}) {
    $before = @(Get-ChildItem $logs -Filter *.jsonl).FullName
    & sc.exe start UtsushiProbe @Arguments | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "sc start $Arguments failed: $LASTEXITCODE" }
    & $During
    (Get-Service UtsushiProbe).WaitForStatus('Stopped', '00:01:00')
    Start-Sleep 1
    $new = Get-ChildItem $logs -Filter *.jsonl | Where-Object { $_.FullName -notin $before }
    $new | ForEach-Object {
        Write-Host "--- $($_.Name)"
        Get-Content $_.FullName | Where-Object { $_ -notmatch '"event":"frame"' } | Out-Host
    }
    if (-not ($new | Select-String -SimpleMatch $Expect)) { throw "no $Expect after: $Arguments" }
}

Invoke-Probe info
Invoke-Probe sessions --watch --duration 2
Invoke-Probe enum
Invoke-Probe dup --duration 5 --snap 2
Invoke-Probe gdi --duration 5 --snap 2
& $Probe input-test | Out-Host   # may fail without an interactive desktop
Invoke-Probe service-install
$launch = 'launch', '--session', 'console', '--'
$capture = '--duration', '8', '--snap', '2'
try {
    foreach ($child in 'info', 'enum', 'input-test') {
        Invoke-Service '"event":"child_exited"' ($launch + $child)
    }
    Invoke-Service '"event":"sas_sent"' 'sas', '--session', 'console'
    # Lock the screen in the middle of a capture; the second one starts locked.
    Invoke-Service '"exit_code":0' ($launch + 'dup' + $capture) {
        Start-Sleep 3
        rundll32.exe user32.dll,LockWorkStation
    }
    Invoke-Service '"exit_code":0' ($launch + 'gdi' + $capture)
} finally {
    Invoke-Probe service-uninstall
}
