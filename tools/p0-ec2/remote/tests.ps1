# Runs on the Windows test instance as LocalSystem, through Systems Manager.
# Phases: install, console and console-sas (nobody signed in), rdp (needs one
# RDP session), collect. See ../README.md.
param(
    [Parameter(Mandatory)][string]$Bucket,
    [Parameter(Mandatory)][ValidateSet('install', 'console', 'console-sas', 'rdp', 'collect')][string]$Phase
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

switch ($Phase) {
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
        $policy = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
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
        $policy = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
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
}
