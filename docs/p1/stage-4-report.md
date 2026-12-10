# P1 stage 4 report: networking

Date: 2026-12-10. Branch: `p1/stage-4-net`. Role: Implementer.

## Status

Merged with pull request #14 (2026-12-10). The Owner approved the formal text of H-4, P-6 and F-8 as merged (specifications §3.3); it is now fixed under rule 5. Exit criterion: tests pass in the container and in CI. In the container the 18 integration tests pass (about 3 s, five runs in a row without a failure), and `scripts/verify.sh` and the fuzz targets pass. In CI the jobs `linux`, `verify`, `fuzz`, `windows-x64` and `windows-arm64` passed on the pull request for commit `35590c5`, which adds H-4, P-6 and F-8, so the proofs pass in CI and the tests pass on Windows x64 and arm64 too.

Decisions of the Owner during the stage:
- Parallel guessing (open question 1 of the first version of this report): fix it in P1. Fixed (see "Handshake" below and choice 10).
- Release input from a guard, so that a panicking connection task still releases its keys. Done (see "Releasing input").
- The three verification proposals of the previous version of this report: carry them out. Done: H-4, P-6 and F-8, proved with Verus (see "Formal verification in this stage"; specifications version 1.4, instruction version 1.6).
- The formal text of H-4, P-6 and F-8: approved as merged with pull request #14.

## Done

New crate `crates/utsushi` (library only for now; `#![forbid(unsafe_code)]`), module `net`, with no Windows code and no `cfg(target_os)`:

| File | Content |
|---|---|
| `source.rs` | `FrameSource` trait, `SourceEvent`, `CursorShape` |
| `input.rs` | `InputSink` trait, `ConnectionId` |
| `hub.rs` | `FrameHub`: one shared copy of the frame, the cursor, and every connection's `ConnectionDamage` |
| `server.rs` | `serve` (listener), `ServerConfig`, the 10 s summary line |
| `handshake.rs` | Runs the `utsushi-rfb` handshake on a socket, with the failed-authentication delay |
| `connection.rs` | ServerInit and the connection loop |

- **`FrameSource`**: `frame()` returns the current frame (`FrameRef`, BGRA32, so its size too) and `next_event()` blocks until the next event: frame (moves, dirty rectangles), size change, cursor shape, cursor position. A blocking call suits desktop duplication (`AcquireNextFrame` blocks), which stage 5 implements. `FrameHub::spawn` calls it from a thread of its own.
- **`InputSink`**: key, extended key (keysym, scancode, down), pointer, connection closed. Every call carries the `ConnectionId`, so stage 5 can release what a closing connection held.
- **`FrameHub`** keeps, under one lock, a copy-on-write copy of the frame (`Arc<FrameCopy>`, F-8) and, per connection, its `ConnectionDamage`, a size-changed flag and a cursor-changed flag. The thread applies each event to the copy (move destinations and dirty rectangles) and to every connection's damage in the same critical section; a connection takes its update and a reference to the frame in one critical section too. So the pixels a connection sends belong to exactly the frames its damage and moves describe. Without this, a connection could send damage from a newer frame than its queued moves refer to, and a later CopyRect would copy the wrong pixels (F-4 assumes the frame matches the events). A connection that is still converting an older frame keeps that copy alive; the thread then copies before it writes.
- **Listener**: accepts up to `max_clients` connections (default 8) at once, counting those still in the handshake; one more is closed at once, before ProtocolVersion. Each connection is a tokio task.
- **Handshake**: 16-byte challenge from `getrandom`; the `utsushi-rfb` state machine does the rest, and says when a close is a failed authentication (H-4). `FailureTracker` is keyed by the source address (IPv4 mapped into IPv6), its clock is milliseconds since the server started, and `--trusted-source` addresses are passed to it as trusted. One connection at a time per untrusted source may be between the delay check and its result (a per-source gate, held from just before the delay until the handshake ends), so a source gets one guess per delay however many connections it opens at once.
- **Connection loop** (pull model): each read goes to `utsushi_rfb::stream::receive` (P-6), which keeps the bytes of an unfinished message and returns the complete ones. a FramebufferUpdateRequest is answered as soon as there are moves, damage, a size change, a cursor change the client can receive, or the Extended Key Event acknowledgement; otherwise the task waits for the hub to wake it. Incremental = 0 calls `on_full`; so does SetPixelFormat. A size change sends DesktopSize if the client listed it, else closes the connection. A cursor change sends a Cursor rectangle if the client listed Cursor, else nothing. Order inside an update: acknowledgement, DesktopSize, Cursor, CopyRect, Raw.
- **Releasing input**: `connection_closed` is called from the `Drop` of a guard created after the handshake, so it runs however the connection loop ends, also when its task panics.
- **Logging** (`tracing`): with `log_keys` every KeyEvent and Extended Key Event at info level (down, keysym in hex, scancode in hex), and a warning at start that the log contains typed text. Without it, keys are never logged. Every frame logs its move and dirty rectangle counts at debug level; a summary line every 10 s gives frames, dirty and move rectangles, and clients.

### Tests (`crates/utsushi/tests/`)

`support/source.rs` is the synthetic source: a moving pattern changed by random repaints, scrolls (a move and the exposed rows) and window drags (one or two moves, then the old places repainted), plus size and cursor changes. The test drives it one event at a time and waits until the hub has applied each. `support/client.rs` is the test client, written from RFC 6143: handshake in 3.3, 3.7 and 3.8, its own copy of the frame in its pixel format built only from Raw, CopyRect and DesktopSize rectangles, and a reference pixel conversion written independently from `utsushi-fb`. After every update it compares its frame with the source frame converted by that reference.

| Test | Checks |
|---|---|
| `every_pixel_format_reconstructs_the_frame` | Six formats (32 bpp both byte orders, RGB565, RGB555 big-endian, BGR233, RGB332) and one client without CopyRect, all on one source at once, 60 random frames; the frame matches after every update; CopyRect is used, and never sent to the client that did not list it |
| `changing_the_pixel_format_resends_the_frame` | Every format in turn on one connection |
| `size_change_sends_desktop_size_or_closes` | DesktopSize then the whole frame in the new size; a client without DesktopSize is closed and its input released |
| `cursor_is_sent_only_to_clients_that_listed_it` | Cursor rectangle with hot spot and sizes; no update for a cursor change alone without Cursor; hidden cursor as 0×0; sent again after SetPixelFormat |
| `input_reaches_the_sink_and_is_released_on_close` | Key, pointer, extended key in order with the connection's id; cut text dropped; `connection_closed` after the client goes |
| `extended_key_event_needs_the_acknowledgement` | Acknowledgement in the first update; type 255 before it, or without listing it, closes |
| `every_version_authenticates_and_gets_server_init` | 3.3, 3.7, 3.8; size and name in ServerInit |
| `wrong_password_is_refused_and_delays_the_next_challenge` | SecurityResult failed with the reason in 3.8, without it in 3.3; after two failures the challenge waits about 2 s (1.9 to 4 s), even for the right password; a success forgets the source |
| `one_failure_delays_about_one_second` | 0.9 to 1.9 s |
| `parallel_connections_of_one_source_get_one_guess_per_delay` | Two connections from one address at once: only one gets a challenge; the other gets its challenge 0.9 to 1.9 s after the first one's failure |
| `parallel_connections_of_a_trusted_source_are_not_serialised` | Two connections from a trusted address both get their challenges at once |
| `a_panicking_connection_still_releases_its_input_and_place` | A sink that panics on a key: the connection closes, `connection_closed` is still called once, and the only place of `max_clients = 1` is free again |
| `trusted_source_is_not_delayed` | Three failures from a trusted address, then no delay |
| `protocol_errors_in_the_handshake_are_not_failures` | Unknown version, other security type: closed, no delay afterwards |
| `early_disconnects_free_their_places` | Disconnect before reading, inside ProtocolVersion, inside a message after the handshake; both places of `max_clients = 2` usable again |
| `clients_beyond_the_limit_are_refused` | The third of two is closed before ProtocolVersion; a freed place is usable |
| `invalid_messages_close_the_connection` | Colour-map pixel format, EnableContinuousUpdates, SetEncodings over the limit, extended-form cut text |
| `a_client_that_never_reads_does_not_hold_up_the_others` | 1280×720; one client asks 50 times for the whole frame and reads nothing; another, in RGB565, still gets every frame right, and the source is never held up |

To check that the tests can fail, five deliberate errors were tried and then removed: not copying move destinations into the hub's frame (2 tests fail), no delay (2 fail), moves not passed to the connections' damage (4 fail), no per-source gate (1 fails), `connection_closed` called after the loop returns instead of from a guard (1 fails).

## Choices the instruction left open

1. **Where the delay goes.** ProtocolVersion is sent at once; the delay comes before the next server bytes (the security types in 3.7 and 3.8, the type and challenge in 3.3). That is "the server must not send a challenge before `not_before`" (3.4) while clients see the server answer at once and do not time out on the TCP connection. Stage 6 check 1 can see the wait.
2. **What counts as a failed authentication.** A wrong response; an unknown version or another security type is not recorded. The first version of this report inferred it from the number of bytes consumed, because `Status::Close` did not say why it closed. Now `Status::Close { failed_authentication }` says it, proved as H-4.
3. **Handshake read timeout**, 30 s per read, not counting the delay. Not in the instruction; without it a client that connects and sends nothing would hold one of the `max_clients` places for ever.
4. **The area of a FramebufferUpdateRequest is ignored**: the connection's damage covers the whole frame. This is right for clients that ask for the whole frame, as VNC viewers usually do; stage 6 will show whether Guacamole, noVNC and TigerVNC do.
5. **Cursor position** is only used for visibility in P1: a hidden pointer is sent as a 0×0 Cursor rectangle, and shown again with the last shape. The position itself would need the pointer-position pseudo-encoding, which is not in P1.
6. **Frames larger than 65535 pixels** in either direction are cropped to that size (RFB uses 16-bit sizes). Desktop duplication textures are at most 16384, so this should never happen.
7. **Moves for a client that did not list CopyRect** are sent as Raw rectangles of their destinations, from the same frame copy.
8. **Refused pixel format** (anything `PixelFormat::validate` refuses, including colour maps): the connection is closed (design §11: colour-map formats are refused).
9. **Extended Key Event** is accepted from the update after the one that carried the acknowledgement; a type 255 message that arrives before is invalid and closes, as 3.2 says.
10. **Parallel connections of one source** (Owner's decision: fix in P1). A connection takes its source's gate just before the delay check and keeps it until its handshake ends, so the failure of one guess is recorded before the next connection checks its delay. Trusted sources take no gate: they are never recorded, so there is no delay to enforce, and a gateway such as guacd may log several users in at once. The gate is held while the client answers, so a client of the same address that is slow to answer (up to the 30 s read timeout) holds up the others of that address; that is the price of one guess at a time. Gates are forgotten when nobody holds or waits for them, so their number is bounded by the open connections.

## Formal verification in this stage

The `utsushi` crate is not verified: design §4.1 gives integration tests as its verification, and it is not marked for Verus. Instead, three facts that it relied on are now properties of the core crates, proved with Verus (the Owner approved the proposals of the previous version of this report under rule 5), and the networking code calls the proved functions.

### Added: H-4, P-6, F-8

| Id | Crate, file | What is proved | Replaces |
|---|---|---|---|
| H-4 | `utsushi-rfb`, `handshake/mod.rs` | `Status::Close { failed_authentication }` is true exactly when the client's response was read and is wrong, at most once per handshake | The 28-byte rule of the first version |
| P-6 | `utsushi-rfb`, `stream.rs` | `receive` appends one read (at most `MAX_READ`, 64 KiB) and takes every complete message; afterwards the buffer holds fewer than `MAX_CLIENT_MESSAGE` bytes unless something was refused, and the bytes taken are exactly the encodings of the returned messages, in order | The connection's own parse loop and buffer |
| F-8 | `utsushi-fb`, `copy.rs` | `FrameCopy`: after `apply`, every pixel under a move's destination or a dirty rectangle equals the source's, every other pixel is unchanged; `new`, `cropped` and `as_frame_ref` keep the bytes equal to the source's; `lemma_copy_follows_source` gives the premise of F-4 | The hub's own `Frame` and its copying |

The formal text, the words and the reasoning are in [specifications](specifications.md) §3.3, version 1.4; the instruction's §4 has the three rows (version 1.6). Results: Verus proves `utsushi-rfb` (122 items) and `utsushi-fb` (129 items) with no errors, no raised `rlimit`, and no new proof escape. For each property a deliberate error was tried and refused by Verus, then removed: reporting a wrong response as not a failure (H-4), keeping one byte too many (P-6), leaving out the last column of each rectangle (F-8), and, after the copy became one per row, leaving out the first pixel of each row. The fuzz target `handshake` asserts H-4 at run time too; 3.4 million runs in 20 s found nothing.

Other changes this brought: `Status::Close` has a field, so the unit tests and the fuzz target match on it; `Handshake::is_done` is a new `closed spec fn`; `step` also ensures that `Continue` is returned exactly when the handshake has not ended. The hub's `expect` when making a `FrameRef` from its copy is gone: `as_frame_ref` is proved not to fail.

### What stage 4 relies on

| Called | Proved |
|---|---|
| Handshake | H-1, H-2 (success only for the correct response), H-3, H-4 |
| Client-message parser and stream | P-1 to P-6 |
| `ConnectionDamage`, `FrameCopy` | F-3, F-4 (damage and CopyRect reproduce the frame), F-8 (the copy follows the events) |
| Pixel and cursor conversion | F-5, F-7 |
| `FailureTracker` | D-1 to D-3 |

The types still hold in stage 4: a `ParserConfig`, ServerInit and every framebuffer message need an `Authenticated` value, so the compiler guarantees that no client byte reaches the parser, and no screen data is sent, before authentication.

### What is still not proved (tested only)

1. **How the hub uses the proved parts**: that it applies each frame event to its `FrameCopy` and to every connection's `ConnectionDamage` under the same lock, and that a connection takes its update and the copy in one critical section. The reconstruction tests in six formats and the deliberate errors above check it.
2. **How failures are recorded**: that the connection records a failure exactly when H-4 reports one, where the delay goes, and the per-source gate. Tests: delay, trusted source, protocol errors, parallel connections.
3. **Connection handling**: the number of clients, releasing input on close, a slow client not holding up the others, and that the connection meets the preconditions of `receive` (the buffer starts empty, each read is at most `MAX_READ`, and a refused message closes the connection). These span tokio tasks, which neither Verus nor Kani can model; progress ("a slow client does not stop the others") is a liveness property that would need a model checker such as TLA+ or loom, which is outside P1's tools.

   While writing this, a gap was found: `connection_closed` was called after `connection::run` returned. A connection task that panics is ended by tokio on its own, so `connection_closed` was not called and keys could stay pressed. The workspace keeps the default panic strategy (unwind), so this path existed. At the time the code could panic only at three `expect` calls: converting a rectangle to `u16`, making a `FrameRef` from the frame copy, and converting the rectangle count. None of them is expected to fire, but none was proved; the second is gone since F-8. Fixed in this pull request: `connection_closed` is now called from the `Drop` of a guard instead of after the return value, so input is released even after a panic (test `a_panicking_connection_still_releases_its_input_and_place`).

## Notes

- `getrandom` failing to deliver a challenge closes that connection; it is not retried.
- A slow client delays only itself: its task blocks in `write_all`, while the hub keeps updating its damage, which is bounded (64 rectangles, 16 moves). Its memory is at most one update.
- Input buffering after the handshake is bounded by `MAX_CLIENT_MESSAGE - 1` plus one read (`MAX_READ`, 64 KiB), by P-6. Before authentication, at most 60 bytes plus an unfinished phase.
- `FrameCopy` copies one row at a time: `extend_from_slice` when it is made and `copy_from_slice` for each row of a rectangle, both specified by the pinned `vstd`. The first version copied byte by byte, as the first proof did; the contract (F-8) did not change. Stage 5 will show whether the release build keeps up with desktop duplication.

## Dependencies

| Crate | Version | Reason |
|---|---|---|
| `tokio` | 1.54.1 | Expected by rule 7. Features `io-util`, `macros`, `net`, `rt`, `sync`, `time`; tests add `rt-multi-thread`. Brings `bytes`, `mio`, `pin-project-lite`, `socket2`, `tokio-macros`, `windows-sys`, `windows-link` |
| `getrandom` | 0.4.4 | Expected by rule 7; already in the lock file through `proptest` |
| `tracing` | 0.1.44 | Expected by rule 7. Brings `tracing-core`, `tracing-attributes`, `once_cell` |

`tracing-subscriber` is not added yet: only the binary of stage 5 needs it. `cargo deny check` passes.

## Measurements

Arm64 devcontainer.

| What | Time |
|---|---|
| `cargo test -p utsushi` (after build) | 3.0 s; the delay tests take most of it |
| `scripts/verify.sh`, whole workspace | 69 s with the copy per row; 64 s after adding H-4, P-6 and F-8 (70 s before; the runs vary by a few seconds) |
| Verus, `utsushi-rfb` (122 items, H-4 and P-6 included) | about 52 s |
| Verus, `utsushi-fb` (129 items, F-8 included, copy per row) | about 55 s |
| `scripts/fuzz.sh 20` | `parser` 0.7 million runs, `handshake` 3.4 million runs, no failure |

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/verify.sh
cargo xwin test -p utsushi --no-run --target x86_64-pc-windows-msvc
cargo xwin test -p utsushi --no-run --target aarch64-pc-windows-msvc
```

## Open questions (Owner)

1. The commits of this branch are unsigned, because the container has no GPG secret key.
