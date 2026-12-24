# P2 service tests, platform B

Machine: Dell XPS 13, arm64, Qualcomm Adreno X1-85, Windows 11 Pro 26H2, build 26300.1625.1. The resolution was 2880×1800 at the first start, 1366×768 from before 10:17 (set by the Owner), then 1600×900 from 10:59:18 (check 6). Scaling 125 % at 2880×1800 (at the two lower resolutions it was not noted); keyboard layout Japanese (106/109 keys). Edition, build, scaling and layout as in P1 stage 6, confirmed by the Owner. · date: 2026-12-24
Client device: Windows 11 Pro 26H2 (192.168.1.6), JIS keyboard; TigerVNC viewer 1.16.2; Guacamole 1.6.0 (guacd 1.6.0). As in P1 stage 6, confirmed by the Owner.

Times in the tables are UTC, as in the log ([utsushi.log](utsushi.log)). The Owner's times are local (UTC+9).

The log has four parts, one for each `utsushi service starting`:

| Part | From | utsushi from | Checks | Connection ids |
|---|---|---|---|---|
| 1 | 10:02:03 | the stage 4 build, before the job fix of pull request #35 | 1, 2, and the first try of 3 | 1 TigerVNC; 2 Guacamole (from 10:24:00) |
| 2 | 10:53:46 | CI run 51567213158 (with #35) | 5, 6 | 1 Guacamole; 2 TigerVNC |
| 3 | 11:54:45 | CI run 51578268316 (with #40: F1, F2 and the measurement lines) | 3, 4, and the start of 8 | 1 closed during the handshake; 2 TigerVNC; 3 Guacamole |
| 4 | 12:04:46 | CI run 51578268316 | 8 | 1 TigerVNC |
| 5 | 12:19:36 | CI run 51578268316 | 5 again, twice | 1 TigerVNC |

Connection ids start again at 1 in each part.

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time, UTC) | Notes |
|---|---|---|---|---|---|
| 1 | Lock, unlock | yes (19:18, 19:19, 19:21 local) | yes: part 1, id 1 | Three cycles, at 10:18:37, 10:19:11, 10:21:29. Each: `lock`; `desktop=Winlogon` **`black=true`**; 0.13 to 0.17 s later `desktop=Default` (lock screen) `black=false`; `desktop=Winlogon` (password) `black=false`; `unlock`; `desktop=Default` `black=false` | The viewer showed the lock screen. See note 6. |
| 2 | UAC prompt | yes (19:22 local) | yes: part 1, id 1 | 10:22:36.9 `desktop=Winlogon` `black=false`; 10:22:38.1 the input thread on `Winlogon` (the click on Yes); 10:22:39.3 `desktop=Default` `black=false` | On the secure desktop (the switch to `Winlogon`). |
| 3 (first try) | Sign out, sign in | no | part 1: ids 1 and 2 kept, no picture | 10:26:28 helper 1 exits (`0x40010004`); 10:26:30 `logoff` session 1; from 10:26:31, every 30 s until the stop at 10:52:50: `starting the helper failed: アクセスが拒否されました。 (os error 5)` (access denied) | The bug that pull request #35 fixed: one job for all helpers. |
| 3 | Sign out, sign in | TigerVNC: yes · Guacamole: yes (20:59 local) | part 3: id 2 (TigerVNC): yes · id 3 (Guacamole): yes, until its `closed` at 12:01:31 | 12:00:01.4 the sign-out begins (`ACCESS_LOST`, `Winlogon`); helpers 5, 6 and 7 end (see note 3); 12:00:03.0 `logoff` session 2; 12:00:04.52 `console session console=Some(5) previous=Some(2)`; 12:00:04.54 `helper started helper=8 session=5`; 12:00:04.61 `desktop=Winlogon` `black=false`, `new section generation=6`; 12:00:44.8 `logon` session 5; 12:00:47.2 `desktop=Default` | Time to the logon screen: 3.2 s in the log (the Owner: about 4 s). |
| 4 | Switch user | yes (21:01 local) | yes: part 3, id 2 | Away: 12:01:48.32 `console=None previous=Some(5)`, `terminating the helper helper=8`, `cause=Some(ConsoleChanged)`, `counts_toward_back_off=false`; 12:01:48.81 `console=Some(4)`, `helper started helper=9 session=4`; 12:02:08.2 `logon` session 4. Back: 12:02:22.28 `console=None`, helper 9 ended the same way; 12:02:22.42 `console=Some(5)`; 12:02:22.64 `helper started helper=10 session=5`; 12:02:33.5 `unlock` session 5 | A new helper 0.5 s and 0.4 s after the console left. Session 4 was made at 11:57:42 (note 8). Just before each switch: `input was refused` and `DXGI_ERROR_NOT_FOUND` (output not present), once each. |
| 5 | End the helper | yes (19:57 local) | yes: part 2, ids 1 and 2 | 10:57:43.62 `helper process exited helper=1 … code=0x1`, `counts_toward_back_off=true … next_delay_s=2`; 10:57:44.65 `helper started helper=2` (1.0 s); 10:57:44.85 `new section generation=2` | No stuck key or button. **No `release all` line** (note 7). Done again in part 5. |
| 5 (again) | End the helper, with Shift held | yes (21:22 local) | yes: part 5, id 1 | First try: 12:22:07.40 `helper process exited helper=1 … code=0x1`; 12:22:08.42 `helper started helper=2`, at once **`release all on the new helper`**. Second try: 12:22:47.40 helper 2 exits (`code=0x1`, `next_delay_s=4`); 12:22:49.43 `helper started helper=3`, at once **`release all on the new helper`**; each with `hello`, a new duplication and a new section | Ended by `timeout /t 5 & taskkill /f /im utsushi-helper.exe` while Shift was held in Notepad. Afterwards `abc` came in lower case: Shift was released. But **Notepad's context menu opened** (F16, note 11); the Owner's photo of the second try, before typing `abc`: [check-5-retry.jpg](check-5-retry.jpg). The log of part 5, to 12:22:50: [utsushi-part5.log](utsushi-part5.log). 12:21:05 to 12:21:08 is the UAC prompt of the administrator Command Prompt. |
| 6 | Resolution change | yes (19:59 local) | yes: part 2, ids 1 and 2 | 10:59:18.65 `ACCESS_LOST`; `screen size width=1600 height=900`; `new section generation=3 width=1600 height=900`; `frame size changed` | 1366×768 → 1600×900. The change back was not made. |
| 8 | Restart, logon screen | yes (21:05 local) | yes: part 4, id 1 | Part 3 ends: 12:04:02 helper 10 exits (`0x40010004`); 12:04:03.2 `logoff` session 5; 12:04:05.8 `stopping`, `helper exited after shutdown … code=0x0`, `stopped`. Part 4: 12:04:46.98 `utsushi service starting`; 12:04:47.01 `running`, then `console session console=Some(1)`; 12:04:47.02 `helper started helper=1 session=1`; 12:04:48.57 `desktop=Winlogon` **`black=true`**; 12:04:48.61 `lock` session 1; 12:04:54.0 `connected`, 12:04:58.1 `authenticated`; 12:04:58.1 `desktop=Default` (lock screen); 12:05:03.6 `desktop=Winlogon` (password); 12:05:09.7 `unlock` session 1 | `unlock`, not `logon`: see note 9. |

Notes:

1. **A2 does not hold on B: the service process is in a job.**
   - `service process job in_job=true` at both starts with this build: by `sc.exe start` (11:54:45) and at boot (12:04:47). In CI it is `false`.
   - Every helper start still worked: 11 in part 3, in sessions 2 to 5, and the one at boot.
   - Which job it is, and its limits, the log does not show. Probably it lets children break away silently, because a helper in a job with the session-0 service would break the rule of the bug.
   - To measure next time: the job's limit flags (`QueryInformationJobObject` with no handle reads the caller's own job), and `IsProcessInJob` for the suspended helper before the assignment.
2. **A1 holds after a sign-out.** Helpers in new sessions 3, 4 and 5, and in session 1 at boot, got their handles by inheritance: each sent `hello`.
3. **A8: a start into an ending session has three outcomes, and none hung.**
   - Refused: part 1, 10:26:31, session 1, `os error 5`.
   - Died within 20 ms: helper 6 (`0xc000013a`) and helper 7 (`0xc0000142`, a DLL failed to initialise), in session 2 in check 3.
   - Lived: helper 11, started at 12:04:03.07 into session 5 just before its `logoff`, ran 2.8 s until the restart stopped the service.
4. **F3 at every sign-out.** The helper is killed 1.1 to 1.5 s before `WTS_SESSION_LOGOFF`, and the exit counts toward the back-off:
   - 11:57:40.9, `logoff` at 11:57:42.4;
   - 12:00:01.5, `logoff` at 12:00:03.0;
   - 12:04:02.1, `logoff` at 12:04:03.2.

   In check 3 the delay rose to 4 s. It did not slow the move to the new session, but only by chance: helper 7 died within 20 ms of its start, and the console read at that exit already gave session 5, so the exit did not count and helper 8 started at once. This build ignores a console change while it waits out the back-off, so otherwise the new session would have waited for its end.
5. **Session notifications can be late by half a minute.** In check 3 the read gave session 5 at 12:00:04.52. `console disconnect` for session 2 came at 12:00:33.1, and `console connect` for session 5 at 12:00:38.3: 29 and 34 s later.
   - The read came early because helper 7 died, and an exit makes the supervisor read the console.
   - Had that start lived, as helper 11 did, the new session would have waited for the late notification. This is F15 in [os-constraints.md](../../os-constraints.md).
6. **Design §17 item 8 (black first pictures).**
   - The first picture on `Winlogon` was black right after each lock (3 of 3) and at boot (1).
   - Within 0.13 to 0.17 s after a lock, the desktop switched to `Default` (the lock screen).
   - Every other first picture was not black.
7. **`ReleaseAll` was not shown on hardware.**
   - When the helper ended, the service had no key recorded as held, so no `release all` line was logged. The Owner saw no stuck key.
   - Perhaps the Enter key had already been released when Task Manager ended the helper; the log cannot tell.
   - The stage 3 tests cover `ReleaseAll`. Check 5 was therefore done again, holding Shift while an administrator Command Prompt ran `timeout /t 5 & taskkill /f /im utsushi-helper.exe` (part 5).
8. **Before the checks, in part 3 (11:56:56 to 11:57:53): a switch to the second account, its sign-in and sign-out, and back.**
   - F2 on hardware: at 11:56:56.23 the console was `None`. At 11:56:57.34 the one-second read found session 3, 1.2 s before the notification. The helper started in session 3 at 11:56:57.39.
   - The sign-out of session 3 left session 4 at its logon screen. Check 4 used it.
   - F1 on hardware: in parts 3 and 4, `running` comes before the first read of the console.
9. **Check 8: the session at boot was already signed in.**
   - The `lock` at 12:04:48, and the `unlock` instead of `logon`, show that Windows signed the account in at the restart and locked it. This is probably the setting "Use my sign-in info to automatically finish setting up".
   - So a session with nobody signed in was not seen at boot. Checks 3 (session 5) and 4 (session 4) did show the helper in sessions with nobody signed in, after a sign-out.
   - Boot itself (the service started 41 s after the stop, a helper 9 ms after `following`) was shown.
10. **The other measurement lines (B).**
    - `dpi awareness per_monitor_v2=true` in every helper: A9 holds.
    - `desktop texture width=1600 height=900 mip_levels=1 array_size=1 sample_count=1 sample_quality=0` for every duplication: A7 holds.
11. **F16: `ReleaseAll` releases what is not down, and a context menu opens.**
    - The helper's `ReleaseAll` sends a release for every modifier (left and right Shift, Ctrl, Alt, Win) and for the left, middle and right buttons, whether they are down or not (`utsushi-helper/src/input.rs:185-196`).
    - Windows opens the context menu when the right button is released, so the injected right-button release opened Notepad's menu under the pointer.
    - The helper also sends `ReleaseAll` each time it ends by the pipe (`process/mod.rs:167`), for example when the service stops.
    - See [os-constraints.md](../../os-constraints.md), F16. The Owner chose fix (b): the service passes what the dead helper held.
