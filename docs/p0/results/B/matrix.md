# P0 behaviour matrix

Platform: B. Machine: Dell XPS 13. GPU: Qualcomm Adreno X1-85, 2880x1800. Windows edition and build: Windows 11 Pro, build 26300. Tested: 2026-12-07.

Values from [summary.md](summary.md); pictures, SAS and input as observed by the Owner. `gdi` and RDP have not been tested.

## Capture

As LocalSystem, launched into the session.

| # | State | Session | Method | Works? | Pictures/s avg / max | Dirty / move rects | Errors | Recovery (max) | Picture correct? | Notes |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Normal desktop, idle and active | console | `dup` | yes | 18.2 / 61 | 1854 / 0 | none | - | yes | |
| 1 | Normal desktop, idle and active | console | `gdi` | not tested | | | | | | |
| 1 | Normal desktop, idle and active | rdp | `dup` | not tested | | | | | | |
| 1 | Normal desktop, idle and active | rdp | `gdi` | not tested | | | | | | |
| 2 | Lock and unlock | console | `dup` | yes | 9.5 / 61 | 907 / 0 | `ACCESS_LOST` x4 | 66 ms | yes | 2 of 15 snapshots black |
| 2 | Lock and unlock | console | `gdi` | not tested | | | | | | |
| 2 | Lock and unlock | rdp | `dup` | not tested | | | | | | |
| 2 | Lock and unlock | rdp | `gdi` | not tested | | | | | | |
| 3 | UAC prompt | console | `dup` | yes | 10.2 / 58 | 965 / 0 | `ACCESS_LOST` x2 | 39 ms | yes | |
| 3 | UAC prompt | console | `gdi` | not tested | | | | | | |
| 3 | UAC prompt | rdp | `dup` | not tested | | | | | | |
| 3 | UAC prompt | rdp | `gdi` | not tested | | | | | | |
| 4a | Sign out: does the process survive? | console | `dup` | until sign-out | 8.4 / 36 | 281 / 0 | none in summaries | 40 ms | yes | Process does not survive: ended after 20 s, exit code 0x40010004 |
| 4a | Sign out: does the process survive? | console | `gdi` | not tested | | | | | | |
| 4a | Sign out: does the process survive? | rdp | `dup` | not tested | | | | | | |
| 4a | Sign out: does the process survive? | rdp | `gdi` | not tested | | | | | | |
| 4b | Logon screen, then sign in | console | `dup` | yes | 17.8 / 59 | 3114 / 0 | `ACCESS_LOST` x4 | 46 ms | yes | New session id (1 before, 3 after); same session before and after sign-in |
| 4b | Logon screen, then sign in | console | `gdi` | not tested | | | | | | |
| 5 | Resolution change | console | `dup` | yes | 17.2 / 54 | 2289 / 0 | `ACCESS_LOST` x2 | 80 ms | yes | |
| 5 | Resolution change | console | `gdi` | not tested | | | | | | |
| 5 | Resolution change | rdp | `dup` | not tested | | | | | | |
| 5 | Resolution change | rdp | `gdi` | not tested | | | | | | |
| 6 | RDP connect, disconnect, reconnect | rdp | `dup` | not tested | | | | | | |
| 6 | RDP connect, disconnect, reconnect | rdp | `gdi` | not tested | | | | | | |
| 7 | RDP client minimised | rdp | `dup` | not tested | | | | | | |
| 7 | RDP client minimised | rdp | `gdi` | not tested | | | | | | |
| 8 | Other duplication users | console | `dup` | **no** | 0 / 0 | 0 / 0 | `NOT_CURRENTLY_AVAILABLE` x58 | none in 30 s | no picture | With four other `dup` processes, which all worked. With one screen-sharing program instead (`console-8-app`): works, 33.3 / 59 |
| 8 | Other duplication users | rdp | `dup` | not tested | | | | | | |

## Sessions (test 6)

| Moment | Session of the user (id, state) | Console session id | Physical screen shows |
|---|---|---|---|
| Before RDP | not tested | | |
| RDP connected | not tested | | |
| RDP disconnected | not tested | | |
| RDP connected again | not tested | | |

## Secure attention sequence (test 9)

First run, 2026-12-07, with a probe that always impersonated a token without the UIAccess flag:

| Session | Policy | Token | Ctrl+Alt+Del screen appeared? |
|---|---|---|---|
| console | 0 | system | no |
| console | 1 | system | no |
| console | 1 | user | no |
| console, locked | 1 | user | no |

The probe was at fault; see the stage 4 report. Second run, 2026-12-08, with the corrected probe:

| Session | Policy | Token | Ctrl+Alt+Del screen appeared? (Owner) | Input desktop 3 s later (log) |
|---|---|---|---|---|
| console | 1 | none | **yes** | `Winlogon` |
| console | 3 | none | **yes** | `Default` |
| console | 3 | system-ui | **yes** | `Default` |
| console | 3 | helper-user | **yes** | `Default` |
| console, `--delay 20` | 3 | none | **yes** | `Default` |

The screen was the one with Lock, Switch user, Sign out and Task Manager. In four runs the log found the normal desktop again after 3 s; the Owner closed the screen with Esc, presumably before the check. In the last run the session was meant to be locked, but the log shows the normal desktop just before the call, so `SendSAS` on a locked session is **not tested**.

Not tested: policy 0 with the corrected probe, and RDP.

## Input (test 10)

| Session | Desktop | Text arrived? | Pointer moved? |
|---|---|---|---|
| console | normal | yes | yes |
| console | lock screen | not observable: only PIN and Windows Hello, no password box. All 14 key events were accepted | first run: 3 of 5 positions reached, while the Owner also moved the pointer. Two later runs without touching it: 5 of 5 |
| rdp | normal | not tested | |
| rdp | lock screen | not tested | |

A second lock-screen run (session 4) ended after 4 s with exit code 0x40010004, before it sent any input. Most likely the Owner signed out during it: the exit code is the same as in test 4a, the session id is new, and the Owner confirms that this fits what was done. The raw log has not been checked for it.
