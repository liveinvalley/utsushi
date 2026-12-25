# P2 service test procedure

For the Owner, stage 5 of the [P2 instruction](../instructions/p2.md). It runs on platform B (Windows 11 arm64, Adreno) and platform A (Windows 11 Pro x64, Intel), with the service installed as LocalSystem. Do B first, then A.

So far only the CI check has run (P2 stage 4 report). On the GitHub runners the service started its helper in the console session, a frame arrived, the pointer moved, and a killed and a frozen helper were each replaced with the connection kept. If a step does not work as written, note what happened and go on.

## Test plan

The checks test the **service**: that one connection survives what the console session goes through, and that the client can operate each screen. Each check is there for what only real hardware and a real session show; the rest is covered by CI and the stage 3 tests.

| # | Check | B | A | What it adds |
|---|---|---|---|---|
| 1 | Lock, unlock | ✓ | ✓ | Capture and input on the secure desktop, by the product, on each GPU. A's Intel console has not been through this as LocalSystem. Design §17 item 8: the log line on black first pictures. |
| 2 | UAC prompt | ✓ | ✓ | As 1, for the UAC desktop. |
| 3 | Sign out, sign in (TigerVNC and Guacamole) | ✓ | — | A new session, a new helper, a new section. Guacamole shows whether the gateway keeps a connection through the longest gap. |
| 4 | Switch user and back | ✓ | — | The console session changes without a sign-out. Skip if there is no second account. |
| 5 | End the helper in Task Manager | ✓ | — | Helper death on real hardware: back-off, `ReleaseAll`, full update. |
| 6 | Resolution change | ✓ | — | A section handed over to a running helper on a real mode change. |
| 7 | GDI fallback | — | ✓ | The GDI fallback, which no real machine has run in product code. |
| 8 | Restart, connect at the logon screen | ✓ | — | The helper in a session with nobody signed in, started at boot. |

The client is the TigerVNC viewer; Guacamole joins in check 3 only. The console session runs at 1920×1080 or less (P1 stage 7, B-5).

**Pass, for every check:**

- the client shows the screen and operates it, as you see it;
- the log shows the same connection id before and after (the `connection{id=…}` at the start of its lines);
- the log has no `closing` line for that connection.

## 0. Before you start

- The client device is set up as in the P1 procedure, [sections 1 and 3](../p1/client-test-procedure.md#1-client-device-once): Docker with Guacamole, and the TigerVNC viewer. In `home\user-mapping.xml` the connection can keep its P1 name; the new example calls it `utsushi`.
- VNC is not encrypted: what you type travels in clear text over the network, **including the Windows password you type at the lock and logon screens**. Use a home network. If you would rather not send your real password, add a local test account for these checks and sign in with it.
- The executables are unsigned. If Smart App Control blocks them, note that and stop on that machine; do not switch Smart App Control off.
- Win+L on a Windows client device locks the client device itself: Windows does not pass it to any program. Lock the tested machine from its Start menu instead (check 1).

## 1. Install on the tested machine

1. Set the network to **Private** (Settings → Network & internet → the connection → Network profile type). With Public, the firewall rule does not apply.
2. Record the machine: edition, version and build (`winver`); the GPU (Task Manager → Performance); resolution and scaling; keyboard layout.
3. Download the service for the machine's architecture: CI artefact `utsushi-x64` or `utsushi-arm64` of the newest successful run on `main`, for example in the devcontainer `gh run download <run id> --name utsushi-arm64 --dir p2-arm64`. It holds `utsushi.exe` and `utsushi-helper.exe`. Copy both to the `Downloads` folder of the tested machine.
4. Open **Command Prompt as administrator** and paste, with `test1234` replaced by a test VNC password of up to 8 characters (no space before `>`):

   ```
   mkdir "C:\Program Files\utsushi"
   copy "%USERPROFILE%\Downloads\utsushi.exe" "C:\Program Files\utsushi\"
   copy "%USERPROFILE%\Downloads\utsushi-helper.exe" "C:\Program Files\utsushi\"
   mkdir C:\ProgramData\utsushi
   icacls C:\ProgramData\utsushi /inheritance:r /grant:r *S-1-5-32-544:(OI)(CI)F *S-1-5-18:(OI)(CI)F
   echo test1234>C:\ProgramData\utsushi\password.txt
   icacls C:\ProgramData\utsushi\password.txt
   ```

   The folder, and so the password file and the log in it, is open to Administrators (`S-1-5-32-544`) and SYSTEM (`S-1-5-18`) only. The last line must list exactly those two, as `BUILTIN\Administrators:(I)(F)` and `NT AUTHORITY\SYSTEM:(I)(F)` (names in the system's language).
5. Create the service and the firewall rule:

   ```
   sc.exe create utsushi binPath= "\"C:\Program Files\utsushi\utsushi.exe\" service --bind 0.0.0.0:5900 --password-file C:\ProgramData\utsushi\password.txt --log C:\ProgramData\utsushi\utsushi.log" start= demand
   netsh advfirewall firewall add rule name="utsushi P2" dir=in action=allow protocol=TCP localport=5900 profile=private program="C:\Program Files\utsushi\utsushi.exe"
   ```

   The first prints `[SC] CreateService SUCCESS`, the second `Ok.`. The space after `binPath=` and `start=` is required.
6. Start it and look at the log:

   ```
   sc.exe start utsushi
   sc.exe query utsushi
   powershell -c "Get-Content C:\ProgramData\utsushi\utsushi.log -Wait -Tail 30"
   ```

   `sc query` shows `STATE : 4 RUNNING`. The log shows, in this order:

   - `utsushi service starting`, then `listening`, then `running`;
   - `following the console session console=Some(<n>)`;
   - `helper started helper=1 session=<n> pid=…`;
   - `helper hello`, `helper started` (from the helper), `screen size`, `new section generation=1`, `section mapped`;
   - `first picture after creating the duplication … black=…`.

   Leave this window open: it shows the log as it grows. Every 10 s the network side logs `last 10 s` and the helper `capture summary`.
7. `ipconfig`: the `IPv4 Address` of the adapter in use, below `<ip>`. Point the client device at it (P1 procedure, section 3).

Connect with TigerVNC to `<ip>:5900` and leave it connected through checks 1 to 7. The log shows `connected`, `client protocol version`, `authenticated` under one `connection{id=<c>}`: note `<c>`.

## 2. The checks

For each check, note the time, then do the steps from the TigerVNC window. Afterwards copy the log lines from the noted time on into the results (section 4). The lines named under "Log" decide the check together with the pass rule above.

### Check 1: lock and unlock (B, A)

1. In the TigerVNC window: Start → your account picture → **Lock**. The lock screen appears in the viewer.
2. Click into it or press Space; the password or PIN field appears. Type the password (or PIN) in the viewer and press Enter. The desktop returns.

Log:

- `helper desktop switched desktop=Winlogon`, later `desktop=Default`;
- one `first picture after creating the duplication` line for each switch, with `black=true` or `black=false`. Note what you saw in the viewer at that moment (black, or the lock screen). This is the measurement of design §17 item 8.

### Check 2: UAC prompt (B, A)

1. In the viewer: Start, type `cmd`, right-click Command Prompt → **Run as administrator**. The UAC prompt appears in the viewer (the desktop behind it dimmed).
2. Click **Yes** in the viewer. The administrator Command Prompt opens; type `exit` in it.

If the prompt does not appear dimmed, UAC is set not to use the secure desktop; note that.

Log: `helper desktop switched desktop=Winlogon`, then `desktop=Default`, with a `first picture after creating the duplication` line for each.

### Check 3: sign out and sign in (B; TigerVNC and Guacamole)

1. Connect Guacamole too (`http://localhost:8080/guacamole/` on the client device). Note its connection id `<g>` (the second `connected` line).
2. In TigerVNC: Start → your account picture → **Sign out**. Wait for the logon screen in both clients. It can take a while; note how long.
3. Sign in again from TigerVNC.

Log:

- `session change event="logoff" session=<n>`;
- `helper exited …`, before or after the `logoff` line. If it says `counts_toward_back_off=true`, then `the last exits do not count …` follows, with `next_delay_s` as it was before the sign-out;
- `the console session is signing out: no helper is started in it`, and after it no `helper started` with `session=<n>`;
- `console session console=Some(<m>)`, and within 1 s of it `helper started … session=<m>`, a `new section`, and later `session change event="logon"`.

Pass for both connections, `<c>` and `<g>`. Disconnect Guacamole afterwards.

### Check 4: switch user (B; skip without a second account)

1. In the viewer: Start → your account picture → the other account (Switch user). Sign in as that account from the viewer.
2. Switch back the same way and sign in as yourself.

Log: `session change event="console disconnect"` and `"console connect"` with the sessions involved; `helper exited … cause=Some(ConsoleChanged)` and `helper started` for each change.

### Check 5: end the helper (B)

1. In the viewer, open Task Manager as administrator: Start, type `taskmgr`, right-click → Run as administrator, Yes.
2. Details → select `utsushi-helper.exe`. Press **Delete**, then, in the question that follows, press **Enter** and hold it a moment: the helper ends while the key is down.
3. The picture may stop for a second, then continues. Click somewhere and type a few letters into a text field: no key or button is stuck.

Log:

- `helper process exited … code=0x1` and `helper exited … counts_toward_back_off=true next_delay_s=…`;
- `helper started helper=<k+1>` about 1 s later (more if there were exits shortly before);
- `release all on the new helper: what the last one held keys=<n> buttons=<mask>`, if a key was down at the end (step 2 means it to be). No menu opens (F16).

### Check 6: resolution change (B)

1. In the viewer: Settings → System → Display → Display resolution: choose another one, then **Keep changes**.
2. Change it back.

Log, for each change: `screen size width=… height=…` and `new section generation=… width=… height=…`. TigerVNC resizes its window. Pass as above: no `closing` line.

### Check 7: GDI fallback (A)

The P0 probe is needed: CI artefact `utsushi-probe-x64`, copied as in the [P0 procedure](../p0/hardware-test-procedure.md#1-install), and `set P="C:\Program Files\utsushi-probe\utsushi-probe.exe"` in a Command Prompt **not** as administrator (the probes run as you, in the console session).

1. Disconnect TigerVNC. Wait 15 s: the helper stops capturing (`capture paused`).
2. Start four other users of desktop duplication; they end by themselves after 60 s:

   ```
   for /l %i in (1,1,4) do start "" /min %P% dup --duration 60 --label p2-check7
   ```

3. Connect TigerVNC at once. The picture comes, more slowly. Move a window.
4. Wait until the probes have ended (their windows close), and 5 s more. The picture is smooth again.

Log: `capture back end backend="gdi"` and `helper capture backend backend=Gdi`; after the probes end, `backend="dxgi"` within 5 s. For this check the pass rule applies from the connection of step 3 on.

### Check 8: restart, connect at the logon screen (B)

1. In an administrator Command Prompt: `sc.exe config utsushi start= auto`.
2. Restart the machine. Do not sign in at it.
3. As soon as the machine is up, connect TigerVNC. The logon screen appears. Sign in from the viewer.

Log (a new part of the log begins with `utsushi service starting`):

- `following the console session console=Some(<n>)`, `helper started`, `helper desktop switched desktop=Winlogon`;
- `connected` and `authenticated` for the new connection;
- after the sign-in, `session change event="logon"` and `desktop=Default`, with the same connection id.

Then `sc.exe config utsushi start= demand`.

## 3. Remove

In an administrator Command Prompt:

```
sc.exe stop utsushi
sc.exe delete utsushi
netsh advfirewall firewall delete rule name="utsushi P2"
```

`sc stop` ends the helper too: Task Manager shows no `utsushi-helper.exe` afterwards. Copy `C:\ProgramData\utsushi\utsushi.log` (as administrator) to hand it over, then delete `C:\ProgramData\utsushi` and `C:\Program Files\utsushi`.

## 4. Results

Hand over, per platform, the results below and `utsushi.log`. The Implementer puts them into `docs/p2/results/<P>/`. The log holds the machine's and the accounts' names; say if they are to be removed first.

```
# P2 service tests, platform <A or B>

Machine: … (edition, build, x64/arm64, GPU, resolution and scaling, keyboard layout) · date: … · utsushi from CI run …
Client device: OS; TigerVNC viewer …; Guacamole 1.6.0 (check 3)
Connection id(s): <c> …

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time) | Notes |
|---|---|---|---|---|---|
| 1 | Lock, unlock | | | desktop switched …; black=… | what the viewer showed at each first picture |
| 2 | UAC prompt | | | desktop switched … | dimmed: yes/no |
| 3 | Sign out, sign in | TigerVNC: · Guacamole: | <c>: · <g>: | logoff …; helper exited … cause=…; helper started session=… | time to the logon screen |
| 4 | Switch user | | | console disconnect/connect …; helper started … | skipped? |
| 5 | End the helper | | | helper exited … counts_toward_back_off=…; release all … | stuck key or button? |
| 6 | Resolution change | | | new section … width= height= | |
| 7 | GDI fallback | | | backend=gdi …; backend=dxgi … (seconds after the probes ended) | |
| 8 | Restart, logon screen | | | following …; helper started …; logon … | |

Notes (anything unusual: a black picture that stayed, a slow switch, an error line):
```

## 5. Recheck on B after the fixes

Only checks 3 and 5, on platform B, with a build of `main` that has the fixes F3 to F25 and runs the verified code of `utsushi-os` (pull requests #48 to #54). The other checks are not repeated: they passed, and this recheck goes through much of what they showed again by itself (starts, the logon screen and the UAC prompt on the secure desktop, new sections).

| Step | What it adds |
|---|---|
| Check 3, TigerVNC only | The sign-out procedure decided after the first run (os-constraints §2.4: F3, F15) has run only in tests. The real order of the logoff, the helper's death and the console change cannot be made in CI. Guacamole passed the first time and has not changed, so it is left out. |
| Check 5, with Shift held | Whether a real Windows opens no menu when the next helper releases what the last one held (F16). |
| The log of the start | Two values not measured so far (assumption A2): the limit flags of the service's own job, and whether a new helper is in a job before the service assigns it to one. |

Do them in this order: check 5 raises the restart delay on purpose, and check 3 is about that delay not rising.

### 5.1 Install the new build

1. Download `utsushi-arm64` of the newest successful CI run on `main` (section 1, step 3), and note the run's number. Copy both executables to the `Downloads` folder of B.
2. If utsushi is still installed there, open **Command Prompt as administrator** and paste:

   ```
   sc.exe stop utsushi
   timeout /t 5
   copy /y "%USERPROFILE%\Downloads\utsushi.exe" "C:\Program Files\utsushi\"
   copy /y "%USERPROFILE%\Downloads\utsushi-helper.exe" "C:\Program Files\utsushi\"
   sc.exe start utsushi
   ```

   Each `copy` says that 1 file was copied. If one says the file is in use, wait a few seconds and paste the last three lines again. If utsushi was removed, do section 1 from step 1 instead.
3. Look at the log (section 1, step 6). After the last `utsushi service starting` there is `service process job in_job=…`, with `limit_flags=…` if it is `true`, and before `helper started` the line `helper created, before it joins its job in_job=…`. Nothing to judge: they are read from the log afterwards.
4. Connect TigerVNC to `<ip>:5900`. Note the connection id `<c>`. Wait one minute: the restart delay is then at its lowest, 1 s.

### 5.2 Check 3 again: sign out and sign in

1. Note the time. In TigerVNC: Start → your account picture → **Sign out**.
2. Wait for the logon screen in the viewer, and note roughly how long it took. Sign in from the viewer. The desktop appears.
3. Do steps 1 and 2 once more. The order in which Windows reports a sign-out can differ from one time to the next; that order is what the fix is about.

Pass, for each of the two sign-outs (`<n>` is the session that ends, `<m>` the new one):

- the viewer shows the logon screen and then the desktop, on the same connection, without a `closing` line;
- after `session change event="logoff" session=<n>` there is no `helper started` with `session=<n>`;
- `helper started … session=<m>` comes within 1 s of the line `console session console=Some(<m>)`;
- the last `next_delay_s` before the new helper starts is the one from before the sign-out (`next_delay_s=1`). It may be higher in between, if the line `the last exits do not count …` follows.

### 5.3 Check 5 again: end the helper with Shift held

1. In the viewer, open Notepad and type a few letters. Then open **Command Prompt as administrator** (Yes at the UAC prompt) and type, without Enter:

   ```
   timeout /t 8 & taskkill /f /im utsushi-helper.exe
   ```

2. Press Enter. Within the 8 seconds click into Notepad's text, leave the pointer over it, then press the **left Shift** key (holding the right one for 8 seconds makes Windows offer Filter Keys) and keep it down until the picture has stopped and come back.
3. Release Shift. Look first, before clicking: **is a menu open?** Then type `abc`: it comes in lower case. Click in the text and select a word with the mouse: no button is stuck.

Pass:

- no menu opened, and `abc` is in lower case;
- `helper process exited … code=0x1`, then about 1 s later `helper started`, then `release all on the new helper: what the last one held keys=1 buttons=0`;
- the same connection, without a `closing` line.

If the `release all` line is missing, Shift was not down when the helper ended: wait one minute and do the check again.

### 5.4 Hand over

1. In the administrator Command Prompt:

   ```
   copy /y C:\ProgramData\utsushi\utsushi.log "%USERPROFILE%\Downloads\utsushi-part6.log"
   ```

2. Hand over that file and these lines. The log is judged by the Implementer; it holds the machine's and the accounts' names, so say if they are to be removed first.

   ```
   utsushi from CI run: …        date: …
   Windows build (winver): …     resolution: …
   Check 3, first sign-out:  time …  logon screen after … s   desktop back: yes/no
   Check 3, second sign-out: time …  logon screen after … s   desktop back: yes/no
   Check 5: time …  menu opened: yes/no   abc in lower case: yes/no   button stuck: yes/no
   Anything unusual: …
   ```

3. Remove utsushi as in section 3, unless you want to keep it.
