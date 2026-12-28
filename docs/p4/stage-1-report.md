# P4 stage 1 report: security review, keyboard tests, specifications

Date: 2026-12-28. Stage 1 has three pull requests; each adds its part here.

| Part | Role | Status |
|---|---|---|
| 1. Security review of the Ctrl+Alt+Del process | Architect | **Draft.** The documentation is read; the measurements below are open. ADR-016 and design §17 item 9 change after them. |
| 2. Keyboard tests on a Japanese keyboard | Implementer | Not started |
| 3. Specifications | Implementer | Not started |

# Part 1: security review

The question of ADR-016: what can other processes of the same user do to a process that runs with the user's token and the UIAccess flag, while it calls `SendSAS(TRUE)`?

## Result so far

1. **Built as in P0, the process gives its flag away.** It gets the default descriptor of the user, so any program of that user can be expected to open it, change its memory or copy its token. The copy keeps the flag after the process has ended. A short life limits when this can be done, not what is gained.
2. **What is gained is the UIAccess flag, not administrator rights.** With it a program can send messages and input to windows of a higher integrity level on the user's desktop, such as the window of an elevated program.
3. **Proposed, if the measurements bear it out:** `SendSAS(FALSE)` by the service for the console in every state, and the process only for RDP sessions, with a descriptor that admits only SYSTEM on the process, its thread and its token.

Sources are named by number, [S1] to [S13], and listed at the end. "Expected" marks a conclusion that no page states.

## The five questions

### 1. What can another process of the same user do while it lives?

| Way | Answer | Basis |
|---|---|---|
| Open it with write access, inject code | **Expected: yes**, with the default descriptor. It is "that of the user referenced in the hToken parameter" [S1]. The integrity level does not help: "no write up" [S2] stops lower levels only, and setting the flag as P0 did does not raise the level. | M2 |
| Take its token | **Expected: yes.** Opening the token needs only `PROCESS_QUERY_LIMITED_INFORMATION` [S3]. Forshaw describes the copy for the UIAccess programs of Windows: "This is allowed as long as you have any access to the process" [S4] (Windows 10 up to RS5). | M2 |
| Send window messages | Little to reach: the process creates no window. A thread has a message queue only after its first call to a User or GDI function [S5]; whether `sas.dll` makes one is not known. | Code review |
| Load a DLL into it by a global hook | Possible if the process has a message queue: a hook "can be used to inject a DLL into another process" [S6]. The policy against extension points blocks global hooks, AppInit DLLs and old input methods [S7]. | M4 |
| Influence its start | Environment: a NULL block is that of the caller, the service [S1], so the user's variables do not count. Program folder: writable by administrators only (P6). **Open:** drive letters belong to the logon session, and a local name hides the global one [S8]. The same page protects names defined at boot. Whether the loader can be led to another `sas.dll` that way is not said. | M4 |

### 2. Does the token stay reachable after the process has ended?

**Expected: yes.** A copy is an object of its own and lives as long as a handle to it. "The OS doesn't do anything special to clear" the flag from a copy [S4]. Forshaw starts new processes with such a copy, once its integrity level is not above the caller's [S4]. So the limit of 5 s is no protection.

### 3. What does a descriptor that admits only SYSTEM change?

It is given to `CreateProcessAsUserW` for the process and the thread, so there is no moment without it.

- `OpenProcess` checks the descriptor of the process [S9]. Without a handle to the process there is no way to its memory or, by `OpenProcessToken`, to its token.
- **The owner matters.** An owner has `WRITE_DAC` whatever the list says [S10] and could let themselves in. So the descriptor names SYSTEM as owner, or has an entry for OWNER RIGHTS (S-1-3-4), with which "the system ignores the implicit READ_CONTROL and WRITE_DAC" [S11].
- **The token has a descriptor of its own.** `DuplicateTokenEx` takes one. Whether the process then runs with this token object or with a copy that has another descriptor is not said.
- A program with `SeDebugPrivilege` gets in all the same [S9]. It is an administrator already.
- **It may break the call.** If `sas.dll`, or the part of Windows that answers it, opens the process or the token as the user, the call fails, and `SendSAS` reports no error.

### 4. What can the user gain that they do not have?

- **Setting the flag needs `SeTcbPrivilege`** [S4, S12]; a user cannot do it. Our service does it for them.
- **What the flag allows:** "Drive any application window by using the SendInput function", "Set journal hooks", "Use AttachThreadInput" [S13]. At the level of the user it is less: "the UI Access flag only permits bypassing a limited set of operations such as sending window messages" [S12].
- **What follows:** a program that runs as the user, without their knowledge, could operate an elevated window on the same desktop, and so act as an administrator. It does not reach the secure desktop, another session, or LocalSystem by the flag alone.
- **Whether they have it already:** by [S4] the UIAccess programs that come with Windows give a user such a token too. Then utsushi adds nothing new. It is described for Windows 10 up to RS5 only; M3 looks at a present system.
- **How Microsoft rates it:** UAC is "defense in depth" in the servicing criteria, not a boundary; UIPI is not named ([page](https://www.microsoft.com/en-us/msrc/windows-security-servicing-criteria)). In Administrator Protection, bypasses by UIAccess were fixed as vulnerabilities [S12]. So the flag should not be given away on the ground that it is worth little.

### 5. The alternatives

| | Way | Console | RDP session | Token within the user's reach | Cost |
|---|---|---|---|---|---|
| A | ADR-016 as it is: default descriptor | yes (P0) | yes (P0) | Yes, for the life of the process | – |
| B | A, with the descriptor of question 3 | M4 | M4 | Expected: no | A descriptor and a check |
| C | Created suspended, then protected | as B | as B | **For a moment**, between the creation and the protection: a suspended process can be opened | More steps than B, and weaker |
| D | `SendSAS(FALSE)` for the console, nothing for RDP | yes (P0); locked: M1 | **no** | No process | A locked RDP session that asks for Ctrl+Alt+Del cannot be unlocked: the exit criterion of P4 is not met there |
| **E** | **D for the console, B for RDP sessions** | as D | as B | No process on the console; expected: no in RDP | The condition of T-1 changes: "the console's session", not "nobody signed in" |

The process is created suspended in any case, to be put into its job before it runs (L-3's order). That is not a protection of its own.

**Proposed: E.** The console is the usual target, and there it needs no process with the flag. If M1 fails, B serves both. If M4 fails, D is what is left, or A with a known weakness; that is the Owner's decision (P4 instruction §3.4).

## Measurements

They need a signed-in user who is not an administrator. The stack of part 2 has one (`tester`), so they run there, in the same session of work.

| # | Measured | What it decides |
|---|---|---|
| M1 | `SendSAS(FALSE)` by the service, console locked and unlocked with a user signed in | D and E. The locked case was never tried. |
| M2 | A program of `tester` asks for write access to the process of way A and for its token, and whether a copy still has the flag after the process has ended | Questions 1 and 2: whether the weakness is real |
| M3 | The same request for the token of a UIAccess program that comes with Windows | Question 4: whether utsushi would add anything |
| M4 | Way B in an RDP session: the desktop changes, and the requests of M2 are refused for the process, the thread and the token. Then with the policies against extension points and against images not signed by Microsoft | B and E. Which of these protections `SendSAS` tolerates |

- **M1 needs no new code**: `utsushi-probe sas --token none`.
- **M2 to M4 need a small measuring program** in `tools/`, to be approved before it is written. It only asks for access and notes the answer; it changes no other process and starts nothing with a copied token. It is no product code and is removed after the review.
- **M4 needs an RDP session on the test stack**, through a forwarded port, without a port open to the internet.

## Also found

- `SendSAS` by a process that is not a service needs **User Account Control turned on** ([page](https://learn.microsoft.com/en-us/windows/win32/api/sas/nf-sas-sendsas)). With UAC off, RDP sessions would get no Ctrl+Alt+Del. ADR-016 does not say so. Proposed: the warning at start covers it too.
- The page asks for a manifest, a signature and a protected folder. P0 needed none of them, since the service sets the flag. This stays undocumented, as ADR-016 says.

## Taken into parts 2 and 3

Found while reading the instruction; the Owner agreed on 2026-12-28 to treat them there.

| Point | Part |
|---|---|
| A shortcut that the helper drops (§3.2, rule 2) is recorded in the service as held; R-1 does not name this case | 3 |
| With AltGr, rule 2 of §3.2 applies before rule 3, since Windows takes AltGr as Ctrl and Alt | 3 |
| Who replaces the Japanese keys of scancode clients: the service always, or the helper by the keyboard that Windows has | 2, 3 |
| Kana lock changes what a key types on a Japanese layout | 2, 3 |

## Sources

Read on 2026-12-28.

- [S1] [CreateProcessAsUserW](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessasuserw)
- [S2] [Mandatory Integrity Control](https://learn.microsoft.com/en-us/windows/win32/secauthz/mandatory-integrity-control)
- [S3] [OpenProcessToken](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-openprocesstoken)
- [S4] J. Forshaw, [Accessing Access Tokens for UIAccess](https://www.tiraniddo.dev/2019/02/accessing-access-tokens-for-uiaccess.html), 2019
- [S5] [PostThreadMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-postthreadmessagew)
- [S6] [SetWindowsHookExW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowshookexw)
- [S7] [UpdateProcThreadAttribute](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute)
- [S8] [Defining an MS-DOS Device Name](https://learn.microsoft.com/en-us/windows/win32/fileio/defining-an-ms-dos-device-name)
- [S9] [Process Security and Access Rights](https://learn.microsoft.com/en-us/windows/win32/procthread/process-security-and-access-rights)
- [S10] [Owner of a New Object](https://learn.microsoft.com/en-us/windows/win32/secauthz/owner-of-a-new-object)
- [S11] [Security identifiers](https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/manage/understand-security-identifiers)
- [S12] Project Zero, [Bypassing Administrator Protection by Abusing UI Access](https://projectzero.google/2026/02/windows-administrator-protection.html), 2026. Read in part.
- [S13] [User Account Control: Only elevate UIAccess applications that are installed in secure locations](https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/security-policy-settings/user-account-control-only-elevate-uiaccess-applications-that-are-installed-in-secure-locations)
