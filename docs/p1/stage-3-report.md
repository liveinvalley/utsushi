# P1 stage 3 report: `utsushi-rfb`

Date: 2026-12-10. Branch: `p1/stage-3-rfb`. Role: Implementer.

## Status

**Stopped on one property, P-5 (Kani), under rule 5.** Everything else of stage 3 is done.

The approved Kani harness `p5_round_trip` cannot be proved within the limits of design §14.2: CBMC runs out of memory, also under a 14 GB cap (evidence below). Following ADR-015 (second amendment), work on P-5's Kani text has stopped, and this report proposes new formal text for the Owner's decision (§ Proposal). The P-5 property test passes.

Until the Owner decides, the exit criterion is not met: `scripts/verify.sh` fails at `p5_round_trip`, and so would the CI job `verify`. Everything else of the exit passes in the container: Verus (all of `utsushi-rfb`), `cargo test -p utsushi-rfb`, and both fuzz targets for 60 s each.

## Done

- **Parser** (instruction 3.2), `parse.rs`: P-1 to P-4 proved with Verus. SetPixelFormat, SetEncodings, FramebufferUpdateRequest, KeyEvent, PointerEvent, ClientCutText, and type 255 sub-type 0 when enabled; everything else is `Invalid`.
- **Handshake** (3.1), `handshake/`: versions 3.3, 3.7, 3.8; VNC Authentication only; DES-ECB of both challenge halves under the bit-reversed key; constant-time comparison of the response; SecurityResult with the 3.8 failure reason; ClientInit. H-1, H-2 and H-3 proved with Verus.
- **Server messages** (3.3), `server.rs`: ServerInit, FramebufferUpdate header, rectangle header, CopyRect; each takes `&Authenticated` (H-3). `SERVER_PIXEL_FORMAT` as in 3.1.
- **Failure tracker** (3.4), `failure.rs`: D-1, D-2 and D-3 proved with Verus. When full, the entry with the oldest latest failure is replaced.
- **DES wrapper** (§4.3), `des.rs`: the body calls `des::Des` (RustCrypto). The only `external_body`, as approved.
- **Serialiser** for client messages, `serialize.rs` (used by P-5, the fuzz targets and the stage 4 test client).
- **Fuzzing** (3.5): `fuzz/` with targets `parser` (both configurations, a stream of messages; each parsed message re-serialises to its length and parses back to itself) and `handshake` (arbitrary bytes in pieces of 1 to 32; after success the rest goes to the parser). Seeds in `fuzz/seeds/` reach the success paths of 3.3 and 3.8. `scripts/fuzz.sh [seconds]`, CI job `fuzz` (60 s per target).
- `[package.metadata.utsushi] proofs-pending` and `#![allow(unused_variables, dead_code)]` are removed from `utsushi-rfb`; the `#[ignore]` of the P-5 property test is removed.
- **Unit tests**: version mapping (3.3, 3.5, 3.7, 3.8, `003.009`, `003.889`; refused: 3.0, 3.4, 3.6, 4.0, non-digits, wrong terminator, lower case), the full handshake fed in pieces of 1, 5, 12, 13, 30 and 100 bytes, wrong password in 3.3 and 3.8, other security types, the eight-byte password limit, bytes after ClientInit left unconsumed, every `NeedMore` and `Invalid` case, the limits exactly, padding and flags, the server message bytes, every delay value, the window, the history cap, a clock going backwards, saturation at `u64::MAX`, eviction when full, trusted sources.
- **Independent check of the cipher**: the response for password `password` and challenge `utsushi-fuzzing!` was computed with OpenSSL (`openssl enc -des-ecb -nopad`, bit-reversed key `0e86ceceeef64e26`) and is a unit test. Also the FIPS 46 textbook vector for DES itself.

## P-5 evidence (Kani)

Arm64 devcontainer, Kani 0.68.0 (CBMC 6.11.0). The harness is as approved; only `#[kani::unwind]` was varied (free, specifications §1), and returned to 40.

| Variant | Result |
|---|---|
| `unwind(40)`, as approved, 8 GB cap | Solver out of memory during propositional reduction; 492 279 steps, about 40 s |
| `unwind(10)` | Unwinding assertion fails in `memcmp` (comparing four `i32` encodings is 16 bytes), so 10 is too small; 5.5 GB peak |
| `unwind(17)`, 8 GB cap | Out of memory, 7.6 GB peak |
| `unwind(17)`, **14 GB cap** | Out of memory, 13.7 GB peak; 291 599 steps |
| `unwind(17)`, `#[kani::solver(cadical)]` | Out of memory in the same phase (it happens before the SAT solver runs) |
| Code with `Vec::with_capacity` in the parser and `reserve` in the serialiser | Worse: 1 060 118 steps, out of memory |

To see where the cost is, three scratch harnesses (not committed) split the message kinds, with `unwind(17)` and the 8 GB cap:

| Scratch harness | Result |
|---|---|
| ClientCutText only, up to 8 bytes | Proved, 19 s |
| SetEncodings only, up to 4 entries | Out of memory |
| The five fixed-length messages only | Out of memory, 788 369 steps |

Even the fixed-length messages fail, because the parser's SetEncodings loop and ClientCutText copy depend on length fields read from symbolic bytes; CBMC unrolls them on every path it cannot rule out by simplification. Design §14.3 describes this case (loops over input-dependent lengths) as a reason to prefer Verus.

## Proposal: P-5 with Verus (for the Owner's decision)

Words of §4.2, unchanged: `parse(serialize(m)) == Message(m, serialize(m).len())` for every client message.

New formal text, to replace the Kani harness as the evidence:

1. `ClientMessage::serialize` moves into `verus!` with
   `requires within_limits(*self)` and
   `ensures final(out)@ == old(out)@ + e, encodes(*self, e)` for the appended bytes `e` (and zero padding, flags 0 or 1, as a `spec fn canonical`).
2. `parse_client_message` gets one more `ensures`:
   for every `m` and `n` with `1 <= n <= buf.len()`, `encodes(m, buf[0..n])` and `message_allowed(m, *config)`, the result is `Message(m2, n)` where `m2` and `m` have the same fields and the same views of their vectors (the meaning of the derived `PartialEq`).

Together they give P-5 for **every** message within the limits (the Kani harness: up to 4 encodings and 8 bytes of cut text), and with any bytes after the message (the property test's addition). The Kani harness's other checks (no panic in `serialize` and `parse`) are Verus checks of every function. So the text is at least as strong. The property test stays as it is.

If approved: the harness `p5_round_trip` in `proofs.rs` is removed (it cannot run within the limits), specifications §3.2 and §2 are updated, and instruction §4.2 gets "Verus, property tests" for P-5, as was done for F-1 to F-7 (pull request #11). The implementation then writes the proof; G2 is measured then.

The alternative, keeping Kani with smaller bounds, would weaken the property and is not proposed.

## Changes to the formal text

None to the fixed text. Changes to text that specifications §1 leaves free:

- **`Authenticated`**: the ghost field `response` and the type invariant are removed, and the body of the closed `response()` is now `expected_response(password, challenge)`. Reason: `lemma_response_correct(&self)` is a spec-mode proof function, where Verus cannot use a type invariant (`use_type_invariant` needs a proof-mode value). The constructor still requires the correct response, so the statement of H-3 is unchanged. Specifications §3.2 H-3 is reworded to match.
- **Bodies of `wf`** (`Handshake`, `FailureTracker`).
- **Private fields**: `Handshake::phase`; `FailureTracker` keeps `model` and adds nothing else.
- **New private functions** with their own contracts: in `parse.rs` byte readers and prefix lemmas; in `handshake/` one method per phase with a shared contract `advanced`, `constant_time_eq`, `append`, `vnc_key_exec`, `read_version` and transcript lemmas; in `failure.rs` lemmas on failure-time lists (`lemma_update` is D-2 for one list) and helpers.
- **New public function**: `server::write_pixel_format`, used by ServerInit and by the serialiser.

D-2 is proved for every later time, not only `later >= now`, which the contract asks for; the contract is unchanged.

## Notes

- `step` first failed with "rlimit exceeded"; it was split into one method per phase rather than raising the rlimit. No `rlimit` was raised anywhere.
- `server.rs` and `serialize.rs` are outside `verus!`, as approved in stage 1: they only append bytes. The serialiser panics for more than 65 535 encodings or 4 GiB of text (documented), which no message within the limits reaches. If the proposal is approved, `serialize` moves into `verus!`.
- The response comparison ORs the XOR of every byte pair, so its time does not depend on where the first difference is. The compiler is not prevented from rewriting it; the delay of 3.4 bounds guessing anyway.
- `getrandom` is not a dependency of `utsushi-rfb`: the core crate reads no OS state (rule 4). The challenge is a parameter; stage 4 adds `getrandom` to `utsushi`.
- Clippy suggests `RangeInclusive::contains` in `read_version`, which `vstd` does not specify; that function allows the lint.

## Measurements (G2, design §14.3)

Arm64 devcontainer, `scripts/verify.sh`'s 8 GB cap.

| What | Time | Peak memory |
|---|---|---|
| Verus, `utsushi-rfb` (106 items: P-1 to P-4, H-1 to H-3, D-1 to D-3), after `vstd` is built | 51 s | 2.5 GB |
| Kani `p5_round_trip` | — | out of memory (above) |
| Fuzz `parser`, 60 s | 3.9 million runs | 0.6 GB |
| Fuzz `handshake`, 60 s | 9.5 million runs | 0.6 GB |

## Trust

- No new proof escapes: `scripts/check-proof-escapes.sh` passes; `verification-allowlist.txt` is unchanged (only `des.rs`).
- Verus relies on `vstd`'s specifications of: `Vec::new`, `push`, `remove`, `len`, `as_slice`, `extend_from_slice`, index assignment on `Vec` and arrays, slice indexing by `usize` and by range, `is_empty`, and `cloned` for `u8`.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `des` | `utsushi-rfb` | 0.9.0 | Expected by rule 7. Brings `cipher`, `crypto-common`, `hybrid-array`, `inout`, `typenum` |
| `libfuzzer-sys` | `fuzz/` only (own workspace) | =0.4.13 | Not in rule 7's list: the runtime `cargo-fuzz` requires (instruction 3.5). Licence `(MIT OR Apache-2.0) AND NCSA`; `deny.toml` allows NCSA for this crate only, with the reason |

Tools: `cargo-fuzz` 0.13.2 (devcontainer and CI job `fuzz`), nightly `nightly-2026-08-21` in `fuzz/rust-toolchain.toml` (the same nightly Kani installs). `cargo deny check` passes for the workspace and, with the root `deny.toml`, for `fuzz/`; the CI job `linux` runs both.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo deny --manifest-path fuzz/Cargo.toml --config deny.toml check
scripts/check-proof-escapes.sh
scripts/verify.sh        # fails at p5_round_trip, see Status
scripts/fuzz.sh 60
```

## Open questions (Owner)

1. P-5: approve the proposal above, or decide otherwise. Stage 3 cannot meet its exit until then.
2. The commits of this branch are unsigned, because the container has no GPG secret key.
