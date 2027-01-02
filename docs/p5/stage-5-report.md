# P5 stage 5 report: Tight and JPEG, and several encodings at once

Date: 2027-01-01. Branches: `p5/stage-5-tight` (pull request 103), `p5/stage-5-measured-on-c` (104), `p5/stage-5-way-e`. Role: Implementer.

## Status

All checks pass in the container ([below](#checks)); CI runs on the pull request. Pull request 103 is measured on C ([below](#measured-on-platform-c)). **[What followed from that](#after-the-measurement-on-c) is measured in the container only.**

## Done

- **Clients that list Tight first get it**, and with a quality level what looks like a photo goes as JPEG.
- **E-2 proved** (`utsushi-fb/src/tight.rs`): what is written, read as the specification says, gives exactly the pixels of the frame. **No module has pending proofs any more.**
- **Several rectangles of a connection are encoded at once.** ZRLE is packed apart for it. U-3 and U-4 are proved anew for that (`outbox.rs`, `order.rs`).
- **The text of Tight covers all four streams and their resets**, as the Owner decided. The five ways A to E are recorded with measurements in [ADR-025](../decisions.md#adr-025-several-encodings-at-once-and-the-zlib-streams); all of them are possible by a change of one function.
- `deny.toml` allows the licence IJG for `jpeg-encoder` alone, and README.md has the sentence that it asks for. The crate is built without its feature `simd`, and then forbids `unsafe`.

## After the measurement on C

Approved by the Owner on 2027-01-01, and in this report's last pull request:

1. **Way E for Tight.** The pieces of a large update stand alone; a small one, up to 2048×64 pixels together, goes on with stream 0.
2. **Three encodings at once** for a connection instead of two. Still three rectangles are held.
3. **The search for pictures is shared among the threads**, and leaves a cell as soon as it is clear that it is text (`pieces::pictures`, `pieces_with`; proved).

**On platform C, measured after the merge** ([results](results/C/way-e.md)). Updates a second; in parentheses pull request 103, neither with a client that draws:

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| ZRLE | 45.5 (42.7) | 53.5 (47.1) | 28.5 (24.9) | 17.2 (15.0) |
| Tight | 49.5 (31.3) | 52.0 (33.6) | 30.7 (17.3) | 19.1 (10.6) |
| Tight with JPEG | 42.8 (23.3) | 40.6 (24.6) | 19.5 (12.7) | 21.0 (16.8) |

- Tight gains 55 to 80%, and with JPEG 25 to 84%. ZRLE gains 7 to 15%, from the third encoding at once.
- **If the client draws, `full` has 25.7 with Tight and 20.5 with ZRLE.** So ZRLE still misses the 25 of the instruction there; `text` and `desktop` meet it with both.
- With JPEG the first byte leaves after 4.6 ms in `text` and 9.8 ms in `video`, before after 13 to 20.

In the container, as [below](#measured-in-the-devcontainer): updates a second, one run of 4 s each.

| | `text` | `full` | `video` |
|---|---|---|---|
| Tight, pull request 103 | 58.5 | 35.8 | 27.5 |
| **Tight, now** | **60.3** | **59.4** | **46.7** |
| Tight with JPEG, pull request 103 | 45.1 | 21.4 | 38.8 |
| **Tight with JPEG, now** | **60.2** | **36.5** | **55.8** |

- The source gives 60, so `text` and `full` may have room left.
- **The search for pictures in a whole frame** takes 2.6 to 6.3 ms on one thread and 1.1 to 2.4 on three, instead of 4.4 to 7.7.
- **JPEG still makes `full` slower on a fast line**, 36.5 against 59.4, for 18% fewer bytes. What is left is the JPEG encoder itself.
- No picture of Tight without JPEG differed from its reference. With JPEG the differences are as before.

## Changed approved text

Asked for by the Owner on 2027-01-01; the merge accepts the wording. [Specifications](specifications.md), version 1.2:

| What | Before | Now |
|---|---|---|
| Encodings at once for a connection | 1 | 3 (2 in pull request 103), all but the first only if a processor is free |
| Encoded rectangles held (U-3) | 2 | 3; since version 1.4 [6](results/C/held.md) |
| `Pack` | One kind of packer | Also one that begins apart |
| U-4 | What a packer has given, in order | The same, and parts that stand alone, and resets |
| `tight::reads`, `tight_ok` | Stream 0, no reset | All four streams, any reset |
| `Stream`, `Streams` | Hold the packers | Replaced by `pack`, `Ticket` and `Done` |
| `pieces` | Looks at the frame itself | The same, made of `pictures` for some rows of cells and `pieces_with` |

Raw gains by it too: several strips may be converted at once.

Later, without a change of approved text:

- [The search for pictures made faster](results/C/search.md), with the same answers.
- [The row comparison of the search in a form that x64 does many pixels at once](results/C/rows.md), with the same answers: a frame of text is looked at in 0.95 ms instead of 3.0 on C. That comparison, about ten lines without `unsafe`, is now plain Rust that Verus does not see ([ADR-028](../decisions.md#adr-028-the-row-comparison-of-the-search-is-outside-verus), the Owner's choice on 2027-01-02).
- [The bytes of the pixels written faster](results/C/pixel-bytes.md), with the same bytes: 5.8 ms become 2.5 ms for a frame in the devcontainer, about a tenth less on C.
- [The build's instruction sets and optimisation](results/instruction-sets.md): what ADR-031 and ADR-032 gain on C and in the devcontainer, and what a build for AVX2 or AVX-512 would gain, which is not in the product.

And with a change of approved text, asked for by the Owner on 2027-01-01: [`zlib-rs` packs the encodings](results/zlib-rs.md), and what does not shrink is stored ([ADR-026](../decisions.md#adr-026-zlib-rs-packs-the-encodings), specifications version 1.5). `miniz_oxide` still unpacks what clients send.

Likewise: [`libjpeg-turbo-rs` makes the JPEG](results/jpeg-turbo.md) ([ADR-027](../decisions.md#adr-027-libjpeg-turbo-rs-makes-the-jpeg)), in two steps: first the library, then the pixels go to it as they are in the frame (specifications version 1.6). It has `unsafe` code, which `jpeg-encoder` as built before had not.

Likewise, on 2027-01-02: [LastRect for large updates with JPEG](results/last-rect.md) ([ADR-029](../decisions.md#adr-029-lastrect-for-large-updates-with-jpeg), specifications version 1.7, U-1 of the instruction): the pieces are sent while the rest of the frame is still looked at.

Also on 2027-01-02, asked for by the Owner: [the pixels of a rectangle are read and written in loops that take many at once, and in memory that a thread keeps](results/pixel-preparation.md). No specification changes; the bytes are the same.

Also on 2027-01-02, asked for by the Owner: [moves found by comparing frames](results/frame-comparison.md), tried outside the repository and decided as [ADR-030](../decisions.md#adr-030-moves-found-by-comparing-frames). The implementation came in its own pull request, with F-3 changed and F-10 new ([specifications](specifications.md) §13, version 1.8), and was measured again ([the implementation](results/frame-comparison.md#the-implementation)).

Both libraries measured on C with the server: [results/C/libraries.md](results/C/libraries.md). `video` with JPEG: 23 → 58 updates a second; `video` without: 18 → 33 to 37; `full` without JPEG: 31 → 38.

## Measured on platform C

After the merge of pull request 103, with the Owner's approval. `g4dn.xlarge`, 4 processors, console 1920×1080, every pixel changes 60 times a second, the client on a second machine; it reads everything and draws nothing. Updates a second, the mean of two runs of 5 s. All output and how it was measured: [results/C/tight.md](results/C/tight.md).

| | At once | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|---|
| ZRLE | 1 | 30.2 | 35.3 | 16.0 | 9.8 |
| **ZRLE, pull request 103** | 2 | 42.7 | 47.1 | 24.9 | 15.0 |
| ZRLE | 3 | 48.7 | 54.1 | 29.4 | 16.9 |
| **Tight A, pull request 103** | 1 | 31.3 | 33.6 | 17.3 | 10.6 |
| Tight B | 2 | 43.1 | 47.7 | 25.8 | 16.4 |
| | 3 | 52.6 | 55.6 | 31.6 | 18.6 |
| Tight E | 2 | 44.0 | 47.9 | 26.4 | 16.1 |
| | 3 | 51.1 | 54.0 | 31.0 | 18.2 |
| **Tight A with JPEG, pull request 103** | 2 | 23.3 | 24.6 | 12.7 | 16.8 |
| Tight E with JPEG | 2 | 29.1 | 29.6 | 15.6 | 16.3 |
| | 3 | 31.9 | 30.9 | 15.8 | 17.5 |

- **Two encodings at once give ZRLE 33 to 56% more updates.** With a client that also draws, as in stage 3, `text` has 39.0 instead of 28.4 to 28.7, and `full` 20.7 instead of 15.3. So `full` with ZRLE still misses the 25 of the instruction, §0, when the client draws one rectangle after the other.
- **B and E are equally fast**; the two runs of one way differ as much. Both have 38 to 55% more updates than A with two at once, and 61 to 83% more with three.
- **Three at once bring another 13 to 22%** over two for ZRLE, Tight B and Tight E.
- **With three clients it makes no difference**, neither better nor worse: the updates of all clients together differ by at most 6% between one, two and three at once, for ZRLE as for Tight. The processors are probably all busy then; that was not measured. The slowest updates of a client take longer, though: in `full` 95% arrive within 93 to 118 ms instead of 82 to 95.
- **JPEG slows everything down but `video`.** The server looks for pictures in the whole frame before it sends anything: 13 ms for `text`, 20 ms for `full` and `video`. In `text` there is no picture at all, and a client that allows JPEG gets 29 updates instead of 44 (E, two at once). For `video` the rate is that of E without JPEG, and above that of A, with a twentieth of the bytes.
- No picture of ZRLE or Tight without JPEG differed from its reference (`text` and `full`, with the ways A, B and E).

Costs: the stack ran for about 33 minutes, about 8 of them lost to a failed sign-in; below 1 USD. Afterwards: programs, configuration, display adapter and log level as before, `t3.medium`, both instances stopped.

## Measured in the devcontainer

Pull request 103. arm64, 8 cores, release build, 1920×1080, every pixel changes 60 times a second, one client over the loopback, 4 s, one run each (`video` ran twice: the updates a second were within 5%) (`rfb-measure serve` and `client`). "One" is the same code with `AT_ONCE` set to 1. Updates a second, and the median age of a picture when it is drawn:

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
| Which updates use the history | `only_large_updates_leave_the_history` (`sending.rs`) |
| Looked at in parts, the frame is cut as at once; answers of a wrong length count as none | `pictures_are_told_from_text` (`pieces.rs`) |

JPEG is unpacked by `zune-jpeg`, and zlib by `zlib-rs` or the other half of `miniz_oxide`.

- Two failures on the way were mistakes of the tests: one compared the unused fourth byte of a pixel, and the fuzz target took colours from a format whose channels lie on each other.
- `assert(false)` at the beginning of 26 functions was refused each time, so their assumptions do not contradict each other.

## Checks

| What | Result |
|---|---|
| `scripts/verify.sh` | Passes: 596 items in `utsushi-os`, 372 in `utsushi-rfb`, 256 in `utsushi-ipc`, 440 in `utsushi-fb`, 0 errors. Kani: 5 harnesses, 0 failures |
| The proofs of the changed modules with other seeds of the solver (four; three for `pieces.rs`) | Pass |
| `scripts/check-proof-escapes.sh`, `scripts/check-verus-coverage.sh` | Pass |
| `cargo test --workspace` | 381 passed, 0 failed |
| The fuzz targets `tight` for 45 s and `zrle` for 40 s | No failure after the correction above |
| The TCP tests of the encodings, 5 times beside the fuzzer | Pass |
| `cargo fmt`, `clippy` for Linux and Windows x64, `cargo deny check` | Pass |

## Next

Stage 6, the test procedure.
