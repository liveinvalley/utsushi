# P1 specifications

Version 1.0 (2026-12-10), P1 stage 1. For approval by the Owner (design §14.1, ADR-015).

This document maps each verified property of the [P1 instruction](../instructions/p1.md) §4 to its formal text, and says how the text expresses the words. The formal text is in the code; where this document and the code differ, the code is what gets approved.

## 1. What is fixed by approval

After approval, a change to any of the following needs the Owner's approval (P1 instruction §2 rule 5). Stages 2 and 3 may change them only to fix syntax that does not compile, listing each such change in their report, or through rule 5: new formal text, possibly with another tool, that is at least as strong, proposed with evidence and approved before the implementation changes (ADR-015, second amendment).

| Kind | Fixed | Not fixed (free for stages 2 and 3) |
|---|---|---|
| Verus | `pub` types and the signatures of `pub` functions; `requires` and `ensures`; every `open spec fn` with its body; the statements of `proof fn` lemmas; the body of `FailureTracker::source_count` | Function bodies; proof bodies; private fields; private functions; bodies of `closed spec fn` (except `source_count`); bodies of the `wf` invariants |
| Kani | Each harness: its inputs, their bounds, its assertions, and the helper predicates in the same file | `#[kani::unwind]` values |
| Property tests | Each property, its assertions, its generators and their ranges | The number of cases; the `#[ignore]` attributes, which the stage that implements the code removes |

Why the "not fixed" column cannot weaken a property:

- **`#[kani::unwind]`.** Kani checks unwinding assertions by default, and `scripts/verify.sh` does not turn them off. A bound that is too small makes the harness fail; it never hides a case.
- **Bodies of `closed spec fn`.** Each closed function (`Handshake::received`, `FailureTracker::times` and others) gets its meaning from the `ensures` of the functions that change or read the state. For example, `Handshake::step` ensures that `received()` grows by exactly the bytes consumed; `FailureTracker::not_before` returns a value equal to `not_before_spec(times(s), now)`, so the ghost history *is* the behaviour. Two exceptions: `FailureTracker::source_count` measures the memory held (D-3), so its body (`self.entries@.len()`) is fixed; and `is_trusted` is pinned by the `ensures` of `FailureTracker::new`.
- **Bodies of `wf`.** Each constructor `ensures wf()`, and every operation `requires` and `ensures` it, so `wf` cannot be `false`. It carries proof facts, not requirements.

## 2. Where the formal text is

| Crate | File | Content |
|---|---|---|
| `utsushi-fb` | `src/proofs.rs` | Kani harnesses F-1 to F-7 |
| `utsushi-fb` | `src/properties.rs` | Property tests for F-2, F-5, F-6 |
| `utsushi-fb` | `src/rect.rs`, `region.rs`, `damage.rs`, `frame.rs`, `pixel.rs`, `tile.rs`, `cursor.rs` | Types and signatures the harnesses call; bodies are stubs |
| `utsushi-rfb` | `src/messages.rs` | Message types, `spec fn encodes` (the encoding of each client message), limits |
| `utsushi-rfb` | `src/parse.rs` | `ParserConfig`, `parse_client_message` with P-1 to P-4 |
| `utsushi-rfb` | `src/handshake/mod.rs` | `Handshake` with H-1 and H-2, transcript and key `spec fn`s |
| `utsushi-rfb` | `src/handshake/authenticated.rs` | `Authenticated` (H-3) |
| `utsushi-rfb` | `src/server.rs` | Server-message writers, each taking `&Authenticated` (H-3) |
| `utsushi-rfb` | `src/failure.rs` | `FailureTracker` with D-1 to D-3 |
| `utsushi-rfb` | `src/des.rs` | The trusted DES wrapper (§4.3) |
| `utsushi-rfb` | `src/proofs.rs`, `src/properties.rs` | P-5 (Kani, property test); `src/serialize.rs` has the serialiser it uses |

Until stages 2 and 3 prove them, both crates carry `[package.metadata.utsushi] proofs-pending = true`. For such a crate `scripts/verify.sh` runs Verus with `--no-verify` (types, modes and visibility of the specifications are checked; nothing is proved) and compiles the Kani harnesses with `--only-codegen`; it ends with a line naming the crates for which nothing was proved. Stage 2 removes the table from `utsushi-fb`, stage 3 from `utsushi-rfb`.

## 3. Properties

### 3.1 `utsushi-fb`

Kani harnesses state their predicates (`covers`, `inside`, `intersect`, ...) themselves, in `u64` arithmetic, without calling the code under test. Where a harness needs "every pixel", it picks one arbitrary pixel: Kani proves the assertion for all values of it.

**F-1** (`f1_rect_operations`). Two arbitrary rectangles, an arbitrary frame size, an arbitrary pixel, all `u32` (pixel `u64`). Kani's overflow and panic checks give "never overflow and never panic". The result of `intersect` lies inside both operands, the result of `clip` inside the operand and the frame. *Added:* both results are non-empty and cover exactly the common pixels, and `None` means there is none; otherwise a function returning `None` always would pass. `bounding_box` covers both operands when its width and height fit in `u32`.

**F-2** (`f2_region_add`; property test `f2_region_add`). Frame up to 8×8, 4 adds of arbitrary rectangles. Before each add the harness records whether the pixel is covered; after it, if the pixel is inside the frame and was covered or lies in the added rectangle, it must be covered. Every rectangle lies inside the frame; the count is at most `MAX_REGION_RECTS`. The Kani bound never reaches 64 rectangles, so the property test covers the bounding-box case: frames up to 64×64, up to 100 adds, every pixel checked.

**F-3** (`f3_no_move_from_damage`). Arbitrary frame size; 4 arbitrary operations (`take_update`, `on_full`, or `on_frame` with at most one arbitrary move and up to 2 arbitrary dirty rectangles). The harness copies the pending damage before `on_frame`; if the queue grew, the new move's source must not intersect that copy. Because moves are handled before dirty rectangles, that copy is exactly the pending damage at the moment of the decision. *Added:* the queued move is the given move, unchanged, non-empty and inside the frame (needed by F-4 and by RFB, which requires CopyRect inside the frame).

**F-4** (`f4_update_reproduces_frame`). As worded: frames of 1×1 to 4×4 one-byte pixels, equal at the start; up to 2 server frames with up to 1 move and up to 2 dirty rectangles each, moves and dirty rectangles inside the frame; the server frame is changed by the move (through a temporary copy) and then by arbitrary values in the dirty rectangles; an optional `take_update` after the first frame; after the final one the client frame equals the server frame. The client applies moves in order, then copies the server's current pixels of the damage, asserting that every rectangle lies inside the frame.

**F-5** (`f5_pixel_conversion`; property tests `f5_*`). Any pixel format; if `validate` accepts it, a frame of up to 4×2 pixels with up to 4 bytes of row padding and an arbitrary rectangle are converted; the output grows by exactly (clipped width × clipped height × bytes per pixel). Safe Rust turns any out-of-bounds access into a panic, which Kani reports. *Added:* `validate` and `FrameRef::new` accept exactly what their rules say, so that refusing everything cannot pass. The property test compares every output byte with `reference_pixel`, written in the test from the formula of instruction 2.1, for frames up to 16×16, padding up to 8 bytes, rectangles near the frame and arbitrary ones, and output appended after up to 3 existing bytes.

**F-6** (`f6_changed_tiles`; property test `f6_changed_tiles`). Kani: frames up to 130×2 with equal size and stride (up to 4 bytes of padding); every returned tile lies inside the frame; if the arbitrary pixel differs in any of its 4 bytes, a returned tile covers it. Property test: frames up to 200×130, up to 8 changed bytes (padding included), the same two assertions. *Added in the property test:* the result is exactly the set of 64×64 grid tiles, clipped at the edges, that contain a difference (the content of instruction 2.1).

**F-7** (`f7_cursor_conversion`). Any of the three shape types; width up to 4; height up to 4 (up to 8 for monochrome, whose header counts both masks); arbitrary pitch and hot spot; any buffer of up to 80 bytes; any valid pixel format. "Never reads outside the shape buffer" is the absence of panics, as in F-5. If a cursor is returned, its mask has `ceil(w/8) × h` bytes. *Added:* the cursor has the shape's width and height, and `w × h × bytes per pixel` bytes of pixels.

### 3.2 `utsushi-rfb`

**P-1** (`parse_client_message`). The function has no `requires`. Verus proves for every call that no arithmetic overflows, no index is out of bounds, no panic is reachable, and every loop terminates (this Verus release requires a `decreases` clause on executable loops; the escape that turns it off is refused by `check-proof-escapes.sh`). That is the formal text of P-1. Allocation failure is outside the model; the allocations are bounded by P-3 and P-4.

**P-2** (`parse_client_message`, first `ensures`; `messages::encodes`). If the result is `Message(m, n)`, then `1 <= n <= buf.len()` and `encodes(m, buf[0..n])`. `encodes` gives, per message type, the length and the value of every byte that carries information: the type byte, each field in big-endian order, every SetEncodings entry, and every byte of the cut text.

**P-3** (same `ensures`, `NeedMore` arm). `buf.len() < k <= MAX_CLIENT_MESSAGE`, with `MAX_CLIENT_MESSAGE = 8 + MAX_CUT_TEXT`, the longest message the limits allow.

**P-4** (`ensures` of `parse_client_message`; `parse::type_enabled`, `message_allowed`). Four implications give `Invalid` as soon as the bytes that show the problem are in the buffer: a type that is unknown or not enabled (255 without the QEMU acknowledgement); type 255 with a sub-type other than 0; SetEncodings with more than `MAX_ENCODINGS` entries; ClientCutText longer than `MAX_CUT_TEXT`. In addition, every returned message satisfies `message_allowed`.

**P-5** (`p5_round_trip` in `proofs.rs` and in `properties.rs`). For every message within the limits, with the configuration that enables type 255: serialise, parse, and get back the same message and the full length. Kani: up to 4 encodings, up to 8 bytes of cut text, all other fields arbitrary. Property test: up to `MAX_ENCODINGS` encodings, up to 4096 bytes of cut text. *Added in the property test:* the same result with up to 16 more bytes after the message, as in a stream.

**H-1** (`Handshake::step`, `ensures` marked H-1; `ParserConfig::new`).
- Server side: `server_output_allowed(sent, challenge)`. `sent` is everything the handshake has emitted (`new` and every `step`); it must be the start of one of the six complete transcripts (3.3, 3.7 or 3.8; success or failure). Each transcript is spelt out byte by byte as ProtocolVersion, security types, the challenge, and SecurityResult with the failure reason in 3.8. So every byte belongs to one of the five message kinds of the words, and they come in protocol order.
- Client side: `received()` grows by exactly the bytes consumed, and never exceeds `MAX_HANDSHAKE_INPUT` (30: version, security type, response, ClientInit). The handshake consumes nothing beyond ClientInit, so the rest of the buffer stays for the parser.
- The parser needs a `ParserConfig`, and outside test builds the only constructor is `ParserConfig::new(&Authenticated)`. So no client byte can reach the parser before success (see 4, reading 5).

**H-2** (`Handshake::step`, `ensures` marked H-2; `client_transcript_authenticated`, `expected_response`, `vnc_key`). If the step reports `Success`, the bytes received are a complete client handshake (a ProtocolVersion that maps to 3.3, then the 16-byte response, then ClientInit; or one that maps to 3.7 or 3.8, then type 2, the response, ClientInit), and the response equals `expected_response(password, challenge)`: DES of each 8-byte half of the challenge under `vnc_key(password)`, which takes the first 8 bytes of the password, zero-pads and bit-reverses each. The returned `Authenticated` carries the same password and challenge.

**H-3** (`handshake/authenticated.rs`; `server.rs`; `parse.rs`). `Authenticated` has only private fields, so it cannot be built outside its module, and its only constructor `new` is `pub(super)`, so only the `handshake` module can call it. Its `requires` is a correct response, and a type invariant keeps that fact with every value (`lemma_response_correct` states it for users). Every function that produces ServerInit (which carries the server name) or a FramebufferUpdate header or rectangle takes `&Authenticated`; pixel and cursor data are appended after such a header.

**D-1** (`failure.rs`: `delay_ms`, `lemma_delay_monotone`, `lemma_delay_bounded`, `delay_for`). `delay_ms` is the formula of 3.4 (0 for no failure, else the smaller of `1000 × 2^(n−1)` ms and 30 000 ms). Two lemmas state that it is non-decreasing and at most 30 000 ms; `delay_for` returns exactly `delay_ms`.

**D-2** (`FailureTracker::record_failure`, `ensures` marked D-2). For every `later >= now`, `not_before_spec(times(s), later)` after the call is at least what it was before. `not_before_spec` is the latest failure time plus `delay_ms` of the number of failures that still count at `later` (0 if none counts). *Added:* unless `s` is trusted, the new failure counts at `now`; a trusted source is not recorded. Without this, a tracker that records nothing would satisfy D-2.

**D-3** (`ensures` marked D-3 on `record_failure`, `record_success`; `new` ensures 0). `source_count()`, the number of entries the tracker keeps in memory, never exceeds `MAX_SOURCES` (4096). Reading-only operations take `&self`.

**§4.3** (`des.rs`). `des_encrypt_spec` is an uninterpreted `spec fn`: the proofs know only that it is a function of key and block. The wrapper `des_encrypt` has `#[verifier::external_body]` and ensures that its result equals `des_encrypt_spec(key, block)`. `des.rs` is the only file in `verification-allowlist.txt`.

## 4. Readings where the words left a choice

1. **Rectangles beyond `u32`.** A `Rect` may have `x + w` above `u32::MAX`. All predicates compute edges in `u64`. `bounding_box` saturates its width and height at `u32::MAX`; F-1 checks that it covers both operands only when the true box fits.
2. **Moves outside the frame.** Instruction 2.1 does not say what happens to a move that is empty or not inside the frame. `on_frame` treats it like a move that cannot be queued: its destination, clipped, becomes damage.
3. **`ConnectionDamage::new`** starts with the whole frame as damage (the client has nothing yet), and `on_resize(size)` is `on_full` for a new frame size, because `on_full()` has no size argument.
4. **`validate`, "max << shift fits in bits per pixel".** Read as: shift below bits per pixel, and `max × 2^shift < 2^bpp`. A channel with maximum 0 and a shift of bits per pixel or more is refused.
5. **H-1, "no client byte is passed to the client-message parser".** This is a property of how the connection code (stage 4) uses two pure functions; the core crate cannot see that code. The formal text makes it impossible outside tests: the parser needs a `ParserConfig`, and only `ParserConfig::new(&Authenticated)` makes one. `ParserConfig::for_tests` exists only under `cfg(test)`, `cfg(kani)` and `cfg(fuzzing)`, because the P-5 harnesses, the property test and the fuzz targets of stage 3 have no handshake.
6. **H-1, when the handshake "reports success".** After the ClientInit byte. SecurityResult OK is therefore sent before success, which the words allow; ServerInit after, with `Authenticated`.
7. **Padding and flags.** RFC 6143 says padding is ignored, and defines flags as 0 or 1. The parser accepts any value in padding bytes, and treats any non-zero flag byte (and the 16-bit down flag of type 255) as true. The serialiser writes zeros and 1.
8. **P-5, "every client message".** Every message within the limits, with type 255 enabled; messages over the limits cannot round-trip, because P-4 makes them `Invalid`.
9. **Failure window.** "Within the last 10 minutes" is read as a sliding window: a failure at `t` counts while `now < t + 10 min`. A failure with `t > now` (clock went backwards) counts too, so no delay can shrink that way. At most 16 failure times are kept per source; the delay is constant from 6 failures on, so the count the delay uses is unaffected, but `failures()` reports at most 16.
10. **Tracker full.** "The source with the oldest last failure is dropped": D-2 is about the recorded source, which is never the one dropped.
11. **Time.** Milliseconds from a monotonic clock, as `u64`, passed in by the caller; `not_before` saturates at `u64::MAX`.
12. **Sources.** `Source(u128)`: an IPv6 address, or an IPv4 address mapped into IPv6. `std::net::IpAddr` would need an external type specification in Verus, which is a proof escape.
13. **F-7 bounds.** The instruction fixes the shape size (4×4); the buffer bound (80 bytes) and arbitrary pitch and hot spot are this document's choice.
14. **F-5, "a frame of up to 4×2 pixels".** Rows may have up to 4 bytes of padding, because real frames have a stride; the harness converts an arbitrary rectangle, of which the whole frame is one case.

## 5. Not stated formally

- That a full, valid client message in the buffer is parsed (the converse of P-2). P-5 covers it for serialised messages; the fuzz targets of stage 3 add coverage.
- The version mapping and security-type handling of instruction 3.1 beyond what H-2 needs. They are covered by unit tests in stage 3 and by the client tests in stage 6.
- That the connection code applies `not_before` before starting the handshake (stage 4 tests).
- The behaviour of cursor conversion (which colours and mask bits it produces): unit tests in stage 2, client tests in stage 6.
