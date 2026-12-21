# P0 behaviour matrix

Platform: A, RDP part. Machine: Windows 11 Pro x64 PC (the P1 stage 6 machine A). GPU: Intel Iris Xe Graphics, 1920x1080 at 100 %. Windows edition and build: Windows 11 Pro 26H2, build 26300. Probe: the build downloaded on 2026-12-14. Tested: 2026-12-21.

The console part of platform A ran on a different machine, a Windows 11 Home PC that cannot accept RDP connections ([../A/matrix.md](../A/matrix.md)). This file covers sections 1, 4 and 5 of the procedure, and `enum`, on the Pro PC. The RDP client was the Microsoft client on a second Windows 11 PC.

Values from [summary.md](summary.md); pictures, SAS and input as observed by the Owner.

**Two runs.** The copy of the first run's logs stopped at 10:12 UTC, and the files were believed lost, so the Owner repeated rdp-5 to rdp-10 (10:50 to 11:20 UTC). The later copy then also held the first run's logs. Both runs are complete and are in the summary; the tables below show the first run, which the Owner's notes describe, and the second where it differs. In the second run the `gdi` capture of test 6 was started with the label `rdp-7` (11:14:55; its session changes show the disconnect); it is counted as test 6 here.

Smart App Control did not block the probe.

## Capture

As LocalSystem, launched into the RDP session.

| # | State | Method | Works? | Pictures/s avg / max | Dirty / move rects | Errors | Recovery (max) | Picture correct? | Notes |
|---|---|---|---|---|---|---|---|---|---|
| 1 | Normal desktop, video | `dup` | yes | 18.4 / 33 | 1278 / 0 | none | - | yes | |
| 1 | Normal desktop, video | `gdi` | yes | 4.4 / 10 | n/a | none | - | yes | |
| 2 | Lock and unlock | `dup` | yes | 0.8 / 6 | 100 / 0 | `ACCESS_LOST` x2 | 77 ms | yes | locking did **not** disconnect the RDP session; 1 of 13 snapshots black |
| 2 | Lock and unlock | `gdi` | yes | 0.8 / 4 | n/a | none | - | yes | |
| 3 | UAC prompt | `dup` | yes | 1.6 / 14 | 118 / 0 | `ACCESS_LOST` x2 | 76 ms | yes | prompt visible |
| 3 | UAC prompt | `gdi` | yes | 1.5 / 7 | n/a | `E_ACCESSDENIED` x1 | 110 ms | yes | prompt visible |
| 4a | Sign out: does the process survive? | `dup` | until sign-out | 2.1 / 12 | 57 / 0 | none | - | yes | Process does not survive: ended after 18 s, exit code 0x40010004 |
| 4a | Sign out: does the process survive? | `gdi` | until sign-out | 1.2 / 7 | n/a | none | - | yes | the same, after 18 s |
| 5 | RDP window resized | `dup` | yes | 0.2 / 3 | 14 / 0 | none | - | yes | no error at all; second run the same |
| 5 | RDP window resized | `gdi` | yes | 0.1 / 1 | n/a | none | - | yes | second run the same |
| 6 | Disconnect about 20 s, reconnect | `dup` | yes, except while disconnected | 0.3 / 4 | 75 / 0 | `ACCESS_LOST` x1, `NOT_FOUND` x13 | 13.2 s | yes, desktop as before | second run: `NOT_FOUND` x27, 28.3 s; the process survives |
| 6 | Disconnect about 20 s, reconnect | `gdi` | yes, except while disconnected | 1.0 / 10 | n/a | `E_ACCESSDENIED` x193 | 19.3 s | yes, desktop as before | 4 of 701 frames black; second run 25.4 s |
| 7 | RDP window minimised about 20 s, video playing | `dup` | **no pictures while minimised** | 6.6 / 20 | 775 / 0 | `ACCESS_LOST` x1, `E_ACCESSDENIED` x60 | 30.9 s | yes, after restoring | down 31 of 60 s; second run down 12 s, `E_ACCESSDENIED` x22 |
| 7 | RDP window minimised about 20 s, video playing | `gdi` | **no pictures while minimised** | 4.2 / 10 | n/a | `E_ACCESSDENIED` x347 | 34.9 s | yes, after restoring | down 35 of 60 s; second run down 34 s |
| 8 | Four other duplication processes running | `dup` | **no** | 0 / 0 | 0 / 0 | `NOT_CURRENTLY_AVAILABLE` x58 | - | - | the four others worked; both runs |
| 8 | Zoom running and sharing the screen | `dup` | yes | 0.1 / 1 | 5 / 0 | none | - | - | Zoom's sharing also worked |

Session ids: tests 1 to 3 and the `dup` run of 4a ran in session 1, the user's session moved from the console. Each sign-out in test 4a ended the session; the user got session 4 for the `gdi` run and session 5 for the rest.

## Sessions during RDP (test 6, console watcher)

| Step | Physical screen (Owner) | Sessions (log) |
|---|---|---|
| RDP connect | lock screen | the user's session 1 moves to RDP and keeps its id; the console gets a new session 2; session 1 is locked and unlocked at once |
| RDP disconnect | lock screen | session 1 is disconnected and locked; session 2 stays on the console |
| reconnect, disconnect, sign in at the console | not noted | session 1 returns to the console and is unlocked; session 2 ends |

Windows 11 keeps one active session, as on B: an RDP connection takes the console user's session away from the console.

## Secure attention sequence (test 9)

Policy value before the test: not set; restored afterwards. Policy 0 was not run in either run.

| State | Policy | Token | Ctrl+Alt+Del screen appeared (Owner) | Input desktop of the RDP session, 3 s later (log) |
|---|---|---|---|---|
| signed in | 1 | none | on the **physical screen** | `Default` |
| signed in | 3 | none | on the **physical screen** | `Default` |
| signed in | 3 | system-ui | on neither | `Default` |
| signed in | 3 | helper-user | in the **RDP session** | `Winlogon` (first run); `Default` (second run) |
| locked | 3 | helper-user | in the **RDP session** | `Winlogon` before and after; the log cannot tell |

- Only `helper-user` reaches the RDP session, as on C. Without impersonation the call goes to the console, whatever `--session` says.
- In the second run the `helper-user` call left the input desktop at `Default` 3 s later, but the Owner saw the screen in the RDP session. The 3-second check is not a reliable sign of success; what the Owner saw decides.

## Input (test 10)

| Desktop | Text arrived? | Pointer moved? |
|---|---|---|
| normal | yes: `utsushi` in Notepad, 14 of 14 key events | yes, in a square; 5 of 5 positions |
| lock screen | **yes**: seven dots in the password box, 14 of 14 key events | 5 of 5 positions |

Both runs the same.

## Findings

1. **Minimising the RDP client stops capture.** With the Microsoft client minimised, Windows stops drawing the session: `dup` gets `E_ACCESSDENIED`, `gdi` gets `E_ACCESSDENIED`, and no picture arrives until the window is restored, 12 to 35 s in these runs. Capture recovers by itself and the picture is correct afterwards. A VNC client watching an RDP session would see a frozen picture for that time. This was not tested on B or C before. It bears on P3, which serves RDP sessions.
2. **Disconnect and reconnect** behave as on C: no pictures while no client is connected (13 to 28 s), recovery by itself, and the process survives.
3. **The process does not survive sign-out** in an RDP session either (test 4a), as on the console and on C.
4. **Locking an RDP session did not disconnect it** on this machine, so tests 9 and 10 on the lock screen were possible.
5. **Four other duplication processes block a fifth** in an RDP session too; a screen-sharing app (Zoom) does not.
