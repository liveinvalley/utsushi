# P2 stage 3 report: the two ends, platform-independent

Date: 2026-12-24. Branch: `p2/stage-3-ends`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: tests pass in the container and in CI (pull request #30).

## Done

All of it lives in the new module `utsushi::helper` (`crates/utsushi/src/helper/`), which has no Windows code and keeps the crate's `#![forbid(unsafe_code)]`.

- **`SectionSource`** (`source.rs`): P1's `FrameSource`, written against `wait` of §3.4. It follows one helper after another.
  - On `Resized` it checks the size (1..=16384), creates a section, writes its header with `SectionReader::new` and puts `Section` into the slot.
  - On the frame signal it collects under the mutex and returns the damage as a `Frame` event (`Full` becomes one rectangle of the frame).
  - A new section is shown from its first publish on: `SizeChanged` if its size differs from the shown one, otherwise the whole frame as damage. Until then, and between two helpers, the last picture stays.
  - `CursorShape` and `CursorPos` become events; `Log` and `Error` go to the service's log; `Hello` with another codec version, or a size out of range, ends the helper.
- **`PipeSink`** (`sink.rs`): P1's `InputSink`, written against `send`. It sends `Key`, `Pointer` and `ConnectionClosed`, plus `StartCapture` for the first connection and `StopCapture` after the last. If a helper ends while a key or button is held, the next helper gets `ReleaseAll`. A full queue ends the helper (rule 3).
- **The queues** (`queue.rs`): `Outbox` (bounded queue plus slot, drained slot first; producers never wait) and `Inbox` (what `wait` returns: the end, then messages, then the frame signal).
- **The reader and writer threads** (`wire.rs`): `run_reader` and `run_writer`, generic over `Read` and `Write` and over the message direction, so the tests' fake helper runs the same code at the other end.
- **The link** (`link.rs`): the traits that stage 4 implements over the real handles (`HelperLink`, `SectionHandle`, `Helpers`, `Terminate`), plus `Sender` and the `Heartbeat` that the reader fills for the watchdog.
- **The watchdog's decision** (`watchdog.rs`): `Watchdog::on_ping(hello, counter) -> Verdict`, counted in pings.
- **The console-following state machine** (`follow.rs`): `Follower::handle(now, input) -> Vec<Action>`, as specifications §6.

## Tests

Each item of the instruction's test list, and where it is:

| Instruction | Test | Where |
|---|---|---|
| Fake helper; P1's test client checks its frame after every update | `the_client_follows_the_fake_helper`: 60 random publishes (repaints and scrolls turned into damage), each checked; the cursor; input from the client reaching the helper as sent; `StartCapture`, `ConnectionClosed`, `StopCapture` | `tests/helper.rs` |
| Trace of the model over real pipes | `the_model_trace_ends_without_a_stuck_thread`: 24 cursor shapes of 256 KiB (4 times the pipe's 64 KiB) and 6 size changes from the helper, while the service sends pings every 100 ms, input in bursts and `Section`. Every thread ends after the pipes close; no `send` took 100 ms; the watchdog never found a stall | `tests/pipes.rs` |
| A peer that stops reading gives "terminate" | `a_peer_that_stops_reading_is_terminated_not_waited_for`: 10 000 key events into a pipe nobody reads. `QueueFull` exactly once; no call took 100 ms | `tests/pipes.rs` |
| Watchdog: a stopped counter after 5 pings, an advancing one never, no `Hello` | 4 unit tests, 2 property tests | `src/helper/watchdog.rs` |
| Size change | `a_size_change_gives_a_new_section`: three changes, one to the same size; each generation one higher | `tests/helper.rs` |
| The "everything" flag | `a_full_damage_list_sends_everything`: 64 rectangles still come as a list; 65 come as the whole frame | `tests/helper.rs` |
| A helper that dies mid-write | `a_helper_that_dies_mid_write_leaves_the_connection`: garbage pixels and a damage entry over them, then the abandoned mutex. Nothing reaches the client; the next helper gets `ReleaseAll` (a key was held) and `StartCapture`; after its first publish the frame is right. Then a clean exit and a helper of another size | `tests/helper.rs` |
| State machine: never two helpers; one in the console session after 60 s of quiet; logoff does not raise the back-off | `one_helper_in_the_console_session`, `an_exit_after_logoff_does_not_raise_the_back_off` (property tests over random sequences of console changes, logoffs, crashes, failed starts, faults, late exits and waits) | `src/helper/follow.rs` |
| One unit test per row of the back-off table | `row_*` (6 tests) and 2 more on the console | `src/helper/follow.rs` |

Also tested: `a_bad_size_or_codec_version_ends_the_helper`, and the queues' order and closing (3 unit tests).

The stand-in for `WAIT_ABANDONED` is a flag beside the fake section's lock: `SectionHandle::locked` returns `None`, as the real one will on `WAIT_ABANDONED`.

The pipe tests passed 15 runs out of 15 in the container.

## Readings

Places where the instruction left the code a choice.

1. **The frame before the first helper** is black, of a size the caller gives to `SectionSource::new`. P3 brings the placeholder frame.
2. **A new section is shown from its first publish on**, recognised by a sequence number that is not 0. The service never writes that field, a new section starts at 0, and each publish advances it. A frame signal left over from the previous section collects nothing visible. It does clear the flag, but the helper's first publish into a section sets the flag again. So the client never sees the black content of an unpublished section.
3. **`wait` returns the end before queued messages.** After the helper has ended, its messages and its section are of no use, and the section is not to be read (the content is discarded, §3.2).
4. **An abandoned mutex counts as the helper's end** for `SectionSource`: the section is not collected and the link is dropped. The process handle remains what decides the death for the supervisor (§3.2).
5. **Queue sizes:** `OUTBOX_CAPACITY` 1024 messages to the helper, `INBOX_CAPACITY` 256 from it. The helper's own queues are stage 4's.
6. **A `Section` replaced in the slot** before the writer sent it: its handle in the helper's process is passed to `HelperLink::close_remote`, so that stage 4 can close it (`DuplicateHandle` with `DUPLICATE_CLOSE_SOURCE`).
7. **A size out of range and another codec version** end the helper with `Fault::Invalid`, which counts toward the back-off.
8. **"A session that has ended"** is read as: when the exit arrives, the console session is no longer the helper's session. Stage 4 therefore sends `Input::Console` with a fresh `WTSGetActiveConsoleSessionId` right before every `Exited` and `StartFailed`. Without that, an exit seen before its notification would count.
9. **The watchdog** checks `Hello` at the 5th ping. A counter that has not arrived yet counts as not advanced.
10. **`ReleaseAll`**: what is held is forgotten when a helper ends. Input that arrives before the next helper starts is dropped, so a key pressed in that gap never reaches a helper and needs no release.
11. **"Does not raise the back-off"** is tested as "the delay is not higher afterwards". An exit after a logoff of a helper that has run 60 s lowers it to 1 s, because the 60 s row of the table applies as well. The first CI run found this case: the property test had asserted an unchanged delay.
12. **Service-to-helper messages are at most 25 bytes**, so in the trace test the service's direction fills its pipe with many small messages rather than one large one.

## Changes outside the new module

- **`InputSink::connection_opened`** (P1 networking): a new method with an empty default body. `serve` calls it once a connection has passed the handshake, before any other call for it. `PipeSink` needs it to send `StartCapture` (§3.2); no other `InputSink` call happens at that point. No formal text changes.
- Test support: `Model::new`, `paint` and `copy` are now `pub`, and `start_with` starts a server with a given sink.
- `docs/p2/stage-2-report.md`: the visibility change of `FrameRef::prove_valid` is marked approved by the Owner (open question 1 of stage 2).

No formal text of P1 or P2 changed, and `utsushi-ipc` is unchanged.

## For stage 4

- Implement `HelperLink`, `SectionHandle`, `Helpers` and `Terminate` over the real handles. `Inbox` can be reused, with a thread or a `WaitForMultipleObjects` for the frame event and the process handle.
- The reader thread's result: `Flooded` gives `Fault::QueueFull`, and `Invalid` and `Truncated` give `Fault::Invalid`. Each is passed to `Terminate` and to the `Follower`.
- Drive `Watchdog` once a second, and `Follower` with `Input::Console` before every exit (reading 8).
- Call `PipeSink::attach` for each new helper and `detach` at its end.
- §3.6's line on black first pictures needs to know when the duplication is recreated, which only the helper knows. It is left to stage 4.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
cargo check -p utsushi --tests --target x86_64-pc-windows-msvc
```

All pass in the devcontainer. `scripts/verify.sh` is unaffected: no Verus-checked crate changed.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `utsushi-ipc` | dependency of `utsushi` | path | the section and the codec |
| `proptest` | dev-dependency of `utsushi` | 1 | the property tests of the state machine and the watchdog (already in P1's list) |

No new external crate. `cargo deny check` passes.

## Open questions (Owner)

1. ~~`InputSink::connection_opened` is a new method on a P1 trait (above).~~ Approved by the Owner: the method stays, with its default body.
2. ~~The commits of this branch are unsigned, as before (no GPG key in the container).~~ Accepted by the Owner.
