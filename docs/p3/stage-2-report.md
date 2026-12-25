# P3 stage 2 report: `utsushi-session` and the configuration file

Date: 2026-12-25. Branch: `p3/stage-2-session-and-config`. Role: Implementer.

## Status

Exit criterion: `scripts/verify.sh` and `cargo test` pass in the container and in CI. Both pass in the container; CI runs on the pull request.

No approved text changed. In the files of stage 1, the only lines removed are the `unimplemented!()` bodies, the temporary `allow` in `lib.rs` and one `allow(unused_imports)`.

## Done

- **S-1 to S-3 proved with Verus**, as approved in pull request #58: 87 items, 0 errors, no proof escape, no raised `rlimit`. The three functions that stage 1 had not tried (`choose_session`, `interactive_sessions`, `signed_out`) needed no change of their contracts.
- **Property tests** of the same three, in `src/properties.rs`, against a plain model. The model keeps every reading of a session and works out each field from that history, where the registry keeps only the last value.
- **The configuration file**, in `crates/utsushi/src/config.rs`: `load` reads the file and the password files it names. Nothing calls it yet; `--config` comes with stage 5.
- `proofs-pending` is removed from `utsushi-session`, so CI now proves the crate. `proofs-pending-modules` of `utsushi-os` stays for stages 3 and 6.
- The P3 instruction is marked as approved.

## How the code is built

- **Loops are in `verus!`** (ADR-018: the attribute form cannot express them), in private helper functions. The approved functions keep the attribute form and call them.
- **`Registry::apply`** goes through the admitted sessions, at most 16, and builds the new entries beside the old ones. `made_of` is its loop invariant, and `lemma_made_push` adds one entry. If 16 keys or fewer are left, it refuses before it changes anything.
- **A clock that goes back** gives no `signin`. The approved text says the same, because it subtracts in mathematical integers.
- Added for other modules of the crate: `Registry::console`, `Registry::holds_key`, `find_session`, `is_connected`, `is_interactive_state`, `copy_user`. None is public outside it.

## Tests

| What | Tests |
|---|---|
| S-2 | `s2_interactive_sessions`, `s2_registry` (sequences of up to 40 events; keys are kept and never used again), and a unit test for a registry with no keys left |
| S-1 | `s1_selection` |
| S-3 | `s3_binding`: both `rebind` rules over the same events |
| Configuration | 11 unit tests: each key, each default, each refusal, two listeners that clash, the top level, text that is not TOML, real files with a byte-order mark |

**Do the property tests find mistakes?** 11 mistakes were put into a copy of the code, one at a time: the 3 s, the kind after a failed query, the move from console to RDP, the start of the wait, the key, the first entry of an id, the order at equal times, `rdp:active` without a user, the domain, and two in the binding. Each made at least one property test fail.

**No value in a message.** The tests of the refusals compare the whole message.

## Readings

Places where the approved text left the code a choice.

1. **Messages name the listener and the key only.** The errors of the `toml` crate quote the file, so they are dropped. For text that is not TOML the message is `listener 2: not valid TOML`, where the number is that of the last `[[listener]]` line before the place, or `not valid TOML, before the first listener`. A line number would help more, but the rule allows the listener and the key only (open question 1).
2. **Names and keys are printed quoted and escaped**, so a line break in one cannot make a second log line.
3. **Spaces in `rdp:user=`**: the grammar says "no spaces", but Windows user names may have them. A space inside a name is part of it; one at either end of the domain or the name is refused, as a mistake.
4. **A second `\` in `rdp:user=`** belongs to the name, since the split is at the first. Such a selector matches nobody.
5. **The same `bind`** means the same address and port. `0.0.0.0:5900` beside `127.0.0.1:5900` is accepted here; whether both can be opened is known when the service listens.
6. **`password_file`** is taken as written, as P2's option. A relative path starts at the directory of the process, which for a service is that of Windows.
7. **TOML 1.1**: the `toml` crate reads version 1.1, which accepts a little more than the 1.0 of the specifications, such as a line break in an inline table.

## For later stages

- **Stage 5, the reading of the session list must fold names with `config::fold_name`**, the function the file uses. Otherwise `rdp:user` does not match.
- Stage 5: P2's warnings, on a password over 8 bytes and on a `bind` that is not loopback, are to be given for each listener.
- `Listener` holds the password and has no `Debug`, so it cannot be logged by accident.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
scripts/verify.sh
```

All pass in the container; `scripts/verify.sh` takes 79 s with the other checks running beside it. The proofs of this crate alone: `cargo verus focus -p utsushi-session`, about 20 s.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `toml` | `utsushi` | 1.2, features `parse`, `serde`, `std` | Reads the configuration file |
| `utsushi-session` | `utsushi` | path | The types of selectors and of `rebind` |
| `proptest` | `utsushi-session`, tests only | 1 | The property tests, as in the other crates |

**`serde` is not a direct dependency.** With derived types, an error is a text of `serde` or `toml`, which may hold a value of the file (`invalid type: integer …`). So the code walks through the `toml::Table` itself and writes its own messages.

## Open questions (Owner)

1. May the message for text that is not TOML also give the line number? It shows nothing of the file's content.

The commits are unsigned, as before (no GPG key in the container).
