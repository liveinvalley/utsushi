# P0 behaviour matrix

Platform: A. Machine: Lenovo IdeaPad 1 14AMN7. GPU: AMD Radeon 610M, 1920x1080. Windows edition and build: Windows 11 Home, build 26200. Tested: 2026-12-09.

Values from [summary.md](summary.md); pictures, SAS and input as observed by the Owner. Console only: Windows 11 Home cannot accept RDP connections, so sections 4 and 5 of the procedure (tests 6 and 7, and every RDP row) wait for a Windows 11 Pro x64 machine. They are needed before P3, which serves RDP sessions; they were run on a Windows 11 Pro x64 PC on 2026-12-21: [../A-pro/matrix.md](../A-pro/matrix.md).

## Capture

As LocalSystem, launched into the console session.

| # | State | Method | Works? | Pictures/s avg / max | Dirty / move rects | Errors | Recovery (max) | Picture correct? | Notes |
|---|---|---|---|---|---|---|---|---|---|
| 1 | Normal desktop, idle and active | `dup` | yes | 34.7 / 60 | 2400 / 0 | none | - | yes | |
| 1 | Normal desktop, idle and active | `gdi` | yes | 8.4 / 10 | n/a | none | - | yes | |
| 2 | Lock and unlock | `dup` | yes | 11.8 / 60 | 1302 / 0 | `ACCESS_LOST` x4 | 123 ms | yes | 2 of 14 snapshots black |
| 2 | Lock and unlock | `gdi` | yes | 4.0 / 10 | n/a | `E_ACCESSDENIED` x1 | 116 ms | yes | 5 of 596 frames black |
| 3 | UAC prompt | `dup` | yes | 4.1 / 28 | 321 / 0 | `ACCESS_LOST` x2 | 94 ms | yes | the screen darkened behind the prompt |
| 3 | UAC prompt | `gdi` | yes | 3.1 / 9 | n/a | `E_ACCESSDENIED` x1 | 94 ms | yes | |
| 4a | Sign out: does the process survive? | `dup` | until sign-out | 14.5 / 39 | 659 / 0 | `ACCESS_LOST` x1 | - | yes | Process does not survive: ended after 21 s, exit code 0x40010004 |
| 4a | Sign out: does the process survive? | `gdi` | until sign-out | 5.4 / 8 | n/a | none | - | yes | Process does not survive: ended after 9 s, exit code 0x40010004 |
| 4b | Logon screen, then sign in | `dup` | yes | 12.6 / 54 and 20.0 / 60 | 3356 / 0 and 3884 / 0 | `ACCESS_LOST` x4 and x2 | 315 ms and 360 ms | yes | run twice; the second was meant to be `gdi` |
| 4b | Logon screen, then sign in | `gdi` | not tested | | | | | | |
| 5 | Resolution change | `dup` | yes | 12.3 / 59 | 1912 / 0 | `ACCESS_LOST` x2 | 190 ms | yes | |
| 5 | Resolution change | `gdi` | yes | 3.8 / 10 | n/a | none | - | yes | 1 of 598 frames black |
| 8 | Four other duplication processes running | `dup` | **no** | 0 / 0 | 0 / 0 | `NOT_CURRENTLY_AVAILABLE` x58 | - | - | the four others worked |
| 8 | A screen-sharing app running | `dup` | yes | 8.7 / 37 | 680 / 0 | none | - | - | |

## Secure attention sequence (test 9)

Console. Home has no Group Policy editor; the policy was set in the registry as in the procedure.

| State | Policy | Token | Ctrl+Alt+Del screen appeared? (Owner) | Input desktop 3 s later (log) |
|---|---|---|---|---|
| desktop | 0 | none | no | `Default` |
| desktop | 1 | none | **yes** | `Winlogon` |
| desktop | 3 | system-ui | **yes** | `Winlogon` |
| desktop | 3 | helper-user | **yes** | `Winlogon` |
| locked | 3 | helper-user | **yes** | `Winlogon` before and after; the log cannot tell |

A sixth call (`helper-user`, unlocked) repeated the fourth with the same result. `SoftwareSASGeneration` works on Home, and the three ways that work on B and in CI work here too.

## Input (test 10)

| Session | Desktop | Text arrived? | Pointer moved? |
|---|---|---|---|
| console | normal | yes | yes, 5 of 5 positions |
| console | lock screen | not observable: PIN only. All 14 key events were accepted | yes, 5 of 5 positions |

A second `console-10-desktop` run found the lock screen (`Winlogon`); it was most likely the lock-screen test with the label left unchanged. 14 of 14 key events and 5 of 5 positions.
