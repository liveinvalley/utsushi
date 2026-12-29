# P4 stage 1 report: security review, keyboard tests, specifications

Date: 2026-12-28, part 1 revised on 2026-12-29. Stage 1 has three pull requests; each adds its part here.

| Part | Role | Status |
|---|---|---|
| 1. Security review of the Ctrl+Alt+Del process | Architect | **Draft.** Documentation read; the measuring subcommands are written; no measurement has run yet. ADR-016 and design §17 item 9 change after them. |
| 2. Keyboard tests on a Japanese keyboard | Implementer | Not started |
| 3. Specifications | Implementer | Not started |

# Part 1: security review

The question of ADR-016: what can other processes of the same user do to a process that runs with the user's token and the UIAccess flag, while it calls `SendSAS(TRUE)`?

## Result so far

1. **Built as in P0, the process gives its flag away.** It gets the default descriptor of the user, so any program of that user can be expected to open it, change its memory or copy its token. The copy keeps the flag after the process has ended. A short life limits when this can be done, not what is gained.
2. **What is gained is the UIAccess flag, not administrator rights.** With it a program can send messages and input to windows of a higher integrity level on the user's desktop, such as the window of an elevated program.
3. **A descriptor alone does not close this.** Four protections are needed together (question 3). Whether `SendSAS` still works with them is measured (M4).
4. **Two ways are left, B and E.** B starts the protected process for the console and for RDP sessions alike. E starts it for RDP sessions only, and the service calls `SendSAS(FALSE)` for the console. **Proposed: M3 decides between them** (question 5).
5. **Nothing is measured yet.** The subcommands of `utsushi-probe` for it are written: `protect-target`, `hold`, `access-check` and `handle-sweep`. Hooks (vectors 6 and 7) are not measured, nor is what a copied token can be used for.

Sources are named by number, [S1] to [S19], and listed at the end. "Expected" marks a conclusion that no page states.

## The five questions

### 1. What can another process of the same user do while it lives?

| Way | Answer | Basis |
|---|---|---|
| Open it with write access, inject code | **Expected: yes**, with the default descriptor. It is "that of the user referenced in the hToken parameter" [S1]. The integrity level does not help: "no write up" [S2] stops lower levels only, and setting the flag as P0 did does not raise the level. | M2 |
| Take its token | **Expected: yes.** Opening the token needs only `PROCESS_QUERY_LIMITED_INFORMATION` [S3]. Forshaw describes the copy for the UIAccess programs of Windows: "This is allowed as long as you have any access to the process" [S4] (Windows 10 up to RS5). | M2 |
| Send window messages | Little to reach: the process creates no window. A thread has a message queue only after its first call to a User or GDI function [S5]; whether `sas.dll` makes one is not known. | Code review |
| Load a DLL into it by a hook | **Expected: yes**, if the process has a message queue and the integrity level of the caller: a hook "can be used to inject a DLL into another process" [S6]. The caller does not open the process for this, so **the descriptor does not stop it**. | Documentation only |
| Reach it through its console host | A console program that is started without a console gets a `conhost.exe`, which is expected to run as the user. Whether that holds a handle to the process is not said. | Avoided, question 3 |
| Reach it through a crash | Error reporting is expected to run as the user and to open the process that crashed. | Avoided, question 3 |
| Influence its start | Environment: a NULL block is that of the caller, the service [S1], so the user's variables do not count. Program folder: writable by administrators only (P6). **Open:** drive letters belong to the logon session, and a local name hides the global one [S8]. The same page protects names defined at boot. Whether the loader can be led to another `sas.dll` that way is not said. | Open |

### 2. Does the token stay reachable after the process has ended?

**Expected: yes.** A copy is an object of its own and lives as long as a handle to it. "The OS doesn't do anything special to clear" the flag from a copy [S4]. Forshaw starts new processes with such a copy, once its integrity level is not above the caller's [S4]. So the limit of 5 s is no protection.

### 3. What does a descriptor that admits only SYSTEM change?

It closes the direct ways: opening the process, and through it its memory and its token. It is given to `CreateProcessAsUserW` for the process and the thread, so there is no moment without it. A descriptor given there takes the place of the default one [S1]; Windows does the same for the processes of services [S14].

- `OpenProcess` checks the descriptor of the process [S9]. `OpenProcessToken` needs a handle with `PROCESS_QUERY_LIMITED_INFORMATION` [S3], the weakest right there is, and the descriptor refuses that too.
- **The owner matters.** An owner has `WRITE_DAC` whatever the list says [S10], for a process as well [S14], and could let themselves in. So the descriptor names SYSTEM as owner, or has an entry for OWNER RIGHTS (S-1-3-4), with which "the system ignores the implicit READ_CONTROL and WRITE_DAC" [S11].
- **A descriptor on the token is not counted on.** `DuplicateTokenEx` takes one, but Windows is expected to make a new token for the process, without it. The descriptor of the process is the barrier. M4 looks at the token too.
- A program with `SeDebugPrivilege` gets in all the same [S9]. It is an administrator already.

It does not close the hook, the console host and the crash of question 1. **So the protection has four parts:**

| # | Protection | Closes |
|---|---|---|
| 1 | Descriptor for process and thread: SYSTEM as owner, access for SYSTEM only | Opening the process, its memory, its token |
| 2 | Integrity level above that of the user's programs, as Windows does for UIAccess programs: "the current integrity plus 16 for normal users", High for an administrator with a split token [S4]; and the start policy against extension points, which blocks global hooks, AppInit DLLs and old input methods [S7] | Hooks |
| 3 | Start without a console (`DETACHED_PROCESS` [S15]), as P0 did | The console host |
| 4 | Error mode `SEM_NOGPFAULTERRORBOX`: "The system does not invoke Windows Error Reporting" [S16]. A child inherits the mode of its parent [S16], so it can hold from the start | The crash |

**They may break the call.** If `sas.dll`, or the part of Windows that answers it, opens the process or the token as the user, the call fails, and `SendSAS` reports no error. M4 tries them one after the other.

### 4. What can the user gain that they do not have?

- **Setting the flag needs `SeTcbPrivilege`** [S4, S12]; a user cannot do it. Our service does it for them.
- **What the flag allows:** "Drive any application window by using the SendInput function", "Set journal hooks", "Use AttachThreadInput" [S13]. At the level of the user it is less: "the UI Access flag only permits bypassing a limited set of operations such as sending window messages" [S12].
- **What follows:** a program that runs as the user, without their knowledge, could operate an elevated window on the same desktop, and so act as an administrator. It does not reach the secure desktop, another session, or LocalSystem by the flag alone.
- **Whether they have it already: not settled by documents.** By [S4] the UIAccess programs that come with Windows give a user such a token too. Then utsushi adds nothing new. But this is described for Windows 10 up to RS5 only. A search result said that Windows now clears the flag when the integrity level of a token is lowered; the page itself could not be read, so this is **not confirmed**. M3 looks at a present system, but only at whether the token can be reached.
- **How Microsoft rates it:** UAC is "defense in depth" in the servicing criteria, not a boundary; UIPI is not named ([page](https://www.microsoft.com/en-us/msrc/windows-security-servicing-criteria)). In Administrator Protection, bypasses by UIAccess were fixed as vulnerabilities [S12]. So the flag should not be given away on the ground that it is worth little.

### 5. The alternatives

| | Way | Console | RDP session | Token within the user's reach | Cost |
|---|---|---|---|---|---|
| A | ADR-016 as it is: default descriptor | yes (P0) | yes (P0) | Yes, for the life of the process | – |
| **B** | **A, with the four protections of question 3** | M4 | M4 | Expected: no | The protections and their check |
| C | Created suspended, then protected | as B | as B | **For a moment**, between the creation and the protection: a suspended process can be opened | More steps than B, and weaker |
| D | `SendSAS(FALSE)` for the console, nothing for RDP | yes (P0); locked: M1 | **no** | No process | A locked RDP session that asks for Ctrl+Alt+Del cannot be unlocked: the exit criterion of P4 is not met there |
| **E** | **D for the console, B for RDP sessions** | as D | as B | No process on the console; expected: no in RDP | As B, and the condition of T-1 changes: "the console's session", not "nobody signed in" |
| F | `WmsgSendMessage` of `wmsgapi.dll`, called by the service | reported | reported | No process | **Not recommended.** Microsoft does not document it. The reports are from the time of Windows 7, others say that it fails on Windows 10, and the author warns that it may stop working [S17] |

The process is created suspended in any case, to be put into its job before it runs (L-3's order). That is not a protection of its own.

**B and E side by side.** The protections are needed for RDP sessions in both.

| | B: the process everywhere | E: the service calls for the console |
|---|---|---|
| Test in CI, which has only a console | **The path of the product runs** | The path for RDP is tested by hand only |
| Cases | Somebody signed in or not, as in ADR-016 now | Also: console or RDP |
| Which session | The one asked for | The one at the console at that moment |
| Locked console | Seen in P0 without the protections | Never tried (M1) |
| When a process with the flag exists | At every Ctrl+Alt+Del with a user signed in | **For RDP sessions only**, so never in the default configuration, which serves the console |
| What it rests on | Behaviour that is not documented: the service sets the flag | For the console, the documented call. Chrome Remote Desktop does the same there [S18]; for RDP sessions it goes through its own RDP client [S19], which utsushi does not have |
| User Account Control off | Expected: no Ctrl+Alt+Del with a user signed in | The console still works |

**Proposed: M3 decides.**

- **A user can still reach the flag of a program of Windows: B**, with the limit named at M3. The process then gives the user nothing new, even if a protection has a gap. The main advantage of E falls away, and B is simpler and tested in CI.
- **Windows refuses it: E.** utsushi would then hold something that Windows guards, and the default configuration should not create it at all.

The four protections are built in both cases. If M1 fails, E is out. If M4 fails, D is what is left, or a way with a known weakness; that is the Owner's decision (P4 instruction §3.4).

## Adversarial coverage

The ways found by which a process of `tester` could reach the target P, whether a protection closes them, and what confirms it. The list is not proven to be complete. Attacker: another process of the same user, medium integrity. P: the user's token with the UIAccess flag, no window, about 5 s.

| # | Vector | Closed by | Confirmed by |
|---|---|---|---|
| 1 | Open with write, inject code | Descriptor 1 | M2 / M4 (`access-check`) |
| 2 | Open → `CreateRemoteThread` | Descriptor 1 | M4 (`create_thread`) |
| 3 | Open → `OpenProcessToken` → copy | Descriptor 1 | M4 (`TOKEN_DUPLICATE`) |
| 4 | `OpenThread` → `SetThreadContext` / APC | Thread descriptor | M4 (`set_context`) |
| 5 | Open with `DUP_HANDLE`, steal a handle P holds | Descriptor 1 | M4 (`dup_handle`) |
| 6 | Global hook | Extension-point policy (protection 2) | Documentation only [S7] |
| 7 | Hook on one thread | Integrity level (protection 2). The policy does not help here: "Local hooks still work with the Extension Point Disable policy enabled" [S7] | Not measured |
| 8 | A third party holds a handle to P (conhost, WER) | Protections 3, 4 | M4 (`handle-sweep`, read-only) |
| 9 | Redirect which DLL P loads | Environment, folder rights, DOS-device names [S1, S8] | Documentation only |
| 10 | AppInit DLLs, LSP, legacy IME | Extension-point policy (protection 2) | Documentation only [S7] |
| 11 | Window messages (shatter) | P creates no window | — |
| 12 | `SeDebugPrivilege` bypass | — (an administrator already) | Out of a user's reach |
| 13 | Open during creation (the suspended window) | Descriptor applied at creation, not after | M4 (`--suspended`) |

Folded into the design from this review: the descriptor is applied at creation for both process and thread, so there is no window (13); `access-check` tries `TOKEN_DUPLICATE`, `PROCESS_CREATE_THREAD` and `PROCESS_DUP_HANDLE` by name, not only a read open (2, 3, 5).

**What the measurements do not settle.** They show whether an open is refused (1 to 5, 13) and who holds a handle to the process (8). They do not cover vectors 6, 7, 9 and 10, and not whether a copy of a token can be *used*. For these the review rests on the documentation, and for the use of a copy on [S4], which describes Windows 10 up to RS5. For vector 9 no source gives an answer; it stays open.

## Measurements

They need a signed-in user who is not an administrator. The stack of part 2 has one (`tester`), so they run there, in the same session of work.

| # | Measured | What it decides |
|---|---|---|
| M1 | `SendSAS(FALSE)` by the service, console locked and unlocked with a user signed in | Whether E is possible. The locked case was never tried. |
| M2 | `tester` asks for each right to the process of way A, to its thread and to its token (`protect-target --protect none`, `access-check`) | Question 1: whether the weakness is real. Question 2, whether a copy keeps the flag after the end of the process, is not measured and rests on [S4]. |
| M3 | `tester` opens the token of a UIAccess program that comes with Windows; its flag and integrity level are read | **B or E.** Refused: E. Reached: this speaks for B, but does not prove it, since whether a copy can still be used rests on [S4], and a later change of Windows is reported (question 4) |
| M4 | Way B, on the console (also locked) and in an RDP session, with the protections added one after the other (`protect-target --protect ... --sas`): the desktop changes; every open of the process, the thread and the token is refused; only SYSTEM holds a handle to the process (`handle-sweep`) | Whether B and E work, and which protections `SendSAS` tolerates |

- **M1 needs no new code**: `utsushi-probe sas --token none`.
- **M2 to M4 use new subcommands** of `utsushi-probe`. `protect-target` starts a process as the product would, with the protections chosen one by one, and can let it call `SendSAS(TRUE)`. `access-check` and `handle-sweep` only ask for access, close what they get, and note the answer. They write to no other process and start nothing with a token they reached. Throw-away; removed after the review.
- **`handle-sweep` may find nothing**: if Windows hides the addresses of its objects from the caller, it says so instead of giving a result.
- **M4 needs an RDP session on the test stack.** FreeRDP on the Linux instance opens it, without a port open to the internet.

## Also found

- `SendSAS` by a process that is not a service needs **User Account Control turned on** ([page](https://learn.microsoft.com/en-us/windows/win32/api/sas/nf-sas-sendsas)). With UAC off, the process gets no Ctrl+Alt+Del through: with B on the console and in RDP sessions, with E in RDP sessions. ADR-016 does not say so. Proposed: the warning at start covers it too.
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

Read on 2026-12-28 and 2026-12-29.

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
- [S12] Project Zero, [Bypassing Administrator Protection by Abusing UI Access](https://projectzero.google/2026/02/windows-administrator-protection.html), 2026. Read in part: most of it could not be loaded.
- [S13] [User Account Control: Only elevate UIAccess applications that are installed in secure locations](https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/security-policy-settings/user-account-control-only-elevate-uiaccess-applications-that-are-installed-in-secure-locations)
- [S14] J. Forshaw, [Empirically Assessing Windows Service Hardening](https://www.tiraniddo.dev/2020/01/empirically-assessing-windows-service.html), 2020
- [S15] [Process Creation Flags](https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags)
- [S16] [SetErrorMode](https://learn.microsoft.com/en-us/windows/win32/api/errhandlingapi/nf-errhandlingapi-seterrormode)
- [S17] [Simulate Ctrl-Alt-Del in Windows Vista, 7 and Server 2008](https://softltd.wordpress.com/simulate-ctrl-alt-del-in-windows-vista-7-and-server-2008/)
- [S18] Chromium, [sas_injector_win.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/remoting/host/sas_injector_win.cc)
- [S19] Chromium, [rdp_client_window.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/remoting/host/win/rdp_client_window.cc)
