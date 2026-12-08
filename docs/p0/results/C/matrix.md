# P0 behaviour matrix

Platform: C. Machine: EC2 `t3.medium`, ap-northeast-1, image `ami-0c7966508457460f7`. GPU: none (Microsoft Basic Render Driver). Windows edition and build: Windows Server 2025 Datacenter, build 26100. Tested: 2026-12-08.

Run unattended with the stack in `tools/p0-ec2`. The RDP client was FreeRDP 3 on Ubuntu 24.04, 1280x800, not the Microsoft client. Values from [summary.md](summary.md); pictures as seen by Claude in the snapshots. Only the rows below were tested: no lock, UAC, sign-out, resolution change, RDP connect and disconnect during a capture, minimised client or second duplication user.

## Capture

As LocalSystem, launched into the session. Nothing moved on the screen, so the picture rates say little.

| # | State | Session | Method | Works? | Errors | Picture correct? | Notes |
|---|---|---|---|---|---|---|---|
| 1 | Logon screen, nobody signed in | console | `dup` | yes | none | yes | 800x600 |
| 1 | Logon screen, nobody signed in | console | `gdi` | yes | none | not looked at | |
| 1 | Normal desktop, idle | rdp | `dup` | yes | none | yes | 1280x800 |
| 1 | Normal desktop, idle | rdp | `gdi` | yes | none | not looked at | |

## Secure attention sequence (test 9)

The RDP session was open and its user signed in; nobody was signed in on the console.

| Target | Policy | Token | RDP session | Console |
|---|---|---|---|---|
| rdp | 0 | none | no effect | not looked at |
| rdp | 1 | none | no effect | see below |
| rdp | 3 | none | no effect | see below |
| rdp | 3 | system | no effect | not looked at |
| rdp | 3 | system-ui | no effect | not looked at |
| rdp | 3 | helper-user | **Ctrl+Alt+Del screen** | not looked at |
| console | 1 | none | not looked at | **reacted** |

- Only `helper-user` reaches the RDP session: a process in that session with the user's token and the UIAccess flag calls `SendSAS(TRUE)`.
- `system-ui` works for the console session in CI, but did not reach the RDP session here.
- A call without impersonation goes to the console, whatever `--session` says. Shown by the pictures of the console: "Press Ctrl+Alt+Delete to unlock" before the call, the password box after it. A second call while the password box was open brought the first screen back.
- After the `rdp` rows the console showed the password box, which fits the two `none` calls with policy 1 and 3. It was not captured between the calls, so the other rows are "not looked at".

## Input (test 10)

| Session | Desktop | Text arrived? | Pointer moved? |
|---|---|---|---|
| rdp | normal | all 14 key events accepted; no window to show the text | yes, 5 of 5 positions |
