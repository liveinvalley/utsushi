# P3 stage 1 report: specifications

Date: 2026-12-25. Branch: `p3/stage-1-specifications`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: the Owner approves the pull request. Merging it fixes the formal text listed in [specifications.md](specifications.md) §1; rule 5 of P1 applies from then on. The product code does not change.

## Decisions (Owner, 2026-12-25)

The first version of this stage had open questions. The Owner asked for an adversarial review of the answers proposed, and then for these changes. Merging the pull request approves them as formal text.

1. **L-8, a reading that fails**: the last list stays in use, no start, the next reading within 1 s.
2. **S-2, console to RDP without a disconnect in between**: newly connected (reading 27).
3. **`on_connect` when nothing matches at the first client**: the placeholder until the last client leaves (reading 29). Added: listening starts only after the first reading that succeeds.
4. **`monitor`**: the helper sends all outputs, the service cuts out each listener's part, as ADR-008 has it. Added: the places belong to a generation of the section. The control message needs approval before stage 6.
5. **`rdp:signin`**, a new selector, and `rdp:active` for signed-in sessions only (ADR-004, amended).

Still for approval with the pull request: the other readings ([specifications.md](specifications.md) §8), the differences from P2 (§5.4) and the assertions marked *Added*. The P3 instruction still says "draft for the Owner's approval"; this stage took the request to carry it out as that approval, and changes its text in the places above.

## The adversarial review

Three defects of the first version. For each, a lemma proved that the approved text would have forced the behaviour:

| Defect | Change |
|---|---|
| One failed protocol query removed a living session: its helper ended, and an `on_connect` listener lost it for good | The session stays, with the kind it had (`NotRead`) |
| A session that a reconnect creates for about a second drew `follow` clients to it. If Windows lists it as connected, check 12 of stage 7 would have failed. | `rdp:active` needs `WTSActive`; `rdp:signin` needs 3 s |
| A session signing out, still listed by Windows, came back as the one connected last and drew clients away from a living session | It is not admitted while the mark lasts |

Not known, and to be measured: the state in which Windows lists the session of a reconnect (the raw log of P0 is not kept), whether an RDP sign-in screen can be captured and operated (stage 7, checks 12 and 14), and whether the enumeration works while Remote Desktop Services is stopped (stage 5, CI).

Not said by the formal text: that every reading that succeeds *is* published. `admitted` fixes only with which sessions. The fakes of stage 3 test it.

## Done

- **`utsushi-session`** (S-1 to S-3): `reading.rs`, `registry.rs`, `select.rs`, `binding.rs`. The crate is marked `proofs-pending`.
- **`utsushi-os`, `service/several/`** (L-4, L-5, L-8): the trait `ServiceOs` with `read_sessions` in the place of `read_console`, the start of one helper, the supervisor, and the comparison with P2.
- **`utsushi-os`, `helper/refused.rs`** (H-1) and **`helper/outputs.rs`** (H-2 for the frame).
- **[specifications.md](specifications.md)** with everything the instruction lists for stage 1.
- **[os-constraints.md](../p2/os-constraints.md)**: §3.7, three rows in §3.6, assumption A10.
- **`scripts/verify.sh`** knows `proofs-pending-modules`. P2's text and the new text live in one crate; with a mark for the whole crate, CI would have stopped proving L-1 to L-10 and H-1 to H-3 until stage 3. Now every other module is still proved. While any proof is pending, `vstd` itself is not verified again (`cargo verus focus`), because `verify` would also verify the pending dependency.

## How the specifications were checked

| Check | Result |
|---|---|
| `scripts/verify.sh` | passes, 60 s. `utsushi-os`: 314 verified, 0 errors: the 303 of P2 and 11 new ones |
| Full verification of the pending modules, expected to fail | Only `unimplemented!` bodies fail. No error points at a malformed specification. |
| A deliberate type error in a `spec fn` | fails, so the check of the specifications runs Verus |
| A premise removed from a comparison lemma | fails, so the modules not pending are proved |
| `cargo clippy`, `cargo test`, `cargo deny check`, the two check scripts | pass |

Proved already, and part of this pull request: the comparison with P2 (5 lemmas), P2's body of `spawn` against the new contract. Proved, but in modules that CI only checks as specifications until their stage: the uniqueness of S-1, "a short session is not matched" (S-1), "an event elsewhere changes nothing" (L-8), P2's theorem across helpers for the new H-1.

**Trial bodies.** In P2, two parts of the approved text of H-1 contradicted themselves, and only the proofs of the next step showed it. So trial bodies were written against the contracts where that seemed likeliest, and proved, in a copy that is not part of this pull request:

| Proved with a trial body | Not tried |
|---|---|
| `Registry::new`, `entries`, `apply` (again after the review); all of `Binding`; the supervisor's `inputs`, `start` and `admitted`; `Injector::new`; `turn`, `on_desktop` | `choose_session`, `interactive_sessions`, `signed_out`; the supervisor's `new`, `due`, `wait`, `step`; `Injector::message`, `retry`, `retry_pending`, `end`; `arrange`, `Composed` |

The largest risk that remains is in `Supervisor::step` and `Injector::message`, whose proofs are the bulk of stage 3.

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

Windows is not covered in the container; the CI jobs build it.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `vstd` | `utsushi-session` | `=0.0.0-2026-12-06-0432` | Verus code needs it, as in the other crates |
| `utsushi-session` | `utsushi-os` | path | The reading of the session list, used by both |

`toml` and `serde` come with stage 2.

The commits are unsigned, as before (no GPG key in the container).
