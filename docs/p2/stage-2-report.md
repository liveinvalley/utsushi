# P2 stage 2 report: `utsushi-ipc`

Date: 2026-12-24. Branch: `p2/stage-2-ipc`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: `scripts/verify.sh`, `cargo test -p utsushi-ipc` and the fuzz job pass in the container and in CI. All three pass in the container and in CI (pull request #29: `linux`, `verify`, `fuzz`, `windows-x64`, `windows-arm64` green).

## Done

- **The section** (instruction §3.1), as approved in pull request #28:
  - `SectionReader::new` writes the header with the "everything" flag set; `SectionReader::collect` reads the sequence number, the flag, the count and the damage entries once each, copies the damaged rows into the private frame, and clears the flag and the count.
  - `SectionWriter::publish` copies the dirty rows from the captured frame, adds each clipped rectangle to the list or sets the flag when the list is full, and advances the sequence number. The first publish into a section copies every row and sets the flag.
  - `RawSection` (`src/raw.rs`, trusted, §4.3): volatile reads and writes of `[u8; 4]` and `copy_nonoverlapping`, through raw pointers only.
  - `VecSection` (`src/vec_section.rs`, new): an exact memory over a `Vec`, verified without escapes, for tests and for the fake helper of stage 3.
- **The codec** (instruction §3.1): both decoders and both encoders.
- **Proved**: I-1 (Kani), I-2, I-3, I-4, C-1, C-2, C-3 (Verus). Kani's `i1_layout` and `i1_layout_refused` run unchanged. `lemma_protocol_keeps_sync` verifies with the empty body of stage 1, as the stage 1 report predicted.
- **Property tests** for C-3: the `#[ignore]` attributes are removed; the three tests pass.
- **Unit tests**:
  - `raw.rs` on Linux over memory the test allocates (5 tests): byte order and place of a field, a copy moves exactly its bytes, the last bytes are reachable, an access past the end and one whose end overflows are refused.
  - `section_tests.rs` (2 tests): the writer and the reader in sequence, over `VecSection` and over `RawSection`: a first publish, overlapping damage, damage reaching past the frame and outside it, a list that overflows, an empty collection, and the header as written.
- **Fuzz targets**, added to `scripts/fuzz.sh` and so to the CI job `fuzz`, 60 s each:
  - `helper_messages`, `service_messages`: each decoder fed a stream of messages; every message decoded re-encodes to exactly the bytes it took.
  - `section_reader`: the reader over a memory whose every read returns the fuzzer's next bytes, so the section changes between any two reads. It checks on the executable code what I-2 and I-3 state.
- `[package.metadata.utsushi] proofs-pending` and `#![allow(unused_variables, dead_code, clippy::ptr_arg)]` are removed from `utsushi-ipc`.

## Measurements (design §14.3)

In the arm64 devcontainer, with `scripts/verify.sh`'s 8 GB cap.

| What | Result | Time |
|---|---|---|
| Verus, whole `utsushi-ipc` | 185 verified, 0 errors (stage 1: 75 verified, 7 errors at the stubs) | about 25 s per module with `cargo verus focus`, of which about 18 s compilation |
| Kani `i1_layout` | verified | 11.8 s |
| Kani `i1_layout_refused` | verified | 0.04 s |
| `scripts/verify.sh`, whole workspace, other crates cached | passes | 32 s |

`scripts/fuzz.sh 60`, all five targets, no failure:

| Target | Runs in 60 s |
|---|---:|
| `parser` (P1) | 1 478 632 |
| `handshake` (P1) | 8 841 567 |
| `helper_messages` | 2 274 163 |
| `service_messages` | 4 684 223 |
| `section_reader` | 364 028 |

## Changes to the formal text

None. Every `requires`, `ensures`, `open spec fn`, lemma statement, constant, harness and property test of pull request #28 is unchanged:

- The removed lines of the diff are stub bodies (`unimplemented!()`, `let _ = …`), the `#[ignore]` attributes, the `proofs-pending` mark and the crate's `allow`.
- `SectionReader::collect` and `SectionWriter::publish` moved from the attribute form into `verus!`, because they contain loops with invariants, which the attribute form cannot express on the pinned toolchain (ADR-018). Their clauses were compared line by line with the approved text: 74 lines for `collect` and 25 for `publish`, identical.

What specifications §1 leaves free, and this stage used:

- Private functions and lemmas: `src/lemmas.rs` (pixel indices, `put_u32`, what `pending` reads), the byte lemmas and `read_*`/`push_*` in `src/bytes.rs`, and per message type decoding functions and lemmas in `src/control/`.
- New public items with their own contracts: `VecSection`; `bytes::read_*` and `bytes::push_*`.

One change outside the crate:

- **`utsushi-fb`: `FrameRef::prove_valid` is now `pub` instead of `pub(crate)`.** The writer's proof needs `FrameRef`'s type invariant (the buffer holds every row) to show that each row it copies lies inside the captured frame. The function is empty, its `ensures` restate the invariant, and its contract is unchanged; only its visibility changed. *For the Owner to confirm* (open question 1).

## Trust

- Proof escapes only in `src/raw.rs`, which `verification-allowlist.txt` lists already: `RawSection::new`, a private bounds check, and the four trait methods carry `external_body`. `scripts/check-proof-escapes.sh` passes.
- **`RawSection` checks every access at run time** and panics if it lies outside the length. The proofs show this never happens for a verified caller; the check guards the callers the proofs do not cover (tests, fuzz targets, stage 3's code if it ever calls the memory directly). It costs one comparison per call, a few per row of damage.
- No `rlimit` was raised. 22 codec lemmas and one encoder carry `spinoff_prover`, which runs a function in its own Z3 instance and adds no assumption. Without it, three of them passed alone (`cargo verus focus`) but exceeded the resource limit in the run over the whole crate, where the solver's context is larger.
- Verus relies on `vstd`'s specifications of: `vec![x; n]`, `Vec::push`, `set`, `len`, `as_slice`, `as_mut_slice`, `extend_from_slice`, slice indexing and ranges, `copy_from_slice`.

## How the proofs are built

For whoever extends them in stage 3 and later.

- **The access log.** `collect` keeps one invariant, `reads_ok`, over the calls made since it started: every read is one the reader may make, every byte before the pixels was read before a cursor that only grows (sequence 28, flag 32, count 36, then the entries in order), so no byte is read twice; the flag and the count were read once, as the values the code holds. A read or a copy of pixels extends it by a lemma (`lemma_push_field`, `lemma_push_copy`, `lemma_push_copies`), and `lemma_finish` adds the two writes.
- **The frame.** `collect`'s loop keeps, for any memory, "outside the rectangles returned so far, the private frame is unchanged", and for an exact memory also "inside them it equals the section" and "every pixel covered by an entry read so far is covered by a rectangle returned". I-4 step 3 follows: a pending pixel is covered by an entry, so its byte was copied; a pixel that is not pending was in sync and is unchanged.
- **The writer** composes three exact-memory facts per rectangle: copying a rectangle changes only its pixels (`write_rect`), adding an entry or setting the flag keeps every pending pixel pending and makes the rectangle's pixels pending (`add_entry`, `set_everything`), and a byte before 32 or from the pixels on does not change what is pending (`lemma_pending_same`). Together they keep `protocol_step(before, now)` after each rectangle.
- **The decoders** follow P1's parser: an inner decoder states what its result says about the first bytes (`needed`, `helper_refused`, `service_refused`); the public one adds C-3 from two lemmas, "a valid encoding at the start is not refused and is as long as it needs" and "two valid messages with the same encoding are the same". The payload is decoded on its own slice, one function per type, so each proof is small.

## Readings

Places where the approved text left the code a choice.

1. **The reader returns the entries clipped to the frame.** An entry partly outside the frame comes back as its part inside; an entry with no pixel inside is dropped. Entries are returned in list order, overlaps included; stage 3 merges them into its region.
2. **A count over 64 is a full list for the writer too.** The writer reads the count once per publish; while it is below 64 it appends, and from 64 on (or if the section holds a larger value) it sets the flag for each further rectangle.
3. **"Everything" does not mean every pixel changed.** After an overflow the writer has still written only the dirty pixels; the flag makes the reader copy the whole frame, which outside the dirty pixels holds the picture before. This is I-4 as stated (the private frame equals the section), and the test `round_trip_*` checks it. Stage 3 sends the whole frame to the connections in that case.
4. **The sequence number** is read and written back plus one, wrapping, at the end of each publish. The reader returns the value it read and does not compare it with anything; the stage 3 code decides what to do with it.
5. **`section_reader`'s memory returns 0 once the input runs out**, and drops writes. Reads continue to be arbitrary, as the helper's writes would make them.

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
scripts/fuzz.sh 60
```

All pass in the devcontainer.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `utsushi-ipc` | dependency of the fuzz crate | path | the three new targets |

The fuzz crate is renamed from `utsushi-rfb-fuzz` to `utsushi-fuzz`, since it now fuzzes `utsushi-ipc` too (the Owner's decision on this pull request). Only its `Cargo.toml` and lock file change; the targets, `scripts/fuzz.sh` and the CI paths (`fuzz/`, `fuzz/artifacts`) do not.

No new external crate. `cargo deny check` passes for both workspaces.

## Open questions (Owner)

1. Confirm the visibility change of `FrameRef::prove_valid` in `utsushi-fb` (above). It changes no contract, but `utsushi-fb` is a P1 crate whose public surface was approved.
2. The commits of this branch are unsigned, as before (no GPG key in the container).
