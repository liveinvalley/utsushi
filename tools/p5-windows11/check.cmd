@echo off
rem Check 6 of the P5 tests: run as utsushitest, by a double click, not as administrator.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0check.ps1"
pause
