@echo off
rem Check 6 of the P5 tests (docs/p5/performance-test-procedure.md): installs utsushi
rem for the console, the files of the check, and the throwaway account utsushitest.
rem Run as administrator, from the folder that has the files named below.
setlocal
net session >nul 2>&1
if errorlevel 1 (echo Run this as administrator. & pause & exit /b 1)
cd /d "%~dp0"
for %%f in (utsushi.exe utsushi-helper.exe rfb-measure.exe check.ps1 check.cmd) do (
    if not exist %%f (echo %%f is missing in this folder. & pause & exit /b 1)
)
set /p VNCPW=A test VNC password, up to 8 letters and digits:
if "%VNCPW%"=="" (echo No password. & pause & exit /b 1)

mkdir "C:\Program Files\utsushi"
copy /y utsushi.exe "C:\Program Files\utsushi\" >nul
copy /y utsushi-helper.exe "C:\Program Files\utsushi\" >nul
mkdir C:\ProgramData\utsushi
icacls C:\ProgramData\utsushi /inheritance:r /grant:r *S-1-5-32-544:(OI)(CI)F *S-1-5-18:(OI)(CI)F >nul
>C:\ProgramData\utsushi\password.txt echo %VNCPW%

rem The client of check.ps1 sends keysyms, as Guacamole does, so the key that
rem switches the input method needs its entry (docs/configuration.md, the sample for
rem Japanese). TigerVNC sends scan codes and does not need it.
>C:\ProgramData\utsushi\utsushi.toml echo [[listener]]
>>C:\ProgramData\utsushi\utsushi.toml echo name = 'console'
>>C:\ProgramData\utsushi\utsushi.toml echo bind = '0.0.0.0:5900'
>>C:\ProgramData\utsushi\utsushi.toml echo password_file = 'C:\ProgramData\utsushi\password.txt'
>>C:\ProgramData\utsushi\utsushi.toml echo select = ['console']
>>C:\ProgramData\utsushi\utsushi.toml echo [listener.keysym_overrides]
>>C:\ProgramData\utsushi\utsushi.toml echo Zenkaku_Hankaku = { key = "VK_KANJI", repeat = false }

rem What utsushitest runs. The VNC password is there for the client on this machine;
rem remove.cmd deletes it.
mkdir C:\Users\Public\utsushi-check
copy /y rfb-measure.exe C:\Users\Public\utsushi-check\ >nul
copy /y check.ps1 C:\Users\Public\utsushi-check\ >nul
copy /y check.cmd C:\Users\Public\utsushi-check\ >nul
>C:\Users\Public\utsushi-check\vncpw echo %VNCPW%

sc.exe create utsushi binPath= "\"C:\Program Files\utsushi\utsushi.exe\" service --config C:\ProgramData\utsushi\utsushi.toml --log C:\ProgramData\utsushi\utsushi.log" start= demand
reg add HKLM\SYSTEM\CurrentControlSet\Services\utsushi /v Environment /t REG_MULTI_SZ /d UTSUSHI_LOG=debug /f >nul
netsh advfirewall firewall add rule name="utsushi P5" dir=in action=allow protocol=TCP localport=5900 profile=private program="C:\Program Files\utsushi\utsushi.exe"
sc.exe start utsushi

echo.
echo Now the throwaway account utsushitest. Invent a password of small letters and digits.
net user utsushitest * /add
rem The group of the administrators, by its number: its name depends on the language.
powershell -NoProfile -Command "Add-LocalGroupMember -SID S-1-5-32-544 -Member utsushitest"

echo.
timeout /t 3 >nul
findstr /c:"listening" C:\ProgramData\utsushi\utsushi.log
ipconfig | findstr IPv4
echo.
echo The line above with "listening" must be there. Note the address for TigerVNC.
echo Next: sign out, sign in as utsushitest, set the highest resolution, and run
echo C:\Users\Public\utsushi-check\check.cmd
pause
