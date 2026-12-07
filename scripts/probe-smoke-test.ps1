# Runs every utsushi-probe subcommand briefly, also as LocalSystem through the
# service. Fails if the probe crashes or an expected log record is missing; what
# the capture calls return is recorded, not judged. Needs an administrator, and
# types "utsushi" into the active window. Meant for CI machines.
param([Parameter(Mandatory)][string]$Probe)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$Probe = (Resolve-Path $Probe).Path
$logs = Join-Path $env:ProgramData 'utsushi-probe'

function Invoke-Probe {
    & $Probe @args | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "utsushi-probe $args failed: $LASTEXITCODE" }
}

function Invoke-Service([string]$Expect) {
    $before = @(Get-ChildItem $logs -Filter *.jsonl).FullName
    & sc.exe start UtsushiProbe @args | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "sc start $args failed: $LASTEXITCODE" }
    (Get-Service UtsushiProbe).WaitForStatus('Stopped', '00:01:00')
    Start-Sleep 1
    $new = Get-ChildItem $logs -Filter *.jsonl | Where-Object { $_.FullName -notin $before }
    $new | ForEach-Object {
        Write-Host "--- $($_.Name)"
        Get-Content $_.FullName | Where-Object { $_ -notmatch '"event":"frame"' } | Out-Host
    }
    if (-not ($new | Select-String -SimpleMatch $Expect)) { throw "no $Expect after: $args" }
}

Invoke-Probe info
Invoke-Probe sessions --watch --duration 2
Invoke-Probe enum
Invoke-Probe dup --duration 5 --snap 2
Invoke-Probe gdi --duration 5 --snap 2
& $Probe input-test | Out-Host   # may fail without an interactive desktop
Invoke-Probe service-install
try {
    foreach ($child in 'info', 'enum', 'input-test') {
        Invoke-Service '"event":"child_exited"' launch --session console -- $child
    }
    foreach ($child in 'dup', 'gdi') {
        Invoke-Service '"exit_code":0' launch --session console -- $child --duration 8 --snap 2
    }
    # The second capture starts after the secure attention sequence.
    Invoke-Service '"event":"sas_sent"' sas --session console
    Invoke-Service '"exit_code":0' launch --session console -- dup --duration 5 --snap 2
} finally {
    Invoke-Probe service-uninstall
}
