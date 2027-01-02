# utsushi: design

A Windows VNC server in Rust. *utsushi* (映し / 写し): a reflection, a copy.

Status: Draft 0.6 (2027-01-01), revised after the P4 review ([docs/p4/stage-7-report.md](p4/stage-7-report.md)): §7.1, §10, §11, §12.3, §14, §15, §16, §17; Draft 0.5 (2026-12-28), revised after the P3 review ([docs/p3/stage-8-report.md](p3/stage-8-report.md)): §5, §6.1, §9, §11, §12, §16, §17, with §4.1, §6, §9, §12 and §17 amended on 2026-12-29 with P4 stage 1 ([docs/p4/specifications.md](p4/specifications.md)); Draft 0.4 (2026-12-25), revised after the P2 review ([docs/p2/stage-6-report.md](p2/stage-6-report.md)): §2, §4.1, §5, §7.1, §12.2, §14, §16, §17; Draft 0.3 (2026-12-21), revised after the P1 review ([docs/p1/stage-7-report.md](p1/stage-7-report.md)), with §5, §8, §9 and §13 amended on 2026-12-24 after the IPC review in the same report; Draft 0.2 (2026-12-10) after the P0 review ([docs/p0/stage-6-report.md](p0/stage-6-report.md))
Binaries: `utsushi` (the service) and `utsushi-helper` (the per-session helper).
Decision records: see [decisions.md](decisions.md). Section headings below cite the relevant ADR numbers.

---

## 1. Purpose

A VNC (RFB) server for Windows that runs as a Windows service and can show and control

- the console session, captured with DXGI Desktop Duplication, and
- Remote Desktop (RDP) sessions,

and that keeps client connections alive across desktop switches (UAC prompt, lock screen, logon screen), logoff/logon, and session changes.

It also serves reduced-size, rate-limited views of the same sessions for overview screens, replacing a separate downscaling proxy.

## 2. Goals and non-goals

### Goals

- One service per machine; no kernel driver.
- No lasting black screen on secure-desktop transitions. (Windows itself presents a black picture for a moment after a lock; §7.1 says how that is kept from the clients.)
- Listener-level configuration of *which session* is shown and *how* (scale, update rate, view-only).
- Several clients on one session, with well-defined input behaviour.
- Works with Guacamole (libvncclient), noVNC and TigerVNC viewers.
- Native x64 and arm64 builds.
- The security-relevant core (network parser, authentication, shared-memory reader) is formally verified or model-checked.
- Licence: MIT OR Apache-2.0.

### Non-goals

- Encryption with Guacamole and noVNC. They support no security type with TLS that utsushi offers (ADR-022); VNC Authentication is for them.
- File transfer, audio, printing.
- Keeping a disconnected RDP session visible (ADR-005).
- RemoteApp sessions.
- Virtual display drivers, GPU-only instances without an output.
- Changing the session's resolution on client request.
- Operating systems in extended support only.

## 3. Supported platforms (ADR-002)

| Item | Decision |
|---|---|
| OS | Windows versions in mainstream support: Windows 11 (24H2 Enterprise/Education/LTSC 2024, 25H2, 26H2, 26H1) and Windows Server 2025 |
| Minimum build | 26100 |
| Architectures | `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`, each installed natively |
| Processor | x64: SSE4.2 and POPCNT (x86-64-v2), which these Windows versions need themselves; arm64: NEON, LSE and RDM (ARMv8.1), which every processor on the Windows 11 list has (ADR-031) |
| Cloud | AWS EC2 with Windows Server 2025 is the reference cloud target |

Notes:

- Windows 11 26H1 ships only on new Arm devices and is built on a different Windows core than 24H2/25H2/26H2. It is in scope; it is tested when hardware is available.
- arm64 integration tests run on a local Windows on Arm machine and on GitHub's `windows-11-arm` runner. AWS has no arm64 Windows.

## 4. Architecture overview (ADR-001)

```
 VNC clients (Guacamole / noVNC / TigerVNC)
        │ RFB over TCP
┌───────▼─────────────────────────────────────────────┐  Session 0, LocalSystem
│ utsushi (Windows service)                            │
│                                                      │
│  Listener ─ Binder ─┐                                │
│  Listener ─ Binder ─┤   SessionRegistry ◀ WTS events │
│                     ▼                                │
│   FrameSource (one per session)                      │
│     ├─ View (1/1, on_change)  ─▶ Connection A, B     │
│     └─ View (1/3, interval)   ─▶ Connection C, D     │
│   InputArbiter (one per session)                     │
│   HelperSupervisor                                   │
└───┬─────────────────────────┬───────────────────────┘
    │ shared memory (frames)  │ pipe (control, input)
┌───▼──────────────┐      ┌───▼──────────────┐         one per interactive session,
│ utsushi-helper   │      │ utsushi-helper   │         runs as LocalSystem inside
│ console session  │      │ RDP session N    │         that session
│ capture + input  │      │ capture + input  │
└──────────────────┘      └──────────────────┘
```

Why two processes: a service lives in Session 0 and cannot capture or inject input into an interactive session. Helpers are disposable; they are restarted on logoff, session change and fatal capture errors. The network side stays in the service, so RFB connections survive helper restarts.

### 4.1 Crates

| Crate | Content | Platform | Verification |
|---|---|---|---|
| `utsushi-rfb` | RFB message parsing/serialising, handshake and authentication state machine, the layout-independent part of the key mapping | any | Verus (auth, bounded parsing), Kani, fuzzing |
| `utsushi-fb` | Rectangle algebra, damage tracking, scaling, pixel-format conversion, tile splitting, encoders | any | Kani, property tests |
| `utsushi-ipc` | Shared-memory layout and reader, control-message codec | any | Verus, Kani (layout), fuzzing |
| `utsushi-os` | Decisions about Windows calls, over a trusted interface (ADR-019) | any | Verus |
| `utsushi-session` | Session registry model, binding evaluation | any | Verus, property tests |
| `utsushi-simd` | Optional AVX2/NEON versions of hot loops in `utsushi-fb` | x64/arm64 | Differential tests against scalar code |
| `utsushi` | Service, tokio networking, wiring. The networking part (listeners, connections, frame source and input sink traits) has no Windows code and is tested on Linux with synthetic frames. | Windows (networking: any) | Integration tests |
| `utsushi-helper` | Capture (DXGI, GDI), input injection, clipboard | Windows | Integration tests, hardware tests |

Core crates have no I/O and no `cfg(target_os)` / `cfg(target_arch)`. They build and are verified on Linux.

## 5. Sessions and helpers (ADR-001, ADR-006)

- `utsushi` accepts `SERVICE_CONTROL_SESSIONCHANGE` and keeps a `SessionRegistry` of interactive sessions: id, kind (console / RDP), connect state, user name, time of last connect.
- The registry is filled from a reading of the session list, made every second and after every notification. Notifications only make the reading earlier: on B they came up to 34 s late (P2).
- Session 0 and RDP listener pseudo-sessions are ignored.
- A helper is started in every interactive session as soon as the session exists, including a console session that shows only the logon screen (*always-on helpers*).
- Start-up: duplicate the service's own LocalSystem token, set `TokenSessionId`, the integrity level and `TokenUIAccess`, `CreateProcessAsUserW` on `winsta0\default`, with a descriptor that admits only SYSTEM. The shared-memory section, mutex and pipe handles are passed to the child by handle inheritance; no named objects are created.
- The helper runs as LocalSystem so that it can open the Winlogon desktop, but at the High integrity level with the UIAccess flag: at the System level Windows hides from it which texts on the clipboard are not to be monitored (ADR-021).
- Each helper has a job object of its own, with kill-on-close: a job takes processes of one session only (P2: one job for all helpers refused every start after a sign-out).
- One thread of the service, the supervisor, creates every process. So the handle list of one start never meets the inheritable handles of another.
- Each session has its own restart state (back-off, the mark of a sign-out), which ends with the session. A helper is not ended when its session leaves the console or is disconnected; it is ended when its session is no longer in the session list.
- The decisions about these Windows calls are verified code over a trusted interface (ADR-019).
- **Capture runs only while at least one View of that session has a client.** An idle helper holds no desktop duplication. (Windows limits the number of processes per session that may use desktop duplication at once.)
- Helper death is decided from the helper's process handle; pipe closure and an abandoned mutex are further signs. The supervisor restarts the helper with back-off. Connections stay open and receive a full update afterwards.
- A helper that is alive but stuck is found by a heartbeat (ADR-007, amended 2026-12-24).
  - The service sends `Ping` every second. `Pong` carries a counter that only the helper's capture thread advances, at least once a second in every state.
  - A watchdog thread of the service terminates a helper whose counter has not advanced over 5 pings. The watchdog never waits on the mutex, a queue or a pipe.
- A helper does not survive the sign-out of its session (P0: exit code `0x40010004` on A, B and C). An exit after a logoff notification for that session is expected: it does not count toward back-off, and the next helper is started for whatever session then exists. The exit usually comes before the notification (P2, B): [p2/specifications.md](p2/specifications.md) §6 says how both orders are handled.
- Sessions can be short-lived: an RDP reconnect creates a session that is joined to the existing one and ends within about a second (P0, C, with FreeRDP; not seen with the Microsoft client in P3). On Windows 11, while another user was at the console, it lived for 4.8 to 6.6 s (P3, B). A helper that fails to start, or exits, because its session has ended is not an error and does not count toward back-off.
- The session kind (console / RDP) is recorded while the session is connected. A disconnected session reports the console protocol type (P0, B); it matches no selector anyway (ADR-005).
- Whether a session is locked comes from the WTS lock and unlock notifications, never from the name of the input desktop: the console lock screen of Windows Server 2025 keeps `Default` as the input desktop (P0, C).

### 5.1 RDP on client vs server editions

- Server: an RDP logon creates a separate session; the console keeps its own session (normally the logon screen).
- Client editions: an RDP logon takes the user's session over to the remote connection; the console is attached to a different session showing the logon screen. After disconnect, `console` therefore shows the logon screen, not the user's desktop.
- Confirmed in P0 (B): an RDP logon of another user disconnects and locks the console user's session, the console shows a new session at the logon screen, and processes in the disconnected session keep running.
- On client editions the RDP session is drawn by the physical GPU: its output belongs to the GPU's adapter, not to the Basic Render Driver (P0, B).

## 6. Listeners and binding (ADR-004, ADR-005)

Each `[[listener]]` block is one TCP endpoint with one password and one presentation.

```toml
[[listener]]
name        = "operate"
bind        = "0.0.0.0:5900"
password    = "..."                    # replaced by an encrypted value on first load
select      = ["rdp:user=alice", "console"]
rebind      = "follow"                 # follow | on_connect
monitor     = "all"                    # all | primary | <index>
view_only   = false
input       = "shared"                 # shared | exclusive | first
shared_flag = "always_shared"          # always_shared | honor | refuse_exclusive
max_clients = 8
keyboard    = "auto"                   # the only value; see also keysym_overrides (§12.1)

[[listener]]
name        = "overview"
bind        = "0.0.0.0:5910"
password    = "..."
select      = ["rdp:user=alice", "console"]
scale       = 3                        # 1/3
update      = { mode = "interval", ms = 1000 }   # or { mode = "on_change" }
view_only   = true
```

### 6.1 `select`

An ordered list of selectors; the first one that matches a session wins.

| Selector | Matches |
|---|---|
| `console` | the session currently attached to the physical console |
| `rdp:active` | a connected RDP session with a user signed in; if several, the most recently connected |
| `rdp:signin` | an RDP session that has waited for a sign-in for 3 s; if several, the most recently connected |
| `rdp:user=<name>` | a connected RDP session of that user, signed in |
| `session=<id>` | that session id |

**`rdp:active` and `rdp:signin` follow whoever connects by RDP** (ADR-023): a user who signs in by RDP, or with `rdp:signin` anyone who reaches the RDP port, brings the clients of the listener to a session of their own. A listener with one of them starts only with `trust_all_rdp_users = true` or `trust_all_rdp_clients = true`, and then warns in the log; [the configuration](configuration.md#selectors-that-follow-whoever-connects) says when they are safe. `rdp:user=<name>` is the selector to prefer.

`["rdp:active", "rdp:signin", "console"]` also shows the sign-in screen of an RDP session, and does not leave a session in use for one that is only being signed in to. The 3 s keep out the session that a reconnect creates for about a second (§5).

**On client editions `rdp:signin` can match the session of a reconnect.** While another user was at the console, that session stayed without a user for longer than 3 s (P3, B); most likely it waits until the question at the console, whether to let the RDP user in, is answered. By this rule a `follow` listener with `rdp:signin` before `console` would then leave the console while the question is open there; this was not run. The selector is meant for servers.

A disconnected RDP session matches nothing (ADR-005). If no selector matches, clients keep their connection and see a placeholder frame.

### 6.2 Binding

- The binding is **per listener**, not per connection: all clients of a listener always see the same session.
- `rebind = "follow"` re-evaluates `select` on every session event and moves connected clients. On a move the server sends the new desktop size followed by a full update. A client that does not support the DesktopSize pseudo-encoding is disconnected when the size changes.
- `rebind = "on_connect"` evaluates when the first client of the listener connects and keeps that session until the last one leaves.

## 7. Capture (ADR-003)

The helper implements a `Capture` trait with two back ends.

### 7.1 DXGI Desktop Duplication (primary, console and RDP)

- Enumerate adapters and outputs; create the D3D11 device on the adapter that owns each output (never assume the default adapter).
- `IDXGIOutput5::DuplicateOutput1` with BGRA8; fall back to `IDXGIOutput1::DuplicateOutput`. The process is Per-Monitor-V2 DPI aware.
- One capture thread per output. Dirty rectangles and move rectangles are taken from the frame metadata; pointer shape and position from the pointer metadata.
- GPU-to-CPU readback uses a small ring of staging textures.
- Before every attempt to create a duplication, the capture thread attaches to the input desktop (`OpenInputDesktop` → `SetThreadDesktop`); otherwise a start on the lock or logon screen never succeeds (P0).
- **No picture without a present.** A frame whose `LastPresentTime` is 0 carries only pointer data; its image is black. The helper publishes a picture only from a frame with a non-zero `LastPresentTime`. After a recreation the last published picture stays in place until such a frame arrives (P0: the first frame of a new duplication, and the first one after a desktop switch, can be black).
- **A black first picture is held back.** Right after a lock, Windows presents a black picture on `Winlogon` before the lock screen follows (P2: B 3 of 3, for 0.13 to 0.17 s; A 2 of 2, for 0.41 to 0.45 s). The rule above does not remove it, because it has a present time. So if the first picture after a recreation of the duplication is black in every pixel, the helper does not publish it until the next picture arrives, or 1 s has passed; then it publishes whatever it has. A screen that is really black is shown 1 s late.
- Error policy (results in brackets are P0 observations):

| Result | Meaning | Action |
|---|---|---|
| `DXGI_ERROR_WAIT_TIMEOUT` | nothing changed | not an error |
| `DXGI_ERROR_ACCESS_LOST` | desktop switch, mode change, output change, session takeover | re-attach to the input desktop → re-enumerate outputs → recreate duplication → full damage. If it repeats before the first frame, wait 100 ms between attempts. [Recovery 27–360 ms on A, B, C.] |
| `DXGI_ERROR_NOT_FOUND` | the session has no output: an RDP session without a connected client | keep the last picture; retry enumeration every second and on every session-change notification for this session; no GDI. [B and C, for as long as the client was away.] |
| `E_ACCESSDENIED` | no access to the current desktop; also returned for the whole time a Microsoft RDP client is minimised | keep the last picture; re-attach to the input desktop and retry, 100 ms apart for the first second, then every second. Not a reason to restart the helper. [B, 28 s while minimised.] |
| `DXGI_ERROR_UNSUPPORTED` | not available in this mode | use GDI; retry at a desktop switch or mode change, and every 5 s [not seen in P0] |
| `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE` | too many duplication users in the session | use GDI, retry every 5 s. [A and B: a fifth duplicating process fails while four others run; one screen-sharing application is fine.] |

- Move rectangles were never reported, in P0 or P1, on any GPU tested (AMD, Intel, Adreno, Basic Display Adapter), also while windows were dragged and pages scrolled. The helper therefore reports each move's destination as a dirty rectangle and counts the moves in its log (ADR-007, amended 2026-12-21). No platform reported one in P3 or P4 either, so none is carried (P5 instruction §3); the count stays in the log. The moves that a scrolled page or a dragged window makes are found by the hub, which compares the frame with its copy (§11, ADR-030).

### 7.2 GDI (fallback)

`BitBlt` with `CAPTUREBLT` from the input desktop. No dirty information from the OS; damage is found by tile comparison against the previous frame.

### 7.3 Multi-monitor

The shared frame is the bounding box of all outputs in virtual-desktop coordinates. The service cuts out the part that a listener's `monitor` names (ADR-008), by the places of the outputs in the same generation of the section. Rotated outputs are un-rotated in the helper. Areas not covered by any output are black. One capture thread runs for each output. If the box does not fit in 16 384 × 16 384, or there are more than 16 outputs, only the primary one is shown. Numbers, a number without an output, and what is proved: [P3 specifications](p3/specifications.md) §9.

### 7.4 Limits that cannot be fixed on the server side

- A disconnected RDP session is not rendered; duplication reports `DXGI_ERROR_NOT_FOUND` until a client connects again (P0).
- A minimised Microsoft RDP client stops rendering of its session; duplication reports `E_ACCESSDENIED` until the window is restored (P0, B; the original assumption was time-outs without an error). Viewers see a frozen picture meanwhile. This can only be changed on the client (`RemoteDesktop_SuppressWhenMinimized`). GDI freezes too: it gets `E_ACCESSDENIED` for the same time (P0, A on the Pro PC).
- Protected content is blanked by the OS.

## 8. Frame transport: shared memory (ADR-007)

One unnamed section per helper, created by the service.

```
┌ Header   magic, layout version, generation, width, height, stride, format (BGRA32 only)
├ Damage   rectangles not yet collected by the service (max N) + "everything" flag
└ Pixels   one frame, the whole bound area
Lock: one Win32 mutex, handle inherited by the helper
```

- Helper: lock → copy changed rectangles into `Pixels` → append to `Damage` (overflow sets the "everything" flag) → unlock → signal an event.
- Service: lock → copy the rectangles listed in `Damage` into its private `FrameSource` → clear `Damage` → unlock.
- Moves are not transported: the helper adds each move's destination to `Damage` and copies its pixels like any other change (§7.1).
- Size change: the helper reports the new size over the pipe; the service creates a new section with a new generation and hands it over.
- The service waits for the mutex without a time-out. A helper that hangs while it holds the mutex is ended by the watchdog (§5); that abandons the mutex and wakes the waiter.
- The helper ends at once on a panic, so no thread can release the mutex by unwinding with the pixels half written.

### 8.1 Rules for the service-side reader

The helper is trusted code, but the reader must stay memory-safe if the helper is buggy.

1. Read the header **once** into local variables, validate, and use only the locals (no double fetch).
2. The section size is the value the service chose at creation; it is never read from the section.
3. Never form `&[u8]` / `&T` references into the section; use raw-pointer volatile reads and `copy_nonoverlapping` into private memory.
4. Every rectangle is clipped to the validated width/height before use.
5. `WAIT_ABANDONED` on the mutex means the helper died while writing: discard, mark full damage, terminate the helper if its process is still alive, start a new one.

Invariant: *private FrameSource ∪ uncollected damage = last frame written by the helper*.

## 9. Control channel (ADR-007)

Two anonymous pipes, one in each direction, handles inherited. Pipes from `CreatePipe` carry data one way only and do not support overlapped I/O, so each end reads and writes on threads of its own. Fixed binary framing defined in `utsushi-ipc`: `u16 type, u16 flags, u32 length, payload`, length bounded per type.

| Direction | Messages |
|---|---|
| helper → service | `Hello` (session id, back end), `Pong` (heartbeat counter), `Log`, `Arranged` (size of the frame, places of the outputs), `DesktopSwitched`, `BackendChanged`, `CursorShape`, `CursorPos`, `Clipboard`, `Error` |
| service → helper | `Section`, `Ping`, `StartCapture`, `StopCapture`, `RequestFull`, `Key` (a fixed key, or a character), `Pointer`, `ConnectionClosed`, `Clipboard` (in parts), `Shutdown` |

Rules for the threads at both ends (ADR-007, amended 2026-12-24; [docs/p1/ipc-model/](p1/ipc-model/README.md) shows the deadlock each one removes):

- A thread that reads a pipe waits for nothing else: it writes to no pipe and blocks on no queue. A full queue means the other side is flooding or stuck, and the helper is ended.
- Messages that the service's frame thread must send (`Section`) go into a slot that never blocks and that the writer thread drains first.
- The queue of input messages is bounded. When it is full, the service terminates the helper.
- When a helper has ended, the service cancels pending I/O on its pipe ends and joins the threads.

## 10. Views and scaling (ADR-008)

A View is identified by (session, monitor selection, scale, update mode, pointer drawn or not). Listeners with the same key share one View.

- **1/1, on_change:** uses the FrameSource directly. Move rectangles, if a later phase carries them (§7.1), and the moves that the hub finds (§11) become CopyRect candidates.
- **1/N:** box filter (mean of N×N source pixels). Damage is expanded outward to multiples of N, then divided. Move rectangles are treated as plain damage.
- **interval mode:** the View refreshes its frame at most every `ms`; damage accumulates in between.
- Scaling happens in the service, so each session is captured once regardless of the number of Views.
- **The pointer** is drawn into the picture for `view_only` listeners, and for clients that do not list Cursor. With Cursor, a client draws the shape where its own mouse is, which tells one that only watches nothing (ADR-008, amended 2027-01-01).
- No cache of encoded data across connections.

## 11. RFB protocol

Sources: RFC 6143 and the community-maintained RFB specification. No code is taken from GPL implementations (ADR-013).

- Protocol 3.8 (3.3/3.7 accepted for compatibility).
- Security types: VNC Authentication, or VeNCrypt 0.2 with the one subtype X509Plain (ADR-022). A listener offers exactly one of them. X509Plain needs protocol 3.7 or 3.8.
- Encodings, in order of implementation: Raw, CopyRect, ZRLE, Tight (with JPEG). Of ZRLE and Tight, the one that the client lists first is used (ADR-024). Pseudo-encodings: Cursor, DesktopSize / ExtendedDesktopSize (server-initiated only; client resize requests are refused), QEMU Extended Key Event, Extended Clipboard (ADR-020), LastRect for large updates with JPEG (ADR-029). The pseudo-encoding for the pointer position is left out: no description of it is known (P5 instruction §3).
- `SetPixelFormat`: true-colour 8/16/32 bpp, either byte order. Conversion from BGRA32 is in `utsushi-fb`. Colour-map formats are refused.
- Update model: pull. Each Connection keeps its own pending-damage region and encoder state (zlib streams). A `FramebufferUpdateRequest` is answered when there is damage. A slow client delays only itself. An update is encoded and sent rectangle by rectangle, and the client's messages are read meanwhile; a new format or list counts from the next update on (P5 specifications §4.1). The zlib streams live as long as the connection. Three rectangles of a connection may be encoded at once (ADR-025).
- **The hub of a session finds moves (ADR-030).** For a frame for which the source reports no move, and while somebody is registered, it compares the frame with its copy before the copy takes it. Places that their own content marks (four pixels in a row that are not of one colour, about one place in 64) vote for a distance, in both directions; a cell of 64×16 pixels under a dirty rectangle that does not equal the copy in place has changed, and the changed cells that equal the copy at the distance with the most votes have moved. One rectangle around them is the move. The damage is then every cell under it that does not equal the copy there, and the changed cells outside it. The move is used if at least four cells have moved and fewer cells are left as damage than have changed. Without a move the damage is the changed cells: what lies under a dirty rectangle and has not changed is not sent. The marks are kept row by row, and only the changed rows and columns are read again. After three frames in which at least half of the cells have changed and nothing has moved, the finder rests: it keeps no marks, gives the changed cells, and looks again at every eighth frame that is not small. It runs on the thread that takes the frame. What it gives is proved to describe the frame (F-10); the marks and the votes only propose it. The hub of a View finds none. The summary line counts the frames with a found move as `found_moves`; `move_rects` stays the count of what the source reports.
- **CopyRect is decided per connection:** a move is queued for a connection that lists CopyRect, whatever its pending damage; the damage inside the move's source is added again where the move takes it (F-3, ADR-030). At most 16 moves are queued; the destination of one beyond that becomes damage. A connection that shows one output sends as CopyRect the queued moves whose source and destination lie in that output, up to the first that does not; from that one on the destinations are sent as pixels, since a later move could copy what an earlier one should have brought.
- **Raw rectangles hold at most 2 MiB of pixels.** A larger one is sent as strips of its full width. RFC 6143 states no limit, but a client may read a whole rectangle into memory and refuse a large one: TigerVNC from 1.12 on takes at most 32 MiB, and one frame of a Full HD and a 4K monitor is 47 MiB. 2 MiB leaves room for clients whose limit is not known, and adds 12 bytes for each strip. Much smaller strips are slower to draw, and at 1 MiB the most damage a connection can hold in a frame of 16,384 × 16,384 would need more rectangles than the `u16` count allows. The limit does not hold for ZRLE and Tight, which need their own (P5).
- Limits enforced by the parser: number of encodings in `SetEncodings`, length of `ClientCutText`, total bytes buffered before authentication.

## 12. Input

### 12.1 Keyboard (ADR-009)

RFB sends keysyms, not physical keys. The service finds the key without a layout, in this order:

1. the listener's `keysym_overrides`;
2. the scan code of a client with the QEMU Extended Key Event, as received;
3. the named keys, which mean the same on every keyboard;
4. what is left is a character.

The helper injects a character

1. as Unicode (`KEYEVENTF_UNICODE`) on the `Winlogon` desktop, or if no layout can be read;
2. as the key of the layout, if that key types exactly this character now. The IME needs keys: characters sent as Unicode are not taken as romaji ([keyboard-tests.md](p4/keyboard-tests.md));
3. as a shortcut while Ctrl, Alt or Win is held;
4. else as Unicode. No modifier is ever pressed or released for a character.

- The helper asks Windows for the layout, for the state of the keyboard and for what the key types, each time. There are no tables of layouts.
- **Nothing for a language is built in.** Japanese keys work by the client's scan code or by an entry of `keysym_overrides`; the documentation has a sample. An entry with `repeat = false` is for a key that switches something: a press less than 50 ms after its last release is dropped.
- The first part is a pure function in `utsushi-rfb`, the second one in `utsushi-os` (P4 instruction §3.1 compares the places).
- Operating assumption: the IME of the server side is used. Text from an IME of the client arrives too, as characters without a key; the server's IME should be off then.

### 12.2 Input arbiter (ADR-010)

One per session.

- Counts, per key and per mouse button, which connections hold it down. A key is released in the OS when the last holder releases it or disconnects.
- Whether Ctrl and Alt are held for Ctrl+Alt+Del is asked of the **session**, not of the sending client. For all else Windows is asked (§12.1).
- A release that Windows refuses is tried again: before the next input, after a desktop switch, and every second while one is left. Refusals were seen at the moment a session leaves the console (P2, B), which is when a rebind releases.
- What utsushi holds is released on: last holder leaving, loss of the right to operate, rebind, helper restart. Not on a desktop switch: Windows lets go of held keys then, and a release by the client later is harmless (measured in P4 stage 1).
- The helper notes what it has down in memory that outlives it, before it presses. The next helper releases what is noted (P4 specifications §3). Only what utsushi pressed and has not released is released: a release with no press is still an input event, and the right button's opens a context menu (P2, [os-constraints.md](p2/os-constraints.md) F16).
- `input` policy per listener: `shared` (everyone), `exclusive` (the last active client holds control for a short time), `first` (first connected client only). `view_only` listeners drop all input in the service.

### 12.3 Pointer, SAS, clipboard

- Pointer: `SendInput` with absolute coordinates on the virtual desktop; if the user has swapped the buttons, the helper swaps them back, since `SendInput` swaps them; scaled listeners are view-only, so no inverse scaling is needed.
- Cursor: sent with the Cursor pseudo-encoding; clients that cannot follow remote pointer movement get the cursor drawn into the frame.
- Ctrl+Alt+Del (ADR-016). P0 showed that `SendSAS` from the service with an impersonated token does not reach an RDP session. Two paths:
  - **A user is signed in to the target session** (`WTSQueryUserToken` succeeds): the service starts a short-lived process `utsushi-helper sas` in that session with the user's token, after setting `TokenUIAccess` on it; the process calls `SendSAS(TRUE)` and exits. Works for the console (also when locked) and for RDP sessions (P0: A, B, C). The process is protected from other programs of the user by a descriptor that admits only SYSTEM, a raised integrity level, a start without a console, an error mode without error reporting, and a policy that lets only DLLs signed by Microsoft load (ADR-016, amended 2026-12-30).
  - **Nobody is signed in** (console logon screen): the service calls `SendSAS(FALSE)` itself, without impersonation. This reaches only the physical console, whatever session is meant (P0: B, C), so the service uses it only when the target is the session attached to the console.
  - An RDP session with nobody signed in (logon screen without NLA) cannot receive Ctrl+Alt+Del; the request is logged and dropped.
  - Requires `SoftwareSASGeneration` = 3 (services and applications). The service reads the value at start and logs a warning if it is not 3, or if User Account Control is off, since the first path is not expected to work then. `SendSAS` reports no error either way; the service logs whether a `DesktopSwitched` message follows within 2 s. At a screen that is on `Winlogon` already, such as the sign-in screen, none follows although it worked (P4 stage 6); the log is to say so (P5).
- Clipboard: text only (`ServerCutText` / `ClientCutText`), in Unicode with clients that have the Extended Clipboard pseudo-encoding, else in Latin-1 (ADR-020). Server clipboard is never sent to `view_only` listeners. Client clipboard is accepted only from a connection that currently has input rights.

## 13. Security (ADR-012, ADR-022, ADR-023)

- VNC authentication is weak: 8 significant password characters, DES challenge-response, no encryption of the session (keystrokes travel in clear text). A listener with it is meant for trusted networks, an IPsec tunnel, or loopback behind a gateway.
- X509Plain: TLS 1.2 or 1.3 with the certificate of the listener, and in it one user name and password for each listener, of which every byte counts. What the client sends before TLS starts is never used after it.
- Failed authentication: per-source increasing delay, not hard lock-out (a gateway such as guacd concentrates many users behind one address). Addresses listed in `trusted_sources` are exempt. A source is what one machine has without asking anybody: one IPv4 address, all of `127.0.0.0/8`, or an IPv6 `/64` (security review 2027-01-01: 200 addresses of `127.0.0.0/8` made 200 guesses without a delay). Many machines could still guess without a delay, one guess each. So the sources that have never logged in are limited together (D-5, proved): once 11 failures of such sources lie within 10 minutes, one of them is admitted for each 30 s; a source that has logged in before is never kept waiting by the others. A VNC password counts 8 bytes at most, so it must still be long and random, and the service warns of one under 8 bytes.
- No screen data, input or clipboard before authentication succeeds (proved).
- Connections that have not authenticated cannot keep clients out (`utsushi-rfb/src/places.rs`, Q-1 to Q-4; security review 2027-01-01, where 8 idle connections held every place of a listener). They have 64 places of their own for each listener, never one of `max_clients`; a source that is not trusted has 8 of them, and a new connection closes the oldest of its source, or of all if the 64 are taken. So a handshake is closed for another one only after 64 newer connections from at least 8 sources, or 8 newer ones of its own source. The handshake has a time limit in all, not for each read: 30 s until the client may guess, 2 minutes from then. With X509Plain a source starts at most 30 connections in 10 s, since TLS costs the server more than the client. The decision is a module without I/O and is proved (Q-1 to Q-4); that the server closes whom it names, and the times, are not.
- Passwords in the configuration file are replaced on first load by a value encrypted with DPAPI **in the LocalSystem user scope** (not machine scope). The file is writable by Administrators and SYSTEM only.
- The service checks that when it starts, and does not start otherwise: the owner and the access list of the configuration file, of each password file and private key, and of the folder of each ([configuration.md](configuration.md), ADR-022). Nobody else may read a password file or a private key.
- No named kernel objects between service and helper. Every process the service starts gets an explicit list of the handles it inherits, or none; that includes the Ctrl+Alt+Del process of §12.3, which runs with the user's token.
- The installer adds firewall rules for the Domain and Private profiles only.
- Disconnecting the last client does not lock the workstation.
- The log is bounded (`log.rs`; security review 2027-01-01: 2000 connections in 2.3 s wrote 343 bytes each, to a file that only grew). Each file is replaced at its limit and keeps one older file. A connection that does not log in is logged only at the `debug` level, and counted in one line for each listener every 10 s. Logins and failed logins go to a second file as well.
- A listener follows only sessions that its administrator named or declared trust in: `rdp:active` and `rdp:signin` need a declaration (§6.1, ADR-023).

## 14. Verification strategy (ADR-011)

Purpose: product quality, not a verification showcase. Effort goes where a defect is a security problem or is hard to reproduce.

| Target | Tool | Property |
|---|---|---|
| Authentication / handshake state machine | Verus | nothing but handshake messages is processed or emitted before success; X509Plain: nothing but the choice of it before TLS, and no answer without a turn (V-1 to V-4); delay bookkeeping is monotone |
| RFB client-message parser | Verus (bounds), fuzzing | no panic, no overflow, bounded allocation for any input |
| Message round trip | Kani, property tests | `parse(serialize(m)) == m` |
| Shared-memory reader | Verus (layout: Kani) | no out-of-bounds access for any header and damage content; single-fetch discipline; the private frame reproduces the section |
| Control-message codec | Verus, fuzzing | no panic, bounded length, round trip |
| Decisions about Windows calls (ADR-019) | Verus | every call meets the documented rules of its API; helpers, jobs and handles (L-1 to L-10); injected input, duplication, desktops (H-1 to H-3) |
| Rectangle algebra, damage scaling | Kani, property tests | scaled damage covers every changed pixel; results stay inside the frame |
| Per-connection CopyRect decision | Verus | a client that applies the queued moves and then the damage shows the server's frame (F-3, F-4); the damage in a move's source is also damage where the move takes it |
| Moves found by comparing frames | Verus | outside the damage left, a pixel under the move equals the frame before at its source, and no other pixel has changed (F-10) |
| Pixel-format conversion, tile splitting | Kani, property tests | no out-of-bounds; tiles partition the rectangle |
| Encoders (ZRLE, Tight) | Kani (small sizes), property tests | round trip through a reference decoder |
| Input arbiter | Verus | OS key set = union of per-connection sets; empty after all connections leave; over the sequence of injections, every release is of a key or button that utsushi pressed and has not released |
| Places of a listener, delays after failed logins | Verus | connections that have not authenticated never take the place of a client, and their number is bounded, for each source too (Q-1 to Q-4 of `places.rs`); guesses are delayed for each source (D-4) and for all new ones together (D-5) |
| Ctrl+Alt+Del process, clipboard | Verus, fuzzing | the process runs only where it may and only after its protections were read back (T-1, T-3); a text goes only to who may have it (T-2), and unpacking is bounded (X-1) |
| Binding evaluation | Verus, property tests | one binding per listener; no binding to a dead session |

Not verified (trusted): Windows and DXGI behaviour, third-party crates, the verification tools. These are covered by integration and hardware tests. A full proof that the update stream reproduces the frame is out of scope.

### 14.1 Rules for implementers (human or AI)

- Specifications (`requires`, `ensures`, `spec fn`, Kani harness bounds) are fixed by the implementation instruction. The instruction states each property in words; the first stage of the phase writes them as formal text, and the Owner approves that text before any proof work starts (ADR-015). After approval, changing one requires approval; proofs and lemmas are free.
- What a property claims is fixed; the tool and the formal text may change, never to a weaker claim, through a pull request with evidence and a strength comparison that the Owner approves before the implementation is rewritten (ADR-015, second amendment). The tools in the table above are starting points; §14.3 decides (ADR-011).
- `assume`, `admit`, `#[verifier::external_body]`, `#[verifier::external]` and similar escapes are allowed only in listed modules; CI fails otherwise.
- Verified crates follow a restricted style that Verus supports (documented per phase).

### 14.2 Toolchains

- Product build: stable Rust.
- Verus and Kani: versions pinned in the devcontainer definition and in CI.
- Verification runs in the arm64 Linux devcontainer and on x86_64 Linux in CI.
- Limits: `scripts/verify.sh` caps each process at 8 GB of virtual memory (`VERIFY_MEMORY_LIMIT_GB`), because an unbounded CBMC run can take down the whole devcontainer VM. A Kani harness, or the Verus run of one crate, that needs more, or more than 30 minutes, does not fit its tool (ADR-015, second amendment).

### 14.3 Choosing the tool for a property

The tool is chosen per property, not per area (ADR-011, second amendment). The table at the top of §14 is a starting point; the criteria below decide.

**Gates.** A tool and its formal text may be the evidence for a claim only if all three hold:

| Gate | Condition | How it is shown |
|---|---|---|
| G1 Claim | The formal text is at least as strong as the claim (the words and the coverage they name), assertion by assertion. | The approved formal text, or a strength comparison table (ADR-015, second amendment). |
| G2 Limits | It runs within the limits of §14.2 in the devcontainer and in CI. | Measured peak memory and time, recorded in the stage report. |
| G3 Trust | Nothing is assumed beyond the claim's premises. | `scripts/check-proof-escapes.sh` passes (escapes only in listed files, each with a reason). In review: every `kani::assume` and every `requires` of a top-level Verus function restates a premise in the words; every `closed` or `uninterp spec fn` in an `ensures` gets its meaning from other `ensures`. |

**Which tool first.** For a new property the instruction recommends:

- **Kani** when the property is mainly bit-level or non-linear arithmetic (overflow, shifts, `u32`/`u64` boundaries, `(v * max + 127) / 255`) with few loops; when its inputs are small enough that the bound covers them all; or when the code relies on standard-library functions that `vstd` does not specify (iterator chains, slice methods).
- **Verus** when the property is about loops or sequences of operations on state (regions, queues, frames updated over time), and in general whenever an unbounded proof is in reach. An unbounded proof covers every bound and so keeps any bounded claim.
- **Both**, when a property has parts of both kinds. Each part is proved with its tool; the strength comparison shows that the parts together give the claim.

When Verus proves a property, a Kani harness for it may stay as a smaller cross-check, marked as not being the evidence.

**Not criteria.** The effort of writing proofs (invariants, lemmas, `decreases`): the tools check them, so a wrong proof fails instead of passing, and an AI implementer writes them. What remains for a human to read is the specification and the escapes (G1, G3).

**Stability.** SMT proofs can stop passing after unrelated changes or a Verus update. A raised `rlimit` is listed in the stage report with the reason.

**Early estimate.** The stage that writes formal text runs each Kani harness at a reduced size (for example one operation, small loop bounds) and records memory and time. If growth to the stated bound would leave the limits of §14.2, it writes that property for Verus instead.

## 15. Build, CI, distribution

- Development in a Linux devcontainer (arm64 host). `cargo-xwin` cross-compiles both Windows targets for compile checks.
- zlib and JPEG are pure Rust. The one exception to Rust is AWS-LC, for TLS, in C and assembler (ADR-022).
- The C runtime is linked statically (`.cargo/config.toml`, ADR-017); no Visual C++ redistributable is installed.
- x64 is built for x86-64-v2 and arm64 for ARMv8.1 (`.cargo/config.toml`, ADR-031). An environment variable `RUSTFLAGS` would replace the flags of that file, so none is set in CI or in the scripts.
- Release builds are optimised across the whole program: `lto = "fat"` and `codegen-units = 1` in the release profile of the workspace (`Cargo.toml`, ADR-032). Debug builds and `cargo test` without `--release` are as before.
- CI (GitHub Actions, public repository):
  - Linux: Verus, Kani, unit/property tests, fuzz smoke run, `cargo-deny` (licence allow-list, no GPL).
  - `windows-latest` (x64) and `windows-11-arm`: build, integration tests, release artefacts.
- Packaging: one MSI per architecture; the installer refuses the non-native architecture.
- No code-signing certificate at the start. Consequences are documented for users (Smart App Control, SmartScreen on downloaded files, possible remote-access-tool detections). SignPath Foundation is the planned route once releases exist.
- Configuration is read at service start. Logs go to files that are bounded by size (§13), and from P6 on to the Windows event log.

## 16. Phases

| Phase | Content | Exit criterion |
|---|---|---|
| P0 | Tooling proof (Kani and Verus in the devcontainer, Kani on `verus!` code); capture proof-of-concept as LocalSystem; hardware/OS behaviour matrix | Matrix filled; go/no-go on assumptions in §17 |
| P1 | `utsushi-rfb`, `utsushi-fb` basics; single-process server with Raw + CopyRect; keysym logging | Guacamole, noVNC and TigerVNC can view and operate |
| P2 | Service/helper split, shared memory, control pipe | Connection survives logoff/logon and UAC |
| P3 | Session registry, listeners, binding, several sessions | Console and RDP sessions served at once; `follow` works |
| P4 | Keyboard mapping, input arbiter, SAS, clipboard, multi-client rules | Unlock and Japanese text entry work remotely |
| P5 | Views and scaling, ZRLE, Tight, performance | Provisional targets: 1080p at about 30 fps for operation, with screen content (video is measured, without a target); 1/3 scale at 1 s interval for overview |
| P6 | Installer, configuration handling, logs, release pipeline | Installable release for both architectures |

Each phase ends with the listed verification targets passing for the crates it touches.

P0 ended on 2026-12-10 with "go" ([stage 6 report](p0/stage-6-report.md)). Entry condition for P3: the RDP part of the P0 procedure (sections 4 and 5) has been run on a Windows 11 Pro x64 machine (platform A) and duplication or GDI gives correct pictures there. **Met on 2026-12-21:** both methods gave correct pictures ([A-pro matrix](p0/results/A-pro/matrix.md)).

P1 ended on 2026-12-21 with "go" ([stage 7 report](p1/stage-7-report.md)).

P2 ended on 2026-12-25 with "go" ([stage 6 report](p2/stage-6-report.md)).

P3 ended on 2026-12-28 with "go" ([stage 8 report](p3/stage-8-report.md)).

P4 ended on 2027-01-01 with "go" ([stage 7 report](p4/stage-7-report.md)).

## 17. Assumptions to confirm in P0

Status after the P4 review (2027-01-01). Evidence: [docs/p4/results/](p4/results/) and the P4 [stage 7 report](p4/stage-7-report.md); before that, [docs/p3/results/](p3/results/) and the P3 [stage 8 report](p3/stage-8-report.md); before that, [docs/p2/results/](p2/results/), [docs/p2/os-constraints.md](p2/os-constraints.md) and the P2 [stage 6 report](p2/stage-6-report.md); before that, [docs/p0/tooling.md](p0/tooling.md), [docs/p0/results/](p0/results/), the P0 [stage 6 report](p0/stage-6-report.md), [docs/p1/results/](p1/results/), [docs/p1/keysyms.md](p1/keysyms.md) and the P1 [stage 7 report](p1/stage-7-report.md). Platforms: A = Windows 11 x64: in P0's console part a Home PC with an AMD Radeon 610M, from P0's RDP part and P1 on a Pro PC with an Intel Iris Xe; B = Windows 11 Pro arm64, Adreno X1-85; C = Windows Server 2025 on EC2, no GPU.

| # | Assumption | Status | Result |
|---|---|---|---|
| 1 | Kani and Verus install and run in the arm64 Linux devcontainer (official artefacts, else build from source, else emulated x86_64 container). | **Confirmed** | Official arm64 releases of both, after moving the devcontainer to Debian 13 (glibc 2.39 needed). Clean run: Verus 58 s (almost all of it checking `vstd`), Kani 13 s. |
| 2 | Kani can analyse crates that contain `verus!` code, or harnesses must live in separate crates. | **Confirmed** | Works in the same crate, without a workaround. |
| 3 | Desktop duplication works as LocalSystem on: EC2 Server 2025 console (Basic Display Adapter), RDP sessions on Server 2025 and Windows 11, x64 (Intel/AMD/NVIDIA) and arm64 (Adreno). | **Confirmed in part; rest open** | Works on the C console and C RDP, the A console (AMD; Intel in P1), A RDP (Intel, 2026-12-21), the B console and B RDP (Adreno). Always `DuplicateOutput1`. Since P4 also on an NVIDIA Tesla T4 (C, console). **Open:** Windows 11 26H1 (no machine). |
| 4 | Behaviour on lock, UAC, logon screen, RDP connect/disconnect/minimise, resolution change — recorded per platform. | **Recorded; design changed** | Recovery from lock, UAC, logon screen and resolution change within 360 ms on A, B, C. Changes: §7.1 (`NOT_FOUND` without an RDP client, `E_ACCESSDENIED` while minimised, no picture without a present, duplication limit), §7.4, §5 (sign-out, short-lived sessions, lock state). Gaps listed in each platform's `matrix.md`. |
| 5 | `SendSAS` with an impersonated session token reaches an RDP session. | **Changed** | No impersonated token reaches an RDP session. A process in the session with the user's token and the UIAccess flag, calling `SendSAS(TRUE)`, does; a call without impersonation reaches only the console. See §12.3 and ADR-016. |
| 6 | Keysyms actually sent by Guacamole for Japanese keys and shifted symbols (measured in P1, which has the first RFB endpoint). | **Answered; design changed** | Guacamole sends keysyms only, although guacd lists the Extended Key Event. Printable characters arrive as the character's keysym, with Shift around them as pressed, from a JIS and from a US layout. The five Japanese function keys all arrive as `Hiragana` 0xff25, repeated every 50 ms while the browser delivers no key-up; the Windows key arrives as `Meta_L`; Yen and Ro are both 0x5c. TigerVNC and noVNC send Extended Key Events with the physical scancode. See [keysyms.md](p1/keysyms.md) and ADR-009, amended 2026-12-21. |

New open items from P0:

7. Move rectangles: none were reported in any P0 run. P1 measures them during window dragging and scrolling (§7.1). **Answered (P1):** none in P1 either, on A (Intel) and B (Adreno). Moves become damage in the helper (ADR-007, amended 2026-12-21).
8. A black picture appears for a moment on secure-desktop transitions in duplication snapshots (2 of 14 on A and B, lock). Whether the "no picture without a present" rule (§7.1) removes it is checked in P2, whose exit criterion covers UAC. **Answered (P2); design changed:** the rule does not remove it. The first picture on `Winlogon` right after a lock is black with a present time: B 3 of 3, A 2 of 2, for 0.13 to 0.45 s; at a UAC prompt it is not. §7.1 now holds a black first picture back for at most 1 s. P3 measures the result on A and B.
9. `SendSAS` path for signed-in sessions gives a user-owned process the UIAccess flag for a moment. Its security implications are reviewed before P4 implements it (ADR-016). **Answered (P4 stage 1); design changed:** without protection a program of the same user can reach the process and its token. With four protections every open that was tried is refused, and the call still works (§12.3). A later test led to a fifth one, for DLLs (ADR-016, amended 2026-12-30). Whether it arrives in a locked RDP session cannot be seen: Windows Server 2025 shows the password field there without asking for it, with FreeRDP and with the Microsoft client (P4 stage 6), so it is not needed. See the [report](p4/stage-1-report.md). **Closed (P4).**
10. GDI while a Microsoft RDP client is minimised, and the Microsoft client against Server 2025: not tested. **Half answered (2026-12-21):** GDI freezes too (A). **Answered (P3):** with the Microsoft client against Server 2025, duplication gives `E_ACCESSDENIED` while the client is minimised (38 s) and then recovers, as on Windows 11. GDI was not tried there; §7.1 does not use it in this case.
11. Handle inheritance into another session through an explicit handle list (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST` with `CreateProcessAsUserW`) has not been run in this project; the P0 probe inherited nothing. First run: the CI jobs of P2 stage 4. **Confirmed (P2):** on both CI runners, and on B in sessions 1 to 5, also after sign-outs. The documentation of `CreateProcessAsUserW` says the opposite, so it stays a trusted assumption with a test (os-constraints A1).
12. Whether cancelling releases another thread's synchronous pipe read or write (`CancelIoEx`) is documented but not measured here. The CI jobs of P2 stage 4 check it; if it does not hold, the pipe kind is reopened (ADR-007). **Confirmed (P2):** two tests in `os/link.rs` block a read and a 16 MiB write on a pipe whose other end stays open; `CancelIoEx` released both on both runners. The pipe kind stays.

New open items from P2:

13. On B the service process is in a job (in CI it is not), and every new helper is in some job before the service assigns it to its own. Which job is not known. Every start and assignment worked, in five sessions, one helper at a time. P3 shows whether two helpers in two sessions can be in their jobs at once (os-constraints A2). **Confirmed (P3):** two on A and B, three on C. Which job it is stays unknown.
14. Several monitors with different scaling: `GetSystemMetrics` in a per-monitor-aware thread is not documented to give physical pixels (os-constraints A5). Checked in P3's multi-monitor test (check 9); the helper logs a warning with both values if they are not those of DXGI. **Confirmed (P3)** for 100 % beside 150 % (A), with the second monitor on the right and on the left. Not seen: an output with a `top` other than 0.
15. Whether `SendInput` swaps the buttons when the user has swapped them in Windows (os-constraints §3.6). Checked in P4, with the input arbiter. **Answered (P4 stage 1):** it does, both ways (C). The helper swaps them back (§12.3). **Confirmed** with the product (P4 stage 6, check 7).
16. A helper that hangs can leave a key down, or have one released that was never pressed: the service records what it sent, not what was injected (os-constraints §2.5, §2.6, way F). No helper has hung on hardware. P4 compares way F with the others when it rewrites this record for the input arbiter. **Answered (P4 stage 1); design changed:** the helper notes what it has down in memory that outlives it, and the next helper releases exactly that (§12.2, way G of the [P4 specifications](p4/specifications.md) §3).

New open items from P3:

17. One helper of 17 on B logged that it was not per-monitor DPI aware, although the manifest says so; `DuplicateOutput1` worked in it all the same (os-constraints A9). The cause is not known. P4 sets the awareness for each thread and logs it before and after. **Closed (P4), the cause unknown:** right in all 23 helpers and 72 threads of stage 6 (C), before the call too. The call and the log lines stay.
18. A Windows call can hold up the supervisor thread, and with it every session: 3.5 s at one start (A), 0.75 s at one reading of the session list (C). The proofs do not bound the time of a call (ADR-019). P4 logs the time of each step of a start. **Answered (P4):** the long step is `CreateProcessAsUserW`: median 9 ms, and 142 to 410 ms at 4 of 23 starts, each the first after a start of the service (C). The longest reading of the session list took 262 ms. The 3.5 s were not seen again. The structure stays.
19. For P5, before the other encodings are added:
    - To prove, for `Connection::update` and `utsushi-rfb/src/server.rs`: the number of rectangles announced is the number written, each with the length its encoding asks for. **Done (P5 stage 2):** U-1 and U-2 of the [P5 specifications](p5/specifications.md).
    - An update is built in memory as a whole before it is sent: about 50 MB for each client at 5760×2160. **Done (P5 stage 2):** at most six rectangles are held (U-3; three until the end of stage 5).
    - ZRLE and Tight need their own limits for a rectangle (§11). A Tight rectangle is at most 2048 pixels wide by its specification.

New open items from P4:

20. The helper runs at the High integrity level with the UIAccess flag (ADR-021). **Confirmed on C (P4 stage 6):** the UAC prompt, the sign-in and the lock screen, without and with a graphics card, and an RDP session of the Microsoft client. **Open:** Windows 11 on a real machine (P5 stage 7), and User Account Control turned off (no check planned). If one fails, the clipboard goes to a process of its own.

New open items from the P4 review:

21. Of the real clients, only Guacamole has connected to the code of pull requests #88 to #95, which decides who gets a place on a listener and how long a login waits, and with one connection ([results](p4/results/C/results.md), note 4). The [security test](p4/security-test.md) used a script. TigerVNC, noVNC and several connections from one gateway: P5 stage 7, check 1.
22. Guacamole listed ZRLE and not Tight in P1, before the commits of ADR-020. If that still holds, it gets no JPEG, and video stays slow through it. P5 stage 1 records the lists of all clients again.
