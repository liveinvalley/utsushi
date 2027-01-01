# P4 security test

Date: 2027-01-01. Platform: Windows Server 2025 (build 26100) on EC2, with a second machine for the clients. Done by the implementer (AI coding assistant) for the Owner.

An attacker's reading of the code and design gave a list of possible attacks. They were tried on the test machine, the findings were fixed in pull requests #88 to #95, and the attacks on what was fixed were tried again.

**The programs and steps of the attacks are not in this repository, which is public.** This document has the results only.

## Result

- The Ctrl+Alt+Del process and the resident helper held against every attack, in RDP sessions too.
- Five weaknesses were found elsewhere (A1 to A5). Four are fixed, and the same attacks fail now. A5 is an accepted risk.

## What was tested

| Run | Build | What |
|---|---|---|
| First | Crates as of c991720 (the exact commit of the build was not recorded; it lacked 22dec59) | The process attacks, and A1 to A5 |
| NLA | The installed build of #86 | `rdp:signin` with and without Network Level Authentication |
| Repeat | `main` fca257c (#88 to #95) | A1 to A4 |

Attackers: a standard user at the console, a standard user in an RDP session, an administrator before elevation, and a client on the network without an account. Where an attack was refused in the first run, a control (an unprotected program, or a build from before the protection) showed that the attack itself works.

## The processes, in RDP sessions

All passed. Details of the protections: [ADR-016](../decisions.md).

| Attack | Result |
|---|---|
| Open the process or its threads, inject code, take its token; from the same session, from another one, and as an administrator before elevation | Refused |
| Put another DLL in the place of an expected one | Refused if Microsoft has not signed it (3 of 3). A signed one is loaded: A5 |
| Take over a thread from a program with the same level and flag | Refused (3 of 3) |
| Hooks and window messages | No DLL loaded, no effect |
| The token that the clipboard keeps | Anonymous only |
| Malformed or never-rendered clipboard data | The helper goes on; up to 30 s without clipboard |
| A view-only client that sends text or asks for Ctrl+Alt+Del | Ignored; it gets no text of the session either |

Ctrl+Alt+Del itself worked in the unlocked RDP session (3 of 3).

## The findings, before and after

| # | Attack | Before | Repeat | Fix |
|---|---|---|---|---|
| A1 | Another user signs in by RDP while an operator is connected | With `rdp:active`, the operator was moved to the attacker's session, and copied text went there | With `["rdp:user=<name>", "console"]`, the operator stayed, and the text reached only the named user | #88, ADR-023 |
| A1 | A listener with `rdp:active` or `rdp:signin` and no declaration of trust | Started | Refused to start; with the declarations it starts and warns | #88 |
| A2 | Wrong passwords, each from another address of `127.0.0.0/8` | No delay (200 guesses in 1.2 s) | 0, 1, 2, 4, 8 s | #91 |
| A2 | One wrong password each from many sources that never logged in | No delay | None for the first 11; the next two waited 30 s and 60 s. A source that had logged in before did not wait | #94, D-5 |
| A3 | 8 connections that send a byte now and then | Held every place for 75 s, when the test ended | Closed after about 30 s | #90 |
| A3 | 80 silent connections from 10 sources | Not tried | 64 stayed open | #90, #95 (Q-1 to Q-4, then called P-1 to P-4) |
| A3 | 2000 connections that send nothing | 343 bytes of log each | 439 bytes in all | #93 |
| A4 | Folder with the default rights of `C:\ProgramData`, or made by a user first; password file that users can read; configuration that users can change | No check. A user could read the password file in a folder with default rights | Refused to start, each with its reason | #89 |
| A5 | A DLL signed by Microsoft in the place of the expected one | Loaded | Not repeated: nothing was changed | None; accepted in ADR-016 (#92) |

In the repeat:

- **Operators were not kept out.** During the attacks of A3, 17 of 17 logins from the other machine succeeded without a wait.
- **The listener followed the named user** in one connection: console, the RDP session after the sign-in, and the console again after the sign-out.
- **The log was replaced at its limit** (16 MiB) by the running service. Both files are open to SYSTEM and Administrators only.

## `rdp:signin` and Network Level Authentication (NLA)

| NLA | Client | Result |
|---|---|---|
| On | No credentials | Refused, no session |
| On | Valid account without the right to sign in by RDP | Refused, no session |
| Off | No credentials | A session at the sign-in screen; the listener showed it 3 s later. The operator signed in there, and the attacker's RDP client had that user's desktop |

## Not tested

- Windows 11, a locked RDP session, and the Microsoft RDP client (FreeRDP was used).
- **A real VNC viewer against the fixed build.** The VNC client was a script of the test.
- The process attacks against the build of the repeat. The code that starts and protects the processes has not changed since 513783e.
- An IPv6 `/64` as one source, and the connection rate for `x509plain`: unit tests only.
- Guessing from many real machines. The many sources were addresses added to the test machine.
- With NLA on, other ways to a session without a user, such as an expired password.

Open: in the repeat, `Set-Clipboard` of PowerShell reported an error in both RDP sessions, although the text was set. P5 stage 2 could not reproduce it in a console session; for RDP it is still open ([report](../p5/stage-2-report.md#set-clipboard)).
