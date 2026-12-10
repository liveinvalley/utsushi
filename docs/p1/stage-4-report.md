# P1 stage 4 report: networking

Date: 2026-12-10. Branch: `p1/stage-4-net`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: tests pass in the container and in CI. They pass in the container (15 integration tests, about 3 s, five runs in a row without a failure); CI runs on the pull request. The tests also build for both Windows targets (`cargo xwin`), so the `windows-x64` and `windows-arm64` jobs run them too.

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
- **`FrameHub`** keeps, under one lock, a copy-on-write copy of the frame (`Arc`) and, per connection, its `ConnectionDamage`, a size-changed flag and a cursor-changed flag. The thread applies each event to the copy (move destinations and dirty rectangles) and to every connection's damage in the same critical section; a connection takes its update and a reference to the frame in one critical section too. So the pixels a connection sends belong to exactly the frames its damage and moves describe. Without this, a connection could send damage from a newer frame than its queued moves refer to, and a later CopyRect would copy the wrong pixels (F-4 assumes the frame matches the events). A connection that is still converting an older frame keeps that copy alive; the thread then copies before it writes.
- **Listener**: accepts up to `max_clients` connections (default 8) at once, counting those still in the handshake; one more is closed at once, before ProtocolVersion. Each connection is a tokio task.
- **Handshake**: 16-byte challenge from `getrandom`; the `utsushi-rfb` state machine does the rest. `FailureTracker` is keyed by the source address (IPv4 mapped into IPv6), its clock is milliseconds since the server started, and `--trusted-source` addresses are passed to it as trusted.
- **Connection loop** (pull model): a FramebufferUpdateRequest is answered as soon as there are moves, damage, a size change, a cursor change the client can receive, or the Extended Key Event acknowledgement; otherwise the task waits for the hub to wake it. Incremental = 0 calls `on_full`; so does SetPixelFormat. A size change sends DesktopSize if the client listed it, else closes the connection. A cursor change sends a Cursor rectangle if the client listed Cursor, else nothing. Order inside an update: acknowledgement, DesktopSize, Cursor, CopyRect, Raw.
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
| `trusted_source_is_not_delayed` | Three failures from a trusted address, then no delay |
| `protocol_errors_in_the_handshake_are_not_failures` | Unknown version, other security type: closed, no delay afterwards |
| `early_disconnects_free_their_places` | Disconnect before reading, inside ProtocolVersion, inside a message after the handshake; both places of `max_clients = 2` usable again |
| `clients_beyond_the_limit_are_refused` | The third of two is closed before ProtocolVersion; a freed place is usable |
| `invalid_messages_close_the_connection` | Colour-map pixel format, EnableContinuousUpdates, SetEncodings over the limit, extended-form cut text |
| `a_client_that_never_reads_does_not_hold_up_the_others` | 1280×720; one client asks 50 times for the whole frame and reads nothing; another, in RGB565, still gets every frame right, and the source is never held up |

To check that the tests can fail, three deliberate errors were tried and then removed: not copying move destinations into the hub's frame (2 tests fail), no delay (2 fail), moves not passed to the connections' damage (4 fail).

## Choices the instruction left open

1. **Where the delay goes.** ProtocolVersion is sent at once; the delay comes before the next server bytes (the security types in 3.7 and 3.8, the type and challenge in 3.3). That is "the server must not send a challenge before `not_before`" (3.4) while clients see the server answer at once and do not time out on the TCP connection. Stage 6 check 1 can see the wait.
2. **What counts as a failed authentication.** `utsushi-rfb`'s `Status::Close` does not say why. A close after the client's bytes up to the response were read (at least 28 bytes: ProtocolVersion and response; 29 in 3.7 and 3.8) is a wrong response; a close before (unknown version, other security type) is not recorded. No change to `utsushi-rfb` was needed.
3. **Handshake read timeout**, 30 s per read, not counting the delay. Not in the instruction; without it a client that connects and sends nothing would hold one of the `max_clients` places for ever.
4. **The area of a FramebufferUpdateRequest is ignored**: the connection's damage covers the whole frame. This is right for clients that ask for the whole frame, as VNC viewers usually do; stage 6 will show whether Guacamole, noVNC and TigerVNC do.
5. **Cursor position** is only used for visibility in P1: a hidden pointer is sent as a 0×0 Cursor rectangle, and shown again with the last shape. The position itself would need the pointer-position pseudo-encoding, which is not in P1.
6. **Frames larger than 65535 pixels** in either direction are cropped to that size (RFB uses 16-bit sizes). Desktop duplication textures are at most 16384, so this should never happen.
7. **Moves for a client that did not list CopyRect** are sent as Raw rectangles of their destinations, from the same frame copy.
8. **Refused pixel format** (anything `PixelFormat::validate` refuses, including colour maps): the connection is closed (design §11: colour-map formats are refused).
9. **Extended Key Event** is accepted from the update after the one that carried the acknowledgement; a type 255 message that arrives before is invalid and closes, as 3.2 says.

## Notes

- `getrandom` failing to deliver a challenge closes that connection; it is not retried.
- A slow client delays only itself: its task blocks in `write_all`, while the hub keeps updating its damage, which is bounded (64 rectangles, 16 moves). Its memory is at most one update.
- Input buffering after the handshake is bounded by `MAX_CLIENT_MESSAGE` plus one read (64 KiB), because the parser never asks for more (P-3). Before authentication, at most 60 bytes plus an unfinished phase.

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
| `scripts/verify.sh`, whole workspace | 70 s; nothing new to prove, Kani builds the new crate without harnesses |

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

1. **Parallel guessing.** The delay is checked when a connection reaches the challenge. Several connections from one address opened at the same moment all pass the check before any of them fails, so an attacker gets up to `max_clients` guesses per delay instead of one. Serialising the challenges of one source would close this; it is not in 3.4. Should P1 do it, or is it for P6?
2. The commits of this branch are unsigned, because the container has no GPG secret key.
