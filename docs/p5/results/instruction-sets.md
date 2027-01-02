# P5: the build's instruction sets and optimisation, measured

Date: 2027-01-02. Four settings of the build were measured against the same commit of `main` (110a0b2, before any of them was merged): the processor baseline of [ADR-031](../../decisions.md#adr-031-x64-is-built-for-processors-with-sse42-arm64-for-armv81), the release profile of [ADR-032](../../decisions.md#adr-032-release-builds-are-optimised-across-the-whole-program), and, to see what is left, a build for processors with AVX2 and one for processors with AVX-512. The first two are in the product now. **The last two are not and cannot be as they were measured:** a build whose every function may use AVX2 does not start on supported processors without it (ADR-028, ADR-031).

## How

- **Platform C:** EC2 g4dn.xlarge, Intel Xeon Platinum 8259CL at 2.5 GHz (Cascade Lake, of 2019; 2 cores, 4 threads), Windows Server 2025. The programs were cross-built in the devcontainer with `cargo xwin build --locked --release --target x86_64-pc-windows-msvc`.
- **The devcontainer:** Linux on arm64, 8 cores. The flags of ADR-031 apply to the Windows targets only, so the arm64 numbers are of a Linux build with `RUSTFLAGS="-C target-feature=+lse,+rdm"`. Linux chooses the LSE instructions when running already; these numbers say little about Windows on arm64, which was not measured.
- **The steps alone:** `rfb-measure bench`, which times the single steps without a network: median of 31 runs for each line. The programs of all builds lay side by side and ran in turns, three times each on C and five times in the devcontainer; the tables have the median of these. One frame of 1920×1080 that changes everywhere.
- **The service:** each build installed in turn on C, twice; `rfb-measure show` with a content of 1920×1080 in a frame of 2720×1080, and the client of `rfb-measure` on the Linux instance beside it (`client --encoding … --seconds 6 --no-draw`, with `--rtt-ms 30` for the request held back).

| Build | Flags |
|---|---|
| main | `-C target-feature=+crt-static`; Cargo's release profile |
| ADR-031 | `-C target-cpu=x86-64-v2` as well |
| ADR-032 | `lto = "fat"`, `codegen-units = 1` |
| Both | ADR-031 and ADR-032 |
| AVX2 | `-C target-cpu=x86-64-v3` on main (AVX, AVX2, BMI1, BMI2, FMA, LZCNT, MOVBE) |
| AVX-512 | `-C target-cpu=x86-64-v4` on main (AVX-512 F, BW, CD, DQ, VL as well) |

## The steps alone, on C

Milliseconds for a frame of 1920×1080, one thread. The three runs of a line differed by 1 to 2%.

| Step | main | ADR-031 | ADR-032 | Both | AVX2 | AVX-512 |
|---|---|---|---|---|---|---|
| `text`, Tight | 16.3 | 16.8 | 15.6 | 16.7 | 12.9 | 12.3 |
| `desktop`, Tight | 15.5 | 15.8 | 15.6 | 15.9 | 12.9 | 12.6 |
| `full`, Tight | 32.6 | 32.5 | 31.1 | 32.2 | 28.4 | 28.0 |
| `video`, Tight | 21.4 | 21.4 | 20.7 | 21.0 | 17.7 | 16.9 |
| `text`, Tight with JPEG | 17.5 | 18.0 | 16.8 | 17.7 | 13.6 | 13.3 |
| `full`, Tight with JPEG | 36.9 | 37.2 | 35.6 | 37.1 | 33.3 | 33.0 |
| `video`, Tight with JPEG | 17.5 | 18.2 | 17.2 | 17.5 | 18.1 | 19.4 |
| `text`, ZRLE | 27.1 | 27.1 | 26.9 | 27.2 | 24.8 | 23.9 |
| `desktop`, ZRLE | 16.9 | 16.7 | 16.4 | 17.1 | 15.8 | 13.8 |
| `full`, ZRLE | 34.7 | 34.6 | 33.6 | 34.5 | 31.0 | 30.3 |
| `video`, ZRLE | 18.0 | 17.5 | 17.4 | 17.5 | 13.6 | 12.7 |
| Conversion to 32 bits | 12.8 | 12.4 | 12.9 | 12.7 | 13.5 | 12.6 |
| Conversion to 16 bits | 20.2 | 20.1 | 20.8 | 21.4 | 18.9 | 19.3 |
| Copy of the hub's frame | 4.25 | 4.25 | 4.25 | 4.22 | 4.25 | 4.26 |

The Tight lines are of each piece alone (way E). The two AVX builds were measured in a second round against main, whose numbers then were within 0.5 ms of the first round's.

The change against main over groups of lines (geometric mean of the ratios of the medians):

| Lines | ADR-031 | ADR-032 | Both | AVX2 | AVX-512 |
|---|---|---|---|---|---|
| Tight without JPEG, one thread (12) | +1.1% | −2.7% | +0.4% | −17.5% | −19.7% |
| Tight without JPEG, three threads (8) | −1.6% | −3.7% | −1.3% | −14.6% | −13.4% |
| Tight with JPEG, one thread (4) | +2.6% | −2.6% | +1.2% | −11.2% | −10.8% |
| Tight with JPEG, three threads (4) | −0.4% | −3.1% | −2.1% | −10.5% | −8.9% |
| ZRLE, one thread (4) | −1.1% | −2.6% | −0.5% | −12.0% | −17.6% |
| ZRLE, three threads (4) | −2.6% | −0.3% | −1.1% | −9.7% | −10.4% |
| Copies and conversions (22) | +1.1% | −0.7% | −0.6% | −4.9% | −1.6% |
| All 74 lines | +0.4% | −2.0% | −0.4% | −11.1% | −10.7% |

- **ADR-031** does not make the encodings faster on this processor: some lines gain up to 3%, Tight of `text` and `desktop` and Tight with JPEG of `video` lose 2 to 4%, each in all three runs.
- **ADR-032** gains 2 to 5% nearly everywhere; the conversion to 16 bits loses 3%.
- **Both** are as main for the steps alone; the conversion to 16 bits loses 6%.
- **AVX2** gains 13 to 23% for Tight without JPEG and 4 to 24% for ZRLE. Tight with JPEG of `video` loses 4% and the conversion to 32 bits 7%.
- **AVX-512** is as AVX2 but for ZRLE, where it gains some percent more, and Tight with JPEG of `video`, where it loses 11% against main.

## The service, on C

What the client saw did not differ between main, ADR-031, ADR-032 and both: for `text`, `desktop`, `full` and `video` with Tight, Tight with JPEG and ZRLE the update was at its end 16.0 to 16.7 ms after the request, at the pace of the screen, and 32.7 to 33.6 ms after it with the request held back by 30 ms (`text`, `desktop`, `full`). Since ADR-030 these contents go mostly as copies, so little is encoded. The one case with much to encode, `video` with Tight and the request held back:

| | main | ADR-031 | ADR-032 | Both |
|---|---|---|---|---|
| Updates a second (first and second time) | 21.4; 22.8 | 23.2; 22.0 | 23.0; 23.3 | 23.6; 23.8 |
| Request to end | 47.9; 44.9 ms | 44.8; 46.3 | 43.2; 44.1 | 42.1; 42.4 |

The thread that takes the frames, which also finds the moves (ADR-030), is not in `rfb-measure bench`. Its time for a frame, from the server's log (`frame`, median; first and second time):

| Content | main | ADR-031 | ADR-032 | Both |
|---|---|---|---|---|
| `text` | 6.9; 7.6 ms | 7.0; 6.8 | 6.6; – | 6.3; 6.5 |
| `desktop` | 6.9; 7.5 | 6.7; 6.8 | 6.6; – | 6.2; 6.4 |
| `full` | 9.8; 9.2 | 8.7; 8.5 | 8.5; – | 8.3; 8.1 |
| `video` | 10.9; 10.4 | 10.1; 9.4 | 8.7; 8.5 | 9.2; 8.3 |

The log saved after the second time of ADR-032 held only `video`. Here both decisions gain, and together the most: 9 to 20% with both.

The AVX builds were not installed: only their `rfb-measure.exe` ran.

## The steps alone, in the devcontainer

Change against main, five runs in turns; the runs of one build differed by 4 to 13%, so none of these is outside the spread.

| Lines | `+lse,+rdm` | ADR-032 | Both |
|---|---|---|---|
| Tight without JPEG, one thread | −0.1% | −0.8% | −2.5% |
| Tight with JPEG, one thread | −1.2% | −3.2% | −3.8% |
| ZRLE, one thread | −0.3% | −2.1% | −3.5% |
| Copies and conversions | +0.2% | −0.1% | −0.7% |
| All 74 lines | −0.1% | −1.0% | −2.1% |

## What it says about AVX2

zlib (`zlib-rs`) and JPEG (`libjpeg-turbo-rs`) look at the processor when running and use AVX2 already, whatever the build's flags. What the AVX2 build gains is therefore in the product's own loops and in what the compiler makes of these crates' plain code; which loops was not looked at. The gain is several times that of ADR-031 and ADR-032 together, so it is worth a decision of its own. The ways to it that keep the service starting everywhere:

| Way | What it needs |
|---|---|
| The same safe function compiled a second time with `#[target_feature(enable = "avx2")]`, chosen when running | One `unsafe` call where it is chosen; a rule for where that lies with regard to Verus (as `utsushi-simd` in the design) |
| Two builds of the service, one for AVX2, and the installer or the service chooses | No `unsafe`; two artefacts to build, test and ship for x64 |
| Build everything for AVX2 | Not possible: ADR-028, ADR-031 |

AVX-512 adds little on this processor and loses where JPEG is made; nothing here speaks for it.

## What was not measured

- Which loops gain from AVX2, and how much of the gain a few functions chosen when running would keep.
- The AVX builds in the service, and on another processor. Cascade Lake lowers its clock for AVX-512; newer processors do so less.
- Windows on arm64, for ADR-031.
- `lto = "thin"` against `"fat"`.
- Real operations. The contents were those of `rfb-measure`.
