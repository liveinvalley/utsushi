# P3 stage 1 report: specifications

Date: 2026-12-25. Branch: `p3/stage-1-specifications`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: the Owner approves the pull request. Merging it fixes the formal text listed in [specifications.md](specifications.md) §1; rule 5 of P1 applies from then on. The product code does not change.

## Open questions (Owner)

Questions 1 to 3 touch the words of the instruction. Question 4 blocks only stage 6.

1. **L-8, a reading that fails** ([specifications.md](specifications.md) §5.3). P2's console reading could not fail; the call that lists the sessions can. *Proposed*: the last list stays in use, no helper is started or ended because of the failure, and the next reading comes within 1 s. This is an exception to "the one in use is never older than 1 s".
2. **S-2, console to RDP without a disconnect in between** (reading 27). *Proposed*: the session counts as newly connected. The literal words would keep the old time, and `rdp:active` could then choose an older RDP connection.
3. **`on_connect` when nothing matches at the first client** (reading 29). *As the words say*: the placeholder stays until the last client leaves, also if a session appears. The alternative is to bind to the first session that appears. It is friendlier, but changes S-3.
4. **`monitor` belongs to a listener, but a session has one helper with one frame.** The instruction does not say what happens when two listeners with different `monitor` values show the same session. Two ways:
   - *Proposed*: the helper always sends the box of all outputs with their places, and the service cuts out each listener's part. It costs capture of outputs nobody looks at, and one new control message, whose formal text (`utsushi-ipc`, C-2 and C-3) needs approval before stage 6.
   - One `monitor` value for each session; a listener with another value is refused or gets the first one's picture. No protocol for the places, but a restriction that depends on which session a listener is bound to.

   The text of H-2 fits both: it speaks of "the outputs chosen".
5. Approve the other readings ([specifications.md](specifications.md) §8), the differences from P2 (§5.4) and the assertions marked *Added*.
6. The P3 instruction still says "draft for the Owner's approval". This stage took the request to carry it out as that approval.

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
| `scripts/verify.sh` | passes, 59 s. `utsushi-os`: 314 verified, 0 errors: the 303 of P2 and 11 new ones |
| Full verification of the pending modules, expected to fail | Only `unimplemented!` bodies fail. No error points at a malformed specification. |
| A deliberate type error in a `spec fn` | fails, so the check of the specifications runs Verus |
| A premise removed from a comparison lemma | fails, so the modules not pending are proved |
| `cargo clippy`, `cargo test`, `cargo deny check`, the two check scripts | pass |

Proved already, and part of this pull request: the comparison with P2 (5 lemmas), P2's body of `spawn` against the new contract. Proved, but in modules that CI only checks as specifications until their stage: the uniqueness of S-1, "an event elsewhere changes nothing" (L-8), P2's theorem across helpers for the new H-1.

**Trial bodies.** In P2, two parts of the approved text of H-1 contradicted themselves, and only the proofs of the next step showed it. So trial bodies were written against the contracts where that seemed likeliest, and proved, in a copy that is not part of this pull request:

| Proved with a trial body | Not tried |
|---|---|
| `Registry::new`, `entries`, `apply`; all of `Binding`; the supervisor's `inputs` and `start`; `Injector::new`; `turn`, `on_desktop` | `choose_session`, `interactive_sessions`, `signed_out`; the supervisor's `new`, `due`, `wait`, `step`; `Injector::message`, `retry`, `retry_pending`, `end`; `arrange`, `Composed` |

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
