# Windows API constraints

For the Owner and the Architect. P2 stage 5 found a bug that a sentence in the Windows documentation describes: on platform B, check 3 (sign out, sign in), every helper start in the new console session failed with access denied, because all helpers shared one job object and "All processes within a job must run within the same session as the job" ([AssignProcessToJobObject](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-assignprocesstojobobject)). Pull request #35 gave each helper its own job.

This document lists the documented constraints of every Windows API that the service and the helper call, checks the code against each, and says for each whether a formal proof would help. Section 4 proposes what to prove, for the Owner's approval (ADR-015).

Status: for review. The audit, its line numbers and the status columns of section 3 describe the code of `main` f32eb2c. Since then F1 and F2 were fixed in pull request #40, and F3 to F16 in the two pull requests of 2026-12-24 (each fix is in section 2.5).

## 1. How it was made

- Five audits, one per area: process, token and job; mutex, event, section and pipes; service control and session notifications; desktops and input; capture.
- Each constraint comes from the Microsoft Learn page of the API, read for this document, and quotes the sentence it rests on. A statement that comes from no page read is marked *(not read)*. No page that was asked for failed to load.
- Each was checked against the code that calls the API, in these situations: the console session changes (sign-out, switch user, restart); the helper dies at any moment, including while it holds the mutex; the service stops; the input desktop switches; the resolution changes; a handle value is wrong.
- Test-only code (`crates/utsushi/tests/service.rs`, the probe) is not covered.
- Added after F16: each call is also checked for its **effects**, what it changes in the system besides its result, and whether the design relied on an effect being harmless (section 3.6). The first audits checked only preconditions and results, and so missed F16.

Each row has a kind and a proof value.

| Kind | Meaning | Where it goes |
|---|---|---|
| **P** | A rule about the state or order of our own calls | A precondition (`requires`) of the trusted interface: a proof shows every call meets it |
| **N** | OS behaviour or timing that we cannot choose: an order of events, a failure, a value | Nondeterminism in the model: a proof shows the code copes with every case |
| **T** | Only a test shows it: undocumented, contradicted by the documentation, hardware, policy | A test (CI or hardware); listed as a trusted assumption |

The proof value (high, medium, low) weighs what a proof would add over the code as it is, review and tests. Low means one of these:
- the arguments are constant, and the first run shows any mistake;
- Rust ownership already guarantees it;
- a proof cannot reach it (real time, the inside of a driver).

## 2. Findings

Ordered by what they can break. "Checks" are the stage 5 checks that can show them.

### 2.1 To fix

| # | Finding | Where | Documentation | Failure | Proposal | Kind |
|---|---|---|---|---|---|---|
| F1 | The console is read, and the first helper started, before the service accepts session notifications. A notification in between is lost. | `os/service.rs:270-275`, `os/supervisor.rs:146` | Notifications go only to a service that accepts `SERVICE_ACCEPT_SESSIONCHANGE`; "a service will only be notified of a user logon if it is fully loaded before the logon attempt is made" ([HandlerEx](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nc-winsvc-lphandler_function_ex)) | At boot (check 8) the read gives `0xFFFFFFFF` (console being attached), the follower stays `Idle`, and the console connect arrives before `RUNNING`. No helper starts until the next notification. | Report `RUNNING`, then read the console | P |
| F2 | While the console is `None`, nothing wakes the follower. | `helper/follow.rs:212-223` | `WTSGetActiveConsoleSessionId` returns `0xFFFFFFFF` while the console "is in the process of being attached or detached" ([page](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-wtsgetactiveconsolesessionid)); no page promises another notification afterwards | The last notification of a sign-out is handled while the read still gives `None`. No helper until some later notification (checks 3, 4, 8). | While the console is `None`, read it again every second | N |
| F3 | A helper killed by the sign-out counts toward the back-off when its exit arrives before `WTS_SESSION_LOGOFF`. | `helper/follow.rs:160-171, 239-247` | No page states the order of the logoff notification and the death of the session's processes. "The shutdown or logoff then proceeds asynchronously" ([ExitWindowsEx](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-exitwindowsex)). | Seen in check 3 (B), and at every sign-out on B with the fixed build: the exit came 1.1 to 1.5 s before the notification and was counted ([results/B](results/B/results.md), note 4); the next helper waits the raised delay, and a start into the ending session may count again (at most 30 s). | **Decided (Owner, 2026-12-24): the procedure of section 2.4.** | N |
| F4 | When a section cannot be created or passed on, nothing recovers. | `helper/source.rs:155-161` | `CreateFileMappingW` "fails" without enough committable pages ([page](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw)) | A resolution change under memory pressure. The helper keeps answering pings, so the watchdog never fires, and the picture stays frozen until the next resize. | End the helper as a fault; the follower starts a new one | N |
| F5 | The result of `ResumeThread` is ignored. | `os/spawn.rs:300` | "If the function fails, the return value is (DWORD) -1" ([page](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-resumethread)) | The helper stays suspended, is logged as started, and is ended 5 s later as `NoHello`. The real error is never logged. | `u32::MAX` is a failed start: terminate, then `StartFailed` | P |
| F6 | `SetServiceStatus` can run after `SERVICE_STOPPED`. | `os/service.rs:139, 181` | "call SetServiceStatus [with STOPPED] one time only … any subsequent calls can cause the process to crash" ([page](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-setservicestatus)) | The network thread fails, and the service reports `STOPPED` while a stop control arrives: `STOP_PENDING` follows `STOPPED`. | Take the status handle when reporting `STOPPED` | P |
| F7 | A failure after start is reported as a clean stop. | `os/service.rs:173-181, 263-266` | "Enter the stopped state with an appropriate exit code if ServiceMain fails" (same page) | The listener fails, the exit code is 0, and the service control manager's recovery actions do not run. | Carry the error to the exit code | P |
| F8 | The helper closes a handle value it has not checked. On one error path it leaks it. | `utsushi-helper/src/process/section.rs:27`; `process/publish.rs:173-179` | Closing a handle another thread waits on: "the function's behavior is undefined" ([WaitForSingleObject](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject)) | A wrong value from the service names the helper's pipe or mutex, which the helper then closes. | Check the object type (`Section`) as for the other handles; close on every path | P |
| F9 | The same value is accepted for two handle arguments. | `utsushi-helper/src/process/handles.rs:30-52` | Close each handle once ([CloseHandle](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-closehandle)) | `--input 5 --output 5` gives two owners of one handle. Latent: the helper ends with `process::exit`. | Reject equal values | P |
| F10 | The input thread opens and closes the input desktop for each event. The result of `CloseDesktop` is ignored. | `utsushi-helper/src/desktop.rs:32, 63` | `CloseDesktop` fails "if the handle refers to the initial desktop of the calling process" ([page](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-closedesktop)). Whether that means this handle or any handle to that desktop is not stated. | If it means the desktop, every pointer move on Default leaks a handle, without limit and without a trace. | Log a `CloseDesktop` failure once. In CI, count the helper's handles before and after 10 000 pointer events (T). | T |
| F11 | The scan code is mapped with the helper's keyboard layout, the virtual key with the foreground window's. | `utsushi-helper/src/input.rs:368, 401` | To map with a given layout, "use the MapVirtualKeyEx function" ([MapVirtualKeyW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-mapvirtualkeyw)) | A shortcut on a layout whose scan codes differ (for example AZERTY Ctrl+A): programs that read scan codes see another key. | `MapVirtualKeyExW` with the same layout | P |
| F12 | The button state is recorded before `SendInput`. | `utsushi-helper/src/input.rs:163` | `SendInput` "returns the number of events that it successfully inserted"; zero when "blocked by another thread" ([page](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)) | After a refused send, the recorded state differs from Windows': a later button-up that was never down. That release is an input event with effects, as in F16: for the right button, a context menu. | Record what was inserted | P |
| F13 | A move rectangle with negative or empty parts is dropped, not sent as damage. | `utsushi-helper/src/capture/dxgi.rs:436-451` | No page limits the values of a move ([GetFrameMoveRects](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-getframemoverects)) | The client keeps stale pixels in that area until it changes again. | Send the clipped destination as damage, as for moves outside the frame | N |
| F14 | After `DXGI_ERROR_UNSUPPORTED`, DXGI is tried again only when the desktop or the output's place changes. | `utsushi-helper/src/capture/worker.rs:255-268` | "wait for system notification of desktop switches and mode changes and then call … again" ([DuplicateOutput1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_5/nf-dxgi1_5-idxgioutput5-duplicateoutput1)) | A mode change that keeps the place (for example a colour depth change). The helper stays on GDI until the next desktop switch. | Also retry every few seconds | N |
| F15 | While a helper runs, a change of the console session is seen only through `WTS_CONSOLE_CONNECT` or `WTS_CONSOLE_DISCONNECT`, or when the helper exits. | `os/supervisor.rs` (the console is read on a notification, an exit, a failed start, and every second while `None`; not before a start on a wake) | No page promises when a notification arrives ([WM_WTSSESSION_CHANGE](https://learn.microsoft.com/en-us/windows/win32/termserv/wm-wtssession-change)) | Measured on B, check 3: the notifications came 29 and 34 s after the read showed the new session. A start into the ending session that lives (as one did at the restart, A8) keeps its helper in the old session until then: no picture for about 30 s. | **Decided (Owner, 2026-12-24): read the console every second, always (section 2.4, step 1).** This replaces the earlier proposal to read only after a `Logoff`: the logoff notification may itself be late or lost. | N |
| F16 | `ReleaseAll` sends a release for every modifier and for the left, middle and right buttons, whether down or not. | `utsushi-helper/src/input.rs:185-196`; sent by the service to a new helper, and by the helper to itself when it ends by the pipe (`process/mod.rs:167`) | A release with no press is still an input event: "The DefWindowProc function generates the WM_CONTEXTMENU message when it processes the WM_RBUTTONUP or WM_NCRBUTTONUP message" ([WM_CONTEXTMENU](https://learn.microsoft.com/en-us/windows/win32/menurc/wm-contextmenu)) | Seen on B, check 5 again: Notepad's context menu opened under the pointer. An Alt or Win release alone may also open a menu bar or Start. | **(b), chosen by the Owner (2026-12-24):** the service puts in `ReleaseAll` what the dead helper held (it knows: `helper/sink.rs`), and the helper's own end releases only what its connections hold (a protocol change: codec version 2). Not chosen: (a) release only what Windows has down (`GetAsyncKeyState`): it cannot tell a key the person at the machine holds from one utsushi pressed, and it reads physical buttons while `SendInput` sends logical ones. | P |

### 2.2 Trusted assumptions, with the test that shows each

| # | Assumption | Documentation | Test |
|---|---|---|---|
| A1 | A process started in another session inherits handles. The helper gets its mutex, event and pipes this way. | Contradicted: "**Terminal Services:** You cannot inherit handles across sessions. Additionally, if this parameter is TRUE, you must create the process in the same session as the caller." ([CreateProcessAsUserW](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessasuserw)) | Works in CI (session 2, design §17 item 11) and on B: checks 1 and 2, and after sign-outs in checks 3, 4 and 8 (sessions 1, 3, 4, 5). If a Windows build ever enforced the sentence, every start would fail, as in check 3. Not inheriting at all (`DuplicateHandle` into the suspended helper, as for the section) is an alternative to put next to the current design if it ever fails. |
| A2 | The service process is not in a job. If it were, the helper would also join that job, which is in session 0: the same conflict as the bug. | A child is associated "with every job in the job chain of its parent process" ([Nested jobs](https://learn.microsoft.com/en-us/windows/win32/procthread/nested-jobs)); that services are not in a job is *(not read)* | Log `IsProcessInJob` at service start. **Does not hold on B**: `in_job=true` (CI: `false`), yet every helper start worked ([results/B](results/B/results.md), note 1). The service's job lets children leave it (`limit_flags=0x1800`), but a new helper is in some job all the same before the assignment; which one is not known (note 13). Every assignment worked, in three sessions. **P3**: also with two helpers at once on A and B, and three on C. |
| A3 | `CancelIoEx` releases a blocked synchronous pipe read or write in another thread. | Only implied ([CancelIoEx](https://learn.microsoft.com/en-us/windows/win32/api/ioapiset/nf-ioapiset-cancelioex)); [ReadFile](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-readfile) points to `CancelSynchronousIo` | The two `os/link.rs` tests, in CI on both architectures |
| A4 | `NtQueryObject` gives the type names `Mutant`, `Event`, `File`. | "may be changed or removed from Windows without further notice"; the names are on no page ([NtQueryObject](https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryobject)) | Every helper start in CI and on hardware |
| A5 | `GetSystemMetrics` gives physical pixels in a per-monitor-aware thread. | "should not be used if the calling thread is per-monitor DPI aware" ([GetSystemMetrics](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getsystemmetrics)) | Only a mixed-DPI multi-monitor test: P3 stage 7, check 9. Since P3 stage 6 the helper compares `SM_*VIRTUALSCREEN` with the box around the outputs of DXGI at every arrangement, and warns with both values if they differ. Holds in CI with one output, and on A for 100 % beside 150 %, on the right and on the left (P3 check 9). |
| A6 | Neither D3D nor a driver creates a window on the capture thread. | `SetThreadDesktop` "will fail if the calling thread has any windows or hooks on its current desktop" ([page](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setthreaddesktop)) | Checks 1 and 2: lock and UAC after DXGI ran |
| A7 | The desktop texture has one mip level, one array slice and no multisampling, so a staging copy with those values matches it. | Not stated; `CopyResource` needs "identical dimensions" ([page](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-copyresource)) | Log the source description once per duplication. Holds in CI and on B (1600×900). |
| A8 | A start into a session that is ending fails or dies, and does not hang. | No page | Checks 3, 4, 8. On B all three outcomes, none hung: refused (`os error 5`), died within 20 ms (`0xc000013a`, `0xc0000142`), and lived until the service stopped ([results/B](results/B/results.md), note 3). Living is the case of F15. |
| A9 | The manifest's PerMonitorV2 takes effect, so `DuplicateOutput1` is allowed. | The requirement is only in a comment of Microsoft's sample, on no Learn page | Log the thread's DPI awareness at helper start. Holds in CI and on B. **P3**: one helper of 17 on B logged `false`, and `DuplicateOutput1` worked in it. So the requirement, or that reading, is in doubt (design §17 item 17). |
| A10 | On a rotated output, dirty and move rectangles are in the coordinates of the surface, and `DXGI_MODE_ROTATION_ROTATE90` turns the picture clockwise. *Added in P3 stage 1.* | On no page read. Microsoft's sample computes so: `DestDirty.left = Width - Dirty->bottom; DestDirty.top = Dirty->left;` for 90° ([DisplayManager.cpp](https://github.com/microsoft/Windows-classic-samples/blob/main/Samples/DXGIDesktopDuplication/cpp/DisplayManager.cpp)) | P3 stage 7, check 10: holds for 90° on A |

### 2.3 Known and accepted

- Rotation: "the surface … is always in the un-rotated orientation" ([Desktop Duplication API](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api)). **Done in P3 stage 6**: the helper turns the picture upright (`utsushi-os/src/helper/outputs.rs`, H-2). The direction is A10.
- The service waits on the mutex with no time-out. A helper that is hostile, not just buggy, could hold the mutex while answering pings. This is a question for the trust model, not for the code.

### 2.4 F3 and F15: how the follower handles a sign-out (decided)

Decided by the Owner on 2026-12-24, after the measurements on B ([results/B](results/B/results.md), notes 3 to 5).

**The facts it rests on (B):**

1. The helper is killed 1.1 to 1.5 s before `WTS_SESSION_LOGOFF` arrives (3 of 3).
2. When the logoff notification arrives, the console is still the old session.
3. A start into an ending session is refused, or dies within 20 ms, or lives (A8).
4. Console notifications can be about 30 s late.
5. The code before this change ignores a console change while it waits out the back-off (`helper/follow.rs`, `Input::Console` in `Waiting`). So the new session waits for the back-off, at most 30 s.

**The procedure:**

1. The console is read every second, always. Notifications only make the reading earlier.
2. When a helper exits, the exit is counted provisionally, and the next start comes after the usual delay (1 s at first). So a real failure recovers as fast as before.
3. If a `Logoff(s)` for the helper's session, or a console change away from it, arrives within 3 s of the exit, all provisional counts of that window are undone: the delay returns to its value before the first of those exits.
4. A session that got a `Logoff` is marked as ending, once per session, for at most 30 s. No helper is started into a marked session, whichever came first, the exit or the logoff. A helper that runs in it is not stopped: it shows the sign-out screen while it lives. The mark ends when the console changes, at a `Logon` of that session, or after 30 s. After the 30 s it is not set again for that session until the console changes or a `Logon` of it arrives.
5. When the console changes to another session, the old helper is terminated and a helper is started there at once, without back-off.

**Candidates considered, and why not:**

| Candidate | Why not |
|---|---|
| (a) Keep counting | The new session waits for the back-off (fact 5), and starts go into the ending session |
| (b) A later `Logoff(s)` undoes the count and starts at once | The console is still the old session then (fact 2): it starts into the ending session on purpose |
| (c) Undo on `Logoff` or console change; start at once only if the console differs | The first delay (1 s) ends before the logoff arrives (fact 1), and only the last count is undone |
| (d) Wait 3 s before any start after an exit | Sound, but a real failure then recovers in 3 s, not 1 s |
| (e) Classify by exit code | The codes are on no page; `0xc0000142` also comes from a broken install, and not counting it would spin |
| (f) Ask the session's state at the exit | Whether it changes during a sign-out is on no page |
| (g) The helper reports the sign-out | Needs a window (A6), and whether a SYSTEM process gets the message is on no page |
| (h) No back-off | A helper that fails at start would restart every second, for ever |

**Adversarial review of the procedure.** The model: notifications may be missing, late, out of order or repeated.

- Found and fixed in the steps above:
  - a late or lost `Logoff` would leave a living helper in the old session, hence step 1 (always read);
  - two exits before the `Logoff` (helpers 5 and 6 of check 3), hence "all provisional counts" in step 3;
  - a repeated `Logoff(s)` would renew the mark for ever, hence "once per session" in step 4.
- Held:
  - a real failure (as check 5) recovers in 1 s and is counted;
  - a helper that fails at every start is counted every time, and the delay grows;
  - a `Logoff` of another session changes nothing;
  - a failure that coincides with a sign-out or a switch is not counted once, which is harmless;
  - a restart (check 8) goes as before.
- Remaining risks:
  - A start into an ending session that hangs. None was seen (A8, a test only). The code before this change has the same risk.
  - The 3 s window is tight. It was chosen from 1.1 to 1.5 s on B; the recheck of 2026-12-25 gave 1.38 s and **2.85 s**. Beyond it, one exit more is counted, as before this change: the delay is one step higher (2 s) until a helper has run 60 s. The start in the new session is not slowed, as it does not wait for the delay (step 5). *P3 stage 7*: 9.4 s on B, 5.2 and 5.3 s on A, 0.5 and 1.1 s on C. The window stays (ADR-006, amended 2026-12-28).
  - A sign-out that takes more than 30 s: after the mark ends, starts go into the ending session, with back-off up to 30 s, as before this change.

Shown on hardware on 2026-12-25 (B, two sign-outs, [results/B](results/B/results.md)): no start into the ending session after the `logoff` line, a helper in the new session 8 ms after the console reading that showed it, and `next_delay_s` back at 1.

### 2.5 The fixes

| # | Fix | Test |
|---|---|---|
| F1, F2 | Pull request #40. F2's reading while `None` is now part of F15's. | Hardware: [results/B](results/B/results.md), note 8 |
| F3, F15 | The procedure of 2.4: `helper/follow.rs`; `os/supervisor.rs` reads the console every second and before every start on a wake | Unit and property tests; check 3 again on hardware (B, 2026-12-25) |
| F4 | A section that cannot be created ends the helper (`Fault::NoSection`). So does the helper's `Error` message, which it sends only when it cannot use its section: until now the service only logged it, with the same frozen picture. | `tests/helper.rs` |
| F5 | A failed `ResumeThread` is a failed start; the process is terminated | Review only |
| F6 | The status handle is given up when `STOPPED` is reported, under the lock that every report holds | Review only |
| F7 | The end of the network thread, or a panic of the supervisor, gives a non-zero exit code | Review only |
| F8 | The helper takes a section handle only if it names a `Section`, and then owns it on every path | `process/handles.rs`, in CI on Windows |
| F9 | Equal handle values are refused | `process/handles.rs`, in CI on Windows |
| F10 | None needed: no handle leaks. 10 000 pointer events left the count as it was, 150 on x64 and 153 on arm64 (CI of pull request #48). | `tests/service.rs` counts the helper's handles before and after, in CI on Windows |
| F11 | `MapVirtualKeyExW` with the foreground window's layout, read once for each event | Review only |
| F12 | Keys (`keyboard.rs`) and buttons (`buttons.rs`) are recorded as `SendInput` inserted them. A refused press is not released and not tried again; a refused release stays recorded. | Unit tests |
| F13 | The part of a move's destination inside the frame is damage, whatever its source | `capture/dxgi.rs`, in CI on Windows |
| F14 | GDI hands back to duplication after 5 s at most. If that fails again, only the changes since the last picture are sent. | Review only |
| F16 | `ReleaseAll` carries the keys and buttons that the last helper of the session held (codec version 2); a helper that ends with the service releases only what its connections hold | `utsushi-helper/tests/release.rs` (the next helper releases exactly what the last one had pressed, for random input), `tests/helper.rs`; `tests/service.rs` in CI on Windows; check 5 again on hardware (B, 2026-12-25: no menu) |

**What F16's fix does not cover.** The service knows what it sent, not what the dead helper injected. In three cases the next helper can still release a key or button that is not down, or miss one:

- the press was on its way when the helper ended (a hung helper: up to 5 s of input);
- Windows refused the press (F12);
- the character was pressed as a shortcut, and the keyboard layout has changed since.

A helper that reported each injection to the service would narrow this, but not close it, as it can die between the injection and the report. H-1 must therefore state its rule across helpers for what the service sent, or take these cases as assumptions.

For A2 the service now logs the limit flags of its own job, and for each helper whether it was in a job before the service assigned it to one.

### 2.6 Found while writing the formal text

Writing L-1 to L-10 and H-1 to H-3 as formal text (ADR-019, [specifications.md](specifications.md) §7) showed places where the code after F1 to F16 does not keep the words. None was seen on hardware. Each fix comes with the move of its code into `utsushi-os`. *All fixed on 2026-12-25*, when the service (F17, F18, F19, F24) and the helper (F20 to F23, F25) began to run that code.

| # | Finding | Where | Breaks | Consequence | Fix that the formal text asks for |
|---|---|---|---|---|---|
| F17 | The helper's threads are started after it was resumed. If a thread cannot be started, the helper is terminated and the next start does not wait for its exit. | `os/spawn.rs`, `os/link.rs` (`start`) | L-5 | For a moment two helpers may run | Start the threads before `ResumeThread` |
| F18 | A failure to clear the inherit flag after the start is ignored. | `os/spawn.rs` (`spawn`) | L-3 | The next helper's handle list no longer names every inheritable handle | Clear before the resume; a failure is a failed start |
| F19 | A `Logon` is fed to the follower before the console reading that was just made. | `os/supervisor.rs` (`run`) | L-8 | A start by a reading up to 1 s old, in a session the console has left | Feed the reading first |
| F20 | The same key or button held twice is released twice: by two connections, or by two characters outside the BMP that share a surrogate. | helper `input.rs`, `keyboard.rs` | H-1 | The second release has no press. For the right button, a context menu, as in F16. The first release ends the other connection's drag. | Release when the last holder lets go |
| F21 | A virtual key of 0 from `VkKeyScanExW` is passed on. | helper `input.rs` (`virtual_key_for`) | H-1 | `KEYBDINPUT` allows 1 to 254 only | Treat it as "no key" |
| F22 | `ReleaseFrame` is called after a call on the frame returned `ACCESS_LOST`. | helper `capture/dxgi.rs` (`next`) | H-2 | None known: the duplication is dropped next | Skip it |
| F23 | `Attached` closes its desktop when dropped, while the thread is on it. | helper `desktop.rs` (`Drop`) | H-3 | The call fails, as expected there | Leave the handle to the end of the process |
| F24 | A refused `RUNNING` report is ignored. | `os/service.rs` (`set_status`) | L-7 | The console is followed without notifications | Stop as a failure |
| F25 | `RowPitch` is used without a check that a row fits. | helper `capture/dxgi.rs` (`read_rects`) | H-2 | A read outside the mapping, if a driver gave a smaller pitch | Check it; an error otherwise |

**A fourth case that F16's fix did not cover** (§2.5): a new helper that dies before it carries out `ReleaseAll`. The service forgot what was left down when it queued the message, so nobody released it. H-1 as worded is about releases without a press, and held. *Left as it was on 2026-12-25, then narrowed the same day by (E) below (Owner).*

The release and its record cannot happen at once, so each way leaves a moment in which a release is lost or made twice. Four ways were compared:

| | Way | Covers | Does not cover | Cost |
|---|---|---|---|---|
| A | Leave it | — | Every early death. With starts that fail one after another, the first one loses the record. | None |
| **E** | **A helper that ends before its `Hello` is taken not to have run: its `ReleaseAll` is kept for the next one, and what was queued after it is forgotten.** | A death before `Hello`: a process that never reaches `main`, the watchdog's "no hello", a console change right after the start. On hardware `Hello` came 18 to 89 ms after the start (11 starts). | A death between `Hello` and the release (about 1 ms: the input thread was ready less than 1 ms after `Hello`, 2 starts). An input thread that could not be started or does not run: `Hello` is sent before it starts. | Service only; no change of the protocol or of the formal text. Not proved: tests. |
| B | The helper confirms `ReleaseAll` with a message of its own | What E covers, and the two cases E does not | A death after the release and before the confirmation: released twice | Codec version 3; the formal text and proofs of `utsushi-ipc` |
| F | The helper counts the input messages it carried out in shared memory that outlives it; the service releases what was held after that many | What B covers, and the first case of §2.5 (input on its way to a helper that hung): no other way does | The message being carried out at the death | A section of its own and a fifth inherited handle (the frame section does not exist yet at the start); the contract of `create_suspended` (L-3), `Record` and the theorem of H-1 change; the service keeps the messages not yet counted |

**Chosen: E.** The early deaths that happen are before `Hello`, and E costs least. B pays a protocol change for some milliseconds. **F stays a candidate**: it is the only one that also covers a hung helper, which is likelier than the fourth case. To be weighed if that is seen on hardware.

What E adds:

- The decision is made when the helper has exited and its reader thread has read everything, not when its queue was found full.
- A release twice, if a helper carried out `ReleaseAll` and died before its `Hello` was written or read. Both must happen within the same milliseconds.
- While no helper can be started, the kept `ReleaseAll` gets older. If the person at the machine presses and releases one of its keys meanwhile, the release that follows has no press. This was so before for the time until the next start; now for as long as starts fail.
- Tests (both gone since P4, which replaces `ReleaseAll` with the section of notes; `utsushi-os/tests/keys_down.rs` takes their place): `helper/sink.rs` (kept over two helpers without `Hello`, sent once to one that said it; a full queue does not decide), `utsushi-helper/tests/release.rs` (with the real injector: nothing stays down and nothing is released without a press, for random input).

**A fifth case, found in this comparison, closed since.** If Windows refused a release of `ReleaseAll` (`SendInput` inserts fewer), the helper tried again only when it ended with the service. Since P3 a refused release is tried again before the next input and every second (`Injector::release_all`, `retry`).

## 3. Constraint tables

Rows are kept short. A row whose status is OK means the code meets the constraint in every situation of section 1.

### 3.1 Process, token, job (service)

| API ([page]) | Constraint | Code | Status | Kind | Value |
|---|---|---|---|---|---|
| [CreateJobObjectW](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-createjobobjectw) | "All processes associated with a job must run in the same session. A job is associated with the session of the first process to be assigned" | `os/spawn.rs` (one job per helper) | OK since #35 | P | **high**: the bug's own rule |
| [AssignProcessToJobObject](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-assignprocesstojobobject) | "All processes within a job must run within the same session as the job" | `os/spawn.rs:291` | OK since #35 | P | **high** |
| [Process creation flags](https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags) | `CREATE_SUSPENDED`: "does not run until the ResumeThread function is called" | `os/spawn.rs:275, 291, 300` | OK: assign, then resume; no resume when assign fails | P | **high**: the helper never runs outside its job |
| [ResumeThread](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-resumethread) | failure returns `(DWORD) -1` | `os/launch.rs` (`Checked::resume`) | F5 | P | medium |
| [UpdateProcThreadAttribute](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute) | handle list: handles "must be created as inheritable handles and must not include pseudo handles"; bInheritHandles TRUE; the value "must persist until the attribute list is destroyed" | `os/launch.rs` (`Attribute`) | OK | P | **high**: inheritable, real and distinct at the call, cleared on every path |
| [SetHandleInformation](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-sethandleinformation) | an inheritable handle goes to any child created with bInheritHandles TRUE | `os/handle.rs:41`, `os/spawn.rs:213-222` | OK: only the supervisor thread creates processes | P | medium |
| [InitializeProcThreadAttributeList](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-initializeprocthreadattributelist) | the first call fails by design; delete when finished | `os/launch.rs` (`Attribute`) | OK | P | medium |
| [CreateProcessAsUserW](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessasuserw) | "You cannot inherit handles across sessions" | `os/launch.rs` (`create`) | A1 | T | none: a proof cannot settle it |
| CreateProcessAsUserW | the token needs `TOKEN_QUERY`, `TOKEN_DUPLICATE`, `TOKEN_ASSIGN_PRIMARY` | `os/launch.rs` (`HelperToken`) | OK | P | low: a constant |
| CreateProcessAsUserW | "The process is run in the session specified in the token" | `os/launch.rs` (`HelperToken`) | OK: a new token for each start | P | medium: token session = start session |
| CreateProcessAsUserW | lpDesktop: full access to the window station and desktop | `os/launch.rs` (`create`) | OK for SYSTEM; a session being created: A8 | T | low |
| CreateProcessAsUserW | "returns before the process has finished initialization" | `os/link.rs:276` (the exit is seen) | OK | N | low |
| [SetTokenInformation](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-settokeninformation), [TOKEN_INFORMATION_CLASS](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ne-winnt-token_information_class) | `TokenSessionId` needs the Act As Part Of the Operating System privilege | `os/launch.rs`, `os/token.rs` | OK as LocalSystem *(not read: that LocalSystem holds it)* | T | low: configuration |
| [DuplicateTokenEx](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-duplicatetokenex) | NULL attributes: "the handle cannot be inherited" | `os/launch.rs` (`copy`) | OK | P | low |
| [SetInformationJobObject](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-setinformationjobobject) | `KILL_ON_JOB_CLOSE` needs the extended structure | `os/spawn.rs:65-75` | OK | P | low |
| [Nested jobs](https://learn.microsoft.com/en-us/windows/win32/procthread/nested-jobs) | a child joins its parent's job chain | `os/spawn.rs:267` | A2 | T | medium as an assumption |
| [TerminateProcess](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-terminateprocess) | "asynchronous; it initiates termination and returns immediately" | `os/spawn.rs:95`; `helper/follow.rs:149-155` (`Stopping` until `Exited`) | OK | P / N | **high**: no start while a helper process exists |
| TerminateProcess | fails with access denied after the process has ended | `os/spawn.rs:95` (ignored) | OK | N | low |
| [GetExitCodeProcess](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getexitcodeprocess) | `STILL_ACTIVE` while running | `os/link.rs:328` (after the handle is signalled) | OK | P | low |
| [WaitForMultipleObjects](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitformultipleobjects) | a handle closed during the wait: "undefined"; no duplicate handles; the smallest index wins | `os/link.rs:273-281` | OK: the waiter owns both; process at index 0 | P | low: ownership |
| [CloseHandle](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-closehandle) | close once; closing a process handle does not end the process | `Handle` drop; `os/spawn.rs:295, 301` | OK | P | low: ownership |
| [WTSGetActiveConsoleSessionId](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-wtsgetactiveconsolesessionid) | `0xFFFFFFFF` during attach or detach | `os/supervisor.rs:45-49` | OK as a value; F2 for what follows | P / N | medium: never `Start(0xFFFFFFFF)` |
| [WTSQueryUserToken](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsqueryusertoken) (P4) | "must be running within the context of the LocalSystem account and have the SE_TCB_NAME privilege" | `UserToken` (`os/launch.rs`) | OK. The supervisor asks only for a session of the last reading with a user | P: T-1 | medium |
| [SendSAS](https://learn.microsoft.com/en-us/windows/win32/api/sas/nf-sas-sendsas) (P4) | no return value; the caller is a service, or has the UIAccess flag and "User Account Control must be turned on"; the local policy must allow it | `SasOs::send_sas_to_console`; the process of ADR-016 (`os/sas.rs`) | OK. The policy and UAC are read at start and warned about | P: T-1 / T | medium |
| `CreateProcessAsUserW` for the Ctrl+Alt+Del process (P4) | as for a helper, but with the user's token and no handle | `SasOs::create_sas`, `confine_sas`, `resume_sas` | OK: L-3 holds for it too | P: T-1, L-3 | **high** |
| `SetTokenInformation` with `TokenUIAccess` and another `TokenIntegrityLevel` (P4) | needs the Act As Part Of the Operating System privilege; no page says that a service may set UIAccess for a process that it starts. A lower level takes the flag away again (measured), so it is set last | `os/token.rs`; for the Ctrl+Alt+Del process (ADR-016) and for each helper (ADR-021) | OK: read back after it is set; CI | T | **high**: see the next row |
| [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) for a process of a higher level (P4) | "This function is subject to UIPI. Applications are permitted to inject input only into applications that are at an equal or lesser integrity level"; neither the result nor `GetLastError` says that it was blocked | helper `input.rs`; `os/token.rs` | OK with the UIAccess flag: input reaches the Ctrl+Alt+Del screen and the lock screen (CI). Without it, it is lost silently (measured) | T | **high**: no unlock |
| `UpdateProcThreadAttribute` with `PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY` (P4) | "The specified policy overrides the policies set for the application and the system and cannot be changed after the child process starts running"; "Local hooks still work" with the extension points disabled | `os/launch.rs` (`sas`) | OK: the process sets no hook, and needs no DLL that Microsoft has not signed; it checks the second policy itself | T | medium |
| [GetProcessMitigationPolicy](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocessmitigationpolicy), GetSecurityInfo, GetTokenInformation on a suspended process (P4) | no page says that they answer for a process that has not run yet | `os/launch.rs` (`Created::check`) | OK: every start is a test of it, since a wrong answer keeps the process from running | T-3 / T | medium: no helper |
| [SetErrorMode](https://learn.microsoft.com/en-us/windows/win32/api/errhandlingapi/nf-errhandlingapi-seterrormode) (P4) | "A child process inherits the error mode of its parent process"; it is one for the whole process | `os/sas.rs` (`no_error_reporting`), once, before any process is started | OK. The helpers inherit it too: a crash of one starts no error reporting | T | medium |

### 3.2 Mutex, event, section, pipes

| API ([page]) | Constraint | Code | Status | Kind | Value |
|---|---|---|---|---|---|
| [WaitForSingleObject](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject), [Mutex objects](https://learn.microsoft.com/en-us/windows/win32/sync/mutex-objects) | `WAIT_ABANDONED`: the caller owns the mutex, and the protected data "is in an undefined state" | `os/section.rs:79-93`; `helper/source.rs:103-131`; helper `process/handles.rs:129-135` | OK: the service drops the section's data | P | **high**: no data from an abandoned lock is used |
| [ReleaseMutex](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-releasemutex) | fails if the caller does not own it; once per acquisition | `os/section.rs:83, 88`; helper `process/handles.rs:135` | OK: same function and thread, no nesting | P | medium |
| WaitForSingleObject | INFINITE returns only when signalled | `os/section.rs:79` | §2.3 (hostile helper) | N | low |
| [CreateEventW](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createeventw), [SetEvent](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-setevent) | auto-reset; "Setting an event that is already set has no effect" | helper `process/publish.rs:251`; `os/link.rs:273` | OK: the reader collects all damage since the last collection (I-4) | N | medium: already in the section's proof (I-4); the event only wakes |
| [CreateFileMappingW](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw) | page-file backed: "initial contents … are 0 (zero)"; a size is required; can fail for lack of commit | `os/section.rs:38-47`; `helper/source.rs:111, 155-161` | OK; F4 | P / N | **high** for zero-filling: "sequence 0 = not yet published" rests on it |
| `CreateFileMappingW` for the notes (P4) | the same sentence: zero names no item | `ServiceOs::create_notes` (`os/spawn.rs`) | OK. A handle that goes to one helper after another: inheritable only during a start, as the others (L-3) | P: Z-1 | **high**: a note that nobody wrote would release a key |
| [MapViewOfFile](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-mapviewoffile) | "All bytes must be within the maximum size"; offset aligned; `FILE_MAP_WRITE` needs `PAGE_READWRITE` | `os/section.rs:52`; helper `process/section.rs:24` | OK | P | medium: success means `len` bytes mapped, the premise of `RawSection::new` |
| [UnmapViewOfFile](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-unmapviewoffile) | the address returned by the map | both `section.rs` | OK | P | low: ownership |
| [DuplicateHandle](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-duplicatehandle) | into the helper: `PROCESS_DUP_HANDLE`; the value is passed by IPC; `DUPLICATE_CLOSE_SOURCE` closes "regardless of any error status" | `os/link.rs:101-127`; `helper/source.rs:166-174` | OK: a value is closed remotely only if it never reached the helper | P | **high**: closing a reused value in the helper would be silent |
| CloseHandle (helper) | a valid handle | helper `process/section.rs:27` | F8 | P | medium |
| [CreatePipe](https://learn.microsoft.com/en-us/windows/win32/api/namedpipeapi/nf-namedpipeapi-createpipe), [Anonymous pipe operations](https://learn.microsoft.com/en-us/windows/win32/ipc/anonymous-pipe-operations) | synchronous only; default buffer size when 0 | Rust `std::io::pipe` (`os/spawn.rs:202-203`) | OK | P / N | low |
| [ReadFile](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-readfile) | a read returns what one write completed (short reads); a closed write end gives `ERROR_BROKEN_PIPE` | `helper/wire.rs:89-97` | OK: framing reads any split | N | medium: already tested by stage 3 |
| [WriteFile](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-writefile) | blocks while the pipe is full; a closed read end gives `ERROR_BROKEN_PIPE` | `helper/wire.rs:110` | OK: neither reader waits on anything else | N | medium: stage 3 rule 1 |
| [CancelIoEx](https://learn.microsoft.com/en-us/windows/win32/api/ioapiset/nf-ioapiset-cancelioex), [CancelSynchronousIo](https://learn.microsoft.com/en-us/windows/win32/fileio/cancelsynchronousio-func) | synchronous cancellation is documented for `CancelSynchronousIo` | `os/link.rs:303, 315` | A3 | T | none |
| [NtQueryObject](https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryobject) | "may be changed or removed" | helper `process/handles.rs:55-101` | A4 | T | none |
| [GetFileType](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfiletype) | `FILE_TYPE_PIPE` covers sockets and named and anonymous pipes | helper `process/handles.rs:93-98` | OK | P | low |
| helper arguments | each handle closed once | helper `process/handles.rs:30-52` | F9 | P | medium |

### 3.3 Service control and sessions

| API ([page]) | Constraint | Code | Status | Kind | Value |
|---|---|---|---|---|---|
| [StartServiceCtrlDispatcherW](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-startservicectrldispatcherw) | call it "within 30 seconds" of start | `main.rs`, `os/service.rs:60-76` | OK | P | low |
| [RegisterServiceCtrlHandlerExW](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-registerservicectrlhandlerexw) | before the first `SetServiceStatus` | `os/service.rs:94-96, 166-172` | OK | P | medium |
| [SetServiceStatus](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-setservicestatus) | no controls accepted during `START_PENDING`; `STOPPED` once, nothing after; an exit code on failure | `os/service.rs:93-121, 139, 181` | OK, F6, F7 | P | **high** for "nothing after `STOPPED`" |
| SetServiceStatus, [SERVICE_STATUS](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/ns-winsvc-service_status) | the next report before `dwWaitHint` elapses | `os/service.rs:113-118` (10 s) | OK if start and stop take less than 10 s; stop is 2 s plus one supervisor step | N | low: seconds are outside a proof |
| [HandlerEx](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nc-winsvc-lphandler_function_ex) | return at once, avoid locks; return values per control; for session change the data is a `WTSSESSION_NOTIFICATION` | `os/service.rs:131-160` | OK: two short locks, no blocking | P | medium |
| HandlerEx | logon notified only "if it is fully loaded before the logon attempt" | `os/service.rs:270-275` | F1 | P | **high** |
| HandlerEx, [Service control handler](https://learn.microsoft.com/en-us/windows/win32/services/service-control-handler-function) | after STOP, no more controls; SHUTDOWN: "about 20 seconds" | `os/supervisor.rs:271-302` | OK: about 2 s | P / N | medium |
| [WM_WTSSESSION_CHANGE](https://learn.microsoft.com/en-us/windows/win32/termserv/wm-wtssession-change) | the codes; no order, delivery or timing is promised | `os/supervisor.rs:166-178` | OK for console changes (the console is read again each time); F3 for logoff | N | **high**: the interleaving the follower must cope with |
| [ExitWindowsEx](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-exitwindowsex), [Logging off](https://learn.microsoft.com/en-us/windows/win32/shutdown/logging-off), [HandlerRoutine](https://learn.microsoft.com/en-us/windows/console/handlerroutine) | logoff "proceeds asynchronously"; interactive processes end before the console's logoff signal | — | the helper's death at sign-out is undocumented; exit code `0x40010004` is `DBG_TERMINATE_PROCESS` ([MS-ERREF](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-erref/596a1078-e883-4972-9bbc-49e60bebca55)), and that sign-out uses it is *(not read)* | T | low: model it as "the helper may die at any time" |
| [ProcessIdToSessionId](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-processidtosessionid) | 0 on failure | helper `process/mod.rs:94-96` (logged only) | OK | P | low |

### 3.4 Desktops and input (helper)

| API ([page]) | Constraint | Code | Status | Kind | Value |
|---|---|---|---|---|---|
| [OpenInputDesktop](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-openinputdesktop) | the process needs a window station that receives input | `desktop.rs:48`; the service passes `winsta0\default` | OK | P | medium: a precondition of the service's start |
| [Desktops](https://learn.microsoft.com/en-us/windows/win32/winstation/desktops) | the Winlogon desktop admits few accounts, "including the LocalSystem account" | the helper's token is SYSTEM | OK | P | medium |
| [SetThreadDesktop](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setthreaddesktop) | fails if the thread has windows or hooks; the desktop must be of the process's window station | `desktop.rs:67` | OK for our code; A6 for D3D | P / T | medium: a lint against window and hook creation is cheaper |
| [CloseDesktop](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-closedesktop) | fails if a thread uses the handle, or for the initial desktop | `desktop.rs:58-87` | OK in order (the old handle is closed after the switch); F10 | P / T | **high** for the order across paths |
| [GetUserObjectInformationW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getuserobjectinformationw) | a short buffer copies nothing | `desktop.rs:16-24` | OK | P | low |
| [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) | UIPI fails silently; returns the count inserted; "does not reset the keyboard's current state"; a release with no press is still an input event (3.6) | `input.rs:163, 239-259`; service `helper/sink.rs:83-91` (`ReleaseAll`) | F12; the warning text names the wrong cause | P / N | medium |
| [KEYBDINPUT](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-keybdinput) | `KEYEVENTF_UNICODE` needs wVk 0 and combines only with `KEYEVENTF_KEYUP`; wVk in 1..254 | `input.rs:351-389` | OK | P | **high**: a pure, total function |
| [MOUSEINPUT](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-mouseinput) | `VIRTUALDESK` with `ABSOLUTE`; 0..65535; mouseData only with wheel or X buttons | `input.rs:266-323` | OK | P | **high**: pure arithmetic |
| [GetSystemMetrics](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getsystemmetrics) | not for per-monitor-aware threads; 0 on failure | `input.rs:288-291`; `capture/gdi.rs:14` | A5; OK for 0 (no division by zero) | T / P | low |
| [MapVirtualKeyW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-mapvirtualkeyw) | uses the calling thread's layout | `input.rs:368` | F11 | P | medium |
| [GetKeyboardLayout](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getkeyboardlayout), [VkKeyScanExW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-vkkeyscanexw) | another process's thread; -1 when no key; the high byte may ask for more than Shift, Ctrl and Alt | `input.rs:397-404` | OK for -1; a layout from another process is *(not read)* | T | low |
| [GetForegroundWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getforegroundwindow), [GetWindowThreadProcessId](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowthreadprocessid) | may be NULL; 0 for an invalid window | `input.rs:397-399` | OK | N | low |
| [GetCursorPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getcursorpos) | "The input desktop must be the current desktop" | `input.rs:408-413`, not called | OK (unused) | P | — |
| [ToUnicodeEx](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-tounicodeex) (P4) | "If bit 2 is set, keyboard state is not changed (Windows 10, version 1607 and newer)". Without it a call would use up a dead key that the user has typed. A negative result is a dead key. | helper `keyboard.rs` | OK: always with bit 2. Measured for five layouts ([keyboard-tests.md](../p4/keyboard-tests.md)) | T | medium |
| [GetAsyncKeyState](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getasynckeystate) (P4) | **0 if the call fails**, which looks like "up": the thread's desktop is not the active one, or the foreground thread is another process's and the thread lacks `DESKTOP_HOOKCONTROL` or `DESKTOP_JOURNALRECORD` on its desktop | helper `keyboard.rs` | OK by the rights: the helper opens the desktop with `GENERIC_ALL` (`desktop.rs`), and attaches before each input. Right after a `SendInput` it shows what that pressed (CI, both architectures) | T | **high**: every Shift would be missed |
| [GetKeyState](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getkeystate) (P4) | "changes as a thread reads key messages from its message queue"; the input thread reads none | helper `keyboard.rs`, for the locks | Measured: Caps Lock follows other processes in a long-lived thread of LocalSystem | T | medium |
| [OpenClipboard](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-openclipboard) (P4) | "fails if another window has the clipboard open"; with a NULL window `SetClipboardData` fails after `EmptyClipboard` | helper `clipboard.rs` | OK: a window of its own; tried 20 times in 0.5 s | P / N | medium |
| [SetClipboardData](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setclipboarddata) (P4) | the memory was allocated with `GMEM_MOVEABLE`; "If SetClipboardData succeeds, the system owns the object" | helper `clipboard.rs` | OK: freed by us only after a failure | P | medium |
| [GetClipboardData](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboarddata) (P4) | the handle must not be freed or left locked, nor used after `CloseClipboard`; "should copy the data immediately" | helper `clipboard.rs` | OK: copied and unlocked before the clipboard is closed. It waits for an owner that renders late: see 3.6 | P | medium |
| [AddClipboardFormatListener](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-addclipboardformatlistener) (P4) | posts `WM_CLIPBOARDUPDATE` to a window, so its thread reads messages and cannot change its desktop | helper `clipboard.rs` | OK: it does not follow a desktop switch (A6) | N | medium |
| [Clipboard formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats) (P4) | `ExcludeClipboardContentFromMonitorProcessing`: "Place any data on the clipboard in this format to prevent all clipboard formats being included in the clipboard history or synchronized to the user's other devices" | helper `clipboard.rs` | OK: such a text is not sent, nor one with `CanIncludeInClipboardHistory` = 0. A process of the System level is not shown these formats if a program below that level put them there; no page read says so (measured). So the helper runs at the High level (ADR-021) | T | **high**: a password would be sent |
| [CloseClipboard](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-closeclipboard) (P4) | not on its page: Windows keeps the token of the thread that closes a changed clipboard, and `GetClipboardAccessToken` gives it to any program (measured) | helper `clipboard.rs` (`Open`, `as_nobody`) | OK: called under `ImpersonateAnonymousToken`; if `RevertToSelf` fails, the helper ends | T | medium |
| [SetThreadDpiAwarenessContext](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setthreaddpiawarenesscontext) (P4) | if the context is invalid, "the thread will not be updated and the return value will be NULL" | helper `dpi.rs`, at the start of the threads that capture, read the outputs or inject | OK: logged before and after; a failure is only logged | T | low |
| [Default DPI awareness](https://learn.microsoft.com/en-us/windows/win32/hidpi/setting-the-default-dpi-awareness-for-a-process) | the manifest's PerMonitorV2 | `utsushi-helper.manifest` | A9 | T | low |

### 3.5 Capture (helper)

| API ([page]) | Constraint | Code | Status | Kind | Value |
|---|---|---|---|---|---|
| [AcquireNextFrame](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-acquirenextframe), [ReleaseFrame](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-releaseframe) | "must release the frame before it acquires the next"; no release without a frame | `capture/dxgi.rs:220-238` | OK | P | **high**: a held/not-held state that a later early return would break |
| GetFrameMoveRects, GetFrameDirtyRects, GetFramePointerShape | only while the frame is held; buffer of `TotalMetadataBufferSize` | `capture/dxgi.rs:322, 406-469` | OK | P | **high** (same state) |
| all duplication calls | `DXGI_ERROR_ACCESS_LOST`: "must release the IDXGIOutputDuplication interface and create a new" one | `capture/worker.rs:138-157` | OK | P | **high**: a lost object is never used |
| [DuplicateOutput](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput), [DuplicateOutput1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_5/nf-dxgi1_5-idxgioutput5-duplicateoutput1) | one duplication per output per process; the device from the output's adapter | `capture/worker.rs:138-147`; `capture/dxgi.rs:65-87` | OK | P | medium |
| DuplicateOutput(1) | errors: `E_ACCESSDENIED` (secure desktop), `UNSUPPORTED`, `NOT_CURRENTLY_AVAILABLE` (limit of four), `SESSION_DISCONNECTED` | `capture/worker.rs:158-173` | OK; F14 | N | medium: each is handled and nothing spins, which a proof can show; whether capture recovers it cannot |
| [D3D11CreateDevice](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-d3d11createdevice), [CreateDXGIFactory1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-createdxgifactory1), [EnumAdapters1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgifactory1-enumadapters1), [EnumOutputs](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiadapter-enumoutputs) | adapter given → driver type UNKNOWN; no mixing of DXGI 1.0 and 1.1; a new factory after adapter changes; session 0 gives `NOT_CURRENTLY_AVAILABLE` | `capture/dxgi.rs:60-154` | OK | P / N | low: constants |
| [DXGI_OUTDUPL_FRAME_INFO](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_frame_info), [POINTER_POSITION](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_pointer_position) | `LastPresentTime` 0: no new image; position valid only if visible | `capture/dxgi.rs:248-265`; `process/publish.rs:355` | OK | P | medium |
| move and dirty rectangles | process moves before dirty | `capture/dxgi.rs:322-362`; `process/publish.rs:322-339` | OK: moves are sent as damage; F13 | P | medium |
| [CreateTexture2D](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11device-createtexture2d) | without initial data the content is undefined until written | `capture/dxgi.rs:286-320` (`has_picture`) | OK | P | **high**: a stale or garbage picture after a refactor |
| [CopyResource](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-copyresource) | identical dimensions, compatible formats, not mapped | `capture/dxgi.rs:313` | OK; A7 | P | medium |
| [CopySubresourceRegion](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-copysubresourceregion) | the box inside the source; outside the destination "undefined … might result in … removal of the rendering device" | `capture/dxgi.rs:324-356, 499-512` | OK: clipped | P | **high**: boxes come from Windows' data |
| [Map](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-map) | `DEVICE_REMOVED`; the pointer is valid until Unmap; rows by `RowPitch` | `capture/dxgi.rs:371-402` | OK; `RowPitch ≥ width × 4` is *(not read)* | P / N | **high**: memory safety of the reads |
| [Desktop Duplication API](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api) | rotated modes need explicit code | `capture/dxgi.rs` (`rotation`), `utsushi-os/src/helper/outputs.rs` | OK since P3 stage 6 | P: H-2 | done |
| [GetDC](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getdc), [ReleaseDC](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-releasedc), [DeleteDC](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-deletedc), [CreateCompatibleDC](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-createcompatibledc) | release on the same thread; never delete a `GetDC` DC | `capture/gdi.rs:27-35` | OK | P | low: one function |
| [SelectObject](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-selectobject), [DeleteObject](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-deleteobject), [CreateDIBSection](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-createdibsection) | restore the old object before deleting; flush GDI before reading the bits | `capture/gdi.rs:60-83` | OK | P | medium |
| [BitBlt](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-bitblt) | `CAPTUREBLT` includes layered windows; another desktop or a left monitor is not covered | `capture/gdi.rs:64-75` | not documented | T | low |

### 3.6 Effects of our calls

Added after F16. A call can meet every precondition and still change the system in a way the design took to be harmless. Each row names the effect, where the code relies on it, and what follows.

| Call | Effect besides the result | Where the code relies on it | Status | Kind |
|---|---|---|---|---|
| `SendInput`, a key or button release | An input event even if nothing was down. "The DefWindowProc function generates the WM_CONTEXTMENU message when it processes the WM_RBUTTONUP or WM_NCRBUTTONUP message" ([WM_CONTEXTMENU](https://learn.microsoft.com/en-us/windows/win32/menurc/wm-contextmenu)). A lone Alt release opening a menu bar, or Win opening Start, is *(not read)*. | Until P4 `ReleaseAll`; now what the notes name (`Noted::new`, `retry`) | F16 (seen on B), F12: only what is noted is released, and only what is pressed is noted | P: H-1 |
| `SendInput`, mouse buttons | If the user has swapped the buttons (`SM_SWAPBUTTON`), `MOUSEEVENTF_LEFTDOWN` arrives as the right button and the reverse (measured on C, 2026-12-29; on no page). A client's left click is then a right click. | `input.rs:309-323` | Changed in P4: the helper swaps them back (`button_item`) | T: [keyboard-tests.md](../p4/keyboard-tests.md) |
| `TerminateProcess` of a helper | Keys and buttons it pressed stay down in Windows: `SendInput` "does not reset the keyboard's current state" | The next helper releases what the notes name (P4 specifications §3) | OK | P: H-1, Z-1 |
| `CreateProcessAsUserW` into a session that is ending | The process may live on in that session (A8, seen on B) | `os/supervisor.rs`: the console is read on notifications and exits | F15 | N |
| `SetServiceStatus(STOPPED)` with exit code 0 | The service control manager treats the stop as clean and runs no recovery action | `os/service.rs:173-181` | F7 | P: L-7 |
| `DuplicateOutput1` | Takes one of the few duplications of the output (check 7: four probes left none). Another program may then fail. | `capture/worker.rs`: the duplication is released while no client is connected (`capture paused`) | OK | N |
| `AssignProcessToJobObject` while the service is in a job | Our job is nested in the service's job, whose limits then apply to the helper ([Nested jobs](https://learn.microsoft.com/en-us/windows/win32/procthread/nested-jobs)) | `os/spawn.rs` | A2 does not hold on B. The service's own job sets no limit that would apply (`0x1800`); the job a new helper is in before the assignment is not known | T |
| `SendInput`, a release tried again (P3) | It comes up to a second or more after the first try. If the person at the machine holds the same key by then, it is released for them. | `Noted::retry` | Accepted: the item is one that utsushi pressed; otherwise it stays down | T |
| `WTSEnumerateSessionsExW`, `WTSQuerySessionInformationW` (P3) | They run on the supervisor thread. No page bounds their time; while one does not return, no helper is started or ended. | `ServiceOs::read_sessions`; `os/sessions.rs` | Measured in CI (P3 stage 5), with two sessions: mean 0.4 ms, longest 1.0 ms (the first reading). `WTSQuerySessionInformationW` is not in these times: no session of a runner is asked. Each stop of the service logs the times. On hardware (P3 stage 7): mean 0.5 to 1.2 ms, longest 28 ms on A, 753 ms on C, and at least 176 ms on B (no summary there) | T |
| `DuplicateOutput1` for each output (P3) | Takes one of the few duplications of *every* output shown | P3 stage 6 | As above: released while no client is bound | N |
| `SendInput` with `KEYEVENTF_UNICODE`, IME on (seen on C, 2026-12-28) | The Microsoft IME takes the character into its composition as it is: no romaji, and a space does not convert | Today's mapping of characters | Changed in P4 (ADR-009) | T: [keyboard-tests.md](../p4/keyboard-tests.md) |
| `SendInput` with the scan code of a Japanese key, where Windows has a US keyboard (seen on C, 2026-12-28) | 0x70 does nothing, 0x29 types a backtick. The virtual keys `VK_IME_ON`, `VK_IME_OFF` and `VK_KANJI` work | Extended Key Event clients | An entry of `keysym_overrides` goes before the scan code (P4 specifications §2.3) | T: as above |
| A change of the input desktop (seen on C, 2026-12-29) | Windows lets go of a held Shift itself at a lock and at a UAC prompt, about 0.3 s after the switch or on the return. A release afterwards is harmless | The state of Shift, and what the arbiter counts as held | The state is asked of Windows before each press; nothing is released for the switch (P4 specifications §2.5, §3.4) | T: as above |
| Writing to the notes before a press (P4) | A helper that dies in between leaves a note without a press. The next one sends a release without a press: for the right button, a context menu (F16) | `NotedOs::note` | Accepted: the other order would leave a key down | P: Z-1 |
| `SetClipboardData`, `EmptyClipboard` (P4) | Our own change comes back as `WM_CLIPBOARDUPDATE`. The sequence number does not tell it: it is raised once more by `CloseClipboard` (measured). "This number is incremented whenever the contents of the clipboard change" ([GetClipboardSequenceNumber](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber)) | The text of a client would go back to that client | The helper does not report a text that it has put there or reported last. The service knows whose text it was (`Clips::changed`) | P: T-2; T |
| `GetClipboardData` (P4) | It asks a program that renders late for its data, and waits for it. If that program hangs, so does our thread | helper `clipboard.rs` | Accepted: texts stop, and nothing else does. The log says so after 10 s | T: none, by review |
| `SetClipboardData`, owning the clipboard (P4) | The next `EmptyClipboard` of any program sends `WM_DESTROYCLIPBOARD` to our window and waits for our thread | helper `clipboard.rs` | Accepted: the thread reads messages; only its tries to open the clipboard keep it from that, for 0.5 s | T: none, by review |
| `SendSAS(FALSE)` by the service (P4) | It reaches the console, whatever session is meant (P0) | `Running::request` | Called only if the console is meant | P: T-1 |

### 3.7 The session list and rotation (P3)

Added in P3 stage 1 (P3 instruction §2 rule 5). The code column names the trait method or the text; the Windows side came in stages 5 and 6.

| API ([page]) | Constraint | Code | Kind |
|---|---|---|---|
| [WTSEnumerateSessionsExW](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsenumeratesessionsexw) | `pLevel`: "Always set this parameter to one"; `Filter`: "Always set this parameter to zero" | `read_sessions` | T |
| WTSEnumerateSessionsExW | "If the function fails, the return value is zero". Whether it works while Remote Desktop Services is stopped: on no page (`WTSGetActiveConsoleSessionId` does) | `read_sessions` returns `Err`; the list stays, no start. **It works while `TermService` is stopped**: seen in CI on Windows x64 and Arm64 (P3 stage 5) | P: L-8; T: `tests/service.rs` |
| WTSEnumerateSessionsExW | "call the WTSFreeMemoryEx function and set the WTSClassType parameter to WTSTypeSessionInfoLevel1" | `read_sessions` | P (ownership) |
| WTSEnumerateSessionsExW | "you need to have the Query Information permission for that session" | LocalSystem *(not read: that it has it)*. In CI it listed the console's session and session 0; a second user's session is for P3 stage 7 | T |
| WTSEnumerateSessionsExW | Which sessions it lists, in which order, and whether an id comes once: on no page | `interactive` takes any list; the first entry of an id counts | P: S-2 |
| [WTS_SESSION_INFO_1W](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ns-wtsapi32-wts_session_info_1w) | "If no user is logged on to the session, the string contains NULL" | `SessionInfo::user` is an `Option`. Null pointer or empty string: on no page, so `sessions/list.rs` takes both as nobody | P |
| [WTS_CONNECTSTATE_CLASS](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ne-wtsapi32-wts_connectstate_class) | `WTSListen`: "A listener session cannot be … changed to a regular client session" | `interactive_state` excludes it | P: S-2, L-4 |
| [WTSQuerySessionInformationW](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsquerysessioninformationw) | "If Remote Desktop Services is not running, calls to WTSQuerySessionInformation fail" | Not asked for the console's session; else `Protocol::NotRead`, the session stays | P: S-2; T: `tests/service.rs`. **Seen otherwise**: with `TermService` stopped it gave 0 for the console's session, on the CI runners (Windows x64 and Arm64, P3 stage 5). Nothing relies on either |
| WTSQuerySessionInformationW | "To free the returned buffer, call the WTSFreeMemory function" | `read_sessions` | P (ownership) |
| [WTS_INFO_CLASS](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ne-wtsapi32-wts_info_class) | `WTSClientProtocolType`: 0 "The console session", 2 "The RDP protocol" | `Protocol` | T: a disconnected session gives 0 (P0, B) |
| [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) | "returns the number of events that it successfully inserted"; neither it nor `GetLastError` says that UIPI blocked | `Injector::retry`: tried again whatever the cause | P: H-1 |
| [Desktop Duplication API](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api) | "In a rotated mode, the surface that you receive from AcquireNextFrame is always in the un-rotated orientation" | `outputs.rs`: `turned`, `draw`; A10 | P: H-2 |
| [DXGI_OUTDUPL_DESC](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_desc) | "describes how the duplicated output rotates an image"; the direction of 90° is A10 | `capture/dxgi.rs`: `rotation`, read once for each duplication. A picture whose turned size is not that of the output's place is refused (N-1), and a new duplication is made | P: `accepted`; T: P3 check 10 |
| [EnumDisplayMonitors](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumdisplaymonitors) | "including invisible pseudo-monitors"; what a call costs, and when the list changes: not on the page | `capture/gdi.rs`: `monitors`. Only a hint to read the outputs of DXGI again; errors of the duplication are another | T: P3 check 9 |
| [DXGI_OUTDUPL_POINTER_POSITION](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_pointer_position) | "relative to the top-left of the adapter output"; `Visible` is for one output. Which way the pointer's shape is turned on a rotated output: not on this page, nor on that of [GetFramePointerShape](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-getframepointershape) | `process/publish.rs`: `position` adds the place of the output; `crew.rs`: `Pointer`, hidden only if hidden on every output. The shape is passed on as it comes | T: `crew.rs`; P3 check 10 |
| [DXGI_OUTPUT_DESC](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_output_desc) | "Desktop coordinates depend on the dots per inch (DPI) of the desktop" | `Place` of each output; A5. The helper is per-monitor aware (A9) | T: P3 check 9 |
| [The virtual screen](https://learn.microsoft.com/en-us/windows/win32/gdi/the-virtual-screen) | "The primary monitor contains the origin (0,0)"; other parts may have negative coordinates | `arranged` takes any `i32`. The primary output is the one at the origin; it gets number 0 (P3 specifications §9.2) | P: H-2; T: `outputs.rs` (`utsushi-helper`) |

## 4. Proposal: what to prove

### 4.1 Approach

1. **Trusted interface.** In a new Verus-checked crate, a trait for the Windows calls of the service: start a helper (token, handle list, create suspended, job, assign, resume), terminate, close a job, create and duplicate a section, close remotely, report a service status, read the console.
   - Its model state is ghost: for each job, whether a process was assigned and in which session; for each process, its session, its job, whether it was resumed, whether it has exited; for each handle, whether it is inheritable; and the service status.
   - Each method's `requires` is a P row of section 3, with the row's source. Its `ensures` gives only what the page promises; a result the OS chooses is left arbitrary (N rows).
2. **Verified code.** The decisions of `os/supervisor.rs` and `os/spawn.rs` move into that crate as exec code over the trait, next to `Follower`, which moves there too. This is the code that runs, so the proof covers what runs.
3. **Windows side.** `os/` implements the trait, one API call per method. That this implementation matches the model is the trusted part. It is listed as an escape with its reason, as `RawSection` is (P2 specifications §3.3).
4. **Tool: Verus.** The properties are about sequences of operations on state (design §14.3). Kani over short sequences could be kept as a cross-check (§14.3); it is not needed as evidence.

### 4.2 Properties (to be written as formal text and approved)

In scope, as the Owner asked: the helper's life and the following of the console session.

| # | Property, in words | Rows |
|---|---|---|
| L-1 | Every assignment to a job is the first assignment to that job. So all processes of a job are in one session. | 3.1 job rows |
| L-2 | A helper is resumed only after its assignment succeeded. If assignment or resumption fails, it is terminated and never resumed. | 3.1 suspended, F5 |
| L-3 | When a helper is created, every handle in its handle list is real, distinct and inheritable. After the start, on every path, no handle of the service is inheritable. | 3.1 handle list |
| L-4 | A helper is started only in the session of the token it is created with, and never in session `0xFFFFFFFF`. | 3.1 token, console |
| L-5 | No helper is started while another helper process exists (has not exited). After stop, every job is closed, so no helper process remains. | 3.1 TerminateProcess, job close |
| L-6 | A job is closed only after its helper has exited, or at stop. | 3.1 job |
| L-7 | The status is reported only after registration. No controls are accepted while start is pending. Nothing is reported after `STOPPED`. The console is read only after session notifications are accepted. After a failure, `STOPPED` carries a non-zero exit code. | 3.3, 3.6, F1, F6, F7 |
| L-8 | Whatever the order of notifications, exits and console readings: while the console is `None`, a reading is pending within 1 s; the console reading in use is never older than 1 s; while the console is some *s* and no helper runs, a start in *s* is pending within 30 s, or, if *s* is marked as ending, within 30 s of the end of the mark, which itself lasts at most 30 s and is set once per session; no start goes into a marked session. A sign-out exit is not counted (2.4). | 2.4, 3.3, 3.6, F2, F3, F15 |
| L-9 | A section handle is closed remotely only if it was duplicated into the current helper and never handed to the writer. | 3.2 DuplicateHandle |
| L-10 | A lock acquired as abandoned gives no data to the frame. | 3.2 mutex |

These properties go beyond that scope. They are rated high in section 3, and they are on the helper side. **All three are in scope (Owner, 2026-12-24).**

| # | Property, in words | Rows |
|---|---|---|
| H-1 | Every `INPUT` built for a key or pointer event meets the field rules of `KEYBDINPUT` and `MOUSEINPUT`, and the pointer coordinates are in 0..65535. **And every injected release is of a key or button that utsushi pressed and has not released**, across helpers: what a dead helper held is released by the next one, and nothing else (F16, F12). | 3.4, 3.6 |
| H-2 | Desktop duplication: no acquire while a frame is held; frame metadata only while held; no release without a frame; nothing used after `ACCESS_LOST`; a staging texture is read only after a full copy; every copy box lies inside both textures; every read of a mapped texture lies inside the mapping. **And no reported change is lost**: every area Windows reports as changed, a dirty rectangle or the destination of a move, is in the damage or in a move sent on, for its part inside the frame (F13; added by the Owner, 2026-12-24). | 3.5, F13 |
| H-3 | The desktop handle a thread is on is never closed. The previous handle is closed only after the switch has succeeded. | 3.4 CloseDesktop |

### 4.3 Not proposed, and why

- **Constant arguments.** Examples: device creation flags, access masks, buffer sizes. The first run shows a mistake, and a proof adds nothing.
- **What Rust ownership already guarantees.** Examples: one close per handle, no wait on a closed handle, unmapping the address that was mapped.
- **Real time.** Examples: the 30 s dispatcher limit, the 20 s shutdown, `dwWaitHint`. Verus has no clock.
- **Behaviour the documentation does not describe, or contradicts (the T rows).** Examples: A1 to A9, the helper's death at sign-out, the GPU and the secure desktop. A proof would only restate the assumption. These need tests.
- **Two rows a lint would cover more cheaply.** "The capture and input threads create no windows or hooks" (a `disallowed-methods` list), and the GDI pairs in one function (review).

### 4.4 Code changes the proof needs

- F1, F2, F5, F6, F7 and F15 are needed for L-7, L-8 and L-2 to hold. F12 and F16 are needed for H-1. F13 is needed for H-2. F3 and F15 change the follower as section 2.4 says; L-8 is stated for that.
- Moving `Follower` changes no behaviour. Its stage 3 tests move with it.

### 4.5 Which properties guard against bugs of the F16 kind

F16 is a call that met every precondition and whose effect the design took to be harmless. A proof finds such a bug only if the property names the effect. The properties above, weighed for this:

| # | Risk of the F16 kind | Evaluation |
|---|---|---|
| H-1 | **High**: every injection is an input event that a person or a program sees. F16 and F12 are of this kind. | The release rule must be stated over the **sequence of injections**, not over the resulting set of keys down: in a set model a release with no press changes nothing, so F16 would pass. The same holds for the input arbiter's property of design §14 (P4), which is corrected with this. Not covered: swapped buttons (3.6, a test). |
| H-2 | **Low**: the duplication calls read the screen. Their one effect on the system, using up a duplication, is handled (3.6). | Still recommended, for another reason: memory safety of the reads of a mapped texture, copy boxes inside both textures, and no stale or garbage picture. These are rated high in 3.5. The rule that no reported change is lost (F13) is the part about stale pictures. |
| H-3 | **Low**: desktop handles have no effect a user sees. The risk is a leak (F10, which a handle count in CI shows) or a failed switch. | Recommended, as it is small: the order of switch and close across all paths. |
| L-1 to L-10 | **Medium**, on the service side. The effects of this kind are F7 (exit code 0 suppresses recovery) and F15 (a start into an ending session lives). | Added to L-7: after a failure, `STOPPED` carries a non-zero exit code (F7). Added to L-8: a start uses a console reading made after the last input that could change it (F15). |
| P4's input arbiter (not P2) | **High**: two connections pressing one button send it twice, and one release ends the other's drag (P1 stage 5 report, item 6). | Same kind as F16. The property of design §14, stated over the sequence of injections, covers it. |

## 5. Questions for the Owner

1. **Fixes.** May F1, F2 and F4 to F14 be fixed now, in one pull request, before checks 3 to 6 and 8 continue? F1 and F2 can break checks 3, 4 and 8. The tests for F10, A2, A7 and A9 (log lines, and the handle count in CI) would come with it.
2. **F3, the logoff that arrives after the exit.** *Decided (2026-12-24): the procedure of section 2.4, which also replaces F15's proposal.*
3. **Scope.** L-1 to L-10, and whether to add H-1 to H-3. *Decided (2026-12-24): H-1 (with the release rule), H-2 and H-3 are in scope, and L-7 and L-8 have the additions of 4.5.*
4. **The trusted interface (section 4.1).** It would go into an ADR: Windows constraints as preconditions of a trusted interface, with one source per row. *Written as ADR-019, with the formal text in the crate `utsushi-os` ([specifications.md](specifications.md) §7); approved by the Owner on 2026-12-25 (pull request #50).*
