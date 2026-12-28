# Before the restart: the Japanese language, no Ctrl+Alt+Del before a sign-in, and
# a sign-in screen that asks for the user name (it would offer Administrator only).
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Install-Language ja-JP | Format-Table | Out-String | Write-Output
$policies = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
Set-ItemProperty $policies -Name DisableCAD -Value 1 -Type DWord
Set-ItemProperty $policies -Name dontdisplaylastusername -Value 1 -Type DWord
