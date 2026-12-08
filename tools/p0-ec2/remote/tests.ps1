# Runs on the Windows test instance as LocalSystem, through Systems Manager.
# One phase per call; ../run.sh shows the order. See ../README.md.
param(
    [Parameter(Mandatory)][string]$Bucket,
    [Parameter(Mandatory)][string]$Phase,
    [string]$Session = 'rdp',
    [ValidateSet('dup', 'gdi')][string]$Method = 'dup',
    [int]$Seconds = 60,
    [string]$Label = ''
)
$ErrorActionPreference = 'Stop'
$folder = 'C:\Program Files\utsushi-probe'
$probe = Join-Path $folder 'utsushi-probe.exe'
$logs = Join-Path $env:ProgramData 'utsushi-probe'

# Starts one service action and waits until the service has stopped.
# Returns the log of the service.
function Start-Probe([string[]]$Arguments, [int]$Seconds = 60) {
    & sc.exe start UtsushiProbe @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "sc start $Arguments failed: $LASTEXITCODE" }
    (Get-Service UtsushiProbe).WaitForStatus('Stopped', [timespan]::FromSeconds($Seconds + 60))
    Start-Sleep 1
    Get-ChildItem $logs -Filter *-service.jsonl | Sort-Object Name | Select-Object -Last 1
}

# Input desktop of a session: 10 = Default, 11 = Winlogon. Esc closes the
# Ctrl+Alt+Del screen again.
function Get-Desktop([string]$Session) {
    try {
        $log = Start-Probe 'launch', '--session', $Session, '--', 'desktop-check', '--escape'
        (Get-Content $log.FullName | ConvertFrom-Json | Where-Object event -eq child_exited).exit_code
    } catch { "error: $_" }
}

# Starts a probe in a session and does not wait for it.
function Start-Detached([string]$In, [string[]]$Child, [switch]$AsUser) {
    $options = @('launch', '--session', $In, '--detach')
    if ($AsUser) { $options += '--as-user' }
    Start-Probe ($options + '--' + $Child) | Out-Null
}

function Start-Capture([string]$In, [string]$With, [int]$For, [string]$Name, [int]$Snap = 5) {
    Start-Probe ('launch', '--session', $In, '--', $With, '--duration', "$For", '--snap', "$Snap", '--label', $Name) $For | Out-Null
}

$policy = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'

# Id of the only RDP session with a user.
function Get-RdpSession {
    $record = & $probe sessions | Where-Object { $_ -match '"event":"sessions"' } | ConvertFrom-Json
    ($record.sessions | Where-Object { $_.protocol -eq 'rdp' -and $_.user }).id
}

switch ($Phase) {
    'capture' {
        Start-Capture $Session $Method $Seconds $Label
    }
    'lock' {
        # Test 2 without the unlock: the session stays locked.
        Start-Detached $Session 'lock', '--delay', '8'
        Start-Capture $Session $Method 30 "$Session-2"
        if ($Method -eq 'dup') {
            Start-Probe 'launch', '--session', $Session, '--', 'input-test', '--label', "$Session-10-lock" | Out-Null
            Start-Capture $Session dup 4 "$Session-10-lock-after" 2
            # Test 9 on a locked session, with the only way that reaches RDP.
            Set-ItemProperty $policy SoftwareSASGeneration 3 -Type DWord
            Start-Probe 'sas', '--session', $Session, '--token', 'helper-user', '--label', "$Session-9-locked" | Out-Null
            Start-Capture $Session dup 4 "$Session-9-locked-after" 2
            Remove-ItemProperty $policy SoftwareSASGeneration
        }
    }
    'uac' {
        # Test 3: a prompt after 8 s, Esc on the secure desktop after 22 s.
        Start-Detached $Session 'uac-prompt', '--delay', '8' -AsUser
        Start-Detached $Session 'desktop-check', '--escape', '--delay', '22'
        Start-Capture $Session $Method 35 "$Session-3"
    }
    'signout' {
        # Test 4a: does a capture survive the sign-out?
        $id = Get-RdpSession
        Start-Detached rdp 'dup', '--duration', '40', '--snap', '5', '--label', 'rdp-4a'
        Start-Sleep 10
        & logoff.exe $id
        Write-Host "logged off session $id"
        Start-Sleep 35
        & $probe sessions | Out-Host
    }
    'watch' {
        # Test 6: the caller disconnects and reconnects in the meantime.
        Start-Process $probe -ArgumentList 'sessions', '--watch', '--duration', "$Seconds", '--label', 'rdp-6'
        Start-Detached rdp $Method, '--duration', "$Seconds", '--snap', '10', '--label', 'rdp-6'
        Start-Capture console $Method $Seconds 'console-6' 10
        Start-Sleep 3
    }
    'tscon' {
        # Moves the RDP session to the console; the RDP client is cut off.
        $id = Get-RdpSession
        & tscon.exe $id /dest:console
        Write-Host "tscon $id ended with $LASTEXITCODE"
        Start-Sleep 5
        & $probe sessions | Out-Host
    }
    'console-user' {
        # After tscon: the console shows the desktop of the test user.
        Start-Capture console dup 15 'console-1'
        Start-Capture console gdi 15 'console-1'
        Start-Probe 'launch', '--session', 'console', '--', 'input-test', '--label', 'console-10-desktop' | Out-Null
        $cases = @(0, 'none'), @(1, 'none'), @(3, 'system-ui'), @(3, 'helper-user'), @(1, 'system')
        $results = foreach ($case in $cases) {
            $value, $token = $case
            Set-ItemProperty $policy SoftwareSASGeneration $value -Type DWord
            $log = Start-Probe 'sas', '--session', 'console', '--token', $token, '--label', "console-9-policy$value-$token"
            $sent = [bool]($log | Select-String -SimpleMatch '"event":"sas_sent"')
            Start-Sleep 2
            [pscustomobject]@{ Policy = $value; Token = $token; Sent = $sent; Console = Get-Desktop 'console' }
            Start-Sleep 2
        }
        Remove-ItemProperty $policy SoftwareSASGeneration
        Write-Host 'SendSAS to the console with a user. Desktop afterwards: 10 = Default, 11 = Winlogon.'
        $results | Format-Table | Out-String | Write-Host
    }
    'install' {
        New-Item -ItemType Directory -Force $folder | Out-Null
        if (Get-Service UtsushiProbe -ErrorAction SilentlyContinue) { & $probe service-uninstall | Out-Host }
        Read-S3Object -BucketName $Bucket -Key 'probe/utsushi-probe.exe' -File $probe | Out-Null
        & $probe service-install | Out-Host
        & $probe info | Out-Host
        Get-ComputerInfo -Property OsName, OsVersion, OsBuildNumber | Format-List | Out-Host
    }
    'console' {
        & $probe sessions | Out-Host
        $run = 'launch', '--session', 'console', '--'
        Start-Probe ($run + 'enum', '--label', 'console') | Out-Null
        Start-Probe ($run + 'dup', '--duration', '30', '--snap', '5', '--label', 'console-1-logon') 30 | Out-Null
        Start-Probe ($run + 'gdi', '--duration', '30', '--snap', '5', '--label', 'console-1-logon') 30 | Out-Null
    }
    'console-sas' {
        # Nobody is signed in, so the input desktop is Winlogon before and
        # after. The pictures show whether the logon screen reacted.
        Set-ItemProperty $policy SoftwareSASGeneration 1 -Type DWord
        $run = 'launch', '--session', 'console', '--'
        Start-Probe ($run + 'dup', '--duration', '4', '--snap', '2', '--label', 'console-9-before') 4 | Out-Null
        Start-Probe 'sas', '--session', 'console', '--token', 'none', '--label', 'console-9-policy1-none' | Out-Null
        Start-Probe ($run + 'dup', '--duration', '4', '--snap', '2', '--label', 'console-9-after') 4 | Out-Null
        Remove-ItemProperty $policy SoftwareSASGeneration
    }
    'rdp' {
        & $probe sessions | Out-Host
        $run = 'launch', '--session', 'rdp', '--'
        Start-Probe ($run + 'enum', '--label', 'rdp') | Out-Null
        Start-Probe ($run + 'dup', '--duration', '30', '--snap', '5', '--label', 'rdp-1') 30 | Out-Null
        Start-Probe ($run + 'gdi', '--duration', '30', '--snap', '5', '--label', 'rdp-1') 30 | Out-Null
        Start-Probe ($run + 'input-test', '--label', 'rdp-10-desktop') | Out-Null

        # Test 9: which way of calling SendSAS reaches the RDP session?
        $cases = @(0, 'none'), @(1, 'none'), @(3, 'none'), @(3, 'system-ui'), @(3, 'helper-user'), @(3, 'system')
        $results = foreach ($case in $cases) {
            $value, $token = $case
            Set-ItemProperty $policy SoftwareSASGeneration $value -Type DWord
            $log = Start-Probe 'sas', '--session', 'rdp', '--token', $token, '--label', "rdp-9-policy$value-$token"
            $sent = [bool]($log | Select-String -SimpleMatch '"event":"sas_sent"')
            Start-Sleep 2
            [pscustomobject]@{
                Policy = $value; Token = $token; Sent = $sent
                Rdp = Get-Desktop 'rdp'; Console = Get-Desktop 'console'
            }
            Start-Sleep 2
        }
        Remove-ItemProperty $policy SoftwareSASGeneration
        & $probe sessions | Out-Host
        Write-Host 'SendSAS to the RDP session. Desktop afterwards: 10 = Default, 11 = Winlogon.'
        $results | Format-Table | Out-String | Write-Host
    }
    'collect' {
        $stamp = Get-Date -Format 'yyyyMMddTHHmmss'
        Get-ChildItem $logs -File | ForEach-Object {
            Write-S3Object -BucketName $Bucket -Key "logs/$stamp/$($_.Name)" -File $_.FullName
        }
        Write-Host "uploaded $((Get-ChildItem $logs -File).Count) files to logs/$stamp"
    }
    default { throw "unknown phase: $Phase" }
}
