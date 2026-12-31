# Before the restart: the Japanese language, no Ctrl+Alt+Del before a sign-in, and
# a sign-in screen that asks for the user name (it would offer Administrator only).
# -Keyboard jis makes Windows take its PS/2 keyboard for a Japanese one (106/109
# keys); us removes that again. Both need the restart that follows.
param([ValidateSet('us', 'jis')][string]$Keyboard = 'us')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
# Not again in a second run, for another build or keyboard.
if ('ja-JP' -notin (Get-InstalledLanguage).LanguageId) {
    Install-Language ja-JP | Format-Table | Out-String | Write-Output
}
$policies = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
Set-ItemProperty $policies -Name DisableCAD -Value 1 -Type DWord
Set-ItemProperty $policies -Name dontdisplaylastusername -Value 1 -Type DWord

# The values are those of the AppStream documentation (see README.md). Microsoft
# documents only that the last two override what is detected at startup.
$i8042 = 'HKLM:\SYSTEM\CurrentControlSet\Services\i8042prt\Parameters'
if ($Keyboard -eq 'jis') {
    Set-ItemProperty $i8042 -Name 'LayerDriver JPN' -Value 'kbd106.dll' -Type String
    Set-ItemProperty $i8042 -Name OverrideKeyboardIdentifier -Value 'PCAT_106KEY' -Type String
    Set-ItemProperty $i8042 -Name OverrideKeyboardType -Value 7 -Type DWord
    Set-ItemProperty $i8042 -Name OverrideKeyboardSubtype -Value 2 -Type DWord
} else {
    Set-ItemProperty $i8042 -Name 'LayerDriver JPN' -Value 'kbd101.dll' -Type String
    Remove-ItemProperty $i8042 -Name OverrideKeyboardIdentifier, OverrideKeyboardType, OverrideKeyboardSubtype -ErrorAction SilentlyContinue
}
