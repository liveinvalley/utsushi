# P1 stage 3 report: `utsushi-rfb`

Date: 2026-12-10. Branch: `p1/stage-3-rfb`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criterion: `scripts/verify.sh`, `cargo test -p utsushi-rfb` and the fuzz job pass in the container and in CI. All three pass in the container; CI runs on the pull request.

The approved Kani harness for P-5 did not fit the limits of design §14.2. Work on it stopped under rule 5, this report proposed Verus text, and the Owner approved it (specifications v1.3, instruction v1.5). P-5 is now proved with Verus, and the harness is removed.

## Done

- **Parser** (instruction 3.2), `parse.rs`: P-1 to P-5 proved with Verus (P-5 together with the serialiser). SetPixelFormat, SetEncodings, FramebufferUpdateRequest, KeyEvent, PointerEvent, ClientCutText, and type 255 sub-type 0 when enabled; everything else is `Invalid`.
- **Handshake** (3.1), `handshake/`: versions 3.3, 3.7, 3.8; VNC Authentication only; DES-ECB of both challenge halves under the bit-reversed key; constant-time comparison of the response; SecurityResult with the 3.8 failure reason; ClientInit. H-1, H-2 and H-3 proved with Verus.
- **Server messages** (3.3), `server.rs`: ServerInit, FramebufferUpdate header, rectangle header, CopyRect; each takes `&Authenticated` (H-3). `SERVER_PIXEL_FORMAT` as in 3.1.
- **Failure tracker** (3.4), `failure.rs`: D-1, D-2 and D-3 proved with Verus. When full, the entry with the oldest latest failure is replaced.
- **DES wrapper** (§4.3), `des.rs`: the body calls `des::Des` (RustCrypto). The only `external_body`, as approved.
- **Serialiser** for client messages, `serialize.rs`, inside `verus!`: it appends a canonical encoding of the message (P-5). Used by the fuzz targets and the stage 4 test client.
- **Fuzzing** (3.5): `fuzz/` with targets `parser` (both configurations, a stream of messages; each parsed message re-serialises to its length and parses back to itself) and `handshake` (arbitrary bytes in pieces of 1 to 32; after success the rest goes to the parser). Seeds in `fuzz/seeds/` reach the success paths of 3.3 and 3.8. `scripts/fuzz.sh [seconds]`, CI job `fuzz` (60 s per target).
- The Kani harness `p5_round_trip` and `src/proofs.rs` are removed (P-5 decision below); `utsushi-rfb` has no Kani harness.
- `[package.metadata.utsushi] proofs-pending` and `#![allow(unused_variables, dead_code)]` are removed from `utsushi-rfb`; the `#[ignore]` of the P-5 property test is removed.
- **Unit tests**: version mapping (3.3, 3.5, 3.7, 3.8, `003.009`, `003.889`; refused: 3.0, 3.4, 3.6, 4.0, non-digits, wrong terminator, lower case), the full handshake fed in pieces of 1, 5, 12, 13, 30 and 100 bytes, wrong password in 3.3 and 3.8, other security types, the eight-byte password limit, bytes after ClientInit left unconsumed, every `NeedMore` and `Invalid` case, the limits exactly, padding and flags, the server message bytes, every delay value, the window, the history cap, a clock going backwards, saturation at `u64::MAX`, eviction when full, trusted sources.
- **Independent check of the cipher**: the response for password `password` and challenge `utsushi-fuzzing!` was computed with OpenSSL (`openssl enc -des-ecb -nopad`, bit-reversed key `0e86ceceeef64e26`) and is a unit test. Also the FIPS 46 textbook vector for DES itself.

## P-5: why the Kani harness was replaced

Arm64 devcontainer, Kani 0.68.0 (CBMC 6.11.0). The harness is as approved; only `#[kani::unwind]` was varied (free, specifications §1).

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

## P-5 with Verus (approved by the Owner)

The Owner approved the proposal of the first version of this report. The formal text (specifications v1.3 §3.2 has the strength comparison):

1. `ClientMessage::serialize` is inside `verus!`, `requires within_limits(*self)`, and ensures that it appends at least one byte, keeps what `out` held, and that the appended bytes `e` satisfy `encodes(*self, e)` and `canonical(*self, e)` (new `open spec fn` in `messages.rs`: zero padding, flags 0 or 1).
2. `parse_client_message` has one more `ensures`, marked P-5: for every `m` and `n` with `1 <= n <= buf.len()`, `encodes(m, buf[0..n])` and `message_allowed(m, *config)`, the result is `Message(m2, n)` with `same_message(m2, m)` (new `open spec fn` in `messages.rs`: equal fields and equal vector contents, the meaning of the derived `PartialEq`).

The proof: `parse_client_message` calls a private `parse_message` (the former body), whose contract also says which length a `NeedMore` asks for and that `Invalid` means the first bytes are refused; two lemmas show that an encoded message has exactly that length and is not refused, and that two messages encoded by the same bytes are the same message.

To check that the new contracts are not vacuous, two deliberate errors were tried and refused by Verus, then removed: a parser that refuses cut text of exactly `MAX_CUT_TEXT` bytes (fails the P-5 `ensures`), and a serialiser that writes a non-zero padding byte in KeyEvent (fails `canonical`).

## Changes to the formal text

To the fixed text: only P-5, as approved (above). Changes to text that specifications §1 leaves free:

- **`Authenticated`**: the ghost field `response` and the type invariant are removed, and the body of the closed `response()` is now `expected_response(password, challenge)`. Reason: `lemma_response_correct(&self)` is a spec-mode proof function, where Verus cannot use a type invariant (`use_type_invariant` needs a proof-mode value). The constructor still requires the correct response, so the statement of H-3 is unchanged. Specifications §3.2 H-3 is reworded to match.
- **Bodies of `wf`** (`Handshake`, `FailureTracker`).
- **Private fields**: `Handshake::phase`; `FailureTracker` keeps `model` and adds nothing else.
- **New private functions** with their own contracts: in `parse.rs` byte readers and prefix lemmas; in `handshake/` one method per phase with a shared contract `advanced`, `constant_time_eq`, `append`, `vnc_key_exec`, `read_version` and transcript lemmas; in `failure.rs` lemmas on failure-time lists (`lemma_update` is D-2 for one list) and helpers.
- **New public function**: `server::write_pixel_format`, used by ServerInit.
- `append` moved from `handshake/` to `messages.rs` (crate-private), shared with the serialiser.

D-2 is proved for every later time, not only `later >= now`, which the contract asks for; the contract is unchanged.

## Notes

- `step` first failed with "rlimit exceeded"; it was split into one method per phase rather than raising the rlimit. No `rlimit` was raised anywhere.
- `server.rs` is outside `verus!`, as approved in stage 1: it only appends bytes.
- The response comparison ORs the XOR of every byte pair, so its time does not depend on where the first difference is. The compiler is not prevented from rewriting it; the delay of 3.4 bounds guessing anyway.
- `getrandom` is not a dependency of `utsushi-rfb`: the core crate reads no OS state (rule 4). The challenge is a parameter; stage 4 adds `getrandom` to `utsushi`.
- Clippy suggests `RangeInclusive::contains` in `read_version`, which `vstd` does not specify; that function allows the lint.

## Measurements (G2, design §14.3)

Arm64 devcontainer, `scripts/verify.sh`'s 8 GB cap.

| What | Time | Peak memory |
|---|---|---|
| Verus, `utsushi-rfb` (117 items: P-1 to P-5, H-1 to H-3, D-1 to D-3), after `vstd` is built | 51 s | 2.5 GB |
| `scripts/verify.sh`, whole workspace | 64 s | — |
| Fuzz `parser`, 60 s | 2.1 million runs, no failure | 0.6 GB |
| Fuzz `handshake`, 60 s | 9.7 million runs, no failure | 0.6 GB |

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
scripts/verify.sh
scripts/fuzz.sh 60
```

## Open questions (Owner)

1. The commits of this branch are unsigned, because the container has no GPG secret key.
