# P1 specifications

Version 1.0 (2026-12-10), P1 stage 1. For approval by the Owner (design §14.1, ADR-015).
Version 1.1 (2026-12-10), P1 stage 2: F-1 to F-7 move to Verus (§3.1), under ADR-015 (second amendment) and design §14.3.
Version 1.2 (2026-12-10), P1 stage 2: the Kani cross-check of F-2 is removed, by the Owner's decision (§3.1).
Version 1.3 (2026-12-10), P1 stage 3: P-5 moves to Verus (§3.2), approved by the Owner under ADR-015 (second amendment); the Kani harness is removed.
Version 1.4 (2026-12-10), P1 stage 4: H-4, P-6 and F-8 are added (§3.3), approved by the Owner under rule 5. They close gaps found in stage 4 between the proved core crates and the networking code that calls them. The Owner approved their formal text as merged with pull request #14 (2026-12-10); from then on it is fixed like that of versions 1.0 to 1.3 (§1).
Version 1.5 (2026-12-10): exec code moves to the Verus attribute form (§3.1), by the Owner's decision (ADR-018). The formal text is unchanged word for word.
Version 1.6 (2026-12-31), approved by the Owner on 2026-12-31 with pull request #84: V-1 to V-3 for X509Plain (§3.4), and a second constructor of `Authenticated` (H-3). The text of H-1, H-2 and H-4 is unchanged.
Version 1.7 (2026-12-31), approved by the Owner on 2026-12-31 with pull request #85: V-1 to V-3 are stronger, V-4 is new (§3.4).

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
- **Bodies of type invariants** (`#[verifier::type_invariant]`, `utsushi-fb`'s `FrameRef` and `ValidPixelFormat`). The only constructor of each must establish its invariant, so it cannot be `false`. It carries proof facts about the private fields, not requirements.

## 2. Where the formal text is

| Crate | File | Content |
|---|---|---|
| `utsushi-fb` | `src/rect.rs` | Predicates on rectangles (`covers`, `inside`, `overlap`, ...); `Rect` with F-1 |
| `utsushi-fb` | `src/region.rs` | `Region` with F-2 |
| `utsushi-fb` | `src/damage.rs` | `ConnectionDamage` with F-3 and F-4; the client model of F-4 (`Pixels`, `apply_update`, `in_sync`) |
| `utsushi-fb` | `src/frame.rs`, `src/pixel.rs` | `FrameRef::new` and `PixelFormat::validate` with their acceptance rules, `convert` with F-5 |
| `utsushi-fb` | `src/tile.rs` | `changed_tiles` with F-6 |
| `utsushi-fb` | `src/cursor.rs` | `convert_cursor` with F-7 |
| `utsushi-fb` | `src/copy.rs` | `FrameCopy` with F-8 (since version 1.4) |
| `utsushi-fb` | `src/proofs.rs` | Kani harness for F-1, kept as a cross-check (§3.1) |
| `utsushi-fb` | `src/properties.rs` | Property tests for F-2, F-5, F-6 |
| `utsushi-rfb` | `src/messages.rs` | Message types, `spec fn encodes` (the encoding of each client message), limits |
| `utsushi-rfb` | `src/parse.rs` | `ParserConfig`, `parse_client_message` with P-1 to P-4 |
| `utsushi-rfb` | `src/handshake/mod.rs` | `Handshake` with H-1, H-2 and H-4 (H-4 since version 1.4), transcript and key `spec fn`s |
| `utsushi-rfb` | `src/stream.rs` | `receive` with P-6 (since version 1.4) |
| `utsushi-rfb` | `src/handshake/authenticated.rs` | `Authenticated` (H-3) |
| `utsushi-rfb` | `src/server.rs` | Server-message writers, each taking `&Authenticated` (H-3) |
| `utsushi-rfb` | `src/failure.rs` | `FailureTracker` with D-1 to D-3 |
| `utsushi-rfb` | `src/places.rs` | `Places` with P-1 to P-4 |
| `utsushi-rfb` | `src/crowd.rs` | `Crowd` with D-5 |
| `utsushi-rfb` | `src/des.rs` | The trusted DES wrapper (§4.3) |
| `utsushi-rfb` | `src/serialize.rs`, `src/parse.rs`, `src/properties.rs` | P-5: the `ensures` of `ClientMessage::serialize` and the P-5 `ensures` of `parse_client_message` (Verus); the property test |

Until stages 2 and 3 prove them, both crates carry `[package.metadata.utsushi] proofs-pending = true`. For such a crate `scripts/verify.sh` runs Verus with `--no-verify` (types, modes and visibility of the specifications are checked; nothing is proved) and compiles the Kani harnesses with `--only-codegen`; it ends with a line naming the crates for which nothing was proved. Stage 2 removes the table from `utsushi-fb`, stage 3 from `utsushi-rfb`.

## 3. Properties

### 3.1 `utsushi-fb`

Since version 1.1, Verus is the evidence for F-1 to F-7 (ADR-015 second amendment, design §14.3). Version 1.0 had a Kani harness for each property. The harness for F-1 stays in `src/proofs.rs` as a cross-check: it still passes, but it is not the evidence. The harnesses for F-3 to F-7 are removed, because they do not fit the limits of design §14.2 and CI could not run them. The harness for F-2 was kept as a cross-check in version 1.1 and removed in version 1.2 (below). The property tests (`src/properties.rs`) are unchanged.

Exec code is in the Verus attribute form (`#[verus_verify]`, `#[verus_spec]`), and `spec fn` and `proof fn` are inside `verus!` (ADR-018). A function with a specified loop also stays in `verus!`, because stable Rust does not accept the loop's attribute: in `utsushi-fb` these are `FrameCopy::new`, `copy_rect` and `apply`, `convert_cursor`, `ConnectionDamage::on_frame`, `convert`, `Region::add` and `intersects`, `changed_tiles` and `tile_differs`. Verus skips without a message a function that has neither attribute; `scripts/check-verus-coverage.sh` fails on any such function, and CI runs it. Until version 1.5 the whole crate was inside `verus!`.

Every function of the crate is verified. Verus rejects any possible arithmetic overflow, out-of-bounds index, division by zero, oversized shift and reachable panic (`unwrap` on `None`, `panic!`, `todo!` were each tried and refused). So "never overflow", "never panic" and "no out-of-bounds access" need no statement of their own: they hold for every input of every function.

The predicates (`covers`, `inside`, `overlap`, `covered`, ...) are `open spec fn`s in the crate, in mathematical integers. They are fixed by approval like the contracts. As in version 1.0, they do not call the code under test. Where version 1.0 picked one arbitrary pixel, the contracts quantify over all pixels.

#### Evidence

Measured in the arm64 devcontainer on the stage 2 implementation draft, with `scripts/verify.sh`'s 8 GB cap.

| Property | Version 1.0 Kani harness | Reason for Verus |
|---|---|---|
| F-1 | Proved, about 5 s | The Owner's choice (pull request for version 1.1): `Region` and `ConnectionDamage` call the `Rect` operations, so Verus needs their contracts for F-2 to F-4 anyway, and those contracts are F-1. One tool is then the evidence. The claim does not get stronger: the harness already covered all `u32` inputs. |
| F-2 | Proved, 75 s, 5.7 GB peak | §14.3: a sequence of operations on state. Verus covers any frame and any number of adds. |
| F-3 | Out of memory. The approved harness (4 operations) reached 2.84 million steps and 9.8 GB under a 10 GB cap; reduced to 1 operation, it still reached the 8 GB cap. | G2 not met; §14.3: a sequence of operations on state. |
| F-4 | Stopped by hand after 12 minutes at 7.3 GB, still in symbolic execution, before the solver. | §14.3: a sequence of operations on state. Same type as F-3. |
| F-5 | Timeout after 30 minutes, 4.3 GB peak, still in symbolic execution. | G2 not met. The claim is about loops, indices and lengths; the pixel values are the property test's. |
| F-6 | Not run. | §14.3: loops (the harness needed an unwind bound of 530). |
| F-7 | Timeout after 30 minutes, 4.2 GB peak, still in symbolic execution. | G2 not met. The claim is about loops, indices and lengths. |

G2 for the new text is measured when stage 2 writes the proofs, and is recorded in the stage 2 report (the Owner's choice). A property that does not fit stops again under ADR-015.

#### Strength comparison

Each table lists every assertion of the version 1.0 harness and where the version 1.1 text states it. Bounds that version 1.0 gave are minimums (ADR-015 second amendment). "Wider" means the new text covers every case of the old one and more.

**F-1** (`rect.rs`).

| Version 1.0 (`f1_rect_operations`) | Version 1.1 | Strength |
|---|---|---|
| Inputs: two arbitrary `Rect`, an arbitrary `FrameSize`, one arbitrary `u64` pixel | Contracts hold for all values; predicates quantify over all `int` pixels | Same inputs; pixel range wider |
| No overflow, no panic (Kani's checks) | Verus checks every function (above) | Same |
| `is_empty` equals the predicate | `is_empty` ensures `r == empty(*self)` | Same |
| `intersect` is `Some(i)`: `i` inside both, non-empty, covers the pixel exactly when both do | `is_intersection`, `Some` case: the same three, for all pixels | Same |
| `intersect` is `None`: the pixel is not in both | `is_intersection`, `None` case: `!overlap`, no pixel in both | Same |
| `intersects == intersect().is_some()` | `intersects` ensures `r == overlap(..)`; `intersect` is `Some` exactly when `overlap` (a non-empty result covering exactly the common pixels has one) | Same, one step of reasoning |
| `clip`: as `intersect` with the frame rectangle | `clip` ensures `is_intersection(*self, frame_rect(size), r)` | Same |
| Both operands empty: `bounding_box` empty | Same `ensures` | Same |
| Bounding box of the non-empty operands fits in `u32`: it covers both | `bounding_box_fits` is that condition (always true with at most one non-empty operand, as in the harness) | Same |

**F-2** (`region.rs`, `Region::add`).

| Version 1.0 (`f2_region_add`) | Version 1.1 | Strength |
|---|---|---|
| Frame up to 8×8 | Any `FrameSize` | Wider |
| 4 adds from `Region::new` | `add` from any state; `new` and every operation ensure `wf` | Wider: any number of adds |
| After `new`, no rectangles | `new` ensures `rects_spec()` empty | Same |
| Pixel in the frame, covered before or in the added rectangle: covered after | For all pixels, the same | Same |
| Count at most `MAX_REGION_RECTS` | Same `ensures` | Same |
| Every rectangle inside the frame | Same `ensures` | Same |

`rects_spec()` gets its meaning from `rects()`, which ensures `r@ == self.rects_spec()`.

**F-3** (`damage.rs`, `ConnectionDamage::on_frame`, `frame_step`, `queued_ok`). *Changed in P5 (ADR-030): a move is queued whatever the pending damage; the [P5 specifications](../p5/specifications.md) §13.1 have the text that holds now. The table below is the text of P1.*

| Version 1.0 (`f3_no_move_from_damage`) | Version 1.1 | Strength |
|---|---|---|
| Any frame size; 4 operations from `new`: `take_update`, `on_full`, or `on_frame` with at most 1 move and 2 dirty rectangles | `on_frame` from any state with any number of moves and dirty rectangles; `new`, `on_full`, `on_resize`, `take_update` ensure `wf` | Wider: any sequence, including `on_resize` |
| The queue does not shrink | The old queue is a prefix of the new one | Stronger: also unchanged |
| It grows by at most the number of moves given | It grows by the moves at the indices `queued`, strictly increasing within the moves given | Same |
| A queued move equals the move given | `moves2[old len + j] == given[queued[j]]` | Same |
| Its source has no pixel in common with the pending damage before the call | `queued_ok`: no `overlap` with any rectangle of the damage before the call | Same |
| (With one move per call, that damage is the pending damage when it was queued) | With several moves, `queued_ok` also excludes the destinations of the earlier moves of the call that were not queued: the damage they add before the decision | Same for one move; wider for several |
| Its source is non-empty | Same, in `queued_ok` | Same |
| Its source and destination lie inside the frame | Same (`move_inside`) | Same |

With several moves in a call, the pending damage at the moment of a decision can be larger than the old damage plus those destinations, when `Region::add` merges rectangles into a bounding box. That state exists only inside the call, and a caller cannot observe it. The text states what it adds by definition.

**F-4** (`damage.rs`: `in_sync`, the `ensures` of `new`, `on_frame`, `on_full`, `on_resize`, `take_update`, and `lemma_take_update`).

The client model: a frame is a function from pixel coordinates to a byte (`Pixels`). `move_pixels` copies a move through a temporary buffer, as the harness's `apply_move` does. `apply_update` applies the moves in order, then takes the damage's pixels from the server frame, as the harness's `apply_update` does. `in_sync(moves, damage, size, client, server)` holds when a client showing `client` that applies those moves and damage shows `server` at every pixel of the frame.

The harness's scenario follows from the contracts in four steps:

1. `new` ensures `in_sync` for any frames.
2. `take_update` returns exactly the pending moves and damage and leaves nothing pending. `lemma_take_update` turns `in_sync` into "the client shows the server frame, and is in sync with nothing pending".
3. `on_frame` keeps `in_sync` when the server frame changes by the moves and then only inside the dirty rectangles.
4. The last `take_update` gives a client equal to the server.

| Version 1.0 (`f4_update_reproduces_frame`) | Version 1.1 | Strength |
|---|---|---|
| Frames of 1×1 to 4×4 one-byte pixels | Any frame size, one-byte pixels | Wider |
| Client and server equal at the start; the first `take_update` applied | `new` ensures `in_sync` for any client and server | Wider: also when they differ |
| Up to 2 server frames | Any number (`on_frame` keeps `in_sync` from any state) | Wider |
| Up to 1 move per frame, inside the frame | Any number of moves, each inside the frame (premise of the `on_frame` `ensures`) | Wider |
| Up to 2 dirty rectangles per frame, inside the frame, with arbitrary values written after the move | Any dirty rectangles; the new server frame equals the old one after the moves, except inside them (`changed_only_in`), so any values there | Wider |
| An optional `take_update` after the first frame | `take_update` at any point (step 2) | Wider |
| Every move of an update lies inside the frame (asserted by `apply_move`) | `take_update` ensures each returned move is non-empty and inside the frame | Same |
| Every damage rectangle of an update lies inside the frame (asserted by `apply_update`) | `take_update` ensures it | Same |
| After the final `take_update`, `client == server` | Step 4: equal at every pixel of the frame | Same; see below |

The harness compared whole 4×4 arrays, including the pixels outside a smaller frame. The harness's model never writes those pixels: its moves and dirty rectangles lie inside the frame, and so, as asserted, do the update's moves and damage. They stay equal for that reason, whatever `ConnectionDamage` does. The new text keeps the assertions that make this so (the two rows on the update's moves and damage).

**F-5** (`frame.rs`, `pixel.rs`).

| Version 1.0 (`f5_pixel_conversion`) | Version 1.1 | Strength |
|---|---|---|
| Any `PixelFormat`: `validate()` is `Some` exactly when the rule holds | `validate` ensures `r.is_some() == format_is_valid(*self)` | Same |
| The rule: `(max as u64) << shift < 1 << bpp`, with `shift < bpp` | `max × 2^shift < 2^bpp`, with `shift < bpp` (no overflow in `u64` for `bpp ≤ 32`, so equal) | Same |
| (The harness reads bytes per pixel from the format it validated) | `validate` ensures that the result holds that format | Makes the harness's reading explicit |
| Frame up to 4×2, up to 4 bytes of row padding, buffer up to 40 bytes | Any buffer, size and stride | Wider |
| `FrameRef::new` is `Some` exactly when the rule holds | Same `ensures`, in integers (the harness's `u64` did not overflow at its bounds) | Same |
| Arbitrary rectangle; output with 0 or 1 bytes before | Any rectangle; any output vector | Wider |
| The output grows by clipped width × clipped height × bytes per pixel | Same (`clipped_len` is the harness's `clipped_size`) | Same |
| No out-of-bounds access (Kani) | Verus | Same |

Formats and frames reach `convert` only through `validate` and `FrameRef::new`; the type invariants carry their rules into `convert`.

**F-6** (`tile.rs`, `changed_tiles`).

| Version 1.0 (`f6_changed_tiles`) | Version 1.1 | Strength |
|---|---|---|
| Frames up to 130×2, equal in size and stride, up to 4 bytes of padding, buffers of exactly `stride × height` bytes | Any two frames | Wider |
| Every returned tile lies inside the frame | Every returned tile lies inside `new`'s frame, whatever the frames | Wider |
| A pixel whose 4 bytes differ (slices compared) lies in a returned tile | For frames of equal size and stride, every pixel of the frame with a differing byte (`pixel_differs`) lies in a returned tile | Same, for all pixels |

**F-7** (`cursor.rs`, `convert_cursor`).

| Version 1.0 (`f7_cursor_conversion`) | Version 1.1 | Strength |
|---|---|---|
| Any of the three shape types, width up to 4, height up to 4 (8 for monochrome), arbitrary pitch and hot spot, buffer up to 80 bytes, any valid format | Any header, buffer and valid format | Wider |
| Never panics, never reads outside the buffer (Kani) | Verus | Same |
| If `Some`: width and height equal the shape's (height halved for monochrome) | Same (`cursor_height`) | Same |
| The mask has `ceil(w/8) × h` bytes | `(w + 7) / 8 × h` | Same |
| The pixels have `w × h × bytes per pixel` bytes | Same | Same |

#### Kani cross-checks

`f1_rect_operations` is unchanged and keeps its bounds. It runs in `scripts/verify.sh` with the other Kani harnesses. It is not the evidence for F-1, so a failure means the Verus contract or the harness has a defect to find. It does not mean the claim is unproved.

`f2_region_add` is removed (version 1.2, the Owner's decision in stage 2). It fits the limits only when `Region` keeps its rectangles in a fixed array: 70 s and 4.6 GB. With a `Vec`, which the Owner prefers for the code, Kani's model of `Vec` runs out of memory: 7.7 GB at unwind 6 and at unwind 10, 7.6 GB with `Vec::with_capacity(64)`. The Verus proof of F-2 covers any frame and any number of adds, and the F-2 property test (frames up to 64×64, up to 100 adds, every pixel) stays.

### 3.2 `utsushi-rfb`

Exec code is in the Verus attribute form, as in `utsushi-fb` (§3.1, ADR-018). These stay in `verus!`:

- Functions with a specified loop: `count_times`, `latest_time`, `updated_times`, `FailureTracker::find`, `trusted_contains` and `oldest`, `append`, `ClientMessage::encoding`, `parse_message`, `receive`, `constant_time_eq`, `vnc_key_exec`, `read_version` and `Handshake::step`.
- Functions that build or take `Ghost` values. `Ghost(...)` expressions need `verus!` (Verus guide), and ghost parameters of `pub` functions are part of their approved signatures. These are `FailureTracker::new`, `record_failure` and `record_success`, `Authenticated::new`, and the `Handshake` methods `new`, `take`, `on_version`, `on_security_type`, `on_response`, `on_client_init` and `advance`.
- Enums that spec code tests with `is` or `->`: `Status`, `Phase`, `ClientMessage` and `ParseResult`. Outside `verus!`, Verus does not generate those accessors.

`des_encrypt` is outside `verus!` as `#[verus_verify(external_body)]` with `#[verus_spec]`. It is still the one trusted function, and its `ensures` is unchanged.

**P-1** (`parse_client_message`). The function has no `requires`. Verus proves for every call that no arithmetic overflows, no index is out of bounds, no panic is reachable, and every loop terminates (this Verus release requires a `decreases` clause on executable loops; the escape that turns it off is refused by `check-proof-escapes.sh`). That is the formal text of P-1. Allocation failure is outside the model; the allocations are bounded by P-3 and P-4.

**P-2** (`parse_client_message`, first `ensures`; `messages::encodes`). If the result is `Message(m, n)`, then `1 <= n <= buf.len()` and `encodes(m, buf[0..n])`. `encodes` gives, per message type, the length and the value of every byte that carries information: the type byte, each field in big-endian order, every SetEncodings entry, and every byte of the cut text.

**P-3** (same `ensures`, `NeedMore` arm). `buf.len() < k <= MAX_CLIENT_MESSAGE`, with `MAX_CLIENT_MESSAGE = 8 + MAX_CUT_TEXT`, the longest message the limits allow.

**P-4** (`ensures` of `parse_client_message`; `parse::type_enabled`, `message_allowed`). Four implications give `Invalid` as soon as the bytes that show the problem are in the buffer: a type that is unknown or not enabled (255 without the QEMU acknowledgement); type 255 with a sub-type other than 0; SetEncodings with more than `MAX_ENCODINGS` entries; ClientCutText longer than `MAX_CUT_TEXT`. In addition, every returned message satisfies `message_allowed`.

**P-5** (since version 1.3; `ClientMessage::serialize` in `serialize.rs`, the `ensures` marked P-5 of `parse_client_message`, `messages::same_message` and `canonical`; the property test in `properties.rs`). Two contracts together:
- `serialize` requires `within_limits(m)` and ensures that it appends bytes `e`, at least one, with `encodes(m, e)` and `canonical(m, e)` (zero padding, flags 0 or 1).
- `parse_client_message` ensures: for every `m` and `n` with `1 <= n <= buf.len()`, `encodes(m, buf[0..n])` and `message_allowed(m, config)`, the result is `Message(m2, n)` with `same_message(m2, m)`: equal fields and equal contents of the vectors, which is what the derived `PartialEq` compares.

With `buf = serialize(m)` and the configuration that enables type 255, the two give `parse(serialize(m)) == Message(m, serialize(m).len())` for every message within the limits, and the same with any bytes after the message. *Kept from version 1.0:* the property test (up to `MAX_ENCODINGS` encodings, up to 4096 bytes of cut text, up to 16 bytes after the message).

**H-1** (`Handshake::step`, `ensures` marked H-1; `ParserConfig::new`).
- Server side: `server_output_allowed(sent, challenge)`. `sent` is everything the handshake has emitted (`new` and every `step`); it must be the start of one of the six complete transcripts (3.3, 3.7 or 3.8; success or failure). Each transcript is spelt out byte by byte as ProtocolVersion, security types, the challenge, and SecurityResult with the failure reason in 3.8. So every byte belongs to one of the five message kinds of the words, and they come in protocol order.
- Client side: `received()` grows by exactly the bytes consumed, and never exceeds `MAX_HANDSHAKE_INPUT` (30: version, security type, response, ClientInit). The handshake consumes nothing beyond ClientInit, so the rest of the buffer stays for the parser.
- The parser needs a `ParserConfig`, and outside test builds the only constructor is `ParserConfig::new(&Authenticated)`. So no client byte can reach the parser before success (see 4, reading 5).

**H-2** (`Handshake::step`, `ensures` marked H-2; `client_transcript_authenticated`, `expected_response`, `vnc_key`). If the step reports `Success`, the bytes received are a complete client handshake (a ProtocolVersion that maps to 3.3, then the 16-byte response, then ClientInit; or one that maps to 3.7 or 3.8, then type 2, the response, ClientInit), and the response equals `expected_response(password, challenge)`: DES of each 8-byte half of the challenge under `vnc_key(password)`, which takes the first 8 bytes of the password, zero-pads and bit-reverses each. The returned `Authenticated` carries the same password and challenge.

**H-3** (`handshake/authenticated.rs`; `server.rs`; `parse.rs`). `Authenticated` has only private fields, so it cannot be built outside its module, and its only constructor `new` is `pub(super)`, so only the `handshake` module can call it. Its `requires` is a correct response, and `response()` is defined as that correct response, so the fact holds for every value (`lemma_response_correct` states it for users). *Changed in stage 3, free text only (§1):* version 1.0 kept the response in a ghost field with a type invariant, but `lemma_response_correct` takes `self` in spec mode, where Verus cannot use a type invariant; the body of the closed `response()` now gives the same fact. Every function that produces ServerInit (which carries the server name) or a FramebufferUpdate header or rectangle takes `&Authenticated`; pixel and cursor data are appended after such a header.

**D-1** (`failure.rs`: `delay_ms`, `lemma_delay_monotone`, `lemma_delay_bounded`, `delay_for`). `delay_ms` is the formula of 3.4 (0 for no failure, else the smaller of `1000 × 2^(n−1)` ms and 30 000 ms). Two lemmas state that it is non-decreasing and at most 30 000 ms; `delay_for` returns exactly `delay_ms`.

**D-2** (`FailureTracker::record_failure`, `ensures` marked D-2). For every `later >= now`, `not_before_spec(times(s), later)` after the call is at least what it was before. `not_before_spec` is the latest failure time plus `delay_ms` of the number of failures that still count at `later` (0 if none counts). *Added:* unless `s` is trusted, the new failure counts at `now`; a trusted source is not recorded. Without this, a tracker that records nothing would satisfy D-2.

**D-3** (`ensures` marked D-3 on `record_failure`, `record_success`; `new` ensures 0). `source_count()`, the number of entries the tracker keeps in memory, never exceeds `MAX_SOURCES` (4096). Reading-only operations take `&self`.

**P-1 to P-4** (`utsushi-rfb/src/places.rs`: `places_step`, `within_limits`, and the proofs named below; approved by the Owner, 2027-01-01, after the security review, in which 8 connections that never authenticated held every place of a listener). `Places` holds the number of clients, and the connections that have not authenticated in the order they came, each with its source; a trusted source has none. The server calls `arrive`, `authenticated`, `pending_left` and `client_left`.

- **P-1** (`p1_clients_keep_their_places`): *whatever connections that have not authenticated do, the clients and their number stay the same.* Formal text: over a run of `Arrive` and `PendingLeft` calls, `clients` and `max_clients` do not change.
- **P-2** (`p2_a_new_connection_is_let_in`): *while a place for a client is free, a new connection is let in*, never refused.
- **P-3** (`p3_limits`): *after every call at most `PENDING` (64) connections are pending, and at most `PENDING_PER_SOURCE` (8) of one source that is not trusted*; and the clients are at most `max_clients`.
- **P-4** (`p4_closed_only_to_make_room`): *a pending connection is closed for a new one only if it is the oldest of the new one's source, of which 8 are pending, or the oldest of all, with all 64 places taken.* In words, with P-3 and the order of the list: only after 8 newer connections of its own source (the new one among them), or after 64 newer ones, of which no source that is not trusted has more than 8. The count of different sources in that last sentence is arithmetic in words, not a proof.

What they do not say: that the server closes the connection that `arrive` names, tells every end, and gives each connection the right source (`net/server.rs` and `net/pending.rs`, not verified); how long a handshake may take; and nothing of a trusted source, which can take all 64 places.

**D-5** (`utsushi-rfb/src/crowd.rs`: `crowd_step`, `d5_one_for_each_delay`, `d5_known_is_admitted`; approved by the Owner, 2027-01-01, after the security review). D-4 (P3 specifications §10.2) delays each source by its own failures, so many sources could each make a guess without a delay. `Crowd` holds the sources with a login on record (at most `MAX_KNOWN` = 1024; beyond it the oldest is forgotten), the times of the last `CROWD_THRESHOLD` + 1 = 11 failures of all other sources, and when one of these was admitted last. Words:

- **D-5a**: *while the last 11 failures of sources without a login on record lie within `FAILURE_WINDOW_MS` (10 minutes), such a source is admitted only `MAX_DELAY_MS` (30 s) after the one before it.* Formal text: in a run of calls, if `i` and `k` admit such sources, no call between them does, and `over` holds at `k`, then the times of the two differ by at least `MAX_DELAY_MS`.
- **D-5b**: *a source with a login on record is always admitted, whatever other sources do.*

What it does not say: that the caller asks before each guess, tells each result, and gives the right source and time (`net/server.rs`, not verified); trusted sources never reach it. An admission is not a turn: several admitted sources may guess at once, so up to the threshold, and for the connections that were admitted before it was passed, there is no delay. A login is forgotten when the service restarts. The price, accepted with the approval: while many sources fail, a source that has never logged in waits, perhaps longer than its handshake may take.

**§4.3** (`des.rs`). `des_encrypt_spec` is an uninterpreted `spec fn`: the proofs know only that it is a function of key and block. The wrapper `des_encrypt` has `#[verifier::external_body]` and ensures that its result equals `des_encrypt_spec(key, block)`. `des.rs` is the only file in `verification-allowlist.txt`.

#### P-5: evidence and strength comparison (version 1.3)

Version 1.0 had the Kani harness `p5_round_trip`. It does not fit the limits of design §14.2: CBMC runs out of memory while converting the problem for the solver, with the approved `unwind(40)` under the 8 GB cap, with `unwind(17)` (the smallest that clears the unwinding checks) under the 8 GB cap and under a 14 GB cap (13.7 GB peak), and with CaDiCaL. Scratch harnesses showed that the fixed-length messages alone already run out of memory: the parser's loops over input-dependent lengths are unrolled on every path (design §14.3). The measurements are in the [stage 3 report](stage-3-report.md).

| Version 1.0 (`p5_round_trip`) | Version 1.3 | Strength |
|---|---|---|
| Any message kind; up to 4 encodings; up to 8 bytes of cut text; other fields arbitrary | Every message within the limits (up to `MAX_ENCODINGS` encodings, up to `MAX_CUT_TEXT` bytes) | Wider |
| Configuration enabling type 255 | Any configuration under which the message is allowed, so also the one enabling 255 | Wider |
| `serialize` and `parse` do not panic (Kani's checks) | Verus checks every function | Same |
| Parsed as `Message`, `parsed == m` | `Message(m2, n)` with `same_message(m2, m)` | Same |
| `n == bytes.len()` | `n` is the length of the appended encoding | Same |
| Buffer is exactly the encoding | Buffer starts with the encoding, anything may follow | Wider |

`within_limits` is a new `requires` of `serialize`. Every input of the version 1.0 harness satisfies it, and a message outside the limits has no round trip (reading 8).

### 3.3 Added in stage 4 (version 1.4)

Stage 4 connects the proved core crates to sockets and a frame source in `crates/utsushi`, which is not verified (design §4.1: integration tests). Three facts that the networking code relied on were only tested there. Each is now a property of a core crate, proved with Verus, and the networking code calls it instead of doing the work itself. They are new properties, not changes to approved ones, so nothing of versions 1.0 to 1.3 gets weaker.

**H-4** (`Handshake::step`, `ensures` marked H-4; `client_transcript_failed`, `Handshake::is_done`). `Status::Close` now carries `failed_authentication`. Words: *the handshake reports a failed authentication exactly when the client's response was read and differs from the correct response.* Formal text: if the step closes and the handshake had not already ended, `failed_authentication == client_transcript_failed(received, password, challenge)`; `client_transcript_failed` is `client_transcript_authenticated` (H-2) with the response *not* equal to `expected_response` and without ClientInit: a ProtocolVersion that maps to 3.3 and 16 response bytes (28 bytes), or one that maps to 3.7 or 3.8, type 2 and 16 response bytes (29 bytes). If the handshake had already ended, `failed_authentication` is false, so one handshake reports at most one failure. In addition `step` ensures `(status is Continue) == !is_done()`. Why: the failure tracker (D-1 to D-3) must record exactly the wrong responses; in the first version of stage 4 the networking code guessed it from the number of bytes consumed. The fuzz target `handshake` also asserts H-4 at run time.

**P-6** (`stream::receive`; `split_into`, `piece_ok`). Words: *after each read, a connection buffers fewer than `MAX_CLIENT_MESSAGE` client bytes, and the bytes it takes from the buffer are exactly the encodings of the messages it handles, in order.* Formal text: `receive(buffer, data, config)` requires `buffer.len() < MAX_CLIENT_MESSAGE` and `data.len() <= MAX_READ` (64 KiB), and ensures, for `all = old(buffer) + data`: `split_into(all, messages, ends, config)` (message `i` is `all[ends[i]..ends[i + 1]]`, non-empty, `encodes` it and is `message_allowed`, and `ends` starts at 0); the buffer afterwards is `all[ends.last()..]`; and if nothing was refused, the buffer holds fewer than `MAX_CLIENT_MESSAGE` bytes. So a connection never holds more than `MAX_CLIENT_MESSAGE - 1 + MAX_READ` bytes. It builds on P-2 and P-3 and is about the loop and the buffer around them, which P-3 alone does not cover. The preconditions are met by the caller: the buffer starts empty, each read is at most `MAX_READ` bytes, and the connection closes when something is refused. The caller is not verified.

**F-8** (`FrameCopy::new`, `cropped`, `apply`, `as_frame_ref`; `lemma_copy_follows_source`; `copy_index`, `source_byte`, `event_covers`). The hub's copy of the source frame. Words: *after the hub takes a frame event, every pixel the event covers (a move's destination or a dirty rectangle) equals the source's pixel, and every other pixel is unchanged.* Formal text: `apply(source, moves, dirty)` returns whether the copy fits in the source, and ensures for every pixel `(x, y)` of the copy and every byte `c < 4`: `byte(x, y, c)` is `source_byte(source, x, y, c)` if it applied and `event_covers(moves, dirty, x, y)`, else the old byte. `new` and `cropped` ensure that every byte equals the source's; `as_frame_ref` that the frame it returns has exactly those bytes. `lemma_copy_follows_source` states the consequence: if the copy equalled the source before the event and the source changed only where the event covers, the copy equals the source after it. That is the premise of F-4 (the frame a connection sends from changes exactly as the events it was given describe). Whether a real source keeps to its events is the source's matter (stage 5); that the hub calls `apply` with each event, under the same lock in which it updates every connection's `ConnectionDamage`, is in unverified code and is covered by the stage 4 tests.

#### Evidence (version 1.4)

| Property | Result | Deliberate error tried, refused by Verus |
|---|---|---|
| H-4 | Proved; `utsushi-rfb` 122 items, about 52 s | Reporting a wrong response as not a failure |
| P-6 | Proved, same run | Keeping one byte too many in the buffer |
| F-8 | Proved; `utsushi-fb` 129 items, about 55 s | Leaving out the last column of each rectangle; leaving out the first pixel of each row |

No `rlimit` was raised, and no new proof escape: `verification-allowlist.txt` is unchanged.

### 3.4 X509Plain (versions 1.6 and 1.7)

ADR-022. The handshake is in two parts with the TLS handshake between them, both in `handshake/x509plain.rs`. `Opening` is a state machine for what goes in clear text. Inside TLS, each step takes the value that the one before it gave, and none of these values can be copied or made elsewhere:

| Value | Made by | Consumed by |
|---|---|---|
| `TlsStart`: the client has chosen X509Plain | `Opening::step` | `Plain::new` |
| `Plain`: waits for the credentials | `Plain::new` | `Plain::check`, which gives it back while they are not complete |
| `Verdict`: they were read; the result is hidden | `Plain::check` | `Verdict::reveal`, with a `Turn` |
| `Login`: they were right | `Verdict::reveal` | `Login::client_init`, which gives `Authenticated` |

**V-1** (`Opening::step`, `ensures` marked V-1; `server_opening`, `client_opening`; `Verdict::reveal`). Words: *before TLS the server sends nothing but the fixed offer of X509Plain; TLS starts only if the client has chosen exactly that and has sent nothing more that was read; inside TLS, until the handshake ends, the server sends nothing but one SecurityResult.* Formal text: what `Opening` has sent is a prefix of `server_opening()`, 23 bytes spelt out. `StartTls(start)` implies that all of them are sent; that the client's bytes are a ProtocolVersion that maps to `start.version()`, 3.7 or 3.8, then type 19, version 0.2 and subtype 262; and that `consumed` is the whole input. The only output inside TLS is that of `reveal`.

**V-2** (`Verdict::reveal`, `Login::client_init`; `credentials_are`). Words: *the server sends SecurityResult OK exactly when the client has sent the right user name and the right password, and `Authenticated` exists only after that.* Formal text: `reveal` gives `Right` with SecurityResult OK if `credentials_are(message, username, password)`, else `Wrong` with SecurityResult failed. `message` is both lengths and both texts as they came. `client_init` needs the `Login` of `Right`.

**V-3** (`Plain::check`; `credentials_ahead`, `credentials_too_long`). Words: *credentials are judged exactly when a complete message within the limits has come, at most once for each connection.* Formal text: `Read` if and only if the input starts with a complete message, and the verdict is about exactly that; `TooLong` if and only if a length is over `MAX_CREDENTIAL` (1024), where nothing was compared; else `Wait`, with fewer than `MAX_CREDENTIALS_MESSAGE` (2056) bytes.

**V-4** (`Verdict::reveal`). Words: *nobody learns whether credentials are right without the turn of the source, and the result is recorded before there is anything to send.* Formal text: `reveal` takes a `Turn` and the `Guesses`, and ensures `guess_step` with `Failed` for `Wrong` and with `Succeeded` for `Right`. So D-4 (P3 specifications §10.2) holds for the answers to X509Plain. That the caller uses the turn of the right source and the right time is not verified.

What versions before did not say (1.6 → 1.7). The code did none of it:

| Version 1.6 allowed | Version 1.7 |
|---|---|
| SecurityResult OK after wrong credentials, if the connection then closes | Excluded (V-2) |
| Closing without a result after right credentials | Excluded (V-2, V-3) |
| An answer without a turn, or before it is recorded | Excluded (V-4) |
| Starting `Plain` without `Opening`, or twice | Excluded (types) |
| Starting TLS with clear text left over in the input | Excluded (V-1) |

Everything that version 1.6 claims still holds. One difference in behaviour: a success is recorded when the credentials were right, no longer after ClientInit.

**H-3, changed.** `Authenticated` has a second constructor, `new_plain`, also `pub(super)`. It requires `credentials_are(message, username, password)`. The new `username()` is `None` for VNC Authentication, which `new` now also ensures; everything else in `new` and `lemma_response_correct` is as approved. For a value made by `new_plain`, `username()` is `Some`, `challenge()` is empty, and `response()` has no meaning.

**Outside the proofs.** That the bytes came through TLS: `log_in` in `net/handshake.rs` takes a `TlsStream` of `tokio-rustls`, which exists only after a completed TLS handshake.

**D-4, how it is used.** Its words speak of the right to send a challenge. X509Plain has none; there the turn is the right to send the answer to the credentials.

**Not stated formally:** that the comparison takes the same time wherever the texts differ (`same_text` always goes over 1024 bytes and combines the differences).

| Property | Result | Deliberate error tried, refused by Verus |
|---|---|---|
| V-1 | Proved; `utsushi-rfb` 248 items | Not checking the last byte of the subtype (1.6); starting TLS with input left over |
| V-2 | Proved, same run | Accepting a right user name *or* a right password; not comparing the lengths (1.6); sending OK for wrong credentials |
| V-3 | Proved, same run | Waiting although the message is complete |
| V-4 | Proved, same run | Recording wrong credentials as a guess that was not made |

No new proof escape. The fuzz target `x509plain` runs all parts and asserts V-1 to V-4 at run time.

## 4. Readings where the words left a choice

1. **Rectangles beyond `u32`.** A `Rect` may have `x + w` above `u32::MAX`. All predicates compute edges in mathematical integers (version 1.0: `u64`). `bounding_box` saturates its width and height at `u32::MAX`; F-1 checks that it covers both operands only when the true box fits.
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
13. **F-7 bounds.** The instruction fixes the shape size (4×4). Since version 1.1 the Verus contract covers any header and buffer.
14. **F-5, "a frame of up to 4×2 pixels".** Any frame `FrameRef::new` accepts, with any row padding, and any rectangle, of which the whole frame is one case. (Version 1.0, Kani: up to 4×2, padding up to 4 bytes.)

## 5. Not stated formally

- The version mapping and security-type handling of instruction 3.1 beyond what H-2 needs. They are covered by unit tests in stage 3 and by the client tests in stage 6.
- That the connection code applies `not_before` before the challenge, and lets one connection per untrusted source at a time between the delay check and its result (stage 4 tests).
- How the networking code calls the proved functions (stage 4 tests): that the hub applies each frame event to its `FrameCopy` and to every `ConnectionDamage` under one lock, that a connection meets the preconditions of `receive`, and that it records a failure exactly when H-4 reports one.
- The behaviour of cursor conversion (which colours and mask bits it produces): unit tests in stage 2, client tests in stage 6.
