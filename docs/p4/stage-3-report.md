# P4 stage 3 report: arbiter, `PipeSink`, clipboard messages

Date: 2026-12-29. Branch: `p4/stage-3-arbiter`. Role: Implementer.

## Status

Exit criterion: `scripts/verify.sh` and the tests pass in the container and in CI. Both pass in the container; CI runs on the pull request.

**Some approved text changed**, all of it about the section of notes in the supervisor, as the header of `notes.rs` foresaw. See "Changes to approved text".

**P1's keyboard mapping is gone.** The service and the helper use the new one, on Windows too: the helper cannot carry out the new messages without its Windows half, so the calls that stage 4 was to connect are there already. Stage 4 tests them.

## Done

- **R-1 to R-3, H-1, Z-1 and Z-2 proved**: `helper/noted.rs` (the injector) and `service/desk.rs` (the arbiter). `helper/input.rs`' `Injector` and `service/held.rs` are removed.
- **P-1 to P-6, X-1 and X-2 proved**: `utsushi-rfb/src/clipboard.rs`, with a fuzz target of its own.
- **Control messages, version 4**: `InputMessage`, texts in parts. `ReleaseAll` is gone.
- **The section of notes**: made for the first helper of a slot, handed to each helper of it as a fifth handle, closed with the slot or once the session has signed out.
- **`view_only`, `input`, `shared_flag`, `keysym_overrides`, `keysym_toggle_debounce_ms`** count. `load` no longer refuses other values than the default, and [configuration.md](../configuration.md) no longer says so.
- `helper::noted` and `service::desk` are no longer in `proofs-pending-modules`; `service::clips` and `service::sas` remain, for stage 4.

## Changes to approved text

No property is weaker. Approved by the Owner on 2026-12-29, with the condition of the review below:

| Where | Change | Why |
|---|---|---|
| `service/os.rs` | The two methods of `NotesOs` are in `ServiceOs`. `create_suspended_with_notes` takes the name `create_suspended` | The supervisor makes every helper through one trait |
| `World` | New field `given`: which helper got which section. It was `NotesOs::given` | As a field, every other call says by itself that it leaves it alone |
| `spawn` | Takes and gives back the notes; its `ensures` say that they are not inheritable afterwards | They outlive the start |
| `SlotView`, `agrees` | New field `notes`; the notes of a slot are what its helpers got, and two slots have different ones | Z-1 |
| `Supervisor::new` | Also requires that no section was given yet | Start of the induction |
| `map_of` | Moved from `desk.rs` to `utsushi-ipc/src/pairs.rs`, unchanged | `utsushi-rfb` uses it too |

## How it is built

- **`PipeSink`** is a lock around a `Desk`, with the queue to the helper and the clock. Everything it decides is in the proved part.
- **The section of notes** (`utsushi-helper/src/notes.rs`): each place is a `u32`, written in one aligned store. A value that names no item that could be sent counts as free.
- **If Windows refuses to make the notes handle non-inheritable again**, it is closed and the start fails. L-3 goes first; what the notes said is lost.
- **The clipboard** goes no further than the service in this stage: `Extended Clipboard` is not offered to clients, a client's text is dropped, and only its length is logged. The transfer is stage 4.
- **Ctrl+Alt+Del** is recognised (R-3) and only logged. Nothing of its process is written (ADR-016, stage 4).
- **No key and no character is logged.** `log_keys`, which logged them for tests, is removed.

## Behaviour that changed

- A key whose press Windows refused is not pressed by the client's repeats. It was tried again with each repeat before.
- The helper is told that a connection has closed only if that connection held something.
- `retried_releases` in the capture summary counts the tries, not the releases in each.
- With `shared_flag = "honor"` and `max_clients` reached, a client that asks for exclusive access is refused: its flag comes after the place is taken.

## Tests

| What | Test |
|---|---|
| Nothing stays down, nothing is released without a press | `utsushi-os/tests/keys_down.rs`: five connections of three listeners, two sessions, moves, closes, helpers that die at any call, refused inputs, a change of the layout; 2000 runs |
| What each half does beyond its contract | `noted/tests.rs`, `desk/tests.rs` |
| `view_only`, each value of `input` and `shared_flag`, overrides, debounce | `utsushi/tests/policies.rs`, over TCP; among them a client that hangs with a key down and loses the right after 10 s |
| The notes in memory, and garbage in them | `utsushi-helper/src/notes.rs` |
| Clipboard messages | `clipboard.rs`; fuzz target `clipboard`, with a seed that unpacks to far more than 1 MiB |
| A killed helper, on Windows | `tests/service.rs` in CI: Shift is up again, and the log says that the notes named one key |

`utsushi-helper/tests/release.rs` is removed: `keys_down.rs` covers all it did, with deaths at any call instead of between two messages.

## The choice for zlib

`miniz_oxide`, alone. It is Rust only and has no `unsafe`, and it was already in `Cargo.lock`. `flate2` would add a layer around it that offers nothing we use. The limit of 1 MiB does not depend on the library: the proved loop asks for at most one step more than fits (X-1), and the fuzz target checks this on the real one.

## Review after the merge

The Owner asked for an adversarial review of the three open questions. It found something in each. Decided on 2026-12-29:

| Question | Found | Decision |
|---|---|---|
| 1. The changes to approved text | **Z-1 did not say that a slot keeps its notes.** A supervisor that threw them away at each exit of a helper met the whole text, and all tests in the container passed. A key would then stay down. The text of stage 1 had this gap already; the code was right | Approved with a new condition, `notes_kept` in `slots_kept` |
| 2. AltGr and a character that the layout has without it | The proposal was wrong: it breaks Ctrl+Alt+Q, E and M on a German server. Guacamole does not need it | `choice` stays. A form for the configuration file is recorded, not built ([specifications](specifications.md) §2.7) |
| 3. `KeyboardRead` | `VkKeyScanExW` can ask for more than Shift, Ctrl and Alt, such as Kana lock. `Found` cannot say so, and the code ignored it: Ctrl with a half-width kana could become another shortcut | Approved. Such a key counts as none |

**The new condition was tested against three mistakes**, each in a copy of the code: the notes closed at each exit, lost at a failed start, and forgotten without being closed. Verus refuses all three. It accepted the first before.

**New in the text for it**: `World::stuck`, the handles of which Windows refused to change the inheritance, and in `spawn` that the notes are lost only then. `handle_id` now says that it is the handle and not its value, which Windows uses again.

Not tested on Windows: which layouts ask for such a state.

## For stage 4

- First the test whether `GetAsyncKeyState` right after `SendInput` shows what it pressed (specifications §2.5).
- Not tested on Windows yet: `utsushi-helper/src/keyboard.rs`, that is the layout, the state of the keys, and `Found::letter` from two calls of `ToUnicodeEx`.
- `Asked::CtrlAltDel` in `helper/sink.rs` is where the process is to be started.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo deny --manifest-path fuzz/Cargo.toml --config deny.toml check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
scripts/verify.sh
scripts/fuzz.sh
scripts/xbuild.sh
```

## Dependencies

`miniz_oxide` in `utsushi-rfb` (above). `utsushi-helper` no longer needs `proptest`.

The commits are unsigned, as before (no GPG key in the container).
