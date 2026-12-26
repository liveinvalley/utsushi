# P2 specifications

Version 1.0 (2026-12-24), P2 stage 1. For approval by the Owner (design §14.1, ADR-015).

Version 1.1 (2026-12-24), P2 stage 5, codec version 2: `ReleaseAll` carries what the last helper held (finding F16 of [os-constraints.md](os-constraints.md)). Changed: §2.2, C-2 and C-3 in §3.2, readings 19 to 21.

Version 1.2 (2026-12-25), P2 stage 5: §7, the Windows calls (ADR-019). Approved by the Owner on 2026-12-25. Nothing else changed.

Version 1.3 (2026-12-25), P3 stage 6, codec version 3: `Arranged` takes the place of `Resized`, and `Section` names the `Arranged` it answers ([P3 specifications](../p3/specifications.md) §9). Changed: §2.2. Approved by the Owner with pull request #64.

This document maps each verified property of the [P2 instruction](../instructions/p2.md) §4 to its formal text, and says how the text expresses the words. It also gives the byte layouts (§2), the threads and queues of each side (§5) and the console-following state machine (§6), as stage 1 asks. The formal text is in the code; where this document and the code differ, the code is what gets approved.

## 1. What is fixed by approval

As in the [P1 specifications](../p1/specifications.md) §1. After approval, a change to any of the following needs the Owner's approval (P1 instruction §2 rule 5, which P2 keeps).

| Kind | Fixed | Not fixed (free for stage 2) |
|---|---|---|
| Verus | `pub` types and the signatures of `pub` functions and trait methods; `requires` and `ensures`; every `open spec fn` with its body; the statements of `proof fn` lemmas; the constants of `layout.rs` and `control/mod.rs` | Function bodies; proof bodies; private fields; private functions; bodies of `closed spec fn`; bodies of the `wf` invariants and type invariants |
| Kani | Each harness in `src/proofs.rs`: its inputs, their bounds, its assertions, and the constants and helpers in the file | `#[kani::unwind]` values |
| Property tests | Each property in `src/properties.rs`, its assertions, its generators and their ranges | The number of cases; the `#[ignore]` attributes, which stage 2 removes |
| This document | The byte layouts of §2 (they are the constants and `spec fn`s above), the thread rules of §5 and the back-off table of §6 | The diagrams' drawing |

The arguments of P1 §1 for why the free column cannot weaken a property apply unchanged: closed functions get their meaning from `ensures`; `wf` is ensured by every constructor; a Kani unwind bound that is too small fails.

The §5 and §6 parts are not formal text. Stage 3 tests them (P2 instruction stage 3); they are fixed so that those tests have something to test against.

## 2. Byte layouts

Every multi-byte field, in the section and on the pipes, is **little-endian**: both ends run on the same machine, and x64 and arm64 Windows are both little-endian.

### 2.1 The section

`crates/utsushi-ipc/src/layout.rs`.

| Offset | Size | Field | Written by | Read by the service |
|---:|---:|---|---|---|
| 0 | 4 | magic `0x4853_5455` ("UTSH") | service, at creation | no |
| 4 | 4 | layout version, 1 | service, at creation | no |
| 8 | 4 | generation | service, at creation | no |
| 12 | 4 | width | service, at creation | no |
| 16 | 4 | height | service, at creation | no |
| 20 | 4 | stride = 4 × width | service, at creation | no |
| 24 | 4 | pixel format, 0 = BGRA32 | service, at creation | no |
| 28 | 4 | frame sequence number | helper, +1 per publish (wrapping) | yes |
| 32 | 4 | "everything" flag; not 0 = set | helper sets, service clears | yes |
| 36 | 4 | damage count | helper raises, service clears | yes |
| 40 | 24 | reserved, 0 | — | no |
| 64 | 1024 | damage list: 64 entries of `x, y, w, h` (`u32` each, 16 bytes) | helper | entries below the count |
| 1088 | 3008 | unused, 0 | — | no |
| 4096 | stride × height | pixels, BGRA32, rows `stride` bytes apart | helper | inside collected damage |

Section size: 4096 + 4 × width × height, at most 4096 + 1 GiB for 16384 × 16384. Width and height are in 1..=16384 (`MAX_SECTION_SIDE`). The helper may read the fields at 0 to 24 to check what it was given; the service never reads them back (design §8.1 rule 2).

### 2.2 Control messages

`crates/utsushi-ipc/src/control/mod.rs`: the types, and the encoding of each message as `spec fn helper_encoding` and `spec fn service_encoding`.

Frame (design §9): `u16 type`, `u16 flags`, `u32 length`, then `length` bytes of payload. `flags` is 0 in P2. Every encoding is unique: no padding, booleans are 0 or 1, enum codes are listed, and anything else is refused.

**Helper → service.**

| Type | Message | Payload | Length | Limit |
|---:|---|---|---|---:|
| 1 | `Hello` | codec version `u32` (3), session id `u32`, process id `u32` | fixed | 12 |
| 2 | `Pong` | heartbeat counter `u64` | fixed | 8 |
| 3 | `Arranged` | arrangement, width, height (`u32` each), then the outputs, the primary first, 16 bytes each: x, y, w, h (`u32` each) | 12 + 16 × *n*, *n* in 1..=16 | 268 |
| 4 | `BackendChanged` | `u32`: 0 DXGI, 1 GDI | fixed | 4 |
| 5 | `DesktopSwitched` | `u32`: 0 default, 1 Winlogon, 2 other | fixed | 4 |
| 6 | `CursorShape` | shape type `u32` (DXGI value 1, 2 or 4), width, height, pitch, hot x, hot y (`u32` each), then the shape buffer | 24 + buffer | 24 + 262 144 |
| 7 | `CursorPos` | x `i32`, y `i32`, visible `u32` (0 or 1) | fixed | 12 |
| 8 | `Log` | level `u32` (0 error, 1 warn, 2 info, 3 debug, 4 trace), then text | 4 + text | 4 + 4096 |
| 9 | `Error` | code `u32` (an `HRESULT` or Win32 error), then text | 4 + text | 4 + 4096 |

**Service → helper.**

| Type | Message | Payload | Limit |
|---:|---|---|---:|
| 1 | `Section` | handle `u64` (the value in the helper's process), generation `u32`, width `u32`, height `u32`, arrangement `u32` | 24 |
| 2 | `Ping` | — | 0 |
| 3 | `StartCapture` | — | 0 |
| 4 | `StopCapture` | — | 0 |
| 5 | `RequestFull` | — | 0 |
| 6 | `Key` | connection `u64`, keysym `u32`, scancode `u32`, flags `u8` (bit 0 down, bit 1 scancode present; other bits 0; scancode 0 when absent) | 17 |
| 7 | `Pointer` | connection `u64`, x `u16`, y `u16`, button mask `u8` | 13 |
| 8 | `ConnectionClosed` | connection `u64` | 8 |
| 9 | `ReleaseAll` | button mask `u8`, then the keys to release, in this order, 9 bytes each: keysym `u32`, scancode `u32`, flags `u8` (bit 0 shortcut, bit 1 scancode present; other bits 0; scancode 0 when absent) | 1 + 9 × 256 = 2305 |
| 10 | `Shutdown` | — | 0 |

All service messages but `ReleaseAll` have a fixed length. The number of keys in a `ReleaseAll` follows from its length, which is refused if it is not 1 + 9 × n. `MAX_CONTROL_MESSAGE` = 8 + 24 + 262 144 = 262 176 bytes, the longest `CursorShape`.

## 3. Properties

### 3.1 Section (`utsushi-ipc`)

| Id | Where | How the formal text expresses the words |
|---|---|---|
| I-1 | `src/proofs.rs`: `i1_layout`, `i1_layout_refused` (Kani); the `ensures` of `Layout` in `src/layout.rs` | For symbolic width and height in 1..=16384, the harness builds the layout and asserts that every area ends inside the section size and that header, damage list and pixels are pairwise disjoint. Kani's overflow checks on the code under test give "computed without overflow". *Added*: the sizes equal those of §2.1, computed in the harness (so zero-length areas cannot pass); the header fields lie in the header without overlapping; every damage entry lies in the list, disjoint from the others; `Layout::new` refuses every size outside the range. |
| I-2 | `SectionReader::collect` in `src/reader.rs`, over the trait of `src/memory.rs` | The reader reaches the section only through `SectionMemory`, whose methods `require` an access inside `len_spec()`; `collect` `requires` that length to be the section size of the service's layout. So Verus checks every access at its call. The `ensures` restate it over the log: every access of the collection lies in `0..section_size`. The private frame keeps its length and Verus checks every index into it. "Read at most once": `single_fetch`, no two reads of the collection overlap on a byte before the pixels. |
| I-3 | Same `ensures` | `Rects(v)`: at most `MAX_SECTION_DAMAGE` rectangles, each `inside_frame` of the layout's size. A read of the flag that returned non-zero, or of the count that returned more than 64, forces `Full`. |
| I-4 | `src/sync.rs` (`in_sync`, `protocol_step`, `lemma_protocol_keeps_sync`), with `SectionReader::new`, `SectionReader::collect` and `SectionWriter::publish` | Three steps, see below. |

**I-2 and I-3 hold for any memory.** The memory's methods promise only that a read returns some value. The `ensures` speak of the values the reader saw through the memory's log (`Access::Read { offset, value }`). That is how "if the flag was read as set" is stated without assuming anything about what the section holds.

**I-4 in three steps.** *Private frame ∪ uncollected damage = the section's pixels* is `in_sync(size, frame, section bytes)`: every pixel byte without pending damage is equal in both. "Pending" (`pending`) is: the flag is set, or the count is over 64, or an entry below the count covers the pixel.

1. `SectionReader::new` writes the header with the flag set, so any private frame is `in_sync` with the new section.
2. `protocol_step(size, before, after)` is any change under the lock in which every changed pixel is pending afterwards and nothing pending was lost. The words' writer, "pixels inside some rectangles, then the rectangles into the list, or the flag", makes such a step, and so does any sequence of them. `lemma_protocol_keeps_sync`: a protocol step keeps every in-sync frame in sync. `SectionWriter::publish` ensures it makes a protocol step.
3. `SectionReader::collect` from an in-sync state ensures that the private frame equals the section's pixels (`frame_equals_section`) and that the state is in sync again.

By induction, after any sequence of publishes and collections, each whole under the lock, the private frame equals the section's pixels after every collection. That is the words' claim. The premise of the words' writer is weakened to "any protocol step", so the claim is stronger.

I-4 is stated for an **exact** memory (`SectionMemory::exact`): one that no one else changes, so that a read returns the bytes of its `view`. Each whole operation under the lock is a call on such a memory; the real section is not exact to the proofs, because the mutex is outside them.

*Added* beyond the words, each to stop an implementation that satisfies the words trivially:

- `collect` reads only the sequence number, the flag, the count, damage entry fields and pixels, and writes only 0 into the flag and the count (P2 instruction §3.1 says so; without it a reader could clear other fields).
- For any memory, outside the returned damage the private frame is unchanged. Stage 3 sends connections only the returned damage, so this is what makes it right.
- `publish` writes the dirty pixels, and on the first publish all pixels, from the captured frame, and the first publish sets the flag. Without it, a writer that writes nothing makes a protocol step.
- `collect` returns the sequence number it read.

### 3.2 Control codec (`utsushi-ipc`)

| Id | Where | How the formal text expresses the words |
|---|---|---|
| C-1 | `decode_helper_message`, `decode_service_message` in `src/control/decode.rs` | No `requires`. Verus proves the absence of panics, overflow, out-of-bounds indexing and non-termination for every call. |
| C-2 | Same | `Message(m, n)`: `1 ≤ n ≤ buf.len()` and `buf[0..n]` is exactly `helper_encoding(m)` (or `service_encoding(m)`), the bytes, not only the length; also `helper_valid(m)` (or `service_valid(m)`), within the limits. `NeedMore(k)`: `buf.len() < k ≤ MAX_CONTROL_MESSAGE`. With the header present, a type outside the direction's list, or a length over the type's limit, gives `Invalid`. |
| C-3 | The C-3 `ensures` of both decoders, the `ensures` of `HelperMessage::encode` and `ServiceMessage::encode` in `src/control/encode.rs`; property tests in `src/properties.rs` | An encoder appends exactly the encoding. A decoder given any buffer that starts with the encoding of a valid message returns that message (for vectors: their contents) and its length. Together: `decode(encode(m)) == Message(m, encode(m).len())`. The property tests check the same through the executable code, with up to 16 arbitrary bytes after the message, and once for the longest message. |

### 3.3 Trusted (§4.3)

`src/raw.rs`, `RawSection`, listed in `verification-allowlist.txt` with the reason "volatile access to memory another process writes". Its methods carry `#[verifier::external_body]`. What they are trusted for:

- An access inside `len` is allowed: the caller of `RawSection::new` (an `unsafe fn`) promises that `len` bytes are mapped.
- A read returns some value: `exact()` is `false`, so no `ensures` says anything about the value.
- The log records the call (offset, length, and the value returned). This is ghost bookkeeping of the call itself, not a claim about the memory.

`RawSection` is the only implementation outside tests. Stage 2 adds an exact implementation over a `Vec` for tests and the fake helper of stage 3, verified without escapes, and a fuzzer-driven one.

## 4. Readings

Places where the words left a choice, and the reading taken.

1. **Byte order**: little-endian everywhere (§2).
2. **Pixels at 4096**: one page into the section, so that rows of the pixels start page-aligned. Costs 3 KB per section.
3. **The new section has the flag set.** P2 instruction §3.1 says the helper's first publish sets it. The service also sets it when it writes the header. Then I-4 holds from the start, whatever the private frame held: after a helper's death it holds the last picture, which the words want kept.
4. **"The section's pixels"** in I-4 means the section as it is after the collection. The reader writes only the flag and the count, so they are also the pixels before it.
5. **Count over the limit**: treated as "everything", both in `pending` and by the reader (I-3 says so for the reader).
6. **"Read at most once"**: extended from the header fields to every byte before the pixels, so the damage list too. Pixels may be read twice where rectangles overlap; that is harmless, because a pixel's value is not used to decide anything.
7. **"Returns the whole frame"**: the variant `CollectedDamage::Full`. The caller turns it into one rectangle of the frame size.
8. **Ghost state in the memory trait** (§4.3 says the specification "says only that an access inside the length is allowed and that a read returns some value"): the log and `exact`/`view` are added. For `RawSection` they add nothing beyond that sentence (§3.3).
9. **`flags` in the frame header**: must be 0 in P2; anything else is `Invalid`. Unknown bits would otherwise be dropped without notice.
10. **Lengths**: a fixed-length type must have exactly its length; a variable one at least its fixed part. Both give `Invalid` otherwise. Only "over the limit" is in the words.
11. **`Ping` has no payload**; `Pong` carries the counter as `u64`.
12. **`Hello`'s codec version** is decoded whatever its value. The service compares it with `CODEC_VERSION` and ends a helper that differs.
13. **`Error`** has a code and a text; the instruction lists no fields.
14. **`Log` and `Error` text**: at most 4096 bytes, not checked as UTF-8. The service writes it lossily.
15. **`CursorShape`**: the limit is the buffer length, 256 × 256 × 4 bytes. The decoder does not check width, height or pitch against the buffer; the cursor conversion of P1 (F-7) does.
16. **`Key` scancode**: an `Option<u32>`, with its own flag bit, so that a scancode of 0 is not lost.
17. **Connection ids** are `u64`, as P1's `ConnectionId`. **The section handle** is a `u64`, the width of a `HANDLE` on 64-bit Windows.
18. **The capture thread's outbound queue** is not named in §3.4. §3.3 forbids anything that could stop the counter, so pushing into it never blocks, and a full queue ends the helper, as R1 does for the reader (§5).
19. **`ReleaseAll`, against the words of the instruction** (§3.2 there: "releases every modifier key and every mouse button"). By the Owner's decision (2026-12-24, F16 (b)) it releases what the last helper held in the same session, and nothing else. A helper that ends because the service ends releases what its own connections hold. One that ends for a fault releases nothing: the next one does. A helper that ends before its `Hello` is taken not to have carried out the `ReleaseAll` it was sent: the next one in that session gets the same one (os-constraints §2.6).
20. **`shortcut`** in a key of `ReleaseAll`: the helper injects a character as a virtual key if Control, Alt or Super was held when it was pressed, and as Unicode otherwise. The next helper cannot know which, so the message says it. The virtual key itself is looked up again in the layout of that moment.
21. **At most 256 keys** in a `ReleaseAll`; the service records no more. The buttons are sent as in `Pointer`; the helper releases only the left, middle and right ones.

## 5. Threads and queues

One helper and the service's threads for it. Arrows are the edges on which a thread can wait; the label names the rule (P2 instruction §3.4, numbered 1 to 4, and §3.3) that keeps the edge out of every cycle.

```
 SERVICE (threads for one helper)                     HELPER

 connection tasks ─┐ send(): never blocks [R3]
 watchdog (Ping) ──┤
                   ▼
            outbound queue ─┐
 frame thread ── slot [R2] ─┴─▶ writer ══ pipe ══▶ reader ─┬─▶ injection queue [R1] ──▶ injection thread
                  (drained first)                          ├─▶ capture commands [R1] ─▶ capture thread
                                                           └─▶ "Pong due" flag [R4] ──┐
                                                                                      ▼
 frame thread ◀─ wait() ◀─ inbound queue [R1] ◀─ reader ◀══ pipe ══ writer ◀── outbound queue ◀── capture thread [§3.3]

 frame thread ── mutex, no time-out [§3.3] ── section ── mutex ── capture thread

 watchdog:   reads the Pong counters (atomics), terminates the helper; waits only on its 1 s timer [§3.3]
 supervisor: waits on the helper's process handle and the state machine's inputs (§6)
```

| Thread | Waits on | Why it cannot be part of a cycle |
|---|---|---|
| Service frame thread | `wait()` | Returns on "helper ended" as well, and the end is decided by the process handle or the watchdog, neither of which waits on the frame thread. |
| Service frame thread | the mutex | No time-out (§3.3). A helper that hangs holding it stops its counter; the watchdog terminates it, which abandons the mutex and wakes the waiter. Under the mutex neither side waits on anything else. |
| Service frame thread | sending `Section` | It does not wait: the slot never blocks (R2). |
| Connection tasks, watchdog | `send()` | They do not wait: `send` returns "full", and the service terminates the helper (R3). |
| Service reader | the pipe | Only on the helper's bytes; it writes no pipe and pushes into a queue that never blocks, terminating the helper when it is full (R1). Released by the helper's end and by `CancelIoEx`. |
| Service writer | its queue and slot | Their producers never block (R2, R3). |
| Service writer | the pipe | The helper's reader drains it, and that reader waits for nothing else (R1 on the helper's side). A stuck helper is ended by the watchdog, which breaks the pipe. |
| Helper reader | the pipe | It writes no pipe (R4: it only sets "Pong due") and pushes into queues that never block; when one is full the helper exits (R1). |
| Helper writer | its queue and the "Pong due" flag | Their producers never block. |
| Helper writer | the pipe | The service's reader drains it (R1 on the service's side). |
| Helper capture thread | the mutex | The service holds it only for a collection, which waits on nothing else. |
| Helper capture thread | its outbound messages | It does not wait, and it never writes a pipe (§3.3). The queue is bounded; when it is full, the helper exits (§4 reading 18). |
| Helper injection thread | its queue, `SendInput` | Nothing waits on it but its queue's producer, which never blocks. |


## 6. Console-following state machine

Amended in stage 5 (2026-12-24, decided by the Owner): the handling of a sign-out, [os-constraints.md](os-constraints.md) §2.4 (findings F3 and F15).

Platform-independent, in `crates/utsushi` (stage 3). Inputs: the console session id from `WTSGetActiveConsoleSessionId` (none while it is `0xFFFFFFFF`), read every second and after every session notification; the notifications `WTS_SESSION_LOGON` and `WTS_SESSION_LOGOFF` (the others only make the console be read); helper exits with their cause, failed starts, and the time. Outputs: start a helper in session *s*, terminate the helper, wake at time *t*. It runs at most one helper.

| State | Meaning |
|---|---|
| `Idle` | No console session. No helper. |
| `Running(s)` | A helper runs in session *s*, the console session. Carries its start time. |
| `Stopping(s)` | The helper of *s* was told to end (terminated); waiting for its process to exit. |
| `Waiting(s, t)` | Start a helper in *s*, the console session, at time *t*, or when *s* is no longer **ending**, whichever is later. |

Beside the state it keeps:

- **Ending.** A logoff of the console session *s* marks *s* as ending, for 30 s. No helper is started in a session marked as ending; one that runs there is not stopped. The mark ends when the console changes, at a logon of *s*, or after the 30 s. After the 30 s it is not set again until the console changes or a logon of *s* arrives.
- **Provisional counts.** An exit that counts toward the back-off counts provisionally for 3 s. A logoff of its session, or a console change, in that time undoes it: `delay` returns to its value before the first exit of the last 3 s.

| From | Input | To | Actions |
|---|---|---|---|
| `Idle` | console session *s* appears | `Running(s)` | start in *s* |
| any | logoff of *s*, the console session | same state; *s* is ending | undo the provisional counts |
| any | logon of *s*, the console session | same state; *s* is not ending | in `Waiting(s, t)`: start in *s* if time ≥ *t* |
| any | logoff or logon of another session | — | — |
| any | console session changes | as below; not ending | undo the provisional counts |
| `Running(s)` | console session becomes *s'* ≠ *s*, or none | `Stopping(s)` | terminate |
| `Running(s)` | helper exits | `Running(c)`, `Waiting(c, t)` or `Idle` | by the table below; *c* is the console session now |
| `Running(s)` | watchdog, full queue, invalid message or no section | `Stopping(s)` | terminate; the exit counts |
| `Stopping(s)` | helper exits | `Running(c)`, `Waiting(c, t)` or `Idle` | start in *c* at once, unless the exit counts (then as `Running` + exit) or *c* is ending |
| `Waiting(s, t)` | time ≥ *t*, and *s* is not ending | `Running(s)` | start in *s* |
| `Waiting(s, t)` | console session becomes *s'* ≠ *s*, or none | `Running(s')` or `Idle` | start in *s'* at once |
| any | start fails | as a helper exit | by the table below |
| any | service stop | — | `Shutdown`, then terminate after 2 s (stage 4) |

Back-off. `delay` starts at 1 s.

| Event | Counts toward back-off | Next start | `delay` afterwards |
|---|---|---|---|
| Helper has run 60 s | — | — | reset to 1 s |
| Exit or failed start that counts (crash, exit code not below, watchdog, full queue, invalid message, no section) | yes, provisionally for 3 s | after `delay` | doubled, at most 30 s: 1, 2, 4, 8, 16, 30, 30, … |
| Logoff of its session, or a console change, within 3 s after such an exit | no longer | when the session is no longer ending; at once in another session | as before the first exit of the last 3 s |
| Exit in a session that is ending | no | when the session is no longer ending; at once in another session | unchanged |
| Exit or failed start in a session that has ended | no | at once | unchanged |
| Exit after the service terminated it for a console change | no | at once | unchanged |

Stage 3's property tests check: never two helpers; after any sequence of inputs that ends with a console session and then 60 s of quiet, exactly one helper runs, in that session (the longest delay and the longest time of ending, 30 s each and at the same time, are shorter); no helper is started in a session that is ending; a sign-out does not raise `delay`, whichever of the exit and the logoff comes first; and one unit test per row of the back-off table.

## 7. Windows calls (`utsushi-os`)

Added in stage 5 (ADR-019). Proved: `scripts/verify.sh` verifies every function of the crate. The words are those of [os-constraints.md](os-constraints.md) §4.2.

### 7.1 Where each property is

A rule in a `requires` of a trait must hold at every call: the proof of the function that makes the call shows it. "Rules" below are such `spec fn`s.

| Id | Where | How the formal text expresses the words |
|---|---|---|
| L-1 | `service/os.rs`: `l1_first_assignment` at `assign`; `agrees` in `service/supervisor.rs` | The job is open and has had no process, and the process has no job. |
| L-2 | `l2_may_resume` at `resume`; the `ensures` of `spawn` | Resumed at most once, in an open job of its own, not after it was terminated. A start that fails leaves no job, and at most a process that was terminated and never resumed. |
| L-3 | `l3_handle_list` at `create_suspended`; `l3_nothing_inheritable` after `spawn` on every path | The four handles are open, distinct and inheritable. *Added*: no other handle is inheritable at that moment. |
| L-4 | `l4_l8_session_just_read` at `create_suspended`; `ensures` of `spawn` | The token's session is the one the console reading gave, and not `0xFFFFFFFF`. |
| L-5 | `l5_no_helper` at `create_suspended`; `all_ended` after the last `step` | Every earlier helper is `gone`: its exit was reported, or it was terminated before it ever ran (reading 22). After stop every job is closed. |
| L-6 | `l6_may_close` at `close_job` | The job's helper is `gone`, or the service is stopping. |
| L-7 | `service/status.rs`: `l7_may_report` at `report`; `Accepting`; `Status::stopped` | Nothing after `STOPPED`; controls accepted exactly in `RUNNING`; the exit code is not 0 exactly after a failure. The console reading takes an `Accepting`, which only a successful `RUNNING` report gives. |
| L-8 | `service/follower.rs`: `follower_ok`, `follower_step`, `l8_a_sign_out_does_not_raise_the_delay`. `service/supervisor.rs`: `following`, `told`, `start`, `due`, `wait`. `l8_may_wait` at `receive` | Three parts, see below. |
| L-9 | `service/section.rs`: the `requires` of `close_remote`, `pass_section` | The value was made in this helper, and the writer thread never had it. *Added*: none stays open unknown to the helper. |
| L-10 | `collect_locked` | If the mutex was abandoned or the wait failed: no access to the section, the frame is as before, and the result says which of the two it was (since P3, [§10.4](../p3/specifications.md)). Otherwise every access lies between the wait and the release. |
| H-1 | `helper/input.rs`: `input_ok` at `send`; `releases_ok` in `Injector::ok`; `h1_the_next_helper_releases_what_the_last_one_left`. `helper/keymap.rs`. `service/held.rs`: `Record::release_all` | See below. |
| H-2 | `helper/capture.rs`: the `requires` of `DuplicationOs`; `nothing_lost`; `changes`; `Capture::next` | The states "a frame is held", "lost", "whole", "mapped" are ghost state, and each call requires the ones it needs. If a frame with a new image was acquired, the call returns a picture that covers every pixel reported as changed. *Added*: a rectangle is read only if it was copied from the frame that is held. |
| H-3 | `helper/desktop.rs`: `close_desktop`, `Attached::ok` | Never the handle the thread is on. *Added*: on every path exactly one handle stays open, the one the thread is on. |

**L-8 in three parts.**

1. *The reading.* Receiving an event, or a time-out, discards the console reading; a start needs one. So each start uses a reading made after the last event. A wait may begin only while the last reading is less than 1 s old, and must end before it is older. (The length of a turn itself comes on top: no clock can bound it.)
2. *The follower.* `follower_step` says for each input what changes. A start is asked for only in the console's session, without a helper, and not while the session is marked. With a session and no helper, a start is pending: within 30 s, or at the end of the mark if that is later. The mark lasts 30 s and is set once.
3. *The back-off.* A sign-out gives back the delay from before the exits of the last 3 s. The theorem says it for whole runs: in whatever order the exits and the notification come, the delay does not grow.

**H-1 in three parts.**

1. *Fields.* `input_ok` allows only the kinds of input utsushi sends, each with the rules of its structure.
2. *Releases.* `happened` is the sequence of inputs Windows took, with the items the service said the last helper had left. `releases_ok`: at its place in that sequence, each release is of an item that is down.
3. *Across helpers.* Both sides define "held" by the same `held_after`. The service ensures that `ReleaseAll` names exactly that (within 256 keys). The theorem: if the dead helper carried out every message, Windows took every input, and the layout did not change, then what it left down is what `ReleaseAll` names. The premises are the cases F16's fix does not cover.

### 7.2 Readings

22. **"Another helper process exists"** (L-5, L-6): a process that was terminated before it ever ran does not count. `TerminateProcess` is asynchronous, so for a moment it still exists, but it never runs. Waiting for its exit would block the supervisor.
23. **"Pressed and has not released"** (H-1) is about the item in Windows, not about each connection. If two connections, or two keys of one, hold the same item, it is released when the last one lets go. This is the union of design §14 for the input arbiter of P4, for releases only.
24. **A frame without a new image** (`LastPresentTime` 0) reports no change of the picture (H-2).
25. **"Nothing used after `ACCESS_LOST`"** (H-2) includes `ReleaseFrame`.
26. **Numbers that run out**: the helper ids are `u64`; when they are used up, the service stops. The text needs this, because a turn in which start after start fails would otherwise have no end.

### 7.3 The proofs

Every contract of §7.1 is met by the code of `utsushi-os`, without a proof escape. One part of the approved text could not be kept, see §7.4. The proof of the whole crate passes at 40 % of the default resource limit.

- **Outside the proofs**: the loop that calls `Supervisor::step`, and the implementations of the traits (ADR-019, point 3).
- **`ServiceOs::tell` and `InputOs::unmapped`** only pass something on for the log or to the other threads of the service. Their contracts say that the ghost state stays the same.
- **Functions inside `verus!`** instead of the attribute form (ADR-018), because they have loops with invariants or build a `Ghost(...)` value: `Record::new` and `queued`, `Injector::new`, `message` and `end`, the supervisor's `feed`, and the helper functions of `follower.rs`, `held.rs`, `capture.rs` and `helper/input/`.

### 7.4 Corrected in H-1

Two parts of the text of `Injector` in `helper/input.rs`, approved on 2026-12-25, contradict themselves. Both are errors of the text, not of the property.

1. **`Injector::holds`, the buttons.** The text said that a connection holds `Button(b)` for *every* `b` that shares a bit with the mask. With the left button down that includes `Button(3)` and `Button(255)`, which no input presses. So `ok` was false as soon as a button was recorded. Corrected: `b` is 1, 2 or 4, as in `items_held`.
2. **`Injector::ok`, the layouts.** `ok` compares with the last layout read. Before the first reading that is the last element of an empty sequence, an arbitrary value, so the first reading made `ok` false if a key was held; nothing in the text said that no key is held then. Corrected: the injector keeps, for the proofs only, the layouts read and whether Windows took everything (`Injector::layouts`, `all_taken`), and `ok` says that both are those of the `InputOs`. `wf` can then say that nothing is held before the first reading.

| Assertion | Approved | Corrected | Strength |
|---|---|---|---|
| `holds`, keys | the items of the recorded keys | the same | Equal |
| `holds`, buttons | every `b` with `buttons & b != 0` | those of 1, 2 and 4 | The set now has exactly the items that can be down. "Down exactly while something holds it" is the same sentence, over the right set. |
| `ok`, all its clauses | five | the same five | Equal |
| `ok`, layouts and `all_taken` | not mentioned | two equations with the state of `InputOs` | Stronger where `ok` is ensured. As a premise of `message` and `end` it asks for more, which the caller gets from `new` and from the call before. |
| `new`, `message`, `end`, `left_only_by`, the theorem | | unchanged | Equal, but for the meaning of `holds` and `ok` |
| `InputOs` | six calls | `unmapped`, which changes nothing in the ghost state | Nothing is assumed about Windows |
