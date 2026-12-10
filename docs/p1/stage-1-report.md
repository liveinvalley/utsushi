# P1 stage 1 report: specifications

Date: 2026-12-10. Branch: `p1/stage-1-specifications`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: the Owner approves the pull request. Merging it fixes the formal text listed in [specifications.md](specifications.md) §1.

## Done

- **`utsushi-fb`**: types and signatures for rectangles, regions, per-connection damage, frames, pixel-format conversion, tile comparison and cursor conversion, with stub bodies (`todo!`). Kani harnesses for F-1 to F-7 in `src/proofs.rs`; property tests for F-2, F-5 and F-6 in `src/properties.rs`, marked `#[ignore]` until stage 2.
- **`utsushi-rfb`**: Verus specifications (types, `spec fn`s, `requires`/`ensures`, lemma statements) for the parser (P-1 to P-4), the handshake (H-1 to H-3) and the failure tracker (D-1 to D-3), with stub bodies (`unimplemented!`). The DES wrapper of §4.3. Server-message writers that take `&Authenticated`. A client-message serialiser (stub), the Kani harness and the property test for P-5.
- **`docs/p1/specifications.md`**: for each property, where its formal text is and how it expresses the words; what is fixed by approval and what is not; 14 readings where the words left a choice.
- **`scripts/verify.sh`**: crates marked `[package.metadata.utsushi] proofs-pending = true` are only checked (Verus `--no-verify`, Kani `--only-codegen`), and the script ends with `NOTE: proofs pending, nothing proved for: ...`. Stage 2 removes the mark from `utsushi-fb`, stage 3 from `utsushi-rfb`.
- **`verification-allowlist.txt`**: `crates/utsushi-rfb/src/des.rs`, reason "third-party cipher". Comment lines explain the file.

## How the specifications were checked

They prove nothing yet, but they compile under every tool that will read them:

| Check | Result |
|---|---|
| `cargo verus verify -p utsushi-rfb -- --no-verify` (types, modes, visibility) | passes |
| Same, with a deliberate error (an opaque field in a public `spec fn`) | fails as expected, so the check really runs Verus |
| Full verification of `utsushi-rfb`, expected to fail | 36 verified, 15 errors, every one a missing proof: 13 `precondition not satisfied` (the `unimplemented!` bodies) and 2 `postcondition not satisfied` (the empty bodies of `lemma_delay_monotone` and `lemma_response_correct`). No error points at a malformed specification. |
| `cargo kani -p utsushi-fb -p utsushi-rfb --only-codegen` | passes |
| `cargo test -- --ignored` on `utsushi-fb` | each property test reaches a `todo!` of the code under test, so the tests call it |

The full run matters because `--no-verify` does not catch every error: an `ensures` comparing a `nat` with a `bool` passed `--no-verify`.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/verify.sh
```

All pass in the devcontainer. `scripts/verify.sh` took 1 min 22 s, most of it Verus checking `vstd`.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `proptest` | dev-dependency of `utsushi-fb` and `utsushi-rfb`, `default-features = false, features = ["std"]` | 1.12.0 | Expected in instruction §2 rule 7 |
| `vstd` | dependency of `utsushi-rfb` | `=0.0.0-2026-12-06-0432` | Not in the expected list. Verus code needs it, at the exact version of the Verus release (as in `tools/verif-probe`). |

`des`, `getrandom` and the others come with the stages that use them. `cargo deny check` passes.

`utsushi-rfb` has `#![allow(unused_variables, dead_code)]` for the stub bodies; stage 3 removes it.

## Notes on Verus 0.2026.12.06

- This release uses the new mutable-reference semantics: a postcondition names the final value of a `&mut` parameter as `final(self)`, the initial one as `old(self)`.
- A `spec fn` is erased in normal builds, so `use path::to::spec_fn;` breaks `cargo build`. The specifications name such functions by path instead.
- A public `spec fn` cannot read a field of a struct that has any private field. Such fields are read through `closed spec fn` accessors.
- Executable loops need a `decreases` clause (checked: a loop without one is rejected), so Verus proves termination; P-1 relies on that.

## Open questions (Owner)

1. Approve the readings in [specifications.md](specifications.md) §4. The ones with most effect: 2 (moves outside the frame become damage), 4 (`validate` refuses a shift at or beyond bits per pixel even for a maximum of 0), 5 (H-1's parser clause through `ParserConfig::new(&Authenticated)`), 9 (sliding 10-minute window; at most 16 failure times per source).
2. Approve the assertions added beyond the words, marked *Added* in specifications.md §3. Each one stops a trivial implementation from passing (for example, a tracker that records nothing satisfies D-2).

3. The commits of this branch are unsigned, with the Owner's consent (2026-12-10), because the container has no GPG secret key.

## Outside this stage

- The instruction's deliverables name the crates `utsushi` and `utsushi-helper`, which do not exist yet. Stages 4 and 5 create them; nothing to do now.
