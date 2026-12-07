# utsushi: architecture decision records

Status of all records: Accepted (2026-12-06) unless noted.
Each record can be split into its own file under `docs/adr/` later.

---

## ADR-001: Service in Session 0 plus one helper per interactive session

**Context.** A Windows service cannot capture or inject input into interactive sessions. Helpers must be recreated on logoff, session changes and capture failures.

**Decision.** `utsushi` (LocalSystem, Session 0) owns networking, authentication, encoding and all state. `utsushi-helper` runs as LocalSystem inside each interactive session and only captures and injects. Helpers are started with a duplicated service token whose session id is changed.

**Consequences.** RFB connections survive helper restarts. Two binaries and an IPC boundary. The helper must run as LocalSystem to reach the secure desktop.

**Rejected.** A single process per session that also listens on the network (connections drop on every restart). A kernel or indirect display driver (signing, scope).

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

**Rejected.** Windows.Graphics.Capture (no secure desktop; unnecessary on the supported builds).

---

## ADR-004: Listener-centred configuration with ordered session selectors

**Context.** The owner wants to configure which session a port shows, including "RDP session if there is one, otherwise console", and to fold the downscaling proxy into the server.

**Decision.** Each `[[listener]]` has `select` (ordered selectors), `rebind`, `scale`, `update`, `view_only`, `input`, `shared_flag`, `max_clients`, `monitor`, `keyboard`. Default `rebind = "follow"`. The binding is per listener.

**Consequences.** Clients may be moved between sessions while connected; clients must support DesktopSize or are disconnected on a size change.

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

---

## ADR-007: Single shared frame with a mutex and in-section damage list; inherited handles

**Context.** Frames must cross a process boundary cheaply, without losing changes when the reader is late, and without trusting the writer for memory safety.

**Decision.** One unnamed section holding header, pending-damage list and one frame, guarded by a Win32 mutex. The service copies damaged areas into private memory. Control and input use an anonymous pipe. All handles are inherited; nothing is named. The reader follows the single-fetch, no-reference rules in the design.

**Consequences.** Two partial copies per frame (helper into section, service out of it). Lock held only for memory copies. `WAIT_ABANDONED` detects a helper that died mid-write.

**Rejected.** Lock-free triple buffering (damage merging across skipped frames is complex). Named pipes and named sections (squatting, ACL design).

---

## ADR-008: Scaling in the service as shared Views

**Context.** Overview screens need 1/N frames at a low rate; the same session may also be operated at full size.

**Decision.** Capture once per session. The service derives Views keyed by (session, monitor, scale, update mode); listeners with equal keys share a View. Box filter; damage expanded to multiples of N. Scaled listeners are view-only.

**Consequences.** The separate Go downscaling proxy can be retired once this server replaces the existing VNC servers.

---

## ADR-009: Keyboard: scancodes when the client sends them, otherwise a table built from the live layout

**Context.** RFB carries keysyms. Mapping must match the layout actually active on the server, which may differ from the UI language (cloud images, 101-key driver on Japanese systems). Clients include Guacamole (keysyms only) and viewers that support QEMU Extended Key Event.

**Decision.** Handling order: extended key event → layout table with modifier compensation → virtual key when Ctrl/Alt/Win is held → Unicode. `keyboard = "auto"` builds the table in the helper from the active layout; fixed tables are overrides. The mapping function is pure and lives in `utsushi-rfb`.

**Consequences.** Deterministic, testable mapping with correct behaviour on unexpected layouts. Server-side IME is the operating assumption.

**Rejected.** Fixed `ja-jp` table as default (wrong on non-JIS servers). Unicode injection for all printable keys (breaks IME and shortcuts).

---

## ADR-010: Several clients per session: session-wide input arbiter, per-connection CopyRect

**Context.** The OS has one key state per session. Clients differ in speed.

**Decision.** An `InputArbiter` per session reference-counts held keys and buttons per connection. Modifier compensation uses session-wide state. CopyRect is used for a connection only if the source does not intersect its pending damage. Defaults: `input = "shared"` for operating listeners, `shared_flag = "always_shared"`. Clipboard never goes to view-only listeners.

**Consequences.** No stuck keys when a client disappears; no corruption for slow clients.

---

## ADR-011: Formal verification limited to the security core and hard-to-reproduce logic

**Context.** The main project risks are Windows behaviours, which proofs do not cover. Proof effort is expensive.

**Decision.** Verus for the authentication state machine and bounded parsing. Kani for the shared-memory reader, codecs, rectangle and damage logic, CopyRect decision, input arbiter and binding. Fuzzing and property tests elsewhere. No end-to-end proof of update-stream correctness. Specifications are fixed by instruction; proof escapes are restricted and checked in CI. Verification runs in the arm64 devcontainer and in x86_64 CI.

**Consequences.** Core crates must be I/O-free, platform-independent and written in a Verus-compatible style. Three pinned toolchains.

---

## ADR-012: VNC authentication only

**Context.** The deployment sits behind gateways and tunnels; compatibility with Guacamole matters more than transport security in the server itself.

**Decision.** Only the VNC Authentication security type. Increasing delay on failures per source address, with a list of exempt gateway addresses. Passwords stored DPAPI-encrypted in the LocalSystem scope. Firewall rules limited to Domain and Private profiles.

**Consequences.** Traffic, including keystrokes, is not encrypted; documented as a deployment requirement (trusted network, IPsec or loopback).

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
