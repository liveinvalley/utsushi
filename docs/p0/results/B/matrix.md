# P0 behaviour matrix

Platform: B. Machine: Dell XPS 13. GPU: Qualcomm Adreno X1-85, 2880x1800. Windows edition and build: Windows 11 Pro, build 26300. Tested: 2026-12-07.

Values from [summary.md](summary.md); pictures, SAS and input as observed by the Owner. `gdi` only in tests 1 to 3 on the console and test 1 in RDP. RDP: tests 1, 2, 3, 6, 7, 9 and 10 (desktop) with the Microsoft client; tests 4a, 5 and 8 not tested.

## Capture

As LocalSystem, launched into the session.

| # | State | Session | Method | Works? | Pictures/s avg / max | Dirty / move rects | Errors | Recovery (max) | Picture correct? | Notes |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Normal desktop, idle and active | console | `dup` | yes | 18.2 / 61 | 1854 / 0 | none | - | yes | |
| 1 | Normal desktop, idle and active | console | `gdi` | yes | 5.6 / 10 | n/a | none | - | not yet reported | |
| 1 | Normal desktop, idle and active | rdp | `dup` | yes | 10.4 / 30 | 732 / 0 | none | - | yes | 1920x1080 |
| 1 | Normal desktop, idle and active | rdp | `gdi` | yes | 10.0 / 10 | n/a | none | - | yes | |
| 2 | Lock and unlock | console | `dup` | yes | 9.5 / 61 | 907 / 0 | `ACCESS_LOST` x4 | 66 ms | yes | 2 of 15 snapshots black |
| 2 | Lock and unlock | console | `gdi` | yes | 3.4 / 10 | n/a | `E_ACCESSDENIED` x2 | 126 ms | not yet reported | 2 of 590 frames black |
| 2 | Lock and unlock | rdp | `dup` | yes | 20.7 / 34 | 4547 / 0 | `ACCESS_LOST` x2 | 87 ms | yes | locking did not disconnect; password box |
| 2 | Lock and unlock | rdp | `gdi` | not tested | | | | | | |
| 3 | UAC prompt | console | `dup` | yes | 10.2 / 58 | 965 / 0 | `ACCESS_LOST` x2 | 39 ms | yes | |
| 3 | UAC prompt | console | `gdi` | yes | 2.0 / 10 | n/a | none | - | not yet reported | |
| 3 | UAC prompt | rdp | `dup` | yes | 18.6 / 33 | 2991 / 0 | `ACCESS_LOST` x2 | 77 ms | yes | |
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
| 6 | RDP connect, disconnect, reconnect | rdp | `dup` | yes, except while disconnected | 21.5 / 34 | 5973 / 0 | `ACCESS_LOST` x1, `NOT_FOUND` x26 | 26.8 s | yes | no pictures without a client; the process survives |
| 6 | RDP connect, disconnect, reconnect | rdp | `gdi` | not tested | | | | | | |
| 7 | RDP client minimised | rdp | `dup` | **no, while minimised** | 17.2 / 33 | 3081 / 0 | `ACCESS_LOST` x1, `E_ACCESSDENIED` x52 | 27.7 s | yes | no pictures for about 28 s, about as long as the window was minimised; the process survives |
| 7 | RDP client minimised | rdp | `gdi` | not tested | | | | | | |
| 8 | Other duplication users | console | `dup` | **no** | 0 / 0 | 0 / 0 | `NOT_CURRENTLY_AVAILABLE` x58 | none in 30 s | no picture | With four other `dup` processes, which all worked. With one screen-sharing program instead (`console-8-app`): works, 33.3 / 59 |
| 8 | Other duplication users | rdp | `dup` | not tested | | | | | | |

## Sessions (test 6)

The RDP client signed in as **another user** than the one at the console, and connected once (no reconnect). From the log of `sessions --watch`, launched into the console session (3):

| Moment | Console user's session | RDP user's session | Console session id | Physical screen shows (Owner) |
|---|---|---|---|---|
| Before RDP | 3, active | - | 3 | desktop |
| RDP connects | 3, active | 6, waiting | 3 | a question whether to let the other user in |
| Question answered | 3, disconnected and locked | 6, active | 7, new, nobody signed in | lock screen |
| RDP disconnected | 3, active, unlocked 2 s later by Windows Hello face recognition | 6, disconnected, still signed in | 3 | lock screen, then the desktop |

- Windows 11 allows one active session: an RDP user takes the screen away from the console user, and the console shows a new, empty session meanwhile.
- The probe launched into session 3 kept running while session 3 was disconnected.
- After the disconnect the log calls session 6 `console`, not `rdp`.
- Session 3 was unlocked 2 s after the disconnect: Windows Hello recognised the Owner's face (confirmed by the Owner).

Not tested: RDP as the same user as at the console, and reconnecting.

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

The screen was the one with Lock, Switch user, Sign out and Task Manager. In four runs the log found the normal desktop again after 3 s; the Owner had closed the screen with Esc before the check. In the last run the session was meant to be locked, but the log shows the normal desktop just before the call, so `SendSAS` on a locked session is **not tested**.

RDP session (the console showed the logon screen of an empty session meanwhile), policy 3, 2026-12-09:

| Session | Policy | Token | What changed (Owner) | Input desktop of the RDP session 3 s later (log) |
|---|---|---|---|---|
| rdp | 3 | none | **the physical screen**: "another user is signed in", offering to sign in | `Default` |
| rdp | 3 | system-ui | nothing | `Default` |
| rdp | 3 | helper-user | **the RDP session**: Ctrl+Alt+Del screen | `Winlogon` |

The same as on platform C: only `helper-user` reaches an RDP session, and a call without impersonation goes to the console.

Not tested: policy 0 with the corrected probe.

## Input (test 10)

| Session | Desktop | Text arrived? | Pointer moved? |
|---|---|---|---|
| console | normal | yes | yes |
| console | lock screen | not observable: only PIN and Windows Hello, no password box. All 14 key events were accepted | first run: 3 of 5 positions reached, while the Owner also moved the pointer. Two later runs without touching it: 5 of 5 |
| rdp | normal | yes | yes, 5 of 5 positions |
| rdp | lock screen | not tested | |

A second lock-screen run (session 4) ended after 4 s with exit code 0x40010004, before it sent any input. Most likely the Owner signed out during it: the exit code is the same as in test 4a, the session id is new, and the Owner confirms that this fits what was done. The raw log has not been checked for it.
