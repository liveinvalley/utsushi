# After the restart: the user's languages, the test user, and utsushi.
param([string]$Bucket, [string]$WindowsSecret, [string]$VncSecret, [string]$RdpSecret, [string]$AdminSecret)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

# English display, English and Japanese input, for users who sign in later.
$languages = New-WinUserLanguageList en-US
$languages.Add('ja-JP')
Set-WinUserLanguageList $languages -Force
Copy-UserInternationalSettingsToSystem -WelcomeScreen $false -NewUser $true

$secure = ConvertTo-SecureString (Get-SECSecretValue -SecretId $WindowsSecret).SecretString -AsPlainText -Force
if (-not (Get-LocalUser tester -ErrorAction SilentlyContinue)) {
    New-LocalUser -Name tester -Password $secure -PasswordNeverExpires | Out-Null
    Add-LocalGroupMember -Group Users -Member tester
}
# A user of its own for RDP: a server gives each user one session, so tester
# would take the session away from the console.
if (-not (Get-LocalUser rdptester -ErrorAction SilentlyContinue)) {
    $secure = ConvertTo-SecureString (Get-SECSecretValue -SecretId $RdpSecret).SecretString -AsPlainText -Force
    New-LocalUser -Name rdptester -Password $secure -PasswordNeverExpires | Out-Null
    Add-LocalGroupMember -Group Users -Member rdptester
    Add-LocalGroupMember -Group 'Remote Desktop Users' -Member rdptester
}
# An administrator whom UAC asks, unlike the built-in one.
if (-not (Get-LocalUser admintester -ErrorAction SilentlyContinue)) {
    $secure = ConvertTo-SecureString (Get-SECSecretValue -SecretId $AdminSecret).SecretString -AsPlainText -Force
    New-LocalUser -Name admintester -Password $secure -PasswordNeverExpires | Out-Null
    Add-LocalGroupMember -Group Administrators -Member admintester
}

$program = 'C:\Program Files\utsushi'
$data = 'C:\ProgramData\utsushi'
New-Item -ItemType Directory -Force $program, $data | Out-Null
icacls $data /inheritance:r /grant:r '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-18:(OI)(CI)F' | Out-Null
# Read-S3Object goes on with a file that exists, so that of an older build goes first.
Stop-Service utsushi -ErrorAction SilentlyContinue
foreach ($exe in 'utsushi.exe', 'utsushi-helper.exe') {
    for ($i = 0; (Test-Path "$program\$exe") -and $i -lt 20; $i++) {
        Remove-Item "$program\$exe" -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 500
    }
    if (Test-Path "$program\$exe") { throw "$exe is still in use" }
    Read-S3Object -BucketName $Bucket -Key "bin/$exe" -File "$program\$exe" | Out-Null
}
[IO.File]::WriteAllText("$data\password.txt", (Get-SECSecretValue -SecretId $VncSecret).SecretString)
# The sample for Japanese of docs/configuration.md.
$overrides = @'
[listener.keysym_overrides]
Zenkaku_Hankaku   = { key = "VK_KANJI", repeat = false }
Muhenkan          = "VK_NONCONVERT"
0xff23            = "VK_CONVERT"
Hiragana_Katakana = 0xF2
0xff25            = 0xF2
'@
[IO.File]::WriteAllText("$data\utsushi.toml", @"
[[listener]]
name = 'console'
bind = '0.0.0.0:5900'
password_file = '$data\password.txt'
select = ['console']
$overrides
[[listener]]
name = 'rdp'
bind = '0.0.0.0:5901'
password_file = '$data\password.txt'
select = ['rdp:active']
trust_all_rdp_users = true
$overrides
[[listener]]
name = 'exclusive'
bind = '0.0.0.0:5902'
password_file = '$data\password.txt'
select = ['console']
input = 'exclusive'
[[listener]]
name = 'plain'
bind = '0.0.0.0:5903'
password_file = '$data\password.txt'
select = ['console']
"@)
if (-not (Get-Service utsushi -ErrorAction SilentlyContinue)) {
    New-Service -Name utsushi -StartupType Automatic -BinaryPathName "`"$program\utsushi.exe`" service --config $data\utsushi.toml --log $data\utsushi.log" | Out-Null
}
Remove-NetFirewallRule -DisplayName 'utsushi test' -ErrorAction SilentlyContinue
New-NetFirewallRule -DisplayName 'utsushi test' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 5900-5903 -Program "$program\utsushi.exe" | Out-Null
Restart-Service utsushi
Start-Sleep 5
Get-Service utsushi | Format-Table Name, Status | Out-String | Write-Output
Get-WinUserLanguageList | Format-List LanguageTag, InputMethodTips | Out-String | Write-Output
Get-Content "$data\utsushi.log" -Tail 15
