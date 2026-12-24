# P2 stage 1 report: specifications

Date: 2026-12-24. Branch: `p2/stage-1-specifications`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: the Owner approves the pull request. Merging it fixes the formal text listed in [specifications.md](specifications.md) §1; rule 5 of P1 applies from then on.

## Done

- **`utsushi-ipc`**, every property of instruction §4 as formal text, with stub bodies (`unimplemented!`) where stage 2 writes the code:
  - `src/layout.rs`: the section layout as constants, `spec fn`s and `Layout`, with real bodies (needed for the Kani estimate below; Verus proves them already).
  - `src/memory.rs`: the trait `SectionMemory` of §4.3, with its access log.
  - `src/raw.rs`: `RawSection`, the trusted implementation (stubs; the `unsafe` code comes in stage 2).
  - `src/sync.rs`: the invariant of design §8 (`in_sync`), the writer's protocol (`protocol_step`) and the lemma of I-4.
  - `src/reader.rs`, `src/writer.rs`: `SectionReader::new` and `collect` (I-2, I-3, I-4), `SectionWriter::publish`.
  - `src/control/`: the messages of both directions, their encodings as `spec fn`s, the decoders (C-1 to C-3) and encoders (C-3).
  - `src/proofs.rs`: Kani harnesses `i1_layout` and `i1_layout_refused` (I-1).
  - `src/properties.rs`: property tests for C-3, `#[ignore]` until stage 2.
- **`docs/p2/specifications.md`**: for each property, where its formal text is and how it expresses the words; the byte layouts of the section and of every control message, with limits; the threads and queues of both sides with the rule that covers each edge; the console-following state machine with its back-off table; 18 readings where the words left a choice.
- **`utsushi-ipc` is marked `proofs-pending`** (`[package.metadata.utsushi] proofs-pending = true`), as P1 stage 1 did: `scripts/verify.sh` checks the specifications with Verus `--no-verify` and compiles the Kani harnesses with `--only-codegen`, and ends with `NOTE: proofs pending, nothing proved for: utsushi-ipc`. Stage 2 removes the mark.
- **`verification-allowlist.txt`**: `crates/utsushi-ipc/src/raw.rs`, reason "volatile access to memory another process writes".

Nothing in `crates/utsushi` or `crates/utsushi-helper` changes: §4 has no property there. The state machine and the thread rules are specified in the document (§5, §6) and tested in stage 3.

## How the specifications were checked

| Check | Result |
|---|---|
| `cargo verus verify -p utsushi-ipc -- --no-verify` | passes |
| Same, with a deliberate error (a `spec fn` comparing an `int` with a `bool`) | fails as expected, so the check runs Verus |
| Full verification of `utsushi-ipc`, expected to fail | 75 verified, 7 errors, every one `precondition not satisfied` at an `unimplemented!` body: the two decoders, the two encoders, `SectionReader::new`, `collect` and `SectionWriter::publish`. No error points at a malformed specification. |
| `cargo kani -p utsushi-ipc` (full run, not only codegen) | both harnesses verified |
| `cargo test -p utsushi-ipc -- --ignored` | each property test reaches an `unimplemented!` of the code under test, so the tests call it |

The full Verus run shows two things beyond the stubs:

- `Layout` is proved already: its bodies are written, and no overflow is possible for any size the type invariant allows.
- `lemma_protocol_keeps_sync` verifies with an empty body. Step 2 of I-4 follows from the definitions alone; the weight of I-4 is in the `ensures` of `collect` and `publish`.

### Early estimate (design §14.3)

I-1 is the only Kani property. Its harness ran at the full bound of the words (every width and height in 1..=16384), since the layout code exists:

| Harness | Time | Peak memory |
|---|---|---|
| `i1_layout` | 11.4 s | under 160 MB for the whole `cargo kani` run (12.9 s) |
| `i1_layout_refused` | 0.04 s | (same run) |

Well inside the limits of design §14.2. No reason to move I-1 to Verus.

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

All pass in the devcontainer. `scripts/verify.sh` took 89 s.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `utsushi-fb` | dependency of `utsushi-ipc` | path | `Rect`, `FrameSize`, `FrameRef` and `PointerShapeInfo`, with their predicates, so that the reader's rectangles and the cursor shape are the types P1 proved things about |
| `vstd` | dependency of `utsushi-ipc` | `=0.0.0-2026-12-06-0432` | Verus code needs it, at the version of the Verus release (as in P1) |
| `proptest` | dev-dependency of `utsushi-ipc` | 1 | C-3 property tests, as in P1 |

`windows-service` (rule 4) comes with stage 4. `cargo deny check` passes.

`utsushi-ipc` has `#![allow(unused_variables, dead_code, clippy::ptr_arg)]` for the stub bodies; stage 2 removes it.

## Open questions (Owner)

1. Approve the readings in [specifications.md](specifications.md) §4. The ones with most effect:
   - 3: the service sets the "everything" flag when it creates a section, so I-4 holds from the start;
   - 8: the access log and the "exact memory" in the trait of §4.3, which is how I-2 and I-3 speak of values read and I-4 of a memory under the lock;
   - 9 and 10: `flags` must be 0, and lengths must match exactly, both refused otherwise;
   - 18: the capture thread's queue, never blocking, and a full queue ending the helper.
2. Approve the assertions added beyond the words, marked *Added* in specifications.md §3. Each one stops a trivial implementation from passing (for example, a writer that writes nothing makes a protocol step).
3. Approve the I-4 formulation as three contracts joined by induction ([specifications.md](specifications.md) §3.1). It is not a single statement about sequences, as F-4 of P1 was; each step is a contract of the code that runs it.
4. The commits of this branch are unsigned, as in P1 (no GPG key in the container).
