# utsushi: architecture decision records

Status of all records: Accepted (2026-12-06) unless noted. Records amended later carry an "Amended" paragraph with its date.
Each record can be split into its own file under `docs/adr/` later.

---

## ADR-001: Service in Session 0 plus one helper per interactive session

**Context.** A Windows service cannot capture or inject input into interactive sessions. Helpers must be recreated on logoff, session changes and capture failures.

**Decision.** `utsushi` (LocalSystem, Session 0) owns networking, authentication, encoding and all state. `utsushi-helper` runs as LocalSystem inside each interactive session and only captures and injects. Helpers are started with a duplicated service token whose session id is changed.

**Consequences.** RFB connections survive helper restarts. Two binaries and an IPC boundary. The helper must run as LocalSystem to reach the secure desktop.

**Rejected.** A single process per session that also listens on the network (connections drop on every restart). A kernel or indirect display driver (signing, scope).

**Amended (2026-12-10, P0).** Confirmed on platforms A, B and C: a process launched this way captures the `Winlogon` desktop (lock screen, UAC, logon screen) and injects input there. It ends at the sign-out of its session, so restarts at logoff are the normal case, not a failure (design §5).

---

## ADR-002: Mainstream-supported Windows only; x64 and arm64 native

**Context.** Older builds use a different RDP display path and lack newer DXGI behaviour. The owner excluded extended support.

**Decision.** Windows 11 and Windows Server 2025, minimum build 26100. Native builds for both architectures; no x64 build on arm64 machines. Windows 11 26H1 (different core, Arm devices) is in scope and tested when hardware is available.

**Consequences.** One RDP display model to support; Windows.Graphics.Capture is not needed. Server 2022 and Windows 10 are unsupported.

---

## ADR-003: DXGI Desktop Duplication first, GDI as fallback

**Context.** Desktop duplication gives dirty and move rectangles and pointer data, but fails or becomes unavailable in some states.

**Decision.** Use desktop duplication for console and RDP sessions. Fall back to GDI `BitBlt` per the error table in the design. Capture only while a client is watching.

**Consequences.** Two back ends behind one trait. Assumption that duplication works in RDP sessions on supported builds must be confirmed in P0.

**Amended (2026-12-10, P0).** Duplication works as LocalSystem in the console and in RDP sessions on B (Windows 11 arm64) and C (Server 2025); RDP on Windows 11 x64 is still to be tested (P3 entry condition). The error table gains `DXGI_ERROR_NOT_FOUND` (RDP session without a client) and `E_ACCESSDENIED` for a minimised Microsoft client; neither leads to GDI, because nothing is rendered. A picture is published only from a frame with a present time (design §7.1).

**Rejected.** Windows.Graphics.Capture (no secure desktop; unnecessary on the supported builds).

**Amended (2026-12-25, P2 review).** The rule "no picture without a present" does not remove the black picture after a lock: Windows presents it (B 3 of 3, A 2 of 2; the lock screen follows 0.13 to 0.45 s later). Three ways were compared:

| Way | Result |
|---|---|
| Publish it, as until now | Black for up to half a second. An overview that samples once a second (P5) can show it for a whole second. With Raw only, one full update more. |
| **The helper holds back a first picture that is all black, for at most 1 s** | Chosen. 1 s is about twice the longest time measured. A screen that is really black comes 1 s late. No formal text changes: the hold is in the helper's publisher, outside `Capture::next` (H-2), and the changes are kept meanwhile. |
| The service holds it back | The same effect in a second place, with no gain. |

---

## ADR-004: Listener-centred configuration with ordered session selectors

**Context.** The owner wants to configure which session a port shows, including "RDP session if there is one, otherwise console", and to fold the downscaling proxy into the server.

**Decision.** Each `[[listener]]` has `select` (ordered selectors), `rebind`, `scale`, `update`, `view_only`, `input`, `shared_flag`, `max_clients`, `monitor`, `keyboard`. Default `rebind = "follow"`. The binding is per listener.

**Consequences.** Clients may be moved between sessions while connected; clients must support DesktopSize or are disconnected on a size change.

**Amended (2026-12-25, P3 stage 1).** `rdp:active` and `rdp:user` match only sessions with a user signed in (`WTSActive`). A new selector `rdp:signin` matches an RDP session that has waited for a sign-in for 3 s. The reason is the session that an RDP reconnect creates for about a second (P0, C): it would have drawn `follow` clients to it and back. Considered next to it:

- `rdp:active` matches a session without a user too, after 3 s. No new selector, but a sign-in screen opened by someone else would take the clients away from a session in use.
- A session without a user matches only while no RDP session is disconnected. No time in it, but on a server disconnected sessions stay for long and would hide the sign-in screen.

**Amended (2026-12-28, P3 review).** The 3 s stay. On Windows 11, while another user is at the console, the session of a reconnect lived for 4.8 to 6.6 s (P3, B), so by its rule `rdp:signin` would match it (not run). Design §6.1 says so. Considered next to it: 10 s. It would not cover a question at the console that stays open for 30 s, and would show every sign-in screen later.

---

## ADR-005: A disconnected RDP session is not shown

**Context.** Windows does not render disconnected RDP sessions. Moving them to the console keeps them visible but leaves them unlocked and changes resolution.

**Decision.** Do nothing. A disconnected session stops matching `rdp:active`; `follow` listeners move to the next selector.

**Consequences.** Simple and safe. After a disconnect a listener typically shows the console logon screen.

---

## ADR-006: Helpers are always running

**Context.** Starting a helper on demand saves resources but adds a gap when a listener switches session.

**Decision.** Start a helper in every interactive session when the session appears. An idle helper does not capture.

**Consequences.** Fast switching. One small idle process per session.

**Amended (2026-12-10, P0).** An RDP reconnect creates a session that lives for about a second. Starting a helper in it is allowed to fail; failures for sessions that have ended do not count toward back-off.

**Amended (2026-12-25, P2 review).** For P3, which runs several helpers:

- A helper stays when its session leaves the console or is disconnected. It is ended when its session is no longer in the session list. (P2 ended the helper when the console left, because it served the console only.)
- Each session has its own restart state: the state machine that P2 proved for the console session (`Follower`), one instance for each session, told whether its session is in the list. Considered next to it: one state machine over the set of all sessions. It states the properties directly, but gives up the proved one.
- The restart state ends with the session. So the back-off of a session that signs out reaches nobody, and the 3 s window in which a sign-out undoes counted exits stays as it is (measured: 1.1 to 2.85 s on B).
- One job object for each helper (P2: a job takes processes of one session only).
- One thread creates all processes.

**Amended (2026-12-28, P3 review).** The 3 s window for a sign-out stays, although sign-outs took up to 9.4 s (B) and 5.3 s (A). The raised delay ended with the session each time, and the one or two helpers started into the ending session did no harm. A longer window would not prevent those starts.

---

## ADR-007: Single shared frame with a mutex and in-section damage list; inherited handles

**Context.** Frames must cross a process boundary cheaply, without losing changes when the reader is late, and without trusting the writer for memory safety.

**Decision.** One unnamed section holding header, pending-damage list and one frame, guarded by a Win32 mutex. The service copies damaged areas into private memory. Control and input use an anonymous pipe. All handles are inherited; nothing is named. The reader follows the single-fetch, no-reference rules in the design.

**Consequences.** Two partial copies per frame (helper into section, service out of it). Lock held only for memory copies. `WAIT_ABANDONED` detects a helper that died mid-write.

**Rejected.** Lock-free triple buffering (damage merging across skipped frames is complex). Named pipes and named sections (squatting, ACL design).

**Amended (2026-12-21, P1 review).** Two changes.

- **Moves are not carried.**
  - No GPU tested reported a move rectangle in P0 or P1: AMD, Intel, Adreno and the Basic Display Adapter, also while windows were dragged and pages scrolled.
  - So the helper adds each move's destination to the damage list and copies its pixels like any other change. It counts the moves in its log.
  - The control pipe carries no moves, so the pipe and the section need no common frame order.
  - The proved CopyRect logic in `utsushi-fb` stays. If a platform reports moves, P5 decides on that count whether to carry them.
- **Two anonymous pipes**, one in each direction, instead of one duplex pipe. Windows anonymous pipes are one-way and do not support overlapped I/O; each end uses threads of its own. They are still inherited, not named.

**Amended (2026-12-24, IPC review).** The transport was reviewed against alternatives in two adversarial rounds ([docs/p1/stage-7-report.md](p1/stage-7-report.md), "IPC review"; models in [docs/p1/ipc-model/](p1/ipc-model/README.md)). The decision stands: pixels and the damage list in one section under a mutex, an event to signal, two anonymous pipes. The review found gaps, and these rules close them.

*Liveness.*

1. **Heartbeat.**
   - The service sends `Ping` every second.
   - `Pong` carries a counter that only the helper's capture thread advances, at least once a second in every state.
   - A helper whose counter has not advanced over 5 pings is terminated.
   - Why the capture thread: a bare ping is answered by the pipe thread while the capture thread is stuck in a driver call, so it would show nothing.
2. **The watchdog is a thread of its own.** It never waits on the mutex, a queue or a pipe. On the frame thread the check would not run in the one case it is for: a helper hung while holding the mutex (model A: 150 stuck states).
3. **The mutex wait has no time-out.**
   - Terminating the helper abandons the mutex and wakes the waiter.
   - A time-out was rejected: page faults or CPU starvation can hold the lock for seconds in a healthy helper, and the restart adds load when the machine is already short.
4. **The helper ends at once on a panic** (a panic hook that aborts the process). Otherwise a thread that unwinds while it holds the mutex releases it with the pixels half written and no damage recorded (model A: 1640 such states). The service's own panic behaviour does not change.
5. **`WAIT_ABANDONED` with the helper's process still alive:** terminate it.
6. **Death is decided from the process handle.** A pipe stays open as long as any copy of its other end exists, so end-of-file alone is not proof.

*Threads and pipes.*

7. **A thread that reads a pipe waits for nothing else.** It writes to no pipe and blocks on no queue. If its queue is full, the other side is flooding or stuck, and the helper is ended.
8. **Messages the frame thread must send** (`Section`) go into a slot that never blocks and that the writer drains first.

   Without rules 7 and 8 the two pipes and the queues can form a cycle in which every thread waits for the next (model A: 22 steps, on a resolution change with large messages in transit).
9. **The input queue is bounded.** When it is full the helper is terminated; `ReleaseAll` to the next helper puts the key state right.
10. **After a helper has ended,** the service cancels pending I/O on its pipe ends and joins the threads. A thread that does not end is logged as a handle leak.

*Handles.*

11. **Every process the service starts** gets an explicit list of the handles it inherits, or none. This matters most for the Ctrl+Alt+Del process of ADR-016, which runs with the user's token: without a list it would inherit the pipes and the section.
12. **The pipes come from `std::io::pipe()`** (`CreatePipe`). The only pipe-specific `unsafe` is making the helper's two ends inheritable. The reader and writer code is plain `Read` and `Write`, so the Linux tests run the product's code.

**Considered and not adopted (2026-12-24).**

- **Token passing.**
  - *What:* pixels only in the section; the helper sends `Published` with the damage list over the pipe and leaves the section alone until `Ack`.
  - *For it:* no mutex, one thread and three handles fewer per helper, one ordered stream, natural back-pressure.
  - *Against it:*
    - every frame depends on both pipes (four thread hops, two of them in the user's session, not measured);
    - large messages such as the clipboard would delay frames;
    - one token does not fit one capture thread per output (§7.1);
    - its weak points would show late, under load on real hardware, where the chosen design's show in the P2 CI tests.
  - *Reopen if:* the `Published`-to-`Ack` round trip is measured with p99 under about 2 ms on platforms A and B, all cores busy and a 1 MB message in transit.
- **Pixels through the pipe, no shared memory.** Excluded by the Owner: the copy cost is several times that of shared memory, and it is the first to reach its limit at high resolutions.
- **Lock-free triple buffering** (rejected before) and **a ring buffer of changes in shared memory.** More verified code than the section, with no gain over it.
- **A pipe with a random name from `CreateNamedPipe`,** both ends opened by the service.
  - *For it:* overlapped I/O through documented calls.
  - *Against it:* a visible name, set-up code that must be right (name, first instance, one instance, access rights), and design §13 would no longer be true as written.
- **An unnamed pipe with an overlapped service end from `NtCreateNamedPipeFile`,** as the Rust standard library and Windows Terminal create theirs.
  - *For it:* no name, overlapped I/O on the service side.
  - *Against it:*
    - the create with an empty name is not described in Microsoft's documentation;
    - the function is not in the `windows` crate;
    - the overlapped reads and writes would be 100 to 150 lines of hand-written `unsafe` in the service.
  - *First candidate if the pipe kind is reopened.* Reopen if:
    - the service stops using a blocking thread per helper;
    - or the number of sessions makes the threads a measured problem;
    - or a CI test shows that a blocked synchronous read or write cannot be released in bounded time by ending the helper and cancelling the I/O.

**Confirmed (2026-12-25, P2).** Handle inheritance by an explicit list into another session works (CI, and B in five sessions), and `CancelIoEx` releases a blocked synchronous read and write on a pipe whose other end stays open (CI, both architectures). The pipe kind stays.

---

## ADR-008: Scaling in the service as shared Views

**Context.** Overview screens need 1/N frames at a low rate; the same session may also be operated at full size.

**Decision.** Capture once per session. The service derives Views keyed by (session, monitor, scale, update mode); listeners with equal keys share a View. Box filter; damage expanded to multiples of N. Scaled listeners are view-only.

**Consequences.** The separate Go downscaling proxy can be retired once this server replaces the existing VNC servers.

**Amended (2027-01-01, P4 review).** Whether the pointer is drawn into the picture becomes part of the key of a View. It is drawn for `view_only` listeners and for clients that do not list the Cursor pseudo-encoding. Until now a client that only watches got the shape of the pointer and never its place. Next to it: a setting for each listener; not taken, since no case for the other choice is known.

---

## ADR-009: Keyboard: scancodes when the client sends them, otherwise a table built from the live layout

**Context.** RFB carries keysyms. Mapping must match the layout actually active on the server, which may differ from the UI language (cloud images, 101-key driver on Japanese systems). Clients include Guacamole (keysyms only) and viewers that support QEMU Extended Key Event.

**Decision.** Handling order: extended key event → layout table with modifier compensation → virtual key when Ctrl/Alt/Win is held → Unicode. `keyboard = "auto"` builds the table in the helper from the active layout; fixed tables are overrides. The mapping function is pure and lives in `utsushi-rfb`.

**Consequences.** Deterministic, testable mapping with correct behaviour on unexpected layouts. Server-side IME is the operating assumption.

**Rejected.** Fixed `ja-jp` table as default (wrong on non-JIS servers). Unicode injection for all printable keys (breaks IME and shortcuts).

**Amended (2026-12-21, P1 review).** The keysym measurement of P1 ([docs/p1/keysyms.md](p1/keysyms.md)) confirms the handling order and adds these rules for P4:

1. **Guacamole sends keysyms only**, although guacd lists the Extended Key Event. The layout table is therefore the main path for the main gateway, not a fallback. Shifted symbols arrive as the character's keysym with Shift held as the client pressed it, from a JIS and from a US client layout. Modifier compensation is needed both ways: adding Shift (a US `'` on a JIS server) and removing it (a US `:`, typed with Shift, on a JIS server).
2. **Japanese function keysyms** 0xff21 to 0xff30 are mapped explicitly to their keys: `Zenkaku_Hankaku`, `Henkan_Mode`, `Muhenkan`, `Hiragana`, `Katakana`, `Hiragana_Katakana`, `Eisu_toggle`. Guacamole from Edge sends `Hiragana` 0xff25 for all five Japanese keys. It maps to the Katakana/Hiragana key, which turns the IME on in hiragana mode; P4 confirms this on the server.
3. **Repeats without a key-up.** When the browser delivers no key-up, Guacamole repeats the key as down/up pairs every 50 ms until the next key. A key that sets a state, like Katakana/Hiragana, is harmless to repeat; a key that toggles one is not. So toggling keys are debounced on the keysym path (rule 6). The Extended Key Event path is not debounced: its clients send real key-ups.
4. **`Meta_L`/`Meta_R`** (0xffe7/0xffe8) map to the Windows keys, like `Super_L`/`Super_R`. Guacamole sends `Meta_L` for the Windows key from Edge.
5. **Yen and Ro** both arrive as 0x5c from Guacamole. This is a client limit: both type U+005C on a JIS layout, and their shifted forms arrive as different keysyms. The table maps 0x5c to whichever key the live layout gives.

6. **Rules follow what arrives, not who sends it.** RFB does not identify the client, so no rule names a client and the server never guesses one. The answers above are built from three general parts:
   - **Table data.** Rules 2, 4 and 5 are entries of the keysym table. They serve every client that sends those keysyms.
   - **A key attribute.** Each key of the table says whether it *toggles* a state: Hankaku/Zenkaku, Eisu, Caps Lock, Num Lock, Scroll Lock. The attribute belongs to the key, not to a keysym.
   - **A debounce stage.** A pure function in `utsushi-rfb`, placed before the mapping, with the time passed in as a value. On the keysym path it drops a press of a toggling key that comes less than the debounce interval after the previous release of the same key from the same connection.
7. **Two listener settings** (added to the list of ADR-004):
   - `keysym_toggle_debounce_ms`, default 200; 0 switches the debounce off. Guacamole's repeats are 50 ms apart.
   - `keysym_overrides`: a table from keysym to a key of the layout table. It is applied before the built-in entries. Example: a site that wants Guacamole's 0xff25 to switch the IME on and off maps it to Hankaku/Zenkaku; the debounce then keeps the repeats from toggling it. An entry that names an unknown key stops the service at start. The P4 instruction fixes how keys are written.

   With the defaults, Guacamole can switch the IME on but not off (rule 2). The override is the answer for sites that need both.

**Rejected (2026-12-21).** Client profiles, set by hand (`client = "guacamole"`) or detected from the encodings a client lists. Detection is a guess that a client update can break, and a profile helps no other client with the same behaviour.

Whether `Katakana`, `Hiragana_Katakana` and the other keysyms in the range are ever sent was not measured; they are mapped because the table is cheap and the cost of a wrong guess is one dropped key.

**Amended (2026-12-28, before P4).** Tests on Windows Server 2025 ([docs/p4/keyboard-tests.md](p4/keyboard-tests.md)) and a review of the alternatives change four points:

1. **No modifier compensation.** A character goes as a key of the live layout only if Shift, AltGr and Caps Lock already are as that key needs them; else as Unicode. This replaces the second and the last step of the handling order, and the need for compensation in rule 1 above. The sign-in screen takes Unicode, and symbols typed on a Japanese keyboard arrive right on a US layout.
2. **The table stays, for the IME.** Characters sent as Unicode enter the composition of the Microsoft IME as they are: `ka` does not become か, and Space does not convert.
3. **0xff25 maps to `VK_IME_ON`**, not to the Katakana/Hiragana key, whose scan code did nothing on a server with a US keyboard. `VK_IME_ON` and `VK_IME_OFF` set a state; Microsoft documents them for [Japanese keyboards](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/keyboard-japan-ime), from Windows 10 version 1903 on. This replaces the second half of rule 2.
4. **The mapping is split**: overrides, named keysyms and debounce in the service (`utsushi-rfb`), the layout in the helper (`utsushi-os`).

| Alternative | Why not |
|---|---|
| No table: P1's mapping with the Japanese keys added | The server's IME cannot be used from Guacamole |
| The IME of the client, through Guacamole's *text input* | Works without a change of utsushi, but in Edge the text arrives only after one more character |
| Table with compensation, as decided first | Also right, but a refused input in the middle leaves Shift up, each repeat has to compensate again, and nothing was found that needs it |
| Scancodes only | Guacamole sends none |

**Amended (2026-12-29, P4 stage 1).** Measurements on servers with a Japanese and with a US keyboard ([keyboard-tests.md](p4/keyboard-tests.md)), and one principle of the Owner: **what belongs to a language works only if the configuration says so.** The text is in the [P4 specifications](p4/specifications.md) §2.

1. **No Japanese keysym is built in.** This replaces rule 2, also its entry for 0xff25. Built in are only keys that mean the same on every keyboard; the documentation lists them, and carries a table for Japanese as a sample. A Japanese key without an entry is dropped, unless the client sends its scan code.
2. **`keysym_overrides`** maps a keysym to a virtual key or a scan code, and goes before the scan code of a client that sends both. This changes the handling order: override → scan code → named key → character.
3. **The debounce belongs to an entry**: `repeat = false`. The default is 50 ms, not 200: Guacamole's own repeats have less than 1 ms between a release and the next press, a fast double press by hand 113 ms or more. This replaces the attribute of rule 6 and the default of rule 7. Caps Lock, Num Lock and Scroll Lock have no debounce unless an entry gives them one.
4. **No fixed layout tables.** The helper asks Windows for each character which key the layout has for it, and whether that key types it now. `keyboard` has the one value `auto`.
5. **The state of the keyboard is asked of Windows**, not of what utsushi pressed: at a lock and at a UAC prompt Windows lets go of held keys itself.
6. **An extension of Guacamole**, in a repository of its own, passes the Japanese keys on, which the IME of the client takes otherwise. A switch leaves the client's IME in use. utsushi does not need it for text that is entered with the client's IME.

| Alternative | Why not |
|---|---|
| Japanese keysyms built in, as rule 2 had it | utsushi would guess the language; other languages would need the same |
| `VK_IME_ON` for 0xff25 | It sets a state and is right for one key, but a table built in for one gateway is the guess again |
| The scan code of Hankaku/Zenkaku | It types a backtick, or does nothing, where Windows has a US keyboard. `VK_KANJI` works on both |
| Fixed tables `ja-jp` and `en-us` | For sessions whose layout is read wrongly; none was found, and `ToUnicodeEx` was right for five layouts |

**Amended (2026-12-29, after P4 stage 3).** A character that arrives while Ctrl and Alt are held stays a shortcut unless the layout has it on AltGr. Whether it is meant as text cannot be told from the event, so a client that needs it gets an entry in the configuration, not a rule. The form is recorded in the [P4 specifications](p4/specifications.md) §2.7 and is built when such a client turns up.

---

## ADR-010: Several clients per session: session-wide input arbiter, per-connection CopyRect

**Context.** The OS has one key state per session. Clients differ in speed.

**Decision.** An `InputArbiter` per session reference-counts held keys and buttons per connection. Whether a modifier is held is asked of Windows when a key is injected (ADR-009), and of the whole session for Ctrl+Alt+Del. CopyRect is used for a connection only if the source does not intersect its pending damage. Defaults: `input = "shared"` for operating listeners, `shared_flag = "always_shared"`. Clipboard never goes to view-only listeners.

**Consequences.** No stuck keys when a client disappears; no corruption for slow clients.

**Amended (2026-12-29, P4 stage 1).** The arbiter is in two parts that share their definitions, both in `utsushi-os`: the service decides who may operate and what is held, the helper which items of Windows are down. The helper notes these in memory that outlives it, and the next helper releases what is noted. The service no longer tells a new helper what to release ([P4 specifications](p4/specifications.md) §3 and §4).

---

## ADR-011: Formal verification limited to the security core and hard-to-reproduce logic

**Context.** The main project risks are Windows behaviours, which proofs do not cover. Proof effort is expensive.

**Decision.** Verus for the authentication state machine and bounded parsing. Kani for the shared-memory reader, codecs, rectangle and damage logic, CopyRect decision, input arbiter and binding. Fuzzing and property tests elsewhere. No end-to-end proof of update-stream correctness. Specifications are fixed by instruction; proof escapes are restricted and checked in CI. Verification runs in the arm64 devcontainer and in x86_64 CI.

**Consequences.** Core crates must be I/O-free, platform-independent and written in a Verus-compatible style. Three pinned toolchains.

**Amended (2026-12-10, P1 stage 2).** The tool named for each area is the recommended one. A property may be proved with another tool, or with both, under the rule of ADR-015 (second amendment). Typical case: a Kani harness whose loops or state space make it too large, proved instead in Verus for all inputs.

**Amended again (2026-12-10, P1 stage 2).** The tool is chosen per property by the gates and criteria of design §14.3: Kani for arithmetic-heavy properties with few loops or small inputs, Verus for loops and sequences of operations on state, both when a property has parts of both kinds. The areas listed in the decision are starting points, not assignments. Reason: in P1 stage 2, Kani proved the rectangle operations in seconds but did not fit in 8 GB for the damage tracker, whose properties are about sequences of operations; Verus proves those for all lengths. With proofs written by an AI implementer and checked by the tool, proof effort no longer outweighs a stronger claim.

---

## ADR-012: VNC authentication only

**Context.** The deployment sits behind gateways and tunnels; compatibility with Guacamole matters more than transport security in the server itself.

**Decision.** Only the VNC Authentication security type. Increasing delay on failures per source address, with a list of exempt gateway addresses. Passwords stored DPAPI-encrypted in the LocalSystem scope. Firewall rules limited to Domain and Private profiles.

**Consequences.** Traffic, including keystrokes, is not encrypted; documented as a deployment requirement (trusted network, IPsec or loopback).

**Amended (2026-12-31).** A listener may use X509Plain instead (ADR-022). VNC Authentication stays the default.

---

## ADR-013: MIT OR Apache-2.0; no code from GPL sources

**Context.** The owner chose a permissive licence. Earlier related work (a GPL capture DLL) and most VNC implementations are GPL.

**Decision.** Dual licence MIT OR Apache-2.0. Write all code anew from the RFB specifications and Windows documentation; reuse knowledge, not code, from GPL projects. `cargo-deny` enforces a licence allow-list.

**Consequences.** Dependencies must be permissively licensed. Contributors and AI implementers are instructed not to consult GPL source while implementing.

---

## ADR-014: Public repository from the first commit; English documentation; no signing initially

**Decision.** The repository is public from the start, documentation and comments are in English. Releases are unsigned until an open-source signing programme is available to the project.

**Consequences.** Free arm64 Windows CI runners. Users must be told about Smart App Control and SmartScreen behaviour for unsigned binaries.

---

## ADR-015: Development by instruction documents

**Decision.** Architecture and implementation instructions are written per phase; an AI coding assistant implements them in the devcontainer and opens one pull request per stage. Hardware verification is done by the owner. Defects found outside the instruction's scope are reported, not fixed silently.

**Amended (2026-12-10, P0 review).** The instruction states each verified property in words. The first stage of a phase turns them into formal text (Verus specifications, Kani harnesses with their bounds) without proofs; the Owner approves that text in its pull request, and only then is it fixed. Reason: exact Verus and Kani text depends on type and function shapes that the Architect cannot fix in advance without writing the code.

**Amended (2026-12-10, P1 stage 2).** What a property claims is fixed; how it is proved may change.

- **The claim** is the property's words in the instruction together with the coverage they name. A bound ("Kani bound: 8×8") is a minimum: a proof that covers more, for example a Verus proof for all inputs, keeps the claim.
- **Tool and formal text.** The instruction recommends a tool for each property. If implementing shows that the approved formal text or its tool cannot prove the claim within the limits of design §14.2, or that another tool fits it better, the implementer stops work on that property and opens a pull request with:
  1. the evidence, as facts that can be recorded: measurements (memory, time, formula size) or a stated limitation of the tool; "easier to write" is not evidence;
  2. the new formal text;
  3. a comparison with the approved text showing, assertion by assertion, that the new text is at least as strong.

  The implementation is rewritten only after the Owner approves that pull request. Other properties continue meanwhile.
- **Weakening is not covered.** Narrowing a bound, dropping an assertion, moving from an unbounded proof to a bounded one, or changing the words needs a new instruction from the Architect and the Owner's approval.
- **The replaced text** is removed, or kept as a smaller cross-check that is marked as not being the evidence for the claim. The approval decides which.
- **Fitting better** (ADR-011, second amendment): a property that falls under a design §14.3 criterion for another tool may move to it on that ground, without first measuring the approved text to failure, if the new text passes the gates G1 to G3. The pull request names the criterion; G2 is shown by measuring the new text.

Reason: in P1 stage 2 the approved Kani harness for F-3 did not fit in 10 GB of memory, although the property itself is simple. Which tool fits a property is often known only once the code exists.

---

## ADR-016: Ctrl+Alt+Del through a short-lived process in the target session

Status: Accepted (2026-12-10). Amended 2026-12-29 after the security review: the process gets four protections. Amended 2026-12-30 after a test: a fifth one. Amended 2027-01-01: the tests in RDP sessions, and the risk that remains.

**Context.** The design assumed that `SendSAS` called by the service while impersonating a token of the target session reaches that session. P0 tested eleven ways to call it on the console (CI, A, B, C) and three in RDP sessions (B, C):

- No impersonated token works unless it carries the UIAccess flag; an impersonated call counts as an application, not a service.
- A call without impersonation (`SendSAS(FALSE)`, policy 1 or 3) reaches only the physical console, whatever session is meant.
- Impersonating a LocalSystem token of the session with the UIAccess flag works on the console but not in an RDP session.
- A process in the session running with the user's token and the UIAccess flag, calling `SendSAS(TRUE)` (policy 2 or 3), works on the console (also locked) and in RDP sessions.
- The service can set the UIAccess flag itself with `SetTokenInformation`; no manifest, signature or protected folder was needed. The policy takes effect at once.

**Decision.**

1. Target session with a signed-in user: the service takes the user's token (`WTSQueryUserToken`), sets `TokenUIAccess`, and starts `utsushi-helper sas` in that session with it. That process does nothing but call `SendSAS(TRUE)` and exit; it takes no arguments from outside the service and opens no handles it was not given.
2. Target session without a user, attached to the console: the service calls `SendSAS(FALSE)` without impersonation.
3. Anything else (an RDP session at its logon screen): no SAS; logged.
4. The product requires `SoftwareSASGeneration` = 3. The service checks it at start and warns. Whether the installer sets it is decided in P6 with the Owner.

**Consequences.** One more process start per Ctrl+Alt+Del, a few tens of milliseconds. The SAS path depends on a behaviour Microsoft does not document (UIAccess on an impersonated or primary token deciding the "application" case); P4 keeps the P0 comparison as an integration test so that a Windows update that changes it is noticed. A user-owned process holds the UIAccess flag for its short life. The security review of P4 stage 1 looked at what other processes of the same user can do to it; the amendment below is the result.

**Amendment (2026-12-29), after the security review** ([P4 stage 1 report](p4/stage-1-report.md), part 1). Without protection, any program of the user can open the process, write to it and reach its token (measured on Server 2025). With the flag it could operate an elevated window on the user's desktop. So the service starts the process of decision 1 with all of these, on the console and in RDP sessions alike:

1. A security descriptor for the process and its thread, given at creation, with SYSTEM as owner and access for SYSTEM only.
2. An integrity level above that of the user's programs (that of the user plus 16), and the start policy that disables extension points.
3. No console (`DETACHED_PROCESS`).
4. The error mode `SEM_NOGPFAULTERRORBOX`, inherited from the service, so that a crash does not bring in error reporting, which runs as the user.

With all four, every open that was tried from the user's side was refused, and `SendSAS(TRUE)` worked on the console, on the locked console and in an unlocked RDP session. Not measured: hooks (closed by 2, by the documentation) and what a copied token can be used for. Not settled: a locked RDP session. Windows Server 2025 showed the password prompt there without asking for Ctrl+Alt+Del, so nothing could be seen, and unlocking did not need it.

By the documentation, `SendSAS` accepts an application only with User Account Control turned on, so decision 1 is not expected to work with it off (not measured); the check at start warns of it as well.

Also considered: `SendSAS(FALSE)` by the service for the console in every state, and the process for RDP sessions only. It works, also on a locked console, and creates no process with the flag in the default configuration. Not chosen: a user can reach the token of a UIAccess program of Windows anyway (measured with `osk.exe`), and one way for both is simpler and is the one that CI, which has only a console, can test.

**Amendment (2026-12-30), after a test of the protections by attacks.** The four protections do not cover where Windows finds the DLLs of the process: it runs in the user's logon session, so the user can influence that. The service therefore adds a fifth one:

5. The start policy that lets only DLLs signed by Microsoft load. The process looks whether it has this policy, and does not call `SendSAS` without it.

Measured on Server 2025, on the console: with it, the DLL of the test was refused, and `SendSAS(TRUE)` still worked. What remains: another DLL signed by Microsoft could still be loaded in place of the expected one. Opens, tokens, hooks and injection were tried against this process and the resident helper; all were refused or had no effect. Not measured: RDP sessions, Windows 11, an administrator before elevation.

Protection 1 is completed: threads that the process starts itself took the default access list of the user's token, so only the integrity level guarded them. A program at the level of the process, which any UIAccess program of Windows has, could take one over (measured). The token now carries a default list by which only SYSTEM has full access and the owner may read, but not change the list. With SYSTEM alone in it, `SendSAS` had no effect (measured).

What a copied token is worth, measured with that of `osk.exe`: a process of the user cannot be started with it as it is, and lowered to the user's level it loses the UIAccess flag. On a thread, Windows makes it one for identification only.

The resident helper now gets the descriptor of protection 1 as well. Before, it had the default one of Windows, which the test user could not get past either.

**Enforced (2026-12-30).** So that no later change loses a protection unnoticed:

- **Types** (`os/launch.rs`): a process is started only with a token that has its protections, and only what was checked has the call that lets it run.
- **At run time:** the process is created suspended. The service reads back from Windows the descriptors of process and thread, the integrity level, the UIAccess flag, the default access list and both policies. If one is missing, the process is ended without having run, and the log says which.
- **Proof** (T-3): the verified code resumes only a process that was checked.
- **Lint** (`clippy.toml`): the calls that start a process, resume a thread or close the clipboard are refused elsewhere, unless the place gives a reason.

The helper is checked in the same way, but for the default list and the policies, which it does not have; for it the types enforce the order, not the proof. Not read back: the start without a console and the error mode. **None of this finds an attack that nobody has thought of.** The tests by attacks are repeated by hand when the way of starting changes, or after a large update of Windows.

**Amendment (2027-01-01), after the same tests in RDP sessions.** On Windows Server 2025, with an RDP session of a standard user and one of an administrator before elevation, and from the console user against the RDP session and back: opens with each of 14 rights, threads, injection, tokens, hooks, messages, the take-over of a thread from a program with the level and the flag of the process, and the redirection of `C:` were tried against the process of decision 1 and the resident helper. All were refused or had no effect, 3 of 3 times where it depends on timing, while each control (an unprotected program, or a build from before the protection) was taken. Ctrl+Alt+Del in the unlocked RDP session worked 3 of 3 times. Not measured: a locked RDP session, Windows 11, the Microsoft RDP client.

With the Microsoft client (P4 stage 6, check 5): Ctrl+Alt+Del worked in the unlocked session. In the locked one Windows showed the password field at once, as with FreeRDP, so there it is not needed. The attacks were not repeated with this client.

**The risk that remains**, confirmed by the test: a DLL signed by Microsoft that the user puts in the place of the expected one is loaded (done with a genuine `sas.dll` in a folder of the user; Ctrl+Alt+Del then still worked). So the process is as safe as every DLL that Microsoft has ever signed: one with a flaw that can be reached while it is loaded would run with the UIAccess flag and the raised level, for the short life of the process. Nothing is changed for it (the Owner, 2027-01-01): the process takes no arguments from outside the service and opens nothing that it was not given (decision 1), which leaves little by which such a flaw could be reached. To be looked at again when the programs are signed (P6).

**Rejected.** Impersonation in the service with any token (does not reach RDP sessions). Moving the RDP session to the console with `tscon` for the SAS (changes resolution and the session's display; ADR-005 rejects the same move for other reasons). A UIAccess helper running all the time as the user (a long-lived, user-owned process with UIAccess).

---

## ADR-017: C runtime linked statically

Status: Accepted (2026-12-10).

**Context.** A fresh Windows installation may lack `VCRUNTIME140.dll`. P0 linked the probe with `+crt-static`; `.cargo/config.toml` applies it to every Windows binary of the workspace.

**Decision.** Keep the static CRT for all product binaries.

**Consequences.** The MSI does not install or depend on the Visual C++ redistributable. CRT security fixes reach users only with a new utsushi release. Cross builds print a harmless `LNK4099` warning.

---

## ADR-018: Exec code in the Verus attribute form

Status: Accepted (2026-12-10, the Owner's review of pull request #17).

**Context.** Until now every Verus crate was written inside `verus!`. `rustfmt` does not format code inside the macro, and the code does not read as plain Rust. The attribute form (`#[verus_spec]`, `#[verus_verify]`) keeps the code outside the macro, but Verus skips without a message a function that has neither attribute. Pull request #17 measured this, added a check that fails on such a function (`scripts/check-verus-coverage.sh`, run in CI), and moved `utsushi-fb/src/rect.rs` as a sample (`docs/p1/attr-form-trial.md`).

**Decision.** In the crates verified with Verus, exec code uses the attribute form: types carry `#[verus_verify]`, `impl` blocks carry `#[verus_verify]`, exec functions carry `#[verus_spec]`, and proof code in their bodies is written with `proof!` and `proof_decl!`. `spec fn` and `proof fn` stay in `verus!`, as the Verus guide recommends. Existing code is rewritten; new code is written in this form.

- The rewrite changes form only. The `requires`, `ensures` and `invariant` clauses, the `open spec fn` bodies and the lemma statements stay word for word, which each pull request shows by a mechanical comparison, and Verus verifies the same number of items. This is not a change of formal text under rule 5.
- Where the attribute form cannot express a function, the function stays in `verus!`, and the pull request names it with the reason.
- Loop specifications cannot be written in the attribute form on the pinned stable toolchain: `#[verus_spec(invariant ...)]` on a `while`, `loop` or `for` is an attribute on an expression, which needs the unstable `proc_macro_hygiene` feature (E0658, measured with Rust 1.100 and Verus 0.2026.12.06). A function that contains a loop with a specification stays in `verus!`. In the code of 2026-12-10 that is 24 of 137 exec functions, about half of the exec lines.
- `tools/verif-probe/src/annotated.rs` stays in `verus!`: it is P0's evidence that Kani works on `verus!` code.

**Consequences.** `rustfmt` formats exec code, but not the contents of `#[verus_spec(...)]` or `proof!`. Most files hold both forms. The coverage check stays in CI for good.

---

## ADR-019: Windows constraints as preconditions of a trusted interface

Status: Accepted (2026-12-25, the Owner's approval of pull request #50).

**Context.** P2 stage 5 found a bug that a sentence of the Windows documentation describes (one job for all helpers). The review that followed (`docs/p2/os-constraints.md`) found 16 more places where the code broke a documented rule, or relied on something no page promises. Tests did not show them, because they depend on order and timing. The decisions about these calls were in Windows-only code, which no proof reaches.

**Decision.**

1. **The interface.** The crate `utsushi-os` holds traits for the Windows calls whose order or state matters: processes, jobs and handles; the service status; the section's handle and mutex; `SendInput`; desktops; desktop duplication. Each trait has ghost state, which says what the calls so far have done.
   - A `requires` is a rule of the documentation, quoted with its page, or one of the approved properties L-1 to L-10 and H-1 to H-3.
   - An `ensures` says only what the page promises. What Windows chooses stays arbitrary: whether a call fails, the order of events, every value read.
2. **The verified code.** The decisions of `os/spawn.rs`, `os/supervisor.rs`, `os/service.rs`, `helper/follow.rs`, `helper/sink.rs` and of the helper's `input.rs`, `keyboard.rs`, `buttons.rs`, `desktop.rs` and `capture/dxgi.rs` move into this crate, as code over the traits. It is the code that runs, not a model beside it.
3. **The trusted part.** The Windows side implements the traits, one API call (or one fixed group of calls that the method names) for each method, without decisions of its own. That it does what the trait says is not proved. It lies in the crates `utsushi` and `utsushi-helper`, which Verus does not check, so it needs no proof escape. Review and the Windows tests in CI cover it.
4. **Tool: Verus** (design §14.3: sequences of operations on state).

**What it does not show.**

- That the documentation is right, or that Windows keeps to it. The assumptions A1 to A9 stay with the tests.
- Real time. Times are values of a clock; how long a call takes is outside.
- The loop that calls `Supervisor::step`, the queues between threads, and what the other threads do with their handles.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Tests and review only, as before | They missed the job bug and F1 to F16. They stay, for what a proof cannot reach. |
| A model of the service beside the code (TLA+, or Verus without exec code) | It can say more about interleavings, but nothing ties it to the code that runs. |
| Rust types alone (states as types) | Good for one object, and used for one rule (`Accepting`). It cannot say "no other helper exists" or "every release follows a press". |
| Kani over short sequences | Bounded; the properties are about sequences of any length. |

**Consequences.** A new Windows call with a rule about order or state gets a trait method with its `requires` and the quotation. The Windows-only code gets thinner. A wrong `ensures` in a trait would make proofs worthless, so each change to a trait needs the Owner's approval, like other formal text (ADR-015).

**Amended (2026-12-25, P2 review).** P2's properties assume one helper at a time. P3 runs one for each session. What that changes:

| Property | In P3 |
|---|---|
| L-1, L-2, L-6, L-9, L-10, H-3 | As they are: each is about one job, one helper or one section. |
| L-3 | As it is, on the rule that one thread creates all processes. |
| L-4 | The session of a start is in a reading of the session list made after the last event; never session 0 or `0xFFFFFFFF`. |
| L-5 | No helper is started in a session while another helper of that session exists. |
| L-8 | For the list of sessions and for each session in it, what P2 says for the console session. |
| H-1 | The record of what a helper held is kept for each session. A new contract is added: a release that Windows refused is tried again. |
| H-2 | Restated for several outputs in one frame. |

The formal text of these is written in P3 stage 1 and approved there (ADR-015).

**Not adopted now: way F** (the helper counts the inputs it carried out in shared memory; os-constraints §2.6). It is the only way that covers a helper that hangs with input on its way. It changes `create_suspended`, `Record` and the theorem of H-1, which P4 rewrites for the input arbiter. P4 compares it there. No helper has hung on hardware.

---

## ADR-020: Unicode clipboard text

Status: Accepted (2026-12-28).

**Context.** `ServerCutText` and `ClientCutText` carry Latin-1 only (RFC 6143). The Owner needs to copy Japanese text, above all through Guacamole.

**Decision.**

1. The Extended Clipboard pseudo-encoding of the community specification, for the format *text* only. The messages of RFC 6143 stay Latin-1, with no setting to change that.
2. Guacamole is used and tested from fixed commits of its branch `patch`, which becomes 1.6.2, not from a release. Another commit is a change of this ADR.
   - guacd (guacamole-server): [`8e9609e1dc15ff847f571a159e44398b59306a1f`](https://github.com/apache/guacamole-server/commit/8e9609e1dc15ff847f571a159e44398b59306a1f) (2026-12-28)
   - the web application (guacamole-client): [`b07bd5176e48a133335c2950f3a09e1aefe4150f`](https://github.com/apache/guacamole-client/commit/b07bd5176e48a133335c2950f3a09e1aefe4150f) (2026-12-11)

**Consequences.** New messages in the proved parser. zlib comes in P4, not P5, with a limit on what is unpacked. TigerVNC, noVNC and the fixed guacd need no setting for Unicode. Clients without the extension, Guacamole 1.6.0 among them, copy Latin-1 only.

**Found in P4 stage 6 (2026-12-31).** libvncclient 0.9.15 sends no *caps*, ignores a *notify* and never asks for a text. It takes one only if it comes unasked. So nothing copied in the session reached Guacamole, until such clients got the text at once ([P4 specifications](p4/specifications.md) §6).

The version that the source of guacd names is no help: it is 1.6.1 on `patch` and on `main` alike. So records name the commit.

The commit alone does not fix the whole build. The Dockerfile of guacamole-server takes the newest version tag of libvncclient, so the build also sets `WITH_LIBVNCCLIENT=LibVNCServer-0.9.15`. With an older one guacd still builds, but without the extension; the output of `configure` shows it (`checking for rfbClient.GotXCutTextUTF8`).

**Background: the clients (2026-12-28).** From release notes, change lists, issues and commit histories; nothing was tried here.

| Client | Extended Clipboard |
|---|---|
| TigerVNC | Yes; Unicode clipboard since 1.10.0. B's viewer is 1.16.2. |
| noVNC | Yes; since 1.2.0 by a statement of a maintainer |
| Guacamole 1.6.0 (latest release) | No |
| Guacamole, the fixed commit | Yes; see below |
| UltraVNC | Its list of changes names it; from which version is not known |
| TightVNC | No; it has an extension of its own (2.8.53), so Latin-1 with utsushi |
| RealVNC Viewer, Remmina | Nothing certain found |

**Background: Guacamole.** 1.6.1 and 1.6.2 are not released; the columns show their branches `staging/1.6.1` and `patch`. The fixed commit is on `patch`. `main`, which becomes 1.7.0, has all five changes too.

| Change of guacamole-server | 1.6.0 | 1.6.1 | 1.6.2 |
|---|---|---|---|
| [GUACAMOLE-2268](https://issues.apache.org/jira/browse/GUACAMOLE-2268) (#668, #671): uses the Extended Clipboard, with libvncclient 0.9.15 or later | – | yes | yes |
| [GUACAMOLE-2365](https://issues.apache.org/jira/browse/GUACAMOLE-2365) (#744): sends by the extension whatever `clipboard-encoding` says | – | – | yes |
| [GUACAMOLE-2364](https://issues.apache.org/jira/browse/GUACAMOLE-2364) (#743): removes the final null and the CR of CR LF from a received text | – | – | yes |
| [GUACAMOLE-2270](https://issues.apache.org/jira/browse/GUACAMOLE-2270) (#689): deadlock in guacd | – | yes | yes |
| [GUACAMOLE-2118](https://issues.apache.org/jira/browse/GUACAMOLE-2118) (#693, #699, #715): connections that hang now and then after the step from 1.5.5 to 1.6.0 | – | yes | yes |

- **Clipboard in 1.6.1**: it sends by the extension only with `clipboard-encoding` set to `UTF-8`. With the default, `ISO8859-1`, Japanese text arrives as `?`. Receiving does not depend on the setting.
- **The deadlock** (GUACAMOLE-2270) needs somebody to join a connection while guacd ends a frame: two threads take the same two locks in opposite orders. From then on the viewers get no more picture, and see a black screen. It happens inside guacd, whatever the VNC server does. In a test of utsushi with a shared connection it would look like a fault of utsushi, which is a second reason not to test with 1.6.0.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Latin-1 only in P4, Unicode in P5 | Less work in P4, but no Japanese text until P5 |
| In addition a setting for UTF-8 in the messages of RFC 6143 (`plain_clipboard_encoding`) | It would serve Guacamole 1.6.0 only, breaks the RFC, and must be set at both ends. Not needed with the fixed commit. |
| UTF-8 in those messages alone | No zlib and no new messages, but every client must be set to it, and TigerVNC and noVNC keep to Latin-1 there |
| guacd from `main` (`428b4023` was compared) | The code for VNC is the same. `main` adds much that is not needed here (SPICE, serial lines, USB redirection), and the way back to a release is longer. Of what only `main` has, GUACAMOLE-2337 touches VNC too: updates can cover more than they need; the picture is not affected. |
| Waiting for 1.6.2 | A release instead of a commit, but its date is not known. It is the natural next step once it is out. |

---

## ADR-021: The helper runs at the High integrity level, with the UIAccess flag

Status: Accepted (2026-12-30).

**Context.** Programs mark a password on the clipboard by a registered format, so that clipboard monitors leave it alone. Such a text must not go to the clients. P4 stage 4 found that Windows hides registered formats from the helper. Measured on Server 2022, Server 2025 and Windows 11 arm64:

- They are hidden from a process of the **System integrity level** (0x3FFF too), if a process below that level has put them there. What counts is the process, not the account and not the token of the thread. A process of LocalSystem at the High level sees all of them.
- No other call shows them: OLE and `GetClipboardMetadata` do not either. `EnumClipboardFormats` names only the first one, and one directly after a text.
- No page of Microsoft was found that says so; [a description by others](https://github.com/Chaoses-Ib/Windows/blob/main/Kernel/Security/UIPI.md) fits.

This matters in practice. By their sources, KeePass 2, Password Safe and Firefox put the mark behind another registered format.

**Decision.**

1. The service starts each helper with its own token, as before, but at the High level (0x3000) and with the UIAccess flag. The account stays LocalSystem, which the desktop `Winlogon` and the capture need.
2. The service reads the flag back, and does not start a helper without it. **Without it, input for the lock screen is lost and `SendInput` reports success** (measured).
3. The helper looks at its own level. If it is above High, it sends no text of the session at all.
4. Not sent is a text with `ExcludeClipboardContentFromMonitorProcessing`, and one with `CanIncludeInClipboardHistory` = 0. Bitwarden, Proton Pass and the password page of Chrome set only the second. (Measured in P4 stage 6 for KeePass and Chrome. **Edge sets neither on its password page**, so its passwords are sent: [results](p4/results/C/results-scripted.md).)
5. The clipboard is closed under the anonymous token. Windows keeps the token of the last writer and gives it to any program that asks (measured). What a program at the Medium level could do with that of LocalSystem was limited to identification. Chromium does the same. A text is put there only if the thread has just been able to take that token.
6. The process and its thread get a descriptor with SYSTEM as owner and access for SYSTEM only, as in ADR-016 (added 2026-12-30).

**Consequences.**

- Like ADR-016, this relies on a service being able to set UIAccess in a token, which Microsoft does not document. CI covers it: input on the Ctrl+Alt+Del screen, and an unlock by password.
- **Measured in P4 stage 6:** the UAC prompt, the sign-in screen and the lock screen, on Server 2025 without and with a real graphics card (NVIDIA Tesla T4): input and capture work ([results](p4/results/C/results-gpu.md)). Also an RDP session of the Microsoft client, unlocked and locked, without a graphics card ([results](p4/results/C/results.md), check 5). **Not measured yet:** Windows 11 with a graphics card, and User Account Control turned off. If one of them fails, the helper goes back to the System level, and the clipboard goes to a process of its own (first alternative).
- Programs that run as administrator are now at the level of the helper, not below it, and can send messages to its window. Such programs have full control of the machine anyway. For the user's other programs nothing changes.
- A program that sets no mark cannot be recognised. Against that only `view_only` helps. **Edge is such a program: a known limitation, accepted by the Owner on 2026-12-31.** Not taken: to look at the URL of the source that Edge puts beside a copied text. That would be a rule for one product, and an update of Edge could end it without notice.

**Alternatives.**

| Alternative | Why not |
|---|---|
| A second process of LocalSystem at the High level, for the clipboard only | Sees every mark and leaves input and capture as they are. But a second long-lived process for each session, with a pipe and proofs of its own. **Kept as the way back** |
| The same with the user's token (RustDesk has such a process) | The user's other programs can reach it; no advantage over the one above |
| The System level, and marks as far as they are shown | Misses KeePass 2, Password Safe and Firefox |
| The System level, and nothing sent if a registered format hides what follows | Most copies from browsers and Office would not be sent |
| Another token for the clipboard thread | No effect (measured) |
| More formats in the list of exceptions in the registry (`UIPI\Clipboard\ExceptionFormats`) | The numbers of registered formats are given at run time, and it would weaken the whole machine |
| A list of programs whose texts are not sent | Never complete |
| A short process for each copy | The clipboard can change before it looks |

---

## ADR-022: X509Plain as a second security type

**Context.** ADR-012 leaves encryption to the network. The Owner wants clients to be able to log in with X509Plain: the VeNCrypt security type with TLS, a certificate for the server, and a user name and password inside TLS.

Of the clients of design §2, only TigerVNC supports it. By their sources (2026-12-31), guacd refuses the request of libvncclient for certificate settings, without which there is no X509 type, and noVNC knows only the subtype Plain, without TLS.

**Decision** (the first two by the Owner, 2026-12-31).

1. **Each listener has one security type**, `"vnc"` (default) or `"x509plain"`. It never offers both: the list of types goes in clear text, so an attacker could lead a client to VNC Authentication.
2. **The user name and the password are in the configuration**, one pair for each listener. They are not a Windows account.
3. X509Plain (262) is the only subtype. No anonymous TLS, since it does not protect against an attacker in between, and no Plain without TLS.
4. TLS comes from `rustls` with AWS-LC. Its versions are 1.2 and 1.3.
5. The two parts of the handshake around TLS are in `utsushi-rfb`, proved with Verus (V-1 to V-4, [P1 specifications](p1/specifications.md) §3.4). TLS itself is trusted.
6. The increasing delay is the same as for VNC Authentication, and counts for the answer: the server reads the credentials, waits for the turn of the source, and only then says whether they were right. So one source learns the result of one guess for each delay (D-4), and somebody who takes a while to type keeps nobody else waiting.
7. A client has 30 s for each step before TLS and for TLS, and 2 minutes after that to log in, since a viewer may first show the certificate and then ask for the password.

**Consequences.**

- A Guacamole or noVNC gateway needs a listener with `"vnc"`.
- The administrator has to supply a certificate and renew it. A new one counts after a restart of the service.
- The build compiles C and assembler code (`aws-lc-sys`). For x64 Windows the assembler objects come prebuilt with the crate.
- The password file and the private key are plain files. Design §13 plans DPAPI for passwords (P6); the key should get the same.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Windows accounts (`LogonUser`) | Account lock-out by a guessing client, domains, and rights to manage. Not wanted now |
| Both types on one listener | See 1 |
| `ring` instead of AWS-LC | No post-quantum key exchange; `rustls` has deprecated it |
| Schannel | Could use the certificate store of Windows, but could not be tested on Linux |
| A TLS proxy in front of utsushi | The usual VNC clients cannot connect to one: they start TLS only through VeNCrypt |

**Amended (2027-01-01, security review).** The service refuses to start if others than SYSTEM, Administrators or TrustedInstaller own or can change the configuration file, a password file, a private key or the folder of one of them, or can read a password file or a private key (`rights.rs`; [configuration.md](configuration.md)). The reason: the service runs as SYSTEM, and a new folder under `C:\ProgramData` lets every user create files in it and read them; only the test procedures said to restrict it. The rights are read from the handle that the contents are then read from.

- Entries for CREATOR OWNER and OWNER RIGHTS, entries that a folder only hands down, and entries that deny do not count: none admits anybody else to the object itself. An entry of an unknown type, or no access list at all, is refused.
- A certificate is not checked, since it is public. The log file gets a warning only: nothing in it lets anybody log in.
- Only the folder that holds a file is checked. Who can rename a folder above it can still put another one in its place; those folders are the administrator's to keep.
- Considered next to it: only a warning for every file. It would let a service run that any user controls.

## ADR-023: `rdp:active` and `rdp:signin` need a declaration of trust

**Context.** A listener with `rdp:active` shows the RDP session that connected last, and one with `rdp:signin` an RDP session that waits at its sign-in screen (ADR-004, design §6.1). So whoever opens such a session decides what the clients of the listener see and where their input goes. Both were done on Windows Server 2025 (2027-01-01, [P4 security test](p4/security-test.md)):

- `rdp:active`: a second user signed in by RDP. The operator's client moved to that session, and the text it cut next was on the clipboard of the second user.
- `rdp:signin`, Network Level Authentication (NLA) off: an RDP client without credentials got a session at the sign-in screen, and 3 s later the operator's client showed it. The operator signed in there, and the session of that user was on the attacker's RDP client. The attacker needed no account.
- `rdp:signin`, NLA on: a client without credentials and one with an account that may not sign in by RDP were refused, and no session appeared. Other ways to a session without a user were not tried.

The samples of the documents used `rdp:active`, and nothing said whom it trusts.

**Decision** (by the Owner, 2027-01-01).

1. The selectors stay: on a machine whose RDP users are all trusted they do what is wanted.
2. **A listener with `rdp:active` starts only with `trust_all_rdp_users = true`, and one with `rdp:signin` only with `trust_all_rdp_clients = true`.** The keys are for each listener, and one does not stand for the other. Each names whom the administrator trusts: every user who can sign in by RDP; everyone who can connect by RDP, without an account too.
3. With the key the service starts and warns in the log. A key without its selector is a mistake, like every key that would be ignored.
4. **The service does not read whether NLA is on.** The setting can change after the start, a policy can override the value that is read, and NLA is not known to be enough. It is a condition in [the configuration](configuration.md#selectors-that-follow-whoever-connects), for the administrator to keep.
5. The samples use `rdp:user=<name>`. `["rdp:user=<name>", "console"]` with `rebind = "follow"` shows the console while that user is not signed in by RDP, their session while they are, and the console again after they sign out.

**Consequences.**

- A configuration with `rdp:active` or `rdp:signin` from before this decision no longer starts; the message names the key to add.
- The selection itself (S-1) and the binding are unchanged, and so are their proofs: the check is in the reading of the configuration.
- What `trust_all_rdp_clients` admits depends on settings of Windows that utsushi does not control.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Remove the two selectors | They have uses; see 1 |
| A warning only, or the documents only | The default of a copied sample would stay a listener that any RDP user can take over |
| Refuse `rdp:signin` at the start if NLA is off | See 4. A check that passes would read as a guarantee |
| Warn at the start if NLA is off | The same: no warning would read as safe |
| One key for both | The two trust different people: users with an account, and anyone who reaches the port |
| A build option or a command-line flag | The declaration belongs next to the selector it is about, for each listener |
| Close the clients when a `follow` listener moves to the session of another user | Considered and dropped: the client connects again and sees the new session all the same; with `rdp:user` there is nothing to close |

---

## ADR-024: ZRLE and Tight, by the client's own order

Status: Proposed (2027-01-01) with the review of P4; the Owner accepts it by merging that pull request.

**Context.** Until P4 all pixels go as Raw: 8.3 MB for a frame of 1920×1080. The lists that the clients sent in P1 ([negotiate.log](p1/results/B/negotiate.log)) differ: TigerVNC and noVNC list Tight before ZRLE and give a JPEG quality; Guacamole lists ZRLE and no Tight. Measured for the review ([report](p4/stage-7-report.md#4-1080p-at-about-30-fps-depends-on-the-content)): ZRLE with a low level of zlib is fast enough for screen content at 30 frames a second. Video is not within its reach, by its size.

**Decision.**

1. ZRLE first, then Tight.
2. Of the two, a connection uses the one that comes first in the client's list. No rule names a client, and there is no setting.
3. Tight uses JPEG only for parts with many colours, and only if the client gave a quality level.
4. zlib stays `miniz_oxide`, at a low level. *Replaced for the encodings by [ADR-026](#adr-026-zlib-rs-packs-the-encodings).*
5. JPEG comes from `jpeg-encoder`, in pure Rust, behind a trait. Its licence is (MIT OR Apache-2.0) AND IJG. `deny.toml` allows IJG for this crate alone. *Replaced by [ADR-027](#adr-027-libjpeg-turbo-rs-makes-the-jpeg).*
6. **What a client does is learned by recording it on the wire**, before formal text is written. The source of a client may be read if its licence does not conflict with that of utsushi; the GPL family (GPL, LGPL, AGPL) does (Owner, 2027-01-01). It is read to learn a behaviour, never to take code, and the record names the place. This makes ADR-013 precise and replaces rule 8 of the P1 instruction.

**Consequences.** Guacamole gets no JPEG as long as it does not list Tight. The Owner's connections have it on (2027-01-01). It does list it, with a quality, if its connection has the parameter `encodings` set to `tight zrle copyrect raw` (recorded in P5 stage 1, [report](p5/stage-1-report.md)); its parameters `compress-level` and `quality-level` have no effect. A part sent as JPEG keeps its loss until it changes. The zlib stream of a connection lives as long as the connection, so a rectangle once encoded has to be sent.

**Alternatives.**

| Alternative | Why not |
|---|---|
| ZRLE only | Less code and no new licence, but video stays out of reach for every client |
| Tight without JPEG | For screen content it is close to ZRLE, so it would add little |
| `zlib-rs` for `miniz_oxide` | At the low level it was not clearly faster, and it would be a second zlib. Measured again with the pieces of P5 and taken: ADR-026 |
| `libjpeg-turbo-rs` for `jpeg-encoder` | Four times as fast ([measured](p4/stage-7-report.md#jpeg-encoders)), but young, and with much `unsafe` code in a service that runs as SYSTEM. It is the first to look at if JPEG turns out too slow |
| libjpeg-turbo, in C | As fast, but C code in the same service |
| The server chooses, whatever the order | It would be a guess about the client |
| H.264, which noVNC and TigerVNC list | Needs an encoder in C or one of Windows, and patents to look at |
| Point 6: no source of any client, as in P1 | Also clean. But facts such as what guacd refuses would cost a test each |
| Point 6: source of every client | Against ADR-013 |

---

## ADR-025: Several encodings at once, and the zlib streams

Status: Accepted (Owner, 2027-01-01). First with two encodings at once and way A for Tight (pull request 103); after the measurement on C, three at once and way E; then room for six encoded rectangles.

**Context.** Until P5 stage 4 a connection had one encoding at a time, and that was what limited the picture rate on C ([P5 stage 3 report](p5/stage-3-report.md#measured-on-platform-c)). zlib stands in the way of more: what it packs refers to up to 32 KB of what went through the same stream before, so the next piece has to wait for the last one.

- ZRLE has one stream for the life of the connection, and no way to reset it (RFC 6143 §7.7.6).
- Tight has four streams. Each rectangle names one, and may reset any of them (community specification).

**The ways.** "With history": the packer goes on from the last piece of its stream. "Alone": the piece refers to nothing before it. In Tight its rectangle resets the stream; in ZRLE its data is put into the middle of the stream, which zlib allows after a flush.

| | Way | Encodings at once | Small updates | A thread needs |
|---|---|---|---|---|
| **A** | One stream, with history | 1 | Smallest | The packer |
| **B** | Several streams, each with history | 4 in Tight, 1 in ZRLE | A little larger than A, as the history is spread | The packer of its stream; the pieces of a stream in order |
| **C** | One stream, every piece alone | No limit | Largest | Nothing |
| **D** | Several streams, every piece alone | No limit | Largest | Nothing. For the server the same as C |
| **E** | Stream 0 with history for small updates; the pieces of large ones alone, on another stream | No limit | Smallest | Nothing for large updates. Tight only: in ZRLE the two cannot be mixed |

**Measured** (devcontainer, arm64, 8 cores, release build, `rfb-measure bench`, 1920×1080, every pixel, level 1, median of 31, ms; the second of two runs differed by at most 5%):

| | Threads | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|---|
| ZRLE, C | 1 | 13.7 | 10.6 | 24.6 | 37.3 |
| | 2 | 7.1 | 5.9 | 13.4 | 20.9 |
| | 3 | 5.4 | 4.5 | 9.3 | 14.4 |
| Tight, A | 1 | 14.4 | 13.2 | 22.4 | 32.0 |
| Tight, B | 2 | 7.5 | 7.6 | 12.7 | 17.4 |
| | 3 | 5.4 | 5.5 | 8.8 | 12.0 |
| Tight, C, D, E | 2 | 7.3 | 7.3 | 12.6 | 17.4 |
| | 3 | 5.2 | 5.5 | 8.8 | 11.9 |

For whole frames the bytes of Tight are the same within 0.5% in every way. They differ for small updates (bytes for each of 100 updates of a text, each at another place):

| Update | ZRLE alone (C) | ZRLE with history (A) | Tight with history (A) | Tight alone (C, D) |
|---|---|---|---|---|
| 10×20 | 118 | 117 | 126 | 130 |
| 100×20 | 727 | 533 | 669 | 777 |
| 600×20 | 3,364 | 2,831 | 2,321 | 3,096 |
| 600×200 | 36,680 | 36,554 | 33,192 | 33,410 |

**Decision.**

1. A connection may have **three** encodings at once, all but the first only if a processor is free.
2. **ZRLE: C.** It is the only way to have more than one at once. Small updates grow by up to 36%, which is 0.2 KB for 100×20 pixels.
3. **Tight: E**, with JPEG beside it. An update is large if its pieces without JPEG have more than 2048×64 pixels together, the most of one piece. So a line of text uses the history also where it crosses the grid of 64 rows. The formal text, the encoder and the `Outbox` take the stream and the reset for each rectangle, and all of A to E are proved and tested there. Which one is used is decided in one function, `need` in `sending.rs`.
4. **Why E and not B.** E has no order to keep between threads, and nothing that limits it to four; B needs no threshold between small and large.

   **Measured on C** (2027-01-01, [all output](p5/results/C/tight.md)): updates a second for one client, every pixel, `g4dn.xlarge` with 4 processors, the mean of two runs:

   | | At once | `text` | `desktop` | `full` | `video` |
   |---|---|---|---|---|---|
   | A | 1 | 31.3 | 33.6 | 17.3 | 10.6 |
   | B | 2 | 43.1 | 47.7 | 25.8 | 16.4 |
   | | 3 | 52.6 | 55.6 | 31.6 | 18.6 |
   | E | 2 | 44.0 | 47.9 | 26.4 | 16.1 |
   | | 3 | 51.1 | 54.0 | 31.0 | 18.2 |

   B and E are equally fast. With three clients at once all ways give the same. So E costs no speed, a thread needs no state for large updates, and small ones stay as small as with A. In this measurement "large" was an update of more than one piece.
5. **A connection may hold six encoded rectangles**, twice as many as are in work (first three). Rectangles are written in their order. With JPEG `full` has about 90 of them instead of 17, and of very different sizes: small ones that were done filled the three places behind a large one, and the threads had nothing to do. On C six places give 27% more updates of `full` with JPEG. Sixteen gain hardly more in the devcontainer ([measured](p5/results/C/held.md)).

**Consequences.** One connection may keep all encoding threads busy on a machine with four processors, if nobody else wants them. A connection holds up to six encoded rectangles instead of two, 12 MiB at most instead of 4 (point 5). The trait `Pack` promises one thing more of zlib: that a packer which began apart refers to nothing before it. Tests show it with another implementation.

**Alternatives.**

| Alternative | Why not |
|---|---|
| The tiles on one thread, zlib on another | At most 14% less time on C, where two threads that each do both take about 40% less ([measured](p5/specifications.md#45-sending-while-encoding-and-more-threads)) |
| Two encodings at once | Three give 13 to 22% more updates on C and cost other connections nothing in all; their slowest updates take longer |
| ZRLE with history for small updates, and alone for large ones | A packer cannot go on after data that it has not seen: the client's history is then another one |

---

## ADR-026: `zlib-rs` packs the encodings

Status: Accepted (Owner, 2027-01-01).

**Context.** After P5 stage 5, zlib is the largest part of the time of an update without JPEG. ADR-024 kept `miniz_oxide` because `zlib-rs` was not clearly faster at the low level. Measured again with the data that the server packs now (one frame of 1920×1080 as Tight, 17 pieces, each packed by itself, level 1; ms and KB; [all numbers](p5/results/zlib-rs.md)):

| | | `text` | `full` | `video` |
|---|---|---|---|---|
| Platform C, x64 | `miniz_oxide` 0.9.1 | 14.3, 498 | 37.4, 1,635 | 68.9, 5,391 |
| | `zlib-rs` 0.6.10 | 8.1, 503 | 24.4, 1,719 | 104.8, 6,383 |
| Devcontainer, arm64 | `miniz_oxide` | 5.7, 498 | 16.5, 1,635 | 24.8, 5,391 |
| | `zlib-rs` | 3.9, 503 | 12.5, 1,719 | 49.5, 6,383 |

`zlib-rs` is a third faster where data repeats, and slower where it does not: its level 1 writes with the fixed codes of the format and builds none for the data. Data without repetitions, as of a photograph, then grows (6,220 KB become 6,383), and every byte is written by itself.

`miniz_oxide` forbids `unsafe` code. `zlib-rs` has several hundred places with it.

**Decision.**

1. **The encodings are packed by `zlib-rs`**, behind the trait `packing::Pack` as before. The levels keep their numbers: 1 for a client's level 0 to 3 or none, 2 for 4 to 6, 3 for 7 to 9.
2. **What a client sends is unpacked by `miniz_oxide`**, as before: the text of the extended clipboard messages. So the code that reads a format from the network has no `unsafe`. What `zlib-rs` reads are pixels of the screen that the server has already made into bytes of a known length. It unpacks nothing.
3. **The data of a rectangle that does not shrink is stored**, at level 0 of zlib, at every level of the stream. Whether it shrinks is asked of a sample: eight runs of 512 bytes at even distances, packed at level 1; if that is not shorter than the sample, the data is stored. Data of less than 8,192 bytes is not asked. Stored and packed rectangles are valid in one stream, and a reader sees no difference.
4. The feature `std` of `zlib-rs` stays on: with it, it asks the processor what it can do.

**Consequences.** `video` without JPEG needs about 1 ms of zlib for a frame instead of 69 on C, and 6,221 KB instead of 5,391. A client that wants it smaller asks for JPEG. At levels 2 and 3 such data would shrink by 13% in 170 to 200 ms for a frame on C; it is stored there too. The product has two zlib libraries, each for one direction. The tests unpack what the server packs with `miniz_oxide`, which is not the one that packed it. Small updates: unchanged rules (ADR-025).

**Alternatives.**

| Alternative | Why not |
|---|---|
| Stay with `miniz_oxide` | No `unsafe`, one library. But a third slower for what the screen mostly shows |
| `zlib-rs` also for unpacking | One library. But then code with `unsafe` would read what any client sends |
| `zlib-rs` at its level 2 as the lowest | 26% smaller for `text` in the time of `miniz_oxide`'s level 1 (13.2 ms on C), 9% smaller for `full` but slower (42.4 ms). The Owner chose speed (2027-01-01); a client gets it with a level of 4 to 6 |
| Pack what does not shrink with Huffman codes only | 55.5 ms and 5,453 KB for `video` on C: smaller than stored by 12%, but 50 times the time. And the strategy of a stream cannot be changed through the safe interface of `zlib-rs`, only its level, so Tight's streams could not use it |
| Accept that `video` without JPEG is slower | 105 ms instead of 69 on C, and 18% more bytes |
| Ask the rule of §3.3 (cells that are pictures) instead of a sample | It is only computed for clients with JPEG, and costs 3 to 9 ms for a frame on C |

---

## ADR-027: `libjpeg-turbo-rs` makes the JPEG

Status: Accepted (Owner, 2027-01-01).

**Context.** ADR-024 took `jpeg-encoder` and named `libjpeg-turbo-rs` as "the first to look at if JPEG turns out too slow". It did: after P5 stage 5, JPEG is most of the time of an update of `video`, 52 ms of one processor for a frame on C ([measured](p5/results/jpeg-turbo.md)). `jpeg-encoder` has SIMD for AVX2 only, behind a feature with `unsafe` code, and it gains a fifth on C. `libjpeg-turbo-rs` has SIMD for x64 and arm64 in every step, and takes the pixels of a frame as they are (blue, green, red and a fourth byte).

**Decision.**

1. **JPEG comes from `libjpeg-turbo-rs`**, version 0.10.3, with its features `std` and `simd`, behind the trait `tight::Jpeg` as before. Its licence is MIT or Apache-2.0.
2. Quality and colours are unchanged (specifications §3.3): the standard's tables at 15 to 96, 4:4:4 from level 8 on and 4:2:0 below.
3. **In two steps.** First the library alone, which still gets red, green and blue. Then the pixels of the frame go to it as they are, which changes the trait and the proved encoder of Tight, and is a pull request of its own.
   The second step: `tight::frame_pixels` copies the rows of the rectangle, four bytes a pixel, and the trait takes those. The library is told `Bgra`, and does not read the fourth byte (a test shows it). Its `Bgrx` means the same pixels but takes more than twice as long in version 0.10.3, and longer than the way over red, green and blue.
4. The library returns the whole picture, and has no limit for it. The limit of the trait is checked before anything is appended. A piece has at most 2048×64 pixels.

**Consequences.** `video` with JPEG needs about half the time in the devcontainer, with the same bytes. **Code with `unsafe` now makes the JPEG**, in a service that runs as SYSTEM: about 300 places, most of them SIMD. The library says of itself that it gives no guarantee of memory safety; it lists every `unsafe` with its reason and checks that list in its CI. It is young. What it reads are pixels of the screen and three numbers that the server sets; it unpacks nothing in the product. The sentence that the licence of the Independent JPEG Group asks for stays in README.md, as the library follows libjpeg-turbo. The exception for IJG in `deny.toml` is gone.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Stay with `jpeg-encoder` | No `unsafe`. But 2.8 times the time for `video` on C |
| `jpeg-encoder` with its feature `simd` | A fifth faster on x64, nothing on arm64, and `unsafe` code too |
| `libjpeg-turbo-rs` without its feature `simd` | Not measured. The speed is what it is taken for |
| libjpeg-turbo, in C | As fast, and old and much used. But C code in the same service, and a C compiler for every target |
| JPEG in a process of its own, without rights | It would keep a fault in the library away from SYSTEM. It costs a copy of every piece both ways and a new kind of process; to look at if the library shows faults |

## ADR-028: The row comparison of the search is outside Verus

Status: Accepted (Owner, 2027-01-02).

**Context.** The search for pictures compares each row of a cell with itself and the row above (`pieces::alike`). On platform C it was about seven times slower than on arm64, while zlib and JPEG were 2.7 times slower: written with an index, the compiler for x64 compares one pixel at a time. Thirteen ways of writing the loop with an index were tried, and none became operations on many pixels at once with the instructions that every x64 processor has. Written over groups of four bytes with iterators it does, on x64 and arm64, without `unsafe`. Verus has no rules for `as_chunks`, and giving it some would be a proof escape.

**Decision.**

1. **The comparison of one row is plain Rust in `utsushi-fb/src/rows.rs`**, behind the trait `pieces::Rows`, and the file is in `verus-coverage-allowlist.txt`. It has no `unsafe`; the crate still forbids it.
2. **No proof rests on what it returns.** The trait promises nothing, and the proved `pieces::alike` limits the count to the width of the cell. Everything else of the search stays proved.
3. What it counts is shown by the test `is_picture_is_the_rule`, row by row against the rule written down plainly.
4. No proof escape is added, and no flag of the build changes.

**Consequences.** On C a frame of text is looked at in 0.95 ms instead of 3.0, and `full` in 3.7 instead of 6.1 ([measured](p5/results/C/rows.md)). `pieces`, `pictures` and `is_picture` take the implementation as a type, so callers name `rows::Chunks`. About ten lines of the search can no longer be wrong in a way that breaks a proof, but can count wrongly; then a cell goes as JPEG or not against the rule, and nothing else follows. That the form is fast rests on the compiler, and is not checked by a test: a later compiler may do worse, and only a measurement shows it.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Leave it | The search of a frame takes 2 to 2.5 ms longer on one thread on C, for every update of a client with JPEG |
| Build for processors with AVX2 | The code stays in Verus, and in a trial of the comparison alone 4.9 ms became 3.1. But the service would not start on processors without AVX2, and the index form got slower with such flags (4.9 to 8.5 ms) until rewritten |
| Look at the processor when running, with AVX2 code apart | Needs `unsafe` and leaves the proofs; it is what `utsushi-simd` would be (P5 instruction §2 rule 7) |
| A specification for `as_chunks` given to Verus | A proof escape, which the rules forbid |

## ADR-029: LastRect for large updates with JPEG

Status: Accepted (approved by the Owner on 2027-01-02).

**Context.** The message of an update begins with the number of its rectangles. For Tight with JPEG the server has to look at every cell of the damage before it knows the pieces (specifications §3.3), so nothing was sent until the whole frame was looked at: 0.7 to 3.8 ms on three threads on platform C ([measured](p5/results/C/rows.md)), and no thread encoded meanwhile. LastRect (−224), of the Tight extensions in the community specification, lets the server announce 65,535 and end the rectangles with a marker. TigerVNC and noVNC list it always, guacd with Tight (P5 stage 1).

**Decision.**

1. **For a client that lists LastRect, an update with JPEG allowed and damage of more than two pieces is sent without its number.** The rectangles that are known go first; each part of the frame is cut and encoded as soon as it is looked at; the marker ends the update.
2. Everything else is announced with its number as before: ZRLE, Raw, Tight without JPEG, and small damage, so that typing keeps its zlib stream.
3. U-1 gets a second form (P5 instruction §4.1): 65,535 announced, and the marker written once and last. `Running::begin_open`, `add` and `close` prove it.
4. No rule names a client: the list decides.

**Consequences.** In the devcontainer the first rectangle with pixels arrives 0.6 to 1.7 ms earlier, and `video` with JPEG gains a sixth in updates a second ([measured](p5/results/last-rect.md)). On platform C, where the screen gives 60 frames a second, the first rectangle arrives about 4 ms earlier for `video`, 1.9 ms for `full` and 0.7 ms for `desktop`; `full` gets about 34 updates a second instead of about 32.5, and the others stay at the pace of the screen. Pieces of one update are cut part by part, so where the damage is in very many rectangles the limit of `MAX_STRIPS` applies to each part and not to the update. An open update is always "large", so a frame that is mostly photo, with little for Tight, begins its zlib stream anew for each piece where it went on with stream 0 before. A client that lists LastRect and does not read it as the extension says would take 65,535 for a number; none is known.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Keep the number | Nothing leaves before the whole frame is looked at |
| Open for every update of such a client | Small updates gain nothing, and would lose the zlib stream that makes typing small |
| Open for ZRLE and Tight without JPEG too | Their pieces are known without looking at pixels; there is nothing to wait for |
| Guess the pieces before looking, and announce that number | A cell that turns out otherwise would need a piece more or less |

## ADR-030: Moves found by comparing frames

Status: Accepted (approved by the Owner on 2027-01-02). Items 1 and 2 were revised on 2027-01-02 after the implementation was measured with real operations; the Owner approved the revision on that day. What they said before is in the alternatives.

**Context.** Desktop Duplication reports no move rectangles on any GPU tested (design §7.1), also not on platform C while pages scrolled and windows were dragged, so CopyRect, which the product has and proves (F-3, F-4), is never sent. A scrolled page of text costs about 500 KB an update and `full` about 1.5 MB, and `full` gets 33 to 35 updates a second on C where the screen gives 60. Comparing the new frame with the one before finds the move; trials in the product's path brought every scrolling content to the pace of the screen with a fortieth to a twelfth of the bytes ([measured](p5/results/frame-comparison.md)).

**Decision.**

1. **The hub of a session looks for one move in each frame for which the source reports none**, before it applies the frame to its copy. Places marked by their own content vote for a distance, in both directions; a cell of 64×16 pixels under a dirty rectangle that does not equal the copy in place has changed, and a changed cell that equals the copy at that distance has moved; one rectangle around the moved cells is the move, and every cell in it that does not equal the copy there is damage, with the changed cells outside it. The move is used when at least four cells have moved and fewer cells are left as damage than have changed. **A cell that has not changed is no damage, with a move and without one:** the dirty rectangles of Desktop Duplication held 2.7 times the pixels that differed while a real screen was used, and a third of the frames changed no cell. The hub of a View looks for none.
2. **Only what changed is read, and the finder rests.** The marks are kept row by row; of a changed row only the changed columns are read again. The finder rests after three frames in which at least half of the cells have changed and nothing has moved, with no move between them: a film. While it rests it keeps no marks and looks for no move, and the damage is still only the changed cells; at every eighth frame with at least four cells under its dirty rectangles it looks again. One thread.
3. **A move is queued whatever the pending damage (F-3 changes).** The damage inside its source is added again where the move takes it. `queued_ok` loses its two clauses about the source and the damage; `frame_step` says in their place that the damage afterwards also covers, for each queued move, the damage before and the destinations of the earlier moves not queued, moved with it. F-4 (`in_sync`) stays as it is written and is proved anew. The queue keeps its limit of 16; a move beyond it becomes damage as before.
4. **A connection that shows one output keeps a move whose source and destination lie in that output.** Today every move becomes damage there. *Made exact with the implementation:* it keeps the queued moves up to the first that does not lie in the output. A move after that one could copy pixels that the dropped move should have brought, so from there on the destinations are sent as pixels.
5. **What is proved.** That the move and the damage given to the hub's copy and to the connections describe the frame (the premise of F-4 and F-8) rests on the comparison of the cells, which is proved except for the comparison of one row of bytes, as in ADR-028. *With the implementation* the comparison of a row is proved too: a loop over the bytes that Verus reads and that the compiler still turns into operations on many bytes at once (F-10, P5 specifications §13). The marks and the votes only propose a distance; no proof rests on them, and they are plain Rust without `unsafe`.
6. No rule names a client: a connection gets CopyRect when it lists it, as today.

**Consequences.** On C, `text`, `full` and `video` reach 57 updates a second where they had 38 to 45, 33 to 35 and 37, with 14, 40 and 397 KB an update instead of 505, 1,490 and 6,207. A connection whose requests are held back by 30 ms gets 23 KB instead of 504 for `text`, and its update ends 8 ms earlier; with the rule of today it would gain nothing. On a real screen a scrolled web page sends 5.8% of the screen instead of 22%, a dragged window 8.6% instead of 15.4%; a jump of a whole page gains nothing. Finding costs 0.2 to 1.1 ms for an update of a real screen of 1280×800, and 3.4 to 4.8 ms and the check of 1.4 to 2.2 ms for a frame of 1920×1080 that changes everywhere on C, on the thread that takes the frame; a content without moves costs under a third of that. The first rectangle with pixels of such an update arrives later than before, the whole update earlier. The hub keeps the marks of its copy and a table of 1 MB. The client shows copied pixels as it has them: with JPEG, what was sent with loss moves with its loss, as what stays in place keeps it today. The design (§7.1, §11, §14), the specifications of P1 (F-3) and of P5 change with the implementation. *With the revision of items 1 and 2*, measured on C against the implementation as first accepted: ten real operations on a screen of 1280×800 (scrolling a web page, a folder and a text four ways, dragging two windows, typing) send 4,011 and 4,186 KB in two runs instead of 11,666 and 12,997, where main before the finder sent 15,897; a wheel on a web page has 24 updates with a copy of 25 instead of 19 of 31. A content of 1920×1080 that changes everywhere and does not move gets 38 to 39 updates a second instead of 30 to 31. The scrolling contents stay at the pace of the screen with the same bytes; the thread that takes the frames needs up to 1 ms more for a frame of them that changes everywhere (7.3 ms instead of 6.3 for `text`), because each changed cell is first compared in place. `full` with requests held back sends 92 KB an update instead of 82. After a rest the first frame that looks makes the marks of both frames anew, about 20 ms for 2720×1080.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Leave it | The numbers above |
| The damage left is the dirty rectangles outside the move, and a move is used when it saves more than twice the cells it adds (items 1 and 2 as first accepted) | Ten real operations on C sent 8,848 KB where the revision sends about 4,000; a sticky column of a web page under the dirty rectangle was sent with every scroll, and moves of a few blank cells were taken |
| Rest after three frames without a move, whatever their size (item 2 as first accepted) | Small frames between the steps of a scroll made the finder rest: a wheel on a web page had 14 updates of 26 with a copy where the revision has 24 |
| No rest | The same bytes for the real operations, but a film over 2720×1080 costs the thread that takes the frames 11 ms a frame instead of 3 |
| Vertical moves only, by columns of 64 pixels | As many pixels moved for scrolling, but 50 to 70 copies an update where 16 are queued, and a dragged window gains 1% |
| Keep the rule of today for the queue | A connection that is behind gains nothing: 508 KB instead of 504 for `text` |
| Find the move for each connection, between the frame it has and the frame now | No queue and no rule for it, but a frame kept for each connection and the finding done for each; not measured |
| Fewer rows (the table of every fourth row, votes from 4 of 16) | Halves the marks and votes, but on a real screen 8 of 24 copies of a scrolled folder were lost; with all rows for small changes 1, and a dragged scrollbar still sends 28.8% of the screen instead of 21.8% |
| AVX2, chosen when running | 5 to 15% of the marks; needs `unsafe` |
| Two threads | 2.0 to 2.9 ms instead of 3.4 to 4.8 alone, but 3.7 to 4.4 instead of 3.8 to 5 beside the encoders, whose cores it takes |
| The check of the cells on the GPU | 0.8 ms instead of 1.2 to 2.2 with a GPU, 9.4 ms without one; much new `unsafe` code, and the frames are on the GPU only in the helper |
| The marks on the GPU | 2.4 to 2.6 ms to bring the keys back, more than the CPU needs for all of it; 25 ms without a GPU |

---

## ADR-031: x64 is built for processors with SSE4.2, arm64 for ARMv8.1

Status: Accepted (approved by the Owner on 2027-01-02, after the measurement below).

**Context.** Without a flag, Rust builds x64 for the processors of 2003: SSE2, with SSE3 and CMPXCHG16B added for Windows. The supported Windows versions (ADR-002) need more to start:

- Windows Server 2025: the [hardware requirements](https://learn.microsoft.com/en-us/windows-server/get-started/hardware-requirements) name SSE4.2, POPCNT, CMPXCHG16B, LAHF/SAHF and PrefetchW.
- Windows 11 24H2 and later: does not start without SSE4.2 and POPCNT. This is from reports about build 26080, not from a Microsoft document.
- AVX and AVX2 are not required by either. The list of supported Intel processors for Windows 11 has some without AVX (Celeron G4000 and N4000, Pentium Gold G5000), and a hypervisor may hide AVX from a guest.
- arm64: the Windows ABI has NEON, which Rust uses already. That 24H2 needs ARMv8.1 (LSE, RDM) is from reports only: processors of ARMv8.0 are said to crash with it. No Microsoft document was found for it. The oldest processor on the list of supported Qualcomm processors for Windows 11 is the Snapdragon 850, which is ARMv8.2.

ADR-028 left the flags alone and rewrote a loop, because AVX2 for the whole build would keep the service from starting on some supported machines. That reason does not hold for SSE4.2.

**Decision.**

1. **The x64 binaries are built with `-C target-cpu=x86-64-v2`** (`.cargo/config.toml`): SSSE3, SSE4.1, SSE4.2 and POPCNT, in addition to what Rust gives already. This holds for every build of the target: debug, release, tests, CI and `scripts/xbuild.sh`.
2. **The arm64 binaries are built with `-C target-feature=+lse,+rdm`**, the instructions of ARMv8.1, in addition to NEON (the Owner, 2027-01-02). It rests on the list of supported processors and on the reports, not on a stated requirement.
3. **Nothing is checked when the program starts.** A processor without these instructions cannot run a supported Windows.
4. Instructions above this level (AVX2, AVX-512, DotProd) are used only where the code looks at the processor when running, as before (`utsushi-simd` in the design, the `simd` feature of the JPEG crate). `target-cpu=native` is never used.

**Consequences.** The compiler may use the instructions of x86-64-v2 anywhere, also where it turns loops into operations on many values at once: the x64 `utsushi.exe` of the cross build has `pmulld`, `pblendw`, `pmovzxbw`, `pcmpgtq`, `ptest` and `pinsrb` in hundreds of places where the build before had next to none. On arm64 the atomic operations (`Arc`, the locks, tokio) become single instructions of LSE: the arm64 `utsushi.exe` of the cross build has `ldadd`, `cas`, `swp` and the like in about 3,500 places where the build before had 2, and the loops of `ldxr` and `stxr` fell from about 6,100 instructions to about 330 (what is left was compiled before, as the standard library). It has no instruction of RDM, which the compiler does not choose by itself. On a processor without SSE4.2, or of ARMv8.0, the programs end with an illegal instruction and no message; such a machine is outside ADR-002. The flags apply only through `.cargo/config.toml`: a `RUSTFLAGS` variable in the environment replaces them, and with them the static CRT. Measured on 2027-01-02 against the same commit without the flags, release builds, 1920×1080. On platform C (x64, g4dn.xlarge), the steps alone (`rfb-measure bench`, three runs in turns, one thread): encoding changes by +0.4% over all lines; Tight of `text` takes 16.8 ms instead of 16.3 and Tight with JPEG of `video` 18.2 instead of 17.5, ZRLE of `video` 17.5 instead of 18.0, and the copies and conversions do not change. In the service, the thread that takes the frames and finds the moves (ADR-030) needs 6.8 to 7.0 ms a frame of `text` instead of 6.9 to 7.6, 8.5 to 8.7 instead of 9.2 to 9.8 for `full` and 9.4 to 10.1 instead of 10.4 to 10.9 for `video`; a client gets the same updates a second and the same time to the end of an update for `text`, `desktop`, `full` and `video` with Tight, Tight with JPEG and ZRLE, also with requests held back by 30 ms. For arm64 only the same features on Linux in the devcontainer were measured (five runs in turns): −0.1% over all lines, inside the spread of 4 to 13%; Linux chooses the LSE instructions when running already, so this says little about Windows, where it was not measured.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Leave it (SSE3) | Gives away instructions that every supported machine has |
| `x86-64-v3` (AVX2, FMA, BMI) | The service would not start on supported processors without AVX2, and not in guests whose hypervisor hides it (ADR-028) |
| Single features (`+sse4.2,+popcnt`) | The same instructions; the named level is shorter and is what GCC and Clang call it |
| arm64 left as it is (NEON) | Safe without the reports, but every supported processor has ARMv8.1, and the atomic operations stay loops of two instructions that can fail and repeat |
| DotProd, SVE for arm64 | Not part of ARMv8.1; the Snapdragon X Elite has no SVE |

---

## ADR-032: Release builds are optimised across the whole program

Status: Accepted (approved by the Owner on 2027-01-02, after the measurement below).

**Context.** The release profile was Cargo's default: each crate is compiled in up to 16 units at once, and only a thin optimisation across the units of one crate follows. A call from one crate into another (`utsushi-session` into `utsushi-fb`, `utsushi-rfb` into the zlib and JPEG crates) is put in line only where the function is generic or marked `#[inline]`. The work of the product is in loops over pixels that cross these borders.

**Decision.**

1. **`lto = "fat"`** in `[profile.release]` of the workspace (`Cargo.toml`): the code of all crates of a program is optimised as one module when it is linked.
2. **`codegen-units = 1`** in the same profile: each crate is compiled as one unit.
3. The debug profile stays as it is, and so do `cargo test` and `cargo clippy` without `--release`. The profile of benchmarks follows the release profile.

**Consequences.** Every release build has the settings: CI, `scripts/xbuild.sh`, the release artefacts and `rfb-measure`. The programs of the cross build get smaller: `utsushi.exe` from 5.03 to 4.71 MB on x64 and from 4.44 to 4.18 MB on arm64, `utsushi-helper.exe` from 2.18 to 0.66 MB and from 1.94 to 0.60 MB. A release build of the whole workspace for both targets took 2 min 20 s instead of 2 min 06 s in the devcontainer (8 cores), with less processor time (7 min 48 s instead of 10 min 03 s), because less runs at once; a change to one crate now optimises every program that contains it again. AWS-LC, in C and assembler, is not part of the optimisation. Numbers in the reports of P5 that were taken with a release build are from the profile before. Measured on 2027-01-02 against the same commit with the profile before, 1920×1080. On platform C (x64, g4dn.xlarge), the steps alone (`rfb-measure bench`, three runs in turns, one thread): −2.0% over all lines; Tight of `text` takes 15.6 ms instead of 16.3, of `full` 31.1 instead of 32.6, Tight with JPEG of `full` 35.6 instead of 36.9, ZRLE of `full` 33.6 instead of 34.7; the conversion to 16 bits is slower, 20.8 ms instead of 20.2. In the service, the thread that takes the frames and finds the moves (ADR-030) needs 6.6 ms a frame of `text` instead of 6.9 to 7.6, 8.5 instead of 9.2 to 9.8 for `full` and 8.5 to 8.7 instead of 10.4 to 10.9 for `video`; a client gets the same updates a second and the same time to the end of an update for `text`, `desktop`, `full` and `video` with Tight, Tight with JPEG and ZRLE, also with requests held back by 30 ms. With the flags of ADR-031 as well, the steps alone are as without both (−0.4%, the conversion to 16 bits 21.4 ms), and the thread that takes the frames needs the least: 6.3 to 6.5 ms for `text`, 8.1 to 8.3 for `full`, 8.3 to 9.2 for `video`. On arm64, Linux in the devcontainer (five runs in turns): −1.0% over all lines, inside the spread of 4 to 13%. `"thin"` was not measured.

**Alternatives.**

| Alternative | Why not |
|---|---|
| Leave it (thin optimisation within a crate, 16 units) | Calls between crates stay calls where nothing is marked `#[inline]` |
| `lto = "thin"` | Builds faster and usually comes close; to be taken in place of `"fat"` if the measurement shows no difference between the two |
| `codegen-units = 1` alone | Helps within a crate only; the loops over pixels cross crates |
| `#[inline]` on the functions that matter | By hand, and for the crates of others not possible |
| `panic = "abort"`, `opt-level`, optimisation guided by a profile | Not asked for here; each is a decision of its own |
