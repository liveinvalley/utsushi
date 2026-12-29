# The keyboard type that Windows reports in the console session of tester.
# Runs as LocalSystem and starts a task in that session, because session 0 may
# answer differently. Type 4: 101/102 keys; type 7, subtype 2: 106/109 keys.
$ErrorActionPreference = 'Stop'
$out = 'C:\Users\Public\keyboard.txt'
$script = 'C:\Users\Public\keyboard-task.ps1'
Remove-Item $out -ErrorAction SilentlyContinue
@'
Add-Type -Namespace T -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern int GetKeyboardType(int n);'
"type $([T.U]::GetKeyboardType(0)), subtype $([T.U]::GetKeyboardType(1)), function keys $([T.U]::GetKeyboardType(2))" |
    Set-Content C:\Users\Public\keyboard.txt
'@ | Set-Content $script
$action = New-ScheduledTaskAction -Execute conhost.exe -Argument "--headless powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script"
$principal = New-ScheduledTaskPrincipal -UserId tester -LogonType Interactive
Register-ScheduledTask utsushi-keyboard -Action $action -Principal $principal -Force | Out-Null
try {
    Start-ScheduledTask utsushi-keyboard
    for ($i = 0; $i -lt 60 -and -not (Test-Path $out); $i++) { Start-Sleep -Milliseconds 500 }
    Start-Sleep 1
    if (-not (Test-Path $out)) { throw 'no answer: is tester signed in at the console?' }
    Get-Content $out
} finally {
    Unregister-ScheduledTask utsushi-keyboard -Confirm:$false
    Remove-Item $script, $out -ErrorAction SilentlyContinue
}
Get-PnpDevice -Class Keyboard -PresentOnly | Format-Table FriendlyName, Service, Status | Out-String | Write-Output
