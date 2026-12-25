# P3 stage 3 report: `utsushi-os` for several helpers

Date: 2026-12-25. Branch: `p3/stage-3-supervisor`. Role: Implementer.

## Status

Exit criterion: `scripts/verify.sh` and `cargo test` pass in the container and in CI. Both pass in the container; CI runs on the pull request, with P2's service tests on Windows x64 and Arm64.

**Approved text changed in four places**, with the Owner's approval of 2026-12-25 (next section). Everything else is as approved in stage 1.

## Changes of the approved text

| Where | Change | Without it |
|---|---|---|
| `over` | *Added* `s.stop_at is Some` | No body of `step` meets the text |
| `following`, `SupervisorView::beyond` | A session of the list without a slot must have been over the limit in the last reading that did not fail, and all 16 slots are in use or the last reading failed | No body of `step` meets the text |
| `due`, `wait` | If `due` returns `true`, the supervisor's time is the time of the world, and `wait` requires that | No body of `wait` meets the text |
| `start` | *Added*: every process that existed before is unchanged | Provable, but with a second private function that says it. An improvement, not a repair |

The counterexamples, each proved with Verus in a copy:

1. **`over`**: no helper runs, because the service waits to start one again. From its state alone, `step` cannot tell this from a service that has to stop and has no helper left, and for the second the only allowed answer is `false`. So the service would have ended during a back-off.
2. **`following`**: 16 slots are in use and a 17th session waits. A helper exits whose session has gone, and the reading of that turn fails. Its slot is free, so the limit is no longer used up; but without a reading, the waiting session cannot get the slot. No state fits both the case that session 17 waits and the case that session 18 does.
3. **`wait`**: after a reading that failed, a wake-up may already be past. How long to wait then depends on the time, which `wait` did not know: no answer is right both at time 100 and at time 200.

Taking any one of the changes out again makes the proof of this code fail. Where the reading worked, the new `following` says at least what the approved one said (proved).

## Done

- **L-4, L-5 and L-8 for several sessions, and H-1 with refused releases, are proved.** L-1 to L-3, L-6, L-7, L-9 and L-10 stay proved. `utsushi-os` has 358 items without an error, no proof escape.
- **The resource limit**: the modules of this stage (244 items) pass at 30 % of the default, not at 20 %. P2 needed 40 % for the whole crate.
- **The new text is in the place of P2's**; `service/several/` and `helper/refused.rs` are gone, `compare.rs` with them.
- **`proofs-pending-modules`** names `helper::outputs` only (stage 6). CI proves everything else.
- **The callers** are adapted: the service, the helper and their tests.
- **The helper's summary line** has `refused_inputs` (what Windows did not take, refused retries included) and `retried_releases`. It is also written when nothing is captured, if one of the two is not 0.

### The move of the text

A script compared the text of commit `8e34317` with the present one, token by token, without comments and layout: each type, constant, trait, `open spec fn`, lemma statement and contract.

| File in stage 1 | Now in | Items the same | Different |
|---|---|---|---|
| `several/os.rs` | `service/os.rs` | 43 | 0 |
| `several/spawn.rs` | `service/spawn.rs` | 4 | 0 |
| `several/supervisor.rs` | `service/supervisor.rs` | 24 | 7: the five functions above, `SupervisorView`, and the private fields of `Supervisor` |
| `helper/refused.rs` | `helper/input.rs` | 32 | 2: the private fields of `Injector`, and the placeholder `Known` for them |
| `service/follower.rs` | the same | 70 | 0 |

## How the code is built

- **`service/supervisor.rs`** holds the approved text, **`service/supervisor/turn.rs`** the private parts of one turn, with their loops in `verus!` (ADR-018).
- **One turn**: read the list, tell every slot, drop the slots of sessions that are gone, add the new sessions, publish the reading, start what is asked for. A start that failed is told to its follower after the next reading, so that `reading` is never used twice.
- **The supervisor waits for no helper**, and its thread alone calls `CreateProcessAsUserW`.
- **Refused releases** are a list in the `Injector`. Every message, `retry` and `end` try it first. An item that is pressed again leaves the list, so it is not released under the user's finger.
- **The helper retries every second** while the list is not empty. Before each try the thread attaches to the current desktop, so a release refused on one desktop goes through after the switch.
- Added for the callers: `Injector::retries`, the number of releases left, for the count. Proved to be 0 exactly if none is left.

## Until stage 5: a list with one session

The service still has one frame hub and one input queue, for one helper. So `read_sessions` in `crates/utsushi/src/os/supervisor.rs` gives a list with **the console's session only**, and an empty list while the helper of another session still runs. A helper that the console left is ended, and the next one starts after its exit, exactly as in P2.

Stage 5 replaces this by `WTSEnumerateSessionsExW`. `publish` does nothing until the registry is connected.

## Tests

| What | Tests |
|---|---|
| The supervisor, on a fake Windows that fails, crashes, stalls and loses notifications at random | `one_helper_in_each_session` (4 sessions), `no_more_helpers_than_the_limit` (20 sessions) |
| The delay of one session after exits in another | `an_exit_elsewhere_leaves_the_delay` |
| The ids are used up while a helper runs | `no_ids_left` |
| Refused releases | 3 new unit tests of the `Injector`, and `what_was_refused_is_released_in_the_end` with the service's own sink |
| P2's `Follower` | unchanged, pass |

The first two check, for any sequence of events: never two helpers in a session, never more than 16, no start outside the list or after a failed reading, no start during a back-off, a reading every second, each successful reading published, and all helpers ended within 2 s of the stop. After 60 s of quiet, each session has exactly one helper.

They also ran once with 250,000 cases each, without a failure.

**The property tests carry one promise alone.** The formal text does not say that a slot is kept from one turn to the next: a supervisor that forgets every slot without a helper, and so its back-off, passes the proof (tried). The tests find it.

**Do the tests find mistakes?** 9 mistakes were put into a copy of the code, one at a time: the back-off forgotten, a wait that is already over, a service that ends without a helper, a limit of 17, a reading not published, the helper of a gone session not ended, an exit told to every session, no retry before an input, a pressed item left in the list. Each made at least one test fail.

## Differences from P2

- **The log**: the lines on sign-outs name the session. `the console session is signing out …` is now `the session is signing out …`, and `the last exits do not count` no longer mentions the console. The P2 test procedure quotes the first line as it was.
- **A new line**, `the session has signed out`.

## Known limits

- **A helper that dies with refused releases left** takes its list with it. The service's `ReleaseAll` to the next helper covers what the *service* believes is down, and it believes these are up.
- **The reason of a failed start** is one text in `WinOs`. With several sessions it has to be kept for each (stage 5).

## Hardware only

Not covered by the container or CI, for stage 7:

- two helpers in two real sessions; CI has only the console's;
- a release that Windows really refuses, and its retry after the desktop switch.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
scripts/verify.sh
```

All pass in the container; `scripts/verify.sh` takes about a minute. The long random test: `PROPTEST_CASES=250000 cargo test --release -p utsushi-os --lib supervisor`, 41 s.

## Dependencies

None new.

## Open questions (Owner)

None.

The commits are unsigned, as before (no GPG key in the container).
