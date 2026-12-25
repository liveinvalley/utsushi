# P3 stage 4 report: several listeners on several sessions

Date: 2026-12-25. Branch: `p3/stage-4-listeners`. Role: Implementer.

## Status

Exit criterion: the tests pass in the container and in CI. They pass in the container; CI runs on the pull request, with P2's service tests on Windows x64 and Arm64.

**No approved text was changed.** The product still serves one listener on the console's session, until `--config` and the real session list come in stage 5.

## Done

- **Each session** has its own frame hub, input sink and record of what is held (H-1).
- **Each listener** of the configuration has its own binding, password, `max_clients`, `trusted_sources` and desktop name. Every change of the registry evaluates all bindings again.
- **A connection moves** when its listener's binding changes, in the order of §3.3. Its id and its log span stay the same.
- **The placeholder** is `placeholder` in `utsushi-fb`: one colour and a fixed mark, a crossed-out monitor. Its contract gives every byte of the frame, and is proved.
- **`StartCapture` and `StopCapture`** follow the number of connections bound to the session, over all listeners.
- **Listening starts after the first successful reading.** The addresses are reserved before, so one that is in use still stops the service at its start.
- **New log lines**: `binding changed` (listener, old and new session, the selector's kind and its place in the list) and `moved` (old and new session, in the span of the connection).
- **`os/`** is only wired to the new structure. There are no new Windows calls.

## How the code is built

| Where | What |
|---|---|
| `sessions/bindings.rs` | The registry and the bindings, under one lock. One function changes the registry, and it tells every binding before it lets go of the lock |
| `sessions/supervised.rs` | The supervisor's side: from readings and helpers to hubs and sinks. A session here is an entry of the registry, by its key, because Windows uses session ids again |
| `sessions/listeners.rs` | The TCP listeners, one source of connection ids for all, and the summary lines |
| `net/seat.rs` | A connection's place at one session or at the placeholder. Dropping it releases what the connection holds, then leaves the hub |
| `helper/watchdog.rs` | `Watched`: one watchdog thread for all helpers. Its lock is not held while it sends or ends a helper |

- **The preconditions of `Binding` and `Registry`**, which the compiler does not check, rest on two facts: the registry changes in one function only, and a connection is counted by a value that uncounts it when dropped, also by a panic.
- **A move drops the old seat, then takes the new one.** So a connection never waits on two hubs, and `ConnectionClosed` always comes first.
- **A client that does not read** is moved too: the release in the old session does not wait until the client has taken its update. The rest of the move follows when it has.
- **`placeholder::draw` stays in `verus!`** because of its loops (ADR-018). The other new functions of `utsushi-fb` use the attribute form.

## Tests

On Linux, with fake helpers, in `crates/utsushi/tests/sessions.rs` unless another place is named:

| Required | Test |
|---|---|
| Two listeners on two sessions | `each_listener_shows_its_own_session` |
| `follow`, there and back, with a change of size | `follow_moves_the_clients_there_and_back` |
| A move releases only what the connection held | `a_move_releases_only_what_the_connection_held`; with the helper's own `Injector`: `a_move_releases_what_the_connection_held` (`utsushi-helper`) |
| No session matches | `without_a_session_the_placeholder_is_shown` |
| `on_connect` | `on_connect_keeps_the_session_until_it_ends` |
| A helper hangs with the mutex | `a_helper_that_hangs_stops_nobody_else` |
| A client without DesktopSize | `a_client_without_desktop_size_is_closed_only_by_another_size` |

Added, each for a way to fail that the required ones do not reach:

- `a_client_that_does_not_read_is_moved_too`
- `a_new_session_with_an_old_id_starts_afresh`: no key, picture or cursor of the old session
- `nobody_listens_before_the_first_reading`
- `a_move_leaves_before_it_arrives` (`tests/net.rs`): the order of a move, and a panic after it
- `the_thread_of_a_session_ends_with_it` (`tests/hub_threads.rs`)

"After every update" allows one exception: an update sent for something else, such as the cursor, may still show the screen from before the last change. The tests accept these two pictures and no other.

**Do the tests find mistakes?** 21 mistakes were put into a copy of the code, one at a time. Each now makes at least one test fail:

| Mistake | Found by (one of the tests) |
|---|---|
| A change of the binding wakes nobody | `follow_moves_…` |
| The new place is taken before the old one is left | `a_move_leaves_…` |
| The old session is not told of a move | `a_move_releases_only_…` |
| The old cursor stays | `follow_moves_…` |
| No DesktopSize after a move | `follow_moves_…` |
| A client without DesktopSize is not closed | `a_client_without_…` |
| A session without a picture is shown as it is | `a_client_without_…` |
| A hub says it has a picture before it has one | `a_client_without_…` |
| The placeholder is always 1024×768 | `without_a_session_…` |
| A move to the placeholder does not happen | `without_a_session_…` |
| `StartCapture` for each connection | `each_listener_…` |
| Connection ids count per listener | `a_move_releases_only_…` |
| A client that left is still counted | `on_connect_…` |
| Listening before the first reading | `nobody_listens_…` |
| The watchdog ends every helper if one hangs | `a_helper_that_hangs_…` |
| One lock for the frame threads of all sessions | `a_helper_that_hangs_…` |
| The exit of a helper is not told to the sink | `a_helper_that_hangs_…` |
| A sign-out does not end the session | `a_new_session_…` |
| What was held goes to the next session with the id | `a_new_session_…` |
| The frame thread of a session is kept | `the_thread_of_a_session_…` |
| A slow client is not moved until it has read | `a_client_that_does_not_read_…` |

The exit that is not told to the sink was missed at first. `a_helper_that_hangs_…` now also presses a key while no helper runs, and finds it.

`sessions.rs` was run 100 times, five at a time, without a failure, to look for tests that depend on timing. Earlier runs had found three such tests, and they were repaired.

**A test of P1 failed once** in the container, while other checks ran beside it: `one_failure_delays_about_one_second` measured 794 ms. The server counts the delay from the failure, the test from its next connection, so the test measures too little if its client is late. The code of the delay is unchanged. This test and its neighbour for two failures now take the least delay from before the first failure. The failure did not come again under load, neither with the old code nor with the new, so this cause is concluded from the code and not observed.

## Readings

Where the specification says nothing, or leaves a choice:

1. **A session whose helper has not drawn yet** is shown as a black frame in the size that the listener showed last (1024×768 at first). So a client without DesktopSize is not closed for a size that is not real. Input goes to the session, as in P2.
2. **"The last frame shown"**, for the size of the placeholder, is the last frame of a session that the listener sent or announced to any of its clients, in `ServerInit` too.
3. **DesktopSize is sent if the size differs from what the client knows.** A move from A to B and back before the client's next update sends none.
4. **The cursor after a move**: if the client has a shape and the new session has none yet, it gets an empty shape. The same at the placeholder.
5. **The selector in the log** is its kind and its place in the list. The user name of `rdp:user` is a value of the configuration file, so it is not logged.
6. **A mouse button that the user still holds during a move** goes up in the old session, and down in the new one with the next pointer event: RFB sends the state of the buttons, not their changes.
7. **A frame thread that cannot be started** stops the service as a failure, as used-up keys do.

## Differences from P2

- **The summary line** `last 10 s` is written for each session, with its id. `clients` counts the connections bound to that session; it was all connections, also those in the handshake.
- **The connection's span** and the line `listening` name the listener.
- **The first frame** is black 1024×768 until the session's first picture, as before, but the size of the first picture now arrives together with it.
- **While the console changes** from one session to another, clients see the placeholder; in P2 the last picture stayed. This comes from the binding to none in between.

## Known limits

- **Until stage 5**, the list holds the console's session only. A session that the console leaves loses its entry, and with it the record of what its helper left down. If that helper dies with a key held, the next helper there does not release it; P2 did, by the session id. With the real list the entry stays.

## Hardware only

Not covered by the container or CI, for stage 7:

- two helpers in two real sessions, and a move between them;
- the release at a move in a real session, above all where Windows refuses it (the lock screen);
- a real helper that hangs while a client of another session is served;
- how long the black frame is seen after a move to a new session.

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

All pass in the container. `scripts/verify.sh` takes about a minute.

## Dependencies

None new.

## Open questions (Owner)

None.

The commits are unsigned, as before (no GPG key in the container).
