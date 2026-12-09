# P0 hardware test procedure

For the Owner, stage 5. Do sections 1 to 7 on every platform (A: Windows 11 x64, B: Windows 11 arm64, C: Windows Server 2025 on EC2, D: Windows 11 26H1 arm64). Section 6 replaces parts of sections 3 and 5 on platform C. Platform D is on hold: the Owner has no such machine (decided 2026-12-07).

Only the smoke test in CI has been run so far. The steps that need RDP, UAC, sign-out or EC2 have not been tried. If a step does not work as written, note what happened and go on.

## 0. Before you start

- The probe saves **screenshots** to `C:\ProgramData\utsushi-probe`, where every user of the machine can read them. Close private windows first. Section 7 deletes them.
- Save your work: the tests sign you out.
- The tests type `utsushi` into the active window. They never press Enter.
- Switch the Japanese IME off (direct input) for test 10.
- For the RDP tests you need a second device with the Microsoft RDP client and, on the tested machine, Remote Desktop switched on.
- The executable is unsigned. If Smart App Control blocks it, note that and skip the machine; do not switch Smart App Control off just for this test, because it may not be possible to switch it on again.

## 1. Install

1. Download the probe, for example in the devcontainer. Use the newest successful CI run on `main`:

   ```
   gh run list --workflow CI --branch main --limit 3
   gh run download <run id> --name utsushi-probe-x64 --dir probe-x64
   gh run download <run id> --name utsushi-probe-arm64 --dir probe-arm64
   ```

2. Copy the `utsushi-probe.exe` for the machine's architecture to the `Downloads` folder of the Windows machine.
3. Open **Command Prompt** (not PowerShell) with **Run as administrator**. If you elevate with a different account, adjust the `Downloads` path. Paste:

   ```
   mkdir "C:\Program Files\utsushi-probe"
   copy "%USERPROFILE%\Downloads\utsushi-probe.exe" "C:\Program Files\utsushi-probe\"
   "C:\Program Files\utsushi-probe\utsushi-probe.exe" service-install
   ```

   The output must contain `service_installed`.

## 2. How to run a test

Paste this into every new administrator Command Prompt:

```
set P="C:\Program Files\utsushi-probe\utsushi-probe.exe"
set RUN=sc start UtsushiProbe launch
```

- `%RUN% ... -- dup ...` starts the capture as LocalSystem inside the chosen session. It has no window. `sc` returns at once; the capture runs for `--duration` seconds.
- Only one test can run at a time. If `sc` prints error **1056**, the previous one is still running: wait and repeat the command. `sc stop UtsushiProbe` ends a test early.
- `--session console` is the session on the physical screen. `--session rdp` is the only active RDP session.
- `--delay <s>` waits before the test starts, to give you time to sign out or lock.
- Do every test twice: once with `dup`, once with `gdi`. The commands below show both.
- Keep the labels as written; the summary uses them.
- After each test write down what you saw: anything unusual, and for `sas` whether the secure attention screen appeared.

## 3. Console session

Sit at the machine, signed in, with no RDP connection. On platform C use section 6 instead.

**Machine data**

```
%RUN% --session console -- enum --label console
```

**Test 1: normal desktop.** Leave the machine alone for 20 s, then move a window, scroll a long page and play a video.

```
%RUN% --session console -- dup --duration 60 --snap 10 --label console-1
%RUN% --session console -- gdi --duration 60 --snap 10 --label console-1
```

**Test 2: lock.** After 10 s press Win+L. Wait 15 s. Press a key, so that the PIN or password box appears. Wait 10 s. Unlock.

```
%RUN% --session console -- dup --duration 60 --snap 5 --label console-2
%RUN% --session console -- gdi --duration 60 --snap 5 --label console-2
```

**Test 3: UAC.** After 10 s start any program with **Run as administrator**. Leave the prompt open for 15 s, then choose **No**. The screen must go dark behind the prompt; if it does not, the UAC setting is not the default, so note it.

```
%RUN% --session console -- dup --duration 45 --snap 5 --label console-3
%RUN% --session console -- gdi --duration 45 --snap 5 --label console-3
```

**Test 4a: does the process survive sign-out?** After 10 s sign out. Wait until 60 s have passed, then sign in again.

```
%RUN% --session console -- dup --duration 90 --snap 5 --label console-4a
%RUN% --session console -- gdi --duration 90 --snap 5 --label console-4a
```

**Test 4b: logon screen, then sign-in.** Sign out at once. After 60 s sign in again.

```
%RUN% --session console --delay 30 -- dup --duration 90 --snap 5 --label console-4b
%RUN% --session console --delay 30 -- gdi --duration 90 --snap 5 --label console-4b
```

**Test 5: resolution change.** After 10 s change the resolution in Settings > System > Display. After another 15 s change it back.

```
%RUN% --session console -- dup --duration 60 --snap 5 --label console-5
%RUN% --session console -- gdi --duration 60 --snap 5 --label console-5
```

**Test 8: other users of desktop duplication.** Windows limits how many processes per session may duplicate the desktop. This starts four more; their windows close by themselves. Then repeat with a screen-sharing program (Teams, OBS) instead of the first line, and label `console-8-app`.

```
for /l %i in (1,1,4) do start "" /min %P% dup --duration 60 --label console-8-other
%RUN% --session console -- dup --duration 30 --label console-8
```

**Test 9: secure attention sequence.** First note the present policy value ("unable to find" means not set):

```
reg query HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System /v SoftwareSASGeneration
```

Policy off. Watch the screen for 10 s. Does the Ctrl+Alt+Del screen appear? If it does, wait 5 s before you close it with Esc: the probe checks the screen 3 s after the call.

```
reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System /v SoftwareSASGeneration /t REG_DWORD /d 0 /f
sc start UtsushiProbe sas --session console --delay 5
```

Policy on for services. Same question.

```
reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System /v SoftwareSASGeneration /t REG_DWORD /d 1 /f
sc start UtsushiProbe sas --session console --delay 5
```

Then set the policy to 3 (`/d 3`) and repeat the second command three times: as it is, with `--token system-ui` and with `--token helper-user` at the end. (In CI these three work with policy 3.) Then run the command with `--token helper-user` once more with `--delay 20` and lock the screen in the meantime; only this way also reaches an RDP session. The log also records the input desktop before and after each call.

In an RDP session, note for each command **which** screen changed: the RDP session or the physical one.

Restore the old value. If it was not set:

```
reg delete HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System /v SoftwareSASGeneration /f
```

**Test 10: input.** Desktop: open Notepad and click into it within 5 s. `utsushi` must appear, and the pointer must move in a square around the centre of the screen.

```
%RUN% --session console -- input-test --label console-10-desktop
```

Lock screen: lock at once and press a key, so that the password box is active. Seven dots must appear. A PIN box may refuse letters: switch to the password, or note "PIN only". Do not touch the mouse or touchpad. Delete them before you sign in.

```
%RUN% --session console --delay 20 -- input-test --label console-10-lock
```

## 4. Sessions during RDP (test 6)

Do this while signed in at the console. The service runs the watcher in the console session.

1. Start:

   ```
   %RUN% --session console -- sessions --watch --duration 240 --label console-6
   ```

2. Connect with RDP from the second device, as the same user. Wait 20 s. Note what the physical screen shows.
3. Disconnect (close the RDP window). Wait 20 s. Note what the physical screen shows.
4. Connect again. Wait 20 s. Disconnect. Sign in at the physical screen.

## 5. RDP session

Connect with RDP and open an administrator Command Prompt inside the RDP session. Paste the two `set` lines of section 2 again.

1. Repeat the machine data and tests 1, 2, 3, 4a, 5, 8, 9 and 10 of section 3 with `--session rdp` instead of `--session console`, and labels that start with `rdp-` instead of `console-`. Changes:
   - Test 2: lock with the Start menu or Ctrl+Alt+End. Windows may disconnect the RDP session when you lock it; note if it does.
   - Test 4a: the RDP window closes when you sign out. Connect again after 60 s. There is no test 4b.
   - Test 5: resize the RDP window, or leave full screen, instead of using Settings.
   - Tests 9 and 10, lock screen: skip them if locking disconnects the session.
2. **Test 6: disconnect and reconnect.** After 10 s close the RDP window. After another 20 s connect again.

   ```
   %RUN% --session rdp -- dup --duration 90 --snap 5 --label rdp-6
   %RUN% --session rdp -- gdi --duration 90 --snap 5 --label rdp-6
   ```

3. **Test 7: minimised client.** Play a video in the session. After 10 s minimise the RDP window. After another 20 s restore it.

   ```
   %RUN% --session rdp -- dup --duration 60 --snap 5 --label rdp-7
   %RUN% --session rdp -- gdi --duration 60 --snap 5 --label rdp-7
   ```

## 6. Platform C (EC2)

There is no physical screen. **Actions > Monitor and troubleshoot > Get instance screenshot** in the EC2 console shows the console session. Use a test user who is a member of Administrators, **not** the built-in `Administrator`: that account gets no UAC prompts by default.

1. Do section 1 over RDP as the test user.
2. **Console with nobody signed in** (the normal state of a server):

   ```
   %RUN% --session console -- enum --label console
   %RUN% --session console -- dup --duration 30 --snap 5 --label console-1-logon
   %RUN% --session console -- gdi --duration 30 --snap 5 --label console-1-logon
   ```

3. **Console, normal desktop, UAC and lock.** `tscon` moves your RDP session to the console. The console then stays **unlocked** until the last step locks it. Open a second, **normal** Command Prompt (not as administrator) and paste this line there. It raises a UAC prompt after 50 s and locks the session after 110 s:

   ```
   timeout /t 50 /nobreak & start "" powershell -NoProfile -Command "Start-Process cmd -Verb RunAs" & timeout /t 60 /nobreak & rundll32.exe user32.dll,LockWorkStation
   ```

   Within 10 s paste this into the administrator window. The RDP window closes:

   ```
   %RUN% --session console --delay 20 -- dup --duration 180 --snap 5 --label console-123
   powershell -NoProfile -Command "tscon (Get-Process -Id $PID).SessionId /dest:console"
   ```

   If the UAC prompt is still open when the lock is due, Windows may not lock. Take an instance screenshot after 2 minutes to see. Connect again after 4 minutes, and choose **No** if the prompt is still there. Make sure that the session is locked or connected by RDP before you leave the machine. Repeat with `gdi` instead of `dup`.
4. Test 9 for the console: run the `sas` commands of section 3 over RDP and take an instance screenshot after each.
5. Do section 5. Connecting with RDP opens a separate session on a server, so also do section 4 from inside an RDP session with this command, then disconnect and reconnect:

   ```
   %RUN% --session console -- sessions --watch --duration 240 --label console-6
   ```

## 7. Collect and clean up

1. Copy the whole folder `C:\ProgramData\utsushi-probe` to a private place, in a folder named after the platform, for example `A`.
2. Look at the PNG files. Their names contain the desktop (`Default`, `Winlogon`). For every test note "picture correct?" in the matrix. A few black or half-drawn pictures right after a switch are normal; a picture that stays black is a result.
3. Remove the probe, in an administrator Command Prompt:

   ```
   "C:\Program Files\utsushi-probe\utsushi-probe.exe" service-uninstall
   rmdir /s /q "C:\Program Files\utsushi-probe"
   rmdir /s /q "C:\ProgramData\utsushi-probe"
   ```

   Check that `SoftwareSASGeneration` has its old value (test 9).
4. In the devcontainer, put the folders outside the repository or in an ignored place, then:

   ```
   mkdir -p docs/p0/results/A
   scripts/summarise-probe-logs.py <path>/A > docs/p0/results/A/summary.md
   ```

5. Fill in a copy of the table in [matrix.md](matrix.md) as `docs/p0/results/A/matrix.md` and commit both files. **Do not commit** the PNG files or the raw logs: the logs contain user and computer names.
