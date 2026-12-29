# P4 stage 1 report: security review, keyboard tests, specifications

Date: 2026-12-28, part 1 revised on 2026-12-29. Stage 1 has three pull requests; each adds its part here.

| Part | Role | Status |
|---|---|---|
| 1. Security review of the Ctrl+Alt+Del process | Architect | **Done**, approved with pull request #74. Way B decided on 2026-12-29; ADR-016, design §12.3 and §17 item 9 changed. |
| 2. Keyboard tests on a Japanese keyboard | Implementer | **Done**, pull request #75 |
| 3. Specifications | Implementer | **Done**, approved with pull request #76: [specifications.md](specifications.md) |

# Part 1: security review

The question of ADR-016: what can other processes of the same user do to a process that runs with the user's token and the UIAccess flag, while it calls `SendSAS(TRUE)`?

## Result

**The process is built as way B: with four protections, for the console and for RDP sessions alike.** Decided by the Owner on 2026-12-29, after the measurements. ADR-016 is amended.

1. **Built as in P0, the process gives its flag away.** Measured: a program of the same user can open it for writing, start a thread in it and reach its token (M2). By [S4] a copy of the token keeps the flag after the process has ended, so a short life limits when this can be done, not what is gained.
2. **What is gained is the UIAccess flag, not administrator rights.** With it a program can send messages and input to windows of a higher integrity level on the user's desktop, such as the window of an elevated program.
3. **With the four protections every open that was tried is refused, and `SendSAS` still works** (M4), on the console, on the locked console and in an RDP session. The descriptor is what refuses the opens; the integrity level alone leaves the token within reach.
4. **Windows leaves the token of its own on-screen keyboard within reach of the user** (M3). So a gap in our protections would probably give the user nothing new. That speaks for B over E, which avoids the process on the console.
5. **Not measured:** hooks (vectors 6 and 7), whether a copied token can be *used*, and whether Ctrl+Alt+Del of the protected process arrives in a **locked** RDP session (M4). There Windows Server 2025 did not ask for it, so unlocking did not need it.

Sources are named by number, [S1] to [S19], and listed at the end. "Expected" marks a conclusion that no page states.

## The five questions

### 1. What can another process of the same user do while it lives?

| Way | Answer | Basis |
|---|---|---|
| Open it with write access, inject code | **Yes, measured**, with the default descriptor. It is "that of the user referenced in the hToken parameter" [S1]. The integrity level does not help: "no write up" [S2] stops lower levels only, and setting the flag as P0 did does not raise the level. | M2 |
| Take its token | **The token can be opened, measured.** That needs only `PROCESS_QUERY_LIMITED_INFORMATION` [S3]. Forshaw describes the copy for the UIAccess programs of Windows: "This is allowed as long as you have any access to the process" [S4] (Windows 10 up to RS5). | M2 |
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

**They do not break the call.** `sas.dll`, or the part of Windows that answers it, could have opened the process or the token as the user. M4 tried them one after the other and together: `SendSAS` worked each time.

### 4. What can the user gain that they do not have?

- **Setting the flag needs `SeTcbPrivilege`** [S4, S12]; a user cannot do it. Our service does it for them.
- **What the flag allows:** "Drive any application window by using the SendInput function", "Set journal hooks", "Use AttachThreadInput" [S13]. At the level of the user it is less: "the UI Access flag only permits bypassing a limited set of operations such as sending window messages" [S12].
- **What follows:** a program that runs as the user, without their knowledge, could operate an elevated window on the same desktop, and so act as an administrator. It does not reach the secure desktop, another session, or LocalSystem by the flag alone.
- **Whether they have it already: not settled by documents.** By [S4] the UIAccess programs that come with Windows give a user such a token too. Then utsushi adds nothing new. But this is described for Windows 10 up to RS5 only. A search result said that Windows now clears the flag when the integrity level of a token is lowered; the page itself could not be read, so this is **not confirmed**. M3 shows that the token can be reached on Windows Server 2025, with the flag set; not whether a copy of it can be used.
- **How Microsoft rates it:** UAC is "defense in depth" in the servicing criteria, not a boundary; UIPI is not named ([page](https://www.microsoft.com/en-us/msrc/windows-security-servicing-criteria)). In Administrator Protection, bypasses by UIAccess were fixed as vulnerabilities [S12]. So the flag should not be given away on the ground that it is worth little.

### 5. The alternatives

| | Way | Console | RDP session | Token within the user's reach | Cost |
|---|---|---|---|---|---|
| A | ADR-016 as it is: default descriptor | yes (P0) | yes (P0) | Yes, for the life of the process | – |
| **B, chosen** | **A, with the four protections of question 3** | yes, also locked (M4) | yes (M4); locked: not settled | No (M4) | The protections and their check |
| C | Created suspended, then protected | as B | as B | **For a moment**, between the creation and the protection: a suspended process can be opened | More steps than B, and weaker |
| D | `SendSAS(FALSE)` for the console, nothing for RDP | yes, also locked (P0, M1) | **no** | No process | A locked RDP session that asks for Ctrl+Alt+Del cannot be unlocked: the exit criterion of P4 is not met there |
| **E** | **D for the console, B for RDP sessions** | as D | as B | No process on the console; no in RDP (M4) | As B, and the condition of T-1 changes: "the console's session", not "nobody signed in" |
| F | `WmsgSendMessage` of `wmsgapi.dll`, called by the service | reported | reported | No process | **Not recommended.** Microsoft does not document it. The reports are from the time of Windows 7, others say that it fails on Windows 10, and the author warns that it may stop working [S17] |

The process is created suspended in any case, to be put into its job before it runs (L-3's order). That is not a protection of its own.

**B and E side by side.** The protections are needed for RDP sessions in both.

| | B: the process everywhere | E: the service calls for the console |
|---|---|---|
| Test in CI, which has only a console | **The path of the product runs** | The path for RDP is tested by hand only |
| Cases | Somebody signed in or not, as in ADR-016 now | Also: console or RDP |
| Which session | The one asked for | The one at the console at that moment |
| Locked console | Works with the protections (M4) | Works (M1) |
| When a process with the flag exists | At every Ctrl+Alt+Del with a user signed in | **For RDP sessions only**, so never in the default configuration, which serves the console |
| What it rests on | Behaviour that is not documented: the service sets the flag | For the console, the documented call. Chrome Remote Desktop does the same there [S18]; for RDP sessions it goes through its own RDP client [S19], which utsushi does not have |
| User Account Control off | Expected: no Ctrl+Alt+Del with a user signed in | The console still works |

**M1 and M4 leave both open; M3 speaks for B.** The rule was set before the measurements: if Windows refuses a user the token of its own UIAccess programs, E, since utsushi would then hold something that Windows guards; if the token can be reached, B, since the main advantage of E falls away, and B is simpler and tested in CI.

It can be reached. **The Owner decided for B** (2026-12-29). E stays possible, should a later Windows refuse this or the call by the process stop working.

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

Run on 2026-12-29 on Windows Server 2025 (build 26100), on the EC2 stack of part 2, with `utsushi-probe` of commit ed24c90. `tester` (console) and `rdptester` (RDP session, FreeRDP) are signed in and are not administrators; their programs run at medium integrity. `access-check` and `handle-sweep` only ask for access, close what they get and note the answer. They write to no other process and start nothing with a token they reached.

**M1: `SendSAS(FALSE)` by the service, on the console.** Works with the session unlocked (desktop `Default` to `Winlogon`) and locked (from "Press Ctrl+Alt+Delete to unlock" to the password prompt). So E is possible.

**M2 and M4: the target process, seen by a program of the same user.** The console and the RDP session gave the same results.

| Protections | Open for reading, writing, a new thread, handles | Thread context | Token | `SendSAS(TRUE)` |
|---|---|---|---|---|
| none (way A, M2) | **open** | **open** | **open** (UIAccess, medium) | works |
| 1, descriptor | refused | refused | refused | works |
| 2a, integrity level | refused, but query is open | refused | **open** (UIAccess, 0x2010) | works |
| 2b, start policy | **open** | **open** | **open** | works |
| 4, error mode | **open** | **open** | **open** | works |
| all | refused | refused | refused | works |
| all, still suspended (vector 13) | refused | refused | refused | not called |

- Protection 3 (no console) held in every run, so it was not compared with a process that has a console.
- 2b and 4 are not meant to refuse an open. The table shows only that they do not disturb the call.
- **Locked console, all protections:** works, seen on pictures before and after.
- **Locked RDP session, all protections: not settled.** The call ran and the opens were refused, but the effect cannot be seen. A second run on the same day looked closer, with the setting that asks for Ctrl+Alt+Del in force before the session was opened:
  - 1 s, 10 s and 25 s after the lock the session showed the password prompt, never the request for Ctrl+Alt+Del. The console showed the request under the same setting.
  - Text could be typed into the prompt at once.
  - With text in the prompt, the call changed nothing. That proves nothing: on the console, where `SendSAS(FALSE)` had just worked, a second call at the prompt changed nothing either.
  - P0 saw the Ctrl+Alt+Del screen come up in a locked RDP session on Windows 11 with the Microsoft client, by the unprotected process ([A-pro](../p0/results/A-pro/matrix.md), seen by the Owner).
  - Only FreeRDP was tried here. Whether another client or Windows 11 asks for it is seen in stage 6 (test 5).
- **`handle-sweep`:** in every case only System and `csrss.exe` held handles to the process, both as LocalSystem.

**M3: `osk.exe`, a UIAccess program of Windows, started by `tester`.** Its token could be opened (UIAccess, integrity 0x2010), and the process for query. Memory, a new thread, handles and the thread were refused. This is the picture of protection 2a alone: Windows guards its own program less than way B guards ours. Whether a copy of the token can be used rests on [S4], and a later change of Windows is reported (question 4).

**The subcommands are not merged.** They were written for this review; they are in the history of this branch, last in ed24c90.

## Also found

- `SendSAS` by a process that is not a service needs **User Account Control turned on** ([page](https://learn.microsoft.com/en-us/windows/win32/api/sas/nf-sas-sendsas)). With UAC off, the process gets no Ctrl+Alt+Del through: with B on the console and in RDP sessions, with E in RDP sessions. ADR-016 now says so, and the warning at start covers it too.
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

# Part 2: keyboard tests on a Japanese keyboard

Run on 2026-12-29 by the Owner and the Architect. Steps, results and what was not shown: [keyboard-tests.md](keyboard-tests.md). `tools/p4-ec2` has the choice of the keyboard and the way for TigerVNC.

| Question | Result |
|---|---|
| Can Windows on EC2 be made to report a Japanese keyboard? | Yes: type 7, and the layout 0411 is a Japanese one |
| Do the Japanese keys of scancode clients need replacing? | Not on a server with a Japanese keyboard: the scan codes of TigerVNC work as they are. On one with a US keyboard 0x29 types `` ` `` |
| How can the helper read Caps Lock? | `GetKeyState` followed a change by another process each time. `GetKeyboardState` in a long-lived thread was one change behind. Measured as the signed-in user, not in the helper |
| Does Guacamole reach the server's IME? | Characters sent as keys: yes. The Japanese keys: **no**, the IME of the client takes them. With a trial extension of Guacamole: yes, without the mouse |
| Japanese text by the client's IME through Guacamole | Works with the product as it is |

**The exit criterion stays as it is** (Owner, 2026-12-29).

Open, for the proposals before part 3:

- ADR-009 counts on 0xff25 to turn the IME on. With this Guacamole and a Japanese IME at the client it does not arrive. The extension delivers a keysym for each Japanese key instead; the Owner asked whether it can have a repository of its own.
- The debounce of 200 ms drops a fast second press of Hankaku/Zenkaku as well.
- The Japanese keys on a server with a US keyboard; Kana lock.
- Caps Lock read by the helper, and keys held across a desktop switch: to be measured.
- `VK_IME_ON` had no effect in one session, and nobody knows why. It did not come back.

# Part 3: specifications

The formal text of every property of §4 is written, without proofs, and [specifications.md](specifications.md) maps the words to it. **Approved by the Owner on 2026-12-29; §1.1 there lists what goes beyond the decisions taken before.**

## Decided by the Owner on 2026-12-29

| Point | Decision |
|---|---|
| Japanese keys | Nothing for a language is built in. `keysym_overrides` maps them; the documentation has the sample |
| Characters | Windows is asked whether the key types the character now. No fixed tables; `keyboard` is only `auto` |
| Repeats | 50 ms, for entries with `repeat = false`; 80 ms in the extension of Guacamole |
| Shortcuts with another state of Shift | Dropped, but for letters |
| What a dead helper leaves down | Way G: the helper notes it |
| Desktop switch | Nothing is released for it |
| Ctrl+Alt+Del | Delete and Delete on the keypad, after the overrides; AltGr alone does not count |
| Swapped mouse buttons | The helper swaps them back |
| Extension of Guacamole | A repository of its own, in English; its switch keeps the client's IME in use |

The measurements behind them are in [keyboard-tests.md](keyboard-tests.md), last part.

## The points taken over from parts 1 and 2

| Point | Settled |
|---|---|
| A shortcut that the helper drops is recorded in the service as held | Harmless now: the service records keys, the helper items. A dropped press has no item, so nothing is released (R-1) |
| AltGr and the order of the rules | "The key types this character now" comes before the shortcut |
| Who replaces the Japanese keys of scancode clients | The service, by an entry of the listener, never by itself |
| Kana lock | `ToUnicodeEx` answers with it; no rule of its own |
| 0xff25 | No entry built in; one line of the sample |

## Trial bodies

| Proved with a trial body | Not tried |
|---|---|
| `Noted::new`, `message`, `retry` (R-1, H-1, Z-1), with a simple body | `Noted::end` |
| `Desk`: the state after each call meets `desk_ok` again (R-1 to R-3, Z-2). The bodies themselves were not written | The bodies of `Desk`; `keys`, `clipboard`, `clips`, `sas`, `input` |

Specifications §11 says what the trial left out. The largest risk that remains is the body of `Noted::message` in stage 3: today's injector has some 3,000 lines of proof for the same task.

## Also changed

- **`scripts/verify.sh`** named modules to Verus that it does not know: tests, Kani harnesses and files without verified code. That showed only now, since `utsushi-ipc` and `utsushi-rfb` have pending modules for the first time. It no longer names them.
- `utsushi-rfb` depends on `utsushi-ipc`, for the type of a key.
- ADR-009 and ADR-010, design §4.1, §6, §9, §12 and §17, the P4 instruction (version 1.2) and os-constraints §3 follow the decisions.

## Open, for later stages

- Whether the state of the keyboard read right after a `SendInput` shows what it pressed (stage 4, in CI, first).
- `GetAsyncKeyState` answers 0 when it fails, which looks like a key that is up. The helper opens the desktop with all rights, so the reasons that its page names should not occur; stage 4 tests it.
- Each *provide* with a zlib stream of its own, with real clients (stage 6).

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
scripts/verify.sh
```

Windows is not covered in the container; the CI jobs build it.
