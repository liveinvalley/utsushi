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
    # Which way of calling SendSAS opens the Ctrl+Alt+Del screen?
    $policy = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
    # The three ways that work, and one of each kind that does not. All 44
    # combinations were compared once; see docs/p0/stage-4-report.md.
    $cases = @(0, 'none'), @(1, 'none'), @(1, 'system'), @(1, 'caller'),
        @(3, 'system-ui'), @(3, 'helper-user'), @(3, 'explorer')
    $results = foreach ($case in $cases) {
        $value, $token = $case
        Set-ItemProperty $policy SoftwareSASGeneration $value -Type DWord
        # A token source such as explorer.exe may be missing: record it.
        Invoke-Service '"event":"sas_token"' 'sas', '--session', 'console', '--token', $token | Out-Null
        $log = Get-ChildItem $logs -Filter *-service.jsonl | Sort-Object Name | Select-Object -Last 1
        $sent = [bool]($log | Select-String -SimpleMatch '"event":"sas_sent"')
        Start-Sleep 2
        # Exit code 10: still on the desktop. 11: secure screen. Esc closes it.
        Invoke-Service '"event":"child_exited"' ($launch + 'desktop-check' + '--escape') | Out-Null
        $log = Get-ChildItem $logs -Filter *-service.jsonl | Sort-Object Name | Select-Object -Last 1
        $exit = (Get-Content $log.FullName | ConvertFrom-Json | Where-Object event -eq child_exited).exit_code
        [pscustomobject]@{ Policy = $value; Token = $token; Sent = $sent; ExitCode = $exit }
        Start-Sleep 2
    }
    Remove-ItemProperty $policy SoftwareSASGeneration
    Write-Host "SAS-RESULTS"
    $results | ForEach-Object { Write-Host "SAS-RESULT $($_ | ConvertTo-Json -Compress)" }
    # Lock the screen in the middle of a capture; the second one starts locked.
    Invoke-Service '"exit_code":0' ($launch + 'dup' + $capture) {
        Start-Sleep 3
        rundll32.exe user32.dll,LockWorkStation
    }
    Invoke-Service '"exit_code":0' ($launch + 'gdi' + $capture)
} finally {
    Invoke-Probe service-uninstall
}
