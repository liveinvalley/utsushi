# P1 stage 2 report: `utsushi-fb`

Date: 2026-12-10. Branch: `p1/stage-2-fb`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: `scripts/verify.sh` and `cargo test -p utsushi-fb` pass in the container and in CI. Both pass in the container; CI runs on the pull request.

## Done

- **`utsushi-fb` implemented** (instruction 2.1): rectangles, `Region`, `ConnectionDamage`, `FrameRef`, pixel-format validation and conversion, tile comparison, cursor conversion. The whole crate is inside `verus!`, and every function is verified.
- **F-1 to F-7 proved with Verus**, as approved in pull request #11 (specifications v1.1 §3.1). The contracts are unchanged from that pull request; this stage wrote the bodies and the proofs.
- **Kani cross-check** `f1_rect_operations` passes on the implementation. The F-2 cross-check `f2_region_add` is removed, by the Owner's decision (below).
- **Property tests** for F-2, F-5 and F-6 pass; the `#[ignore]` attributes are removed. F-5's test compares every output byte with a reference written in the test, so the pixel values are checked too.
- **Cursor unit tests** (specifications §5: which colours and mask bits a shape gives): the monochrome AND/XOR table, the colour alpha threshold, the masked-colour rule, mask rows padded to bytes, the hot-spot clamp, refused shapes, and the DXGI type values.
- `[package.metadata.utsushi] proofs-pending` and `#![allow(unused_variables, dead_code)]` are removed from `utsushi-fb`.

## Measurements (G2, design §14.3)

In the arm64 devcontainer, with `scripts/verify.sh`'s 8 GB cap. Peak memory is the resident size sampled every second or two.

| What | Time | Peak memory |
|---|---|---|
| Verus, whole `utsushi-fb` (114 items, F-1 to F-7), including building `vstd` | 53 s | 1.5 GB (Verus and Z3 together) |
| Kani `f1_rect_operations` (cross-check) | 8 s | 0.1 GB |
| `scripts/verify.sh`, whole workspace | 81 s | — |

Per property, from `cargo verus focus --verify-module`: `rect` (F-1) 21 s, `region` (F-2) 15 s, `damage` (F-3, F-4) 19 s, `frame` and `pixel` (F-5) 21 s, `tile` (F-6) 17 s, `cursor` (F-7) 18 s. Each of these includes about 15 s of compilation.

For comparison, version 1.0's Kani harnesses for F-3 to F-7 ran out of memory or time (specifications §3.1, Evidence).

## Changes to the formal text

One change to the fixed text, decided by the Owner in this stage: the Kani cross-check of F-2 (`f2_region_add`) is removed (specifications v1.2 §3.1, instruction v1.4). It was not the evidence for F-2. It fits the limits only if `Region` keeps its rectangles in a fixed array, and the Owner prefers a `Vec` for the code:

| `Region` storage | `kani::unwind` | `f2_region_add` |
|---|---|---|
| Fixed array of 64 | 6 | passes, 70 s, 4.6 GB |
| `Vec::new()` | 10 | out of memory, 7.7 GB |
| `Vec::new()` | 6 | out of memory, 7.7 GB after 32 s |
| `Vec::with_capacity(64)` | 6 | out of memory, 7.6 GB after 22 s |

The Verus proof of F-2 holds for both storages; the code uses `Vec::new()`. The F-2 property test stays.

The other changes are to text that specifications §1 leaves free:

- Bodies of `wf` (`Region`, `ConnectionDamage`) and of the type invariant of `FrameRef`. The `FrameRef` invariant also records that the buffer length fits in `usize`, which the proofs of F-5 and F-6 need to bound indices.
- New functions that the approved text does not mention, each with its own contract: `Rect::right`, `Rect::bottom`, `Rect::is_inside`, `Rect::contains` (public); `FrameRef::prove_valid`, `ValidPixelFormat::prove_valid`, `encode_pixel` (crate-private); private helpers and lemmas.

## Trust

- No proof escapes: `scripts/check-proof-escapes.sh` passes, and `verification-allowlist.txt` is unchanged (only `utsushi-rfb`'s DES wrapper).
- No `rlimit` was raised.
- `prove_valid` is an empty function that does nothing at run time. It makes a type invariant available to a proof in another module, because a proof function cannot take the value in the mode the invariant needs.
- Verus relies on `vstd`'s specifications of the standard-library functions used: `Vec::new`, `push`, `len`, `as_slice`, slice indexing, `core::mem::swap`, `Option`. `core::mem::take` and `core::mem::replace` have no specification in this `vstd`, so the code uses `swap`.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/verify.sh
```

All pass in the container.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `vstd` | dependency of `utsushi-fb` | `=0.0.0-2026-12-06-0432` | Added in pull request #11 for the Verus contracts; the same version as `utsushi-rfb` |

`cargo deny check` passes.

## Notes on Verus 0.2026.12.06

- In the attribute form (`#[verus_verify]`, `#[verus_spec]`), a function with neither attribute is skipped without a message. `--no-external-by-default` is deprecated and also breaks `vstd`. That is why the crate uses `verus!` (specifications §3.1).
- Clippy suggests `div_ceil` and `is_multiple_of`, which `vstd` does not specify; `convert_cursor` allows those two lints and writes the arithmetic out.
- `cargo verus focus -p <crate> -- --verify-module <module>` verifies one module; `cargo verus verify` refuses partial verification.

## Open questions (Owner)

1. The commits of this branch are unsigned, because the container has no GPG secret key.

## Outside this stage

- `utsushi-rfb` is stage 3. It keeps `proofs-pending`.
