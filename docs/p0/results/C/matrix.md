# P0 behaviour matrix

Platform: C. Machine: EC2 `t3.medium`, ap-northeast-1, image `ami-0c7966508457460f7`. GPU: none (Microsoft Basic Render Driver). Windows edition and build: Windows Server 2025 Datacenter, build 26100. Tested: 2026-12-08, two runs; the tables show the second, with the SAS rows of the first.

Run unattended with the stack in `tools/p0-ec2`. The RDP client was FreeRDP 3 on Ubuntu 24.04, 1280x800, not the Microsoft client. Values from [summary.md](summary.md); pictures as seen by Claude in a sample of the snapshots. Nothing moved on the screen, so the picture rates say little.

## Capture

As LocalSystem, launched into the session. "console, user" is the test user's session after `tscon` moved it to the console.

| # | State | Session | Method | Works? | Errors | Recovery (max) | Picture correct? | Notes |
|---|---|---|---|---|---|---|---|---|
| 1 | Logon screen, nobody signed in | console | `dup` | yes | none | - | yes | 800x600 |
| 1 | Logon screen, nobody signed in | console | `gdi` | yes | none | - | not looked at | |
| 1 | Normal desktop, idle | rdp | `dup` | yes | none | - | yes | first run |
| 1 | Normal desktop, idle | rdp | `gdi` | yes | none | - | not looked at | first run |
| 1 | Normal desktop, idle | console, user | `dup` | yes | none | - | not looked at | |
| 1 | Normal desktop, idle | console, user | `gdi` | yes | none | - | not looked at | |
| 2 | Lock | rdp | `dup` | yes | `ACCESS_LOST` x1 | 68 ms | yes | password box at once |
| 2 | Lock | rdp | `gdi` | yes | none | - | not looked at | 1 of 298 frames black |
| 2 | Lock | console, user | `dup` | yes | `ACCESS_LOST` x2 | 58 ms | yes | 2 of 8 snapshots black; see below |
| 3 | UAC prompt | rdp | `dup` | yes | `ACCESS_LOST` x2 | 37 ms | yes | prompt visible |
| 3 | UAC prompt | rdp | `gdi` | yes | `E_ACCESSDENIED` x1 | 102 ms | yes | prompt visible |
| 3 | UAC prompt | console, user | `dup` | yes | `ACCESS_LOST` x2 | 27 ms | not looked at | |
| 4a | Sign out: does the process survive? | rdp | `dup` | until sign-out | none | - | not looked at | Process does not survive: the log ends 1 s after `logoff` |
| 5 | Resolution change by reconnecting with 1024x768 | rdp | `dup` | yes | `ACCESS_LOST` x1, `NOT_FOUND` x4 | 4.1 s | not looked at | includes the time without a client |
| 5 | Resolution change by reconnecting with 1024x768 | rdp | `gdi` | yes | `E_ACCESSDENIED` x24 | 2.7 s | not looked at | 5 of 585 frames black |
| 6 | RDP disconnect for about 25 s, reconnect | rdp | `dup` | yes, except while disconnected | `ACCESS_LOST` x1, `NOT_FOUND` x27 | 27 s | not looked at | no pictures without a client; the process survives |
| 6 | The same, seen from the console | console | `dup` | yes | none | - | not looked at | logon screen throughout |

Not tested: unlock and sign-in during a capture (4b), `gdi` in tests 4a and 6, a resolution change inside a connection, minimised client (7), second duplication user (8).

Test 6, sessions: the RDP session keeps its id (2). The disconnect locks it. The reconnect creates session 3 for a moment, which is then joined to session 2 and ends; session 2 is unlocked.

Lock on the console: a black picture on `Winlogon` for a moment, then "Press Ctrl+Alt+Delete to unlock" with **`Default` as the input desktop**. So the desktop name does not show that this session is locked.

## Secure attention sequence (test 9)

| Target | State | Policy | Token | Result |
|---|---|---|---|---|
| rdp | user signed in | 0, 1, 3 | none | no effect on the RDP session |
| rdp | user signed in | 3 | system | no effect |
| rdp | user signed in | 3 | system-ui | no effect |
| rdp | user signed in | 3 | helper-user | **Ctrl+Alt+Del screen** |
| rdp | locked | 3 | helper-user | no visible change: the password box was already there |
| console | nobody signed in | 1 | none | **reacted**: password box instead of "Press Ctrl+Alt+Delete to unlock" |
| console, user | signed in | 0 | none | no effect |
| console, user | signed in | 1 | none | **Ctrl+Alt+Del screen** |
| console, user | signed in | 1 | system | no effect |
| console, user | signed in | 3 | system-ui | **Ctrl+Alt+Del screen** |
| console, user | signed in | 3 | helper-user | **Ctrl+Alt+Del screen** |
| console, user | locked | 3 | helper-user | **reacted**: password box instead of "Press Ctrl+Alt+Delete to unlock" |

- Only `helper-user` reaches the RDP session: a process in that session with the user's token and the UIAccess flag calls `SendSAS(TRUE)`.
- A call without impersonation goes to the console, whatever `--session` says.
- `helper-user` needs a signed-in user. For the console with nobody signed in, only the call without impersonation was tried.

## Input (test 10)

| Session | Desktop | Text arrived? | Pointer moved? |
|---|---|---|---|
| rdp | normal | all 14 key events accepted; no window to show the text | yes, 5 of 5 positions |
| rdp | lock screen | **yes**: seven dots in the password box | yes, 5 of 5 positions |
| console, user | normal | all 14 key events accepted; no window to show the text | yes, 5 of 5 positions |
| console, user | lock screen ("Press Ctrl+Alt+Delete") | no visible effect, as expected on that screen | yes, 5 of 5 positions |
