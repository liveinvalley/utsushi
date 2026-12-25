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

Part 6 is the [recheck of 2026-12-25](#recheck-after-the-fixes-2026-12-25) below, with a log of its own.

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

## Recheck after the fixes, 2026-12-25

Procedure: [section 5](../../service-test-procedure.md#5-recheck-on-b-after-the-fixes). Log: [utsushi-part6.log](utsushi-part6.log). utsushi from CI run 51702874979 (`main` with pull requests #48 to #54). Resolution 2880×1800 at the start of the service, 1360×768 when the client connected. Client: TigerVNC, connection id 1 for the whole run; the log has no `closing` line. Times are UTC; the Owner's are local (UTC+9).

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time, UTC) | Notes |
|---|---|---|---|---|---|
| 3, first | Sign out, sign in | yes (10:52 local); logon screen after a little under 2 s | yes: id 1 | 01:51:58.91 helper 1 exits (`0x40010004`), `next_delay_s=2`; 01:51:59.92 helper 2 starts, exits at 01:52:00.03, `next_delay_s=4`; 01:52:00.297 `logoff` session 1, `the last exits do not count … next_delay_s=1`; 01:52:01.308 `console=Some(2)`; 01:52:01.316 `helper started helper=3 session=2` | No start in session 1 after its `logoff`. 8 ms from the reading to the start. |
| 3, second | Sign out, sign in | yes (10:53 local); logon screen after a little under 2 s | yes: id 1 | 01:53:08.01 helper 3 exits, `next_delay_s=2`; 01:53:09.03 helper 4 starts, exits at 01:53:10.70, `next_delay_s=4`; 01:53:10.868 `logoff` session 2, `the last exits do not count … next_delay_s=1`; 01:53:11.871 `console=Some(3)`; 01:53:11.879 `helper started helper=5 session=3` | No start in session 2 after its `logoff`. 8 ms from the reading to the start. See note 12. |
| 5, first | End the helper, with Shift held | yes (10:56:20 local): no menu, `abc` in lower case | yes: id 1 | 01:56:37.30 helper 5 exits (`code=0x1`); 01:56:38.318 `helper started helper=6`, `release all on the new helper: what the last one held keys=1 buttons=0` | Started again after 1.0 s |
| 5, second | the same | yes (10:57:30 local): no menu, `abc` in lower case | yes: id 1 | 01:57:44.28 helper 6 exits (`code=0x1`); 01:57:45.304 `helper started helper=7`, the same `release all` line | Started again after 1.0 s |

Whether a mouse button was stuck after check 5 was not reported. The service had none recorded as held (`buttons=0`).

12. **The 3 s window of the sign-out procedure is tight.** In the second sign-out the first helper was killed 2.85 s before the `logoff` (1.38 s in the first; 1.1 to 1.5 s on 2026-12-24). An exit more than 3 s before the `logoff` stays counted. See os-constraints §2.4.
13. **A2: the job of the service, and that of a new helper.**
    - `service process job in_job=true limit_flags=0x1800`: `JOB_OBJECT_LIMIT_BREAKAWAY_OK` (0x800) and `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK` (0x1000), and no other limit.
    - So a child process leaves that job by itself. Still, all 7 helpers were in some job before the service assigned them to theirs (`in_job=true`).
    - Which job that is, the log does not show. By [the documentation](https://learn.microsoft.com/en-us/windows/win32/procthread/nested-jobs) a child leaves the chain only up to the first job that does not permit it, so it may be a job above the service's; or Windows put the helper into one when it created it.
    - Every start and every assignment worked, in sessions 1, 2 and 3.
14. **Notifications were late again**: `console disconnect` came 29 s after the reading that showed the new session, both times. The helper was running by then.
15. **From the start of a helper to its `Hello`**: 18 to 49 ms (7 starts). In both runs of check 5 the input thread was on the input desktop less than 1 ms after the `Hello`, so a `ReleaseAll` is carried out very soon after it.
16. **No black first picture** in this run: 15 of 15 were not black. There was no lock in it.
