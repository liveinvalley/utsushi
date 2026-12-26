# P3 report: fixes and proofs before the hardware tests

Date: 2026-12-26. Role: Implementer. This is the work between stages 6 and 7 ([instruction](../instructions/p3.md)), in three pull requests: the text of the supervisor came after the other proofs. This report covers all of them.

## Status

| Part | Branch | State |
|---|---|---|
| Pull request 1: five fixes | `p3/stage-6b-fixes` | Merged, pull request #65 |
| Pull request 2: the five items that change running code, and the text of `Exited` | `p3/stage-6b-proofs` | Merged, pull request #67 |
| The stronger text of the supervisor | `p3/stage-6b-supervisor` | Done, pull request #68. It changes no code that runs |

Stage 7 can start: pull request 2 is merged, and it does not wait for the supervisor's text (Owner, 2026-12-26).

No proof escape was added. Pull request 1 changed no approved text. Pull request 2 adds to approved text, as the Owner approved on 2026-12-26 ([specifications](specifications.md) §10). The supervisor's text adds to approved text, and changes one point of it, as the Owner approved on the same day (§11).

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

## Pull request 2: proofs

One commit for each item. "Item" is the row in the table of the instruction.

| Item | Property | Verified code | What runs it now |
|---|---|---|---|
| 1, `run_reader` | C-4 | `utsushi-ipc`, `control/stream.rs`: `Incoming` | `helper/wire.rs`, in the service and in the helper |
| 2, the delay | D-4 | `utsushi-rfb`, `guess.rs`: `Guesses` | `net/server.rs`, `net/handshake.rs` |
| 3, `Bindings` | S-4 | `utsushi-session`, `listeners.rs`: `Listeners` | `sessions/bindings.rs`, `sessions/supervised.rs` |
| 5, `collect_locked` | L-10 | `utsushi-os`, `service/section.rs`, `service/shown.rs` | `helper/source.rs` |
| 6, `Exited` | — | Comments only | — |
| 7, `fold_name` | none | `utsushi-session`, `folded.rs`; `fold.rs` is not verified | `config.rs`, `sessions/list.rs` |

### What changes when it runs

- **Items 1, 2, 3 and 7**: nothing is meant to change for a client.
- **Item 5**: the log says `its mutex was abandoned` or `the wait for its mutex failed`. Both still end the helper. The procedure's check 7 names the new line.

### What the proofs do not cover

The callers in `utsushi` are not verified. The new types ask nothing of them but `wf`, which every value has. What is left to the callers:

- **Item 1**: that every read is given to `receive`, whole and in order.
- **Item 2**: that no challenge is sent without a turn, and that the result is reported. A turn that is dropped is given back.
- **Item 3**: that the screens belong to the entries of the registry, and that the moved clients are woken.
- **Item 2, order**: the gates stay, so that the connections of one source get their turns as they came. The property does not need them.
- **Item 7**: `Folded::new` is `str::to_lowercase`, which Verus does not know. A test covers every character there is, alone and between others.

### Do the checks find mistakes?

- **Proofs**: 12 wrong versions of the verified code all fail verification.
- **Callers**: 18 single steps were changed in a copy. The tests found 12. Four of the other six showed missing tests: three about the reader loop (a pipe that closes in a message, a refused message, an interrupted read), one about a success after failures. These tests were added and find them now.
- **Not found by any test, two**: without the gates only the order of connections is lost; a screen that is kept after its session has ended costs memory and is never shown.

### Proofs near the limit

The first run in CI failed where the container passed: `service_payload_decode` (`control/decode.rs`), not changed itself, went over the resource limit. Two of its branches are functions of their own now. All four crates were then checked with 40 % of the default limit. Two older lemmas of `decode.rs` do not pass there, nor at 80 %: `lemma_cursor_shape_payload` and `lemma_section_payload`. Each is a query of its own, so other code does not disturb it, but a new version of Verus may.

### Functions with loops

They stay in `verus!`, since the attribute form does not take them (ADR-018): `Incoming::receive`, `Listeners::tell`, `make` and `arrivals`, `holds`, and `Guesses::end` and `is_open`. `Incoming::new` has no loop; it is there for its ghost fields. The methods of the traits `PipeMessage` and `Deliver` stand with their `spec fn`s.

### What CI showed for pull request 2

Run 51894132242: all five jobs green. The service logs of both runners were read:

- **The helper killed by the test and the frozen helper** gave the same lines as before: `code=0x1` and a new helper after about 1 s; one fault, `Stalled`, and a new helper after about 2 s.
- **The end**: the last helper exits 104 to 125 ms after `stopping`, with code 0.
- **`the section cannot be read`** appears in no log: the killed helper was again not writing a picture. So the new lines of item 5 have been seen only in the tests.
- **Item 3**: only the console session exists there. No binding moved between two sessions in the service; the tests with a fake helper cover that.

### Not verified

- Nothing of pull request 2 has run on a real machine; stage 7 does that.
- A failed wait for the mutex has only been seen in the tests.

## The stronger text of the supervisor

Two promises that only the property tests carried are proved now, in `utsushi-os` ([specifications](specifications.md) §11):

- A slot, and so its back-off, is kept as long as its session is in the list.
- No more starts are said to have failed in a turn than calls failed in it. The Owner asked for this one too.

**No code that runs changed.** The changes are contracts, lemmas and ghost arguments. The procedure for the hardware tests stays as it is.

**Changed in approved text**: a call of a start that fails now adds one to the ghost number `refused`; before, it left `World` as it was.

### Does the text find the mistakes?

- **Proved from the contract alone**, for a session that waits for its start: its delay of 8 s is not back at 1 s within 60 s without a report; without a failed call and a report its delay does not grow; no helper runs before the start was due.
- **Control**: with one failed call allowed, the second of these cannot be proved, as it should be.
- **The tests find a false failed start too**: a supervisor that sometimes does not try fails all 4 property tests. One that never tries fails 3; the fourth did not end within 110 s.

### What CI showed for the supervisor

Run 51905924082: all five jobs green. The service logs of both runners were read. They show the behaviour of before, and the back-off that is now proved: after the killed helper a new one in about 1 s, after the frozen one in about 2 s, with 4 s announced for the next. The last helper exits 104 ms after `stopping`, with code 0.

### What it does not say

- To which session a failed call belongs: a start that really failed in one session lets the text accept a false failure in another, in the same turn.
- What the follower of a new slot was told in its first turn.
- Anything about a session that leaves the list, even for one reading. Its restart state may end then, which is meant.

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
