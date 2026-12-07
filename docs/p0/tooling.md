# P0 verification tooling

Date: 2026-12-07.

## Versions

| Tool | Version |
|---|---|
| Kani (`kani-verifier` and bundle) | 0.68.0 |
| CBMC (in the Kani bundle) | 6.11.0 |
| Rust used by Kani | nightly-2026-08-21 (rustc 1.100.0-nightly, 8925ea358) |
| Verus | 0.2026.12.06.d8ac11a |
| Z3 (in the Verus release) | 4.16.0 |
| Rust used by Verus | 1.100.1 (20ddd0171) |
| `vstd` | 0.0.0-2026-12-06-0432 |
| Rust for normal builds | 1.100.0 |
| Devcontainer base image | `devcontainers/rust:1-trixie`, digest `sha256:b7d424781c0e8b5b2897f0c57cb69a15675cc2bbd260be24dce6e0672914830e` |

`.devcontainer/install-verification-tools.sh` pins the Kani and Verus releases by version and SHA-256. The Dockerfile and the CI job `verify` both run it.

## Install route

Both tools use route 1, the official release for `aarch64-unknown-linux-gnu`, after a change of base image:

- The arm64 binaries of both releases need glibc 2.39. The previous base image (Debian 12, glibc 2.36) could not start `kani-driver`, `verus`, `cargo-verus` or the bundled `z3` (`version 'GLIBC_2.39' not found`; `GLIBC_2.38` for `z3`).
- The Owner chose on 2026-12-07 to move the devcontainer to Debian 13 (glibc 2.41) instead of building Z3, Verus and Kani from source.
- Verus publishes arm64 Linux binaries, but its `INSTALL.md` does not list that platform among those with prebuilt artefacts.

| Platform | Result |
|---|---|
| x86_64, CI (Ubuntu 26.04) | both tools install and run |
| arm64, devcontainer (Debian 13, glibc 2.41) | both tools install and run |

Time for a clean image build: about 5 minutes on arm64. This is an estimate from timestamps inside the rebuilt container, not a stopwatch value: base image unpacked 08:50:15, `apt-get install` layer 08:51:53, container started 08:55:16 (UTC). It includes the devcontainer features and leaves out at least part of the base image download.

## Outcomes of the probe crate (`tools/verif-probe`)

| Item | x86_64 CI | arm64 devcontainer |
|---|---|---|
| 1. Verus proof of `checked_len`, no `assume` or `admit` | verified | verified |
| 2. Kani on the plain-Rust copy | successful, 0.3 s | successful, 0.3 s |
| 3. Kani on the Verus-annotated function | **works**, no workaround, 0.6 s | **works**, no workaround, 0.5 s |
| 4. Build and test with stable Rust 1.100.0 (`cargo test -p verif-probe`) | works | works |

Negative check (arm64, in a scratch copy): with `len <= buf.len() - off` weakened to `len <= buf.len()` in both versions, Verus rejects the function (`possible arithmetic underflow/overflow`, `precondition not satisfied`) and both Kani harnesses fail. `verify.sh` exits non-zero then, and also when only the plain copy is broken.

For item 3, the harness is in the same crate as the `verus!` code and calls the annotated function directly. It proves that the function does not panic and that it returns a slice of the same length as the plain copy, or `None` in the same cases. Kani compiles `vstd` with its own nightly toolchain. It warns about unsupported constructs in the crate (`caller_location`, `foreign function`); neither is reachable from the harnesses, otherwise verification would fail.

## Run time of `scripts/verify.sh`

| Part | CI, clean | Devcontainer, clean | Devcontainer, repeated |
|---|---|---|---|
| Verus | 67 s | 58 s | 50 s |
| Kani | 14 s | 13 s | 3 s |

The devcontainer has 8 CPUs. "Clean" means without `target/verus` and `target/kani`; downloaded crates were not cleared.

Most of the Verus time is `cargo verus verify` checking `vstd` itself (2368 items); the probe is one item. A repeated run checks `vstd` again, so it saves little. `trusted_crates` in `[workspace.metadata.verus]` can skip that if run time matters later.

Installing both tools takes about 20 s in CI.

## Notes on Verus

- Range indexing (`&buf[off..off + len]`) verifies directly; no `vstd` helper function is needed.
- In specifications `off + len` is a mathematical integer, so "no overflow" needs no separate clause. In executable code Verus requires a proof that the addition does not overflow; the preceding check supplies it.
- `rustfmt` does not format code inside `verus!`.
- `vstd` must match the Verus release exactly. `verify.sh` passes `--check-toolchain`, which fails on a mismatch.
- Verus runs its own Rust version (1.100.1) whatever `rust-toolchain.toml` says.
- Crates with `verus!` code depend on `vstd` and its macro crates in normal builds too. All pass `cargo deny check`.
