@echo off
rem Check 6 of the P5 tests: takes away what install.cmd put there, and leaves the log
rem and the result in the Downloads folder. Run as administrator, signed in as yourself.
setlocal
net session >nul 2>&1
if errorlevel 1 (echo Run this as administrator. & pause & exit /b 1)
sc.exe stop utsushi
timeout /t 5 >nul
copy /y C:\ProgramData\utsushi\utsushi.log "%USERPROFILE%\Downloads\utsushi-p5.log"
copy /y C:\Users\Public\utsushi-check\result.txt "%USERPROFILE%\Downloads\utsushi-p5-result.txt"
sc.exe delete utsushi
netsh advfirewall firewall delete rule name="utsushi P5"
rmdir /s /q C:\ProgramData\utsushi
rmdir /s /q "C:\Program Files\utsushi"
rmdir /s /q C:\Users\Public\utsushi-check
net user utsushitest /delete
echo.
echo Hand over utsushi-p5.log and utsushi-p5-result.txt from the Downloads folder.
echo The folder of utsushitest stays in C:\Users: Settings, System, About, Advanced
echo system settings, User Profiles removes it.
pause
