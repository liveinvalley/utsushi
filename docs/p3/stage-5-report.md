# P3 stage 5 report: the real session list and the configuration file

Date: 2026-12-25. Branch: `p3/stage-5-windows`, pull request #63. Role: Implementer.

## Status

The exit criterion is met: the tests pass in the container, and the service tests pass in CI on Windows x64 and Arm64. The service logs of both were read.

**No approved text was changed.** The two cases in which the work had to stop did not occur: the runners let `TermService` be stopped, and the enumeration works without it.

## Done

- **The real session list**: `WTSGetActiveConsoleSessionId`, then `WTSEnumerateSessionsExW`, then `WTSQuerySessionInformationW`. A failed enumeration is `Err`; a failed query about one session is `Protocol::NotRead`.
- **`--config <path>`**, refused together with any of `--bind`, `--password-file`, `--name` and the other options of the old form. The old form still works. `--log` stays required.
- **The hold of a black first picture**, in the helper's publisher.
- **The reason of a failed start** is kept for each session.
- **Log lines** for what differs between two readings, for a held picture, and for the time of the readings.
- **[The procedure for stage 7](session-test-procedure.md)**, and the results in [os-constraints.md](../p2/os-constraints.md) §3.6 and §3.7.

## How the code is built

| Where | What |
|---|---|
| `os/sessions.rs` | The Windows calls and the freeing of what they return, nothing else |
| `sessions/list.rs` | From the values of Windows to `SessionInfo`, and the difference of two readings. No Windows code, tested on Linux |
| `sessions/failures.rs` | The reason of a failed start, by session. The supervisor tells of a failure only after the next reading, when other starts may have failed too |
| `os/supervisor.rs` | `read_sessions` and the log lines |
| `cli.rs`, `config.rs` | `--config`; the old options become a configuration with one listener |
| `pending.rs` (`utsushi-helper`) | What is not published yet, and the hold. **Every** publish goes through it, so a held picture has no other way out: not a new section, not a request for everything, not a tick |

## Tests

| Required | Test |
|---|---|
| `--config` alone; refused with each old option; `--log` required | `a_configuration_file`, `a_configuration_file_replaces_the_other_options` (`cli.rs`) |
| Values of Windows to `SessionInfo` | `each_value_of_windows`, `protocols`, `the_console_is_not_asked`, `users` (`list.rs`) |
| Difference of two readings | `differences`, `the_first_entry_of_an_id_counts` (`list.rs`) |
| Black first picture waits for the next, and comes with its changes | `a_black_first_picture_waits_for_the_next_one` (`pending.rs`) |
| It comes after 1 s | `…_is_published_after_a_second` (`pending.rs`) |
| Another picture is not held | `another_first_picture_is_not_held`, `a_black_picture_that_is_not_the_first_is_not_held` (`pending.rs`) |
| CI 1: P2's checks on `console` | `the_service_survives_its_helper` (`tests/service.rs`) |
| CI 2: the client of `rdp:active` gets the placeholder and stays connected | the same test |
| CI 3: the time of a reading | the same test; values below |
| CI 4: `console` shows a picture with `TermService` stopped | `the_console_is_shown_without_remote_desktop_services` |

Added: `the_console_goes_to_another_session_and_back` (`tests/sessions.rs`), for the limits of stage 4 below. The CI test also calls `WTSQuerySessionInformationW` for the console's session itself, because the service has no reason to on a runner.

### What CI showed

The times are from run 51855125126; the last run with code changes, 51856805859, gave the same picture (mean 0.31 and 0.33 ms, longest 0.82 and 0.92 ms).

Both runners list two sessions: session 0 (disconnected) and session 2 (the console, active, signed in).

| | x64 | Arm64 |
|---|---|---|
| Readings, `TermService` running | 24, none failed | 23, none failed |
| Time of a reading, mean | 0.39 ms | 0.35 ms |
| Longest (the first) | 0.98 ms | 0.93 ms |
| Readings, `TermService` stopped | 1, not failed | 23, none failed |
| Longest | 0.86 ms | 0.90 ms |

- **`TermService` stopped**: `Stop-Service -Force` stopped it and `UmRdpService`. The enumeration worked, and `console` showed a 1024×768 picture. Both services ran again afterwards, and the probe step after the test passed.
- **No black first picture came** on the runners (`black=false` each time), so the hold itself has run on Linux only.
- **`WTSQuerySessionInformationW` differs from its page**, which says that it fails while Remote Desktop Services is not running. With `TermService` stopped it gave 0 (console) for the console's session, on both. The code relies on neither: the console's session is not asked, and a failure is `NotRead`.
- **It is not in the times**: the service asks only for connected sessions other than the console's.

### Do the tests find mistakes?

34 mistakes were put into a copy of the code, one at a time. Each makes at least one test fail.

| Part | Mistakes |
|---|---|
| The list | State 4 is not disconnected; connected is taken for active; no console is a session; the console is asked; a disconnected session is asked; a failed query is `Unknown`; RDP is 1; user or domain is not folded; an empty name is a user; the last entry of an id counts; a session that is gone is not seen; a change is not seen; the list has the console's session only |
| Failures | One reason for all sessions; a reason is kept too long; a start keeps the old session; a repeated failure is always news |
| Command line and file | `--config` passes with an old option; `--log` is optional; another `monitor` is accepted; a warning only for the first listener |
| The hold | No hold; every first picture is held; it lasts 2 s; it never ends by time; a change does not end it; a whole picture does not end it; each new duplication restarts it; a request lets it out; only the change is published; what is pending is cleared before it is published; alpha counts as colour; a patch that does not fit is ignored |

One planned mistake did not build, and another took its place. Some rows stand for more than one mistake.

## The limits of stage 4, with the real list

- **The record of what is held is no longer lost** when the console leaves a session: the session stays in the list, so its entry stays. If its helper dies with a key held, the next one releases it.
- **The placeholder at a change of the console**: gone if one reading goes straight from the old session to the new one. It is still seen, for up to about a second, if a reading falls into the time in which Windows names no console session (`0xFFFFFFFF`).
- **New**: a session whose helper has not drawn yet is black until it has (stage 4, reading 1). With a black first picture this can take the second of the hold longer.

## Readings

Where the specification says nothing, or leaves a choice:

1. **No user names in the log**, only `signed_in=true` or `false`.
2. **No values of the configuration file in the log**: `listening` names only the listener; its address is gone, and so are the address and `max_clients` from `connection refused: too many clients`.
3. **An empty user name is nobody**, like a null pointer: the page does not say which of the two it gives.
4. **The hold ends** with the next picture, or after 1 s. Its end is looked for at each tick, so it can last up to about 1.25 s. A change of size is sent at once, also during a hold.
5. **A duplication that is created again during a hold** and is black again does not prolong it. A GDI picture is never held, and ends a hold.
6. **`StopCapture` during a hold** does not end it: the picture is published when its second is over.
7. **A failure of the enumeration is logged once** for each run of the same error, and once more when the list can be read again.
8. **A failed start without a call of its own** gets a reason in words: `not tried, because the session list could not be read`, or `… the session is signing out`.

## Differences from before

- `console session console=… previous=…` replaces `following the console session`.
- A change is no longer lost when the helper cannot get the frame's mutex in time: it stays pending for the next publish.
- `tracing` and `utsushi-fb` are dependencies of `utsushi-helper` on every platform now, for the tests of `pending.rs` on Linux.

## Known limits

- **`monitor`**: only `"all"` is accepted; another value is refused at the start, naming the listener. `"all"` still shows the primary output only, until stage 6.
- **The time of the calls has no bound** in the documentation. The times above are for two sessions.

## Hardware only

Not covered by the container or CI, for stage 7:

- a second real session: its helper, its line in the list, its protocol, its user name in `rdp:user`;
- a failed query about one session, and a session that lives for a second (check 12);
- moves between real sessions, and the release at a move;
- the black first picture on a real GPU (check 6);
- the time of a reading with more sessions.

Points about the procedure:

- **On B, RDP is used as a second user.** With the same user the session itself goes from the console to RDP (P0, A), so a `follow` listener would stay on the same session, and check 2 would show no move.
- **Check 14 needs Network Level Authentication off.** The page of the WMI class says that window stations not associated with the console cannot use it, so the procedure also gives the way by the settings dialog. The commands of the procedure have not been run.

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

All pass in the container.

## Dependencies

None new.

## Open questions (Owner)

None.

The commits are unsigned, as before (no GPG key in the container).
