# P5 stage 5 report: Tight and JPEG, and several encodings at once

Date: 2027-01-01. Branch: `p5/stage-5-tight`. Role: Implementer.

## Status

All checks pass in the container ([below](#checks)); CI runs on the pull request. **Nothing of this stage has been measured on Windows or on C.**

## Done

- **Clients that list Tight first get it**, and with a quality level what looks like a photo goes as JPEG.
- **E-2 proved** (`utsushi-fb/src/tight.rs`): what is written, read as the specification says, gives exactly the pixels of the frame. **No module has pending proofs any more.**
- **Two rectangles of a connection are encoded at once.** ZRLE is packed apart for it. U-3 and U-4 are proved anew for that (`outbox.rs`, `order.rs`).
- **The text of Tight covers all four streams and their resets**, as the Owner decided. The server uses stream 0 with history, as before. The five ways A to E are recorded with measurements in [ADR-025](../decisions.md#adr-025-several-encodings-at-once-and-the-zlib-streams); all of them are possible by a change of one function.
- `deny.toml` allows the licence IJG for `jpeg-encoder` alone, and README.md has the sentence that it asks for. The crate is built without its feature `simd`, and then forbids `unsafe`.

## Changed approved text

Asked for by the Owner on 2027-01-01; the merge accepts the wording. [Specifications](specifications.md), version 1.2:

| What | Before | Now |
|---|---|---|
| Encodings at once for a connection | 1 | 2, the second only if a processor is free |
| Encoded rectangles held (U-3) | 2 | 3 |
| `Pack` | One kind of packer | Also one that begins apart |
| U-4 | What a packer has given, in order | The same, and parts that stand alone, and resets |
| `tight::reads`, `tight_ok` | Stream 0, no reset | All four streams, any reset |
| `Stream`, `Streams` | Hold the packers | Replaced by `pack`, `Ticket` and `Done` |

Raw gains by it too: two strips may be converted at once.

## Measured in the devcontainer

arm64, 8 cores, release build, 1920×1080, every pixel changes 60 times a second, one client over the loopback, 4 s, one run each (`video` ran twice: the updates a second were within 5%) (`rfb-measure serve` and `client`). "One" is the same code with `AT_ONCE` set to 1. Updates a second, and the median age of a picture when it is drawn:

| | At once | `text` | `full` | `video` |
|---|---|---|---|---|
| ZRLE | One | 50.9, 28 ms | 32.7, 38 ms | 22.5, 52 ms |
| | **Two** | **60.3, 10 ms** | **50.7, 28 ms** | **37.3, 35 ms** |
| Tight | One | 51.5, 27 ms | 35.5, 37 ms | 27.0, 46 ms |
| | Two | 59.7, 26 ms | 35.9, 36 ms | 27.5, 44 ms |
| Tight, JPEG quality 8 | One | 43.1, 32 ms | 18.9, 57 ms | 26.4, 40 ms |
| | Two | 47.5, 29 ms | 22.0, 49 ms | 38.8, 29 ms |
| KB for each update: ZRLE, Tight, with JPEG | | 528, 493, 496 | 1,778, 1,684, 1,384 | 5,077, 5,417, 269 |

- **ZRLE gains most**, up to two thirds more updates. `text` reaches the 60 that the source gives.
- **Tight without JPEG gains nothing from the second thread**, as expected: its pieces share one stream.
- No picture of ZRLE or of Tight without JPEG differed from its reference. With JPEG the mean difference was 0.19 of 255 in `full` and 2.15 in `video`, and the largest 41 and 12; `text` had none.

**JPEG makes `full` slower on a fast line**: 22 updates a second against 36 without it, for 18% fewer bytes. Two things cost the time: looking for pictures before anything is sent (7 ms here), and the JPEG encoder itself. For video it pays: a twentieth of the bytes, and faster.

## To know

- **Small updates of ZRLE grow by up to 36%** (100×20 pixels: 727 bytes instead of 533), since no piece may refer to an earlier one. An update of 10×20 takes 11 µs instead of 4.
- **The bench of stage 3 cannot be compared directly**: it packed on one thread without slots, and now each piece goes through a channel between threads.

The encoding alone, in all its ways: [results/stage-5-bench.txt](results/stage-5-bench.txt) (`rfb-measure bench`).

## Tests

| What | Where |
|---|---|
| E-2 through a decoder written for the test: every pixel format, 1 to 300 colours, any stream | `e2_tight_reads_back` (`utsushi-fb`), fuzz target `tight` |
| ZRLE packed apart is one stream, also if the pieces come back in another order, and with data that repeats | `zrle_packed_apart_is_one_stream` (`outbox.rs`) |
| Every use of the four streams mixed: with history, alone, and both on one stream | `tight_on_four_streams` (`outbox.rs`) |
| Over TCP: ZRLE, Tight and Raw in turns on one connection, in six pixel formats | `net.rs` |
| Over TCP: four clients compete for the processors with many pieces | `many_pieces_at_once_stay_in_order` (`net.rs`) |
| Over TCP: only the photo goes as JPEG; its size, and the mean difference at three qualities; the rest has no loss | `a_photo_goes_as_jpeg` (`net.rs`) |
| The limit of a JPEG picture | `jpeg.rs` |

JPEG is unpacked by `zune-jpeg`, and zlib by `zlib-rs` or the other half of `miniz_oxide`.

- Two failures on the way were mistakes of the tests: one compared the unused fourth byte of a pixel, and the fuzz target took colours from a format whose channels lie on each other.
- `assert(false)` at the beginning of 23 functions was refused each time, so their assumptions do not contradict each other.

## Checks

| What | Result |
|---|---|
| `scripts/verify.sh` | Passes: 596 items in `utsushi-os`, 372 in `utsushi-rfb`, 256 in `utsushi-ipc`, 438 in `utsushi-fb`, 0 errors. Kani: 5 harnesses, 0 failures |
| The proofs of the changed modules with four other seeds of the solver | Pass |
| `scripts/check-proof-escapes.sh`, `scripts/check-verus-coverage.sh` | Pass |
| `cargo test --workspace` | 380 passed, 0 failed |
| The fuzz targets `tight` for 45 s and `zrle` for 40 s | No failure after the correction above |
| The TCP tests of the encodings, 5 times beside the fuzzer | Pass |
| `cargo fmt`, `clippy` for Linux and Windows x64, `cargo deny check` | Pass |

## Next

1. **Recommended: measure on C** with ZRLE, Tight and JPEG, and with B and E for Tight, before one of them is chosen (ADR-025, point 4). That starts the EC2 stack, which costs money.
2. **For a later decision: JPEG on fast lines.** The search for pictures can be spread over threads as the encoding is.
3. Stage 6, the test procedure.
