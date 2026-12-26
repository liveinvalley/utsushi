# P3 report: fixes and proofs before the hardware tests

Date: 2026-12-26. Role: Implementer. This is the work between stages 6 and 7 ([instruction](../instructions/p3.md)), in two pull requests. This report covers both.

## Status

| Part | Branch | State |
|---|---|---|
| Pull request 1: five fixes | `p3/stage-6b-fixes` | Done, pull request #65. CI is green, both Windows jobs too |
| Pull request 2: proofs | — | Not started |

Stage 7 can start once pull request 1 is merged.

No approved text changed, and no proof escape was added.

## Pull request 1: fixes

All five findings were still in the code after stage 6. None was seen on hardware; the tests below provoke each of them.

| # | Fix | Test that fails without it | Runs on |
|---|---|---|---|
| 1 | `SectionSource::on_frame` ends the helper (`Fault::NoSection`) when the section could not be collected from | `a_failed_wait_for_the_mutex_ends_the_helper` (`utsushi/tests/helper.rs`) | all |
| 2 | Without the watchdog thread no helper is started, and the service stops as a failure, with the reason in the log | `without_a_watchdog_the_service_stops_as_a_failure` (`os/supervisor.rs`) | Windows |
| 3 | The end of the helper waits until the injection thread has carried out `End`, for 1.5 s at most; if the queue is full, `End` waits for a place within that time | `end_waits_for_the_releases`, `end_gets_into_a_full_queue`, `end_does_not_wait_for_ever` (`utsushi-helper/src/input_queue.rs`) | all |
| 4 | A failed authentication is recorded before its answer is sent | `a_guess_counts_although_its_answer_cannot_be_sent` (`net/handshake.rs`) | all |
| 5 | The outbox is closed if the waiter thread cannot be started | `a_thread_that_cannot_start_leaves_no_other` (`os/link.rs`), for each of the three threads | Windows |

### Do the tests find the mistakes?

Each fix was taken out of a copy of the code. For 1, 3 and 4 the tests named above failed in the container. For 2 and 5 see "What CI showed".

The tests of 3 are about the queue. That `main` calls it is not covered by a test that fails without it: the service test in CI now stops the service while a client holds Shift, and Shift goes up, but a wait of 100 ms was enough for that before too.

### An abandoned mutex (fix 1)

`on_frame` cannot tell an abandoned mutex from a failed wait, so both end the helper. For an abandoned one this does no harm:

- **The process has exited**: `TerminateProcess` fails, and that is ignored, as everywhere in the service.
- **`Event::Fault` before `Event::Exited`**: the follower goes to `Stopping`, and the exit is counted as it would have been. **After it, or while the service stops**: the supervisor ignores it.
- **The service ended the helper itself** (watchdog, full queue): only the first fault is reported.
- **A thread of the helper died with the mutex, and the process lives**: then ending it is what is wanted.

What changes is the log. A helper that dies while it writes a picture now also gives `ending the helper … fault=NoSection` and, from the supervisor, `terminating the helper`. The procedure says so at check 7. Pull request 2 (L-10) lets the two cases be told apart.

### Readings

1. **The limit of fix 3** is 1.5 s for the releases and 0.1 s for the last log lines, together below the 2 s of `SHUTDOWN_WAIT`. The compiler checks that. The 0.1 s are not new: they are the old wait, now only for the log.
2. **Only the helper's main thread waits**, and only at its end, when it reads the pipe no more. So the rule that the reader never waits on the injection thread holds until then.
3. **Fix 2 stops before the first helper is started.** The listeners are open by then, so a client may be connected for a moment.

### Known limits

- **A release that Windows refuses at the end** is not tried again: `End` counts as carried out after one try. The retry every second (instruction §3.5) needs a helper that goes on.
- **If the injection thread hangs** for longer than 1.5 s, the helper ends without the releases and logs `ending without the releases`.

### Changes beside the fixes

- `InputThread` is now the function `input::spawn` and the type `InputQueue`, in a module without Windows code, so that the queue is tested on Linux.
- `handshake::run` takes any stream, and `Shared::new` is a function of its own, for the test of fix 4.
- The fake helper of the tests keeps only the first fault, as `WinTerminate` does.
- New log lines: `the section cannot be read: …` in the place of `section mutex abandoned`; `ending without the releases: …`. The failure of the watchdog thread is logged as `stopped: watchdog thread: …`.

### What CI showed

**The fixes** (run 51885412509): all five jobs green. The service logs of both runners were read:

- **The end of the helper** takes as long as before: it exits 104 to 124 ms after `stopping`, with code 0, and Shift, held when the service stopped, goes up. `ending without the releases` did not appear.
- **The helper killed by the test** was not writing a picture: no `the section cannot be read` in any log. So fix 1 has run in the tests on Linux and Windows, but not in the service.
- **The frozen helper** gave one fault, `Stalled`, as before.

**Without fixes 2 and 5** (run 51885425549, on a branch that is deleted now): both tests fail, on x64 and on Arm64, for the reason they are meant to: no failure is reported, and the pipe to the helper is still open after 5 s.

### Not verified

- None of the five situations has been seen on a real machine.
- Whether `WaitForSingleObject` can fail on a mutex that this service made and still has open: the page names no cause. Fix 1 does not depend on it.

## Dependencies

None new.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo clippy --workspace --all-targets --target aarch64-pc-windows-msvc -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
scripts/verify.sh
```

All pass in the container.

The commits are unsigned, as before (no GPG key in the container).
