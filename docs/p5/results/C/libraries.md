# P5 on platform C: `zlib-rs` and `libjpeg-turbo-rs`

Date: 2027-01-01. [ADR-026](../../../decisions.md#adr-026-zlib-rs-packs-the-encodings) and [ADR-027](../../../decisions.md#adr-027-libjpeg-turbo-rs-makes-the-jpeg), measured with the server. What was measured of the libraries alone: [zlib](../zlib-rs.md), [JPEG](../jpeg-turbo.md).

`g4dn.xlarge` (Xeon Platinum 8259CL, 4 processors, Tesla T4), Windows Server 2025, console 1920×1080, every pixel changes 60 times a second (`rfb-measure show`), so 60 updates a second are the most there can be. The client is `rfb-measure client` on a `t3.large` in the same network; it only receives (`--no-draw`), 4 s each: ZRLE, Tight, Tight with JPEG at quality level 8, and the three again in the other order. Then once Tight drawn and compared with the reference (`--content`, 3 s). Four builds of the server for x64, each from one commit, installed one after the other, and the first one again at the end.

Updates a second, both runs:

| | | Before | `zlib-rs` | and `libjpeg-turbo-rs` | and the frame's pixels | Before, again |
|---|---|---|---|---|---|---|
| `text` | ZRLE | 54.8, 55.6 | 58.8, 59.3 | 58.4, 55.2 | 58.1, 57.6 | 55.1, 57.7 |
| | Tight | 54.0, 54.4 | 57.1, 58.3 | 58.6, 55.5 | 58.3, 58.0 | 52.9, 55.9 |
| | with JPEG | 48.7, 47.9 | 50.2, 50.1 | 51.9, 48.5 | 50.1, 50.4 | 47.6, 45.6 |
| `desktop` | ZRLE | 59.5, 58.5 | 59.3, 59.5 | 59.9, 59.9 | 59.2, 55.9 | 54.8, 59.3 |
| | Tight | 56.9, 53.1 | 59.3, 59.1 | 59.5, 59.6 | 58.7, 59.0 | 57.8, 57.9 |
| | with JPEG | 49.8, 49.8 | 47.4, 50.2 | 53.2, 49.8 | 51.7, 49.3 | 50.1, 50.2 |
| `full` | ZRLE | 28.7, 29.6 | 34.7, 38.0 | 38.5, 38.4 | 37.2, 34.6 | 32.4, 32.7 |
| | Tight | 29.2, 32.8 | 36.1, 37.9 | 40.1, 37.8 | 39.0, 38.4 | 32.1, 34.2 |
| | with JPEG | 26.0, 26.5 | 25.6, 25.4 | 28.1, 28.3 | 29.4, 29.2 | 24.6, 26.0 |
| `video` | ZRLE | 17.5, 16.5 | 36.8, 36.1 | 39.6, 39.4 | 36.7, 38.2 | 18.9, 18.7 |
| | Tight | 17.7, 18.6 | 32.9, 29.9 | 34.3, 32.4 | 32.2, 33.1 | 19.0, 20.1 |
| | with JPEG | 22.9, 24.3 | 22.3, 22.5 | 46.7, 46.0 | **56.1, 59.8** | 24.2, 22.9 |

- **`video` with JPEG: from 23 to 58 updates a second.** The library alone doubles it; the pixels as they are in the frame add a quarter, and the limit of 60 is near.
- **`video` without JPEG: from 18 to 33 (Tight) and 37 (ZRLE)**, since it is stored. An update has 6.2 MB instead of 5.1 (ZRLE) and 5.4 (Tight): at 37 updates a second that is 1.8 Gbit a second, which this network carried. A slower line would be the limit, before as now.
- **`full` without JPEG: from about 31 to about 38.** Its bytes grow by 5% (Tight) and 9% (ZRLE).
- `full` with JPEG: from 26 to 29. `zlib-rs` alone gains nothing there.
- `text` and `desktop` were near 60 already; they gain 2 to 4 updates a second, and `desktop` grows by 4 to 8% in bytes.
- With the first build again at the end, the numbers are those of the beginning, but for `full` without JPEG, where it is 2 to 3 updates a second higher. So the machine had not changed much meanwhile.
- **No picture of Tight differed from its reference** in any build (`differ=0`), and the log had no `closing`, no `ERROR` and no refused input.
- From the request to the first byte, `video` with JPEG: 5.9 ms before, 6.3 ms with the new library, 9.2 ms with the frame's pixels. The search for pictures is the same code in all of them; in the last build there are more than twice as many updates a second, so it shares the processors with more encoding.

## The JPEG library alone, on C

The throw-away program of [the JPEG page](../jpeg-turbo.md#the-second-step-the-pixels-as-they-are-in-the-frame), built for x64, twice:

```
video 4:4:4: to red, green, blue 3.46 ms; a copy of the rows 4.62; from RGB 9.02 ms, 269 KB; from BGRX 24.15 ms, 269 KB; from BGRA 9.24 ms, 269 KB; from RGBX 21.16 ms, 269 KB;
video 4:2:0: to red, green, blue 3.46 ms; a copy of the rows 0.64; from RGB 5.74 ms, 207 KB; from BGRX 16.73 ms, 208 KB; from BGRA 5.95 ms, 207 KB; from RGBX 16.22 ms, 208 KB;
video 4:4:4: to red, green, blue 3.46 ms; a copy of the rows 0.44; from RGB 8.99 ms, 269 KB; from BGRX 23.96 ms, 269 KB; from BGRA 9.22 ms, 269 KB; from RGBX 21.53 ms, 269 KB;
video 4:2:0: to red, green, blue 3.46 ms; a copy of the rows 0.65; from RGB 5.74 ms, 207 KB; from BGRX 16.38 ms, 208 KB; from BGRA 5.95 ms, 207 KB; from RGBX 16.18 ms, 208 KB;
```

`Bgra` and red, green and blue take the same time in the library (9.2 and 9.0 ms); what the second step saves is the conversion, 3.5 ms against 0.4 to 0.6 ms for the copy of the rows (4.6 ms once, in the first run). `Bgrx` takes 24 ms.

## All output

Each line: the encoding, updates a second, KB for an update, and the median time from the request to the first byte in ms.

### Before (`miniz_oxide`, `jpeg-encoder`; commit 2160eac)

```
== text
zrle | updates/s=54.8 KB/update=533 request to answer 1.8
tight | updates/s=54.0 KB/update=490 request to answer 2.4
jpeg | updates/s=48.7 KB/update=497 request to answer 3.0
jpeg | updates/s=47.9 KB/update=497 request to answer 3.5
tight | updates/s=54.4 KB/update=490 request to answer 2.5
zrle | updates/s=55.6 KB/update=533 request to answer 2.2
draws tight | updates/s=48.2 differ=0 most=0
== desktop
zrle | updates/s=59.5 KB/update=458 request to answer 4.3
tight | updates/s=56.9 KB/update=470 request to answer 3.8
jpeg | updates/s=49.8 KB/update=318 request to answer 3.4
jpeg | updates/s=49.8 KB/update=320 request to answer 3.5
tight | updates/s=53.1 KB/update=469 request to answer 3.9
zrle | updates/s=58.5 KB/update=458 request to answer 4.2
draws tight | updates/s=51.8 differ=0 most=0
== full
zrle | updates/s=28.7 KB/update=1777 request to answer 0.3
tight | updates/s=29.2 KB/update=1685 request to answer 0.4
jpeg | updates/s=26.0 KB/update=1385 request to answer 4.7
jpeg | updates/s=26.5 KB/update=1383 request to answer 4.8
tight | updates/s=32.8 KB/update=1687 request to answer 0.4
zrle | updates/s=29.6 KB/update=1774 request to answer 0.7
draws tight | updates/s=29.7 differ=0 most=0
== video
zrle | updates/s=17.5 KB/update=5078 request to answer 0.7
tight | updates/s=17.7 KB/update=5418 request to answer 0.7
jpeg | updates/s=22.9 KB/update=270 request to answer 5.9
jpeg | updates/s=24.3 KB/update=270 request to answer 5.9
tight | updates/s=18.6 KB/update=5416 request to answer 0.7
zrle | updates/s=16.5 KB/update=5079 request to answer 0.7
draws tight | updates/s=17.1 differ=0 most=0
```

### `zlib-rs` (1c9a450)

```
== text
zrle | updates/s=58.8 KB/update=528 request to answer 4.4
tight | updates/s=57.1 KB/update=502 request to answer 3.1
jpeg | updates/s=50.2 KB/update=496 request to answer 3.7
jpeg | updates/s=50.1 KB/update=501 request to answer 3.8
tight | updates/s=58.3 KB/update=504 request to answer 4.2
zrle | updates/s=59.3 KB/update=526 request to answer 4.6
draws tight | updates/s=54.8 differ=0 most=0
== desktop
zrle | updates/s=59.3 KB/update=498 request to answer 4.1
tight | updates/s=59.3 KB/update=491 request to answer 4.9
jpeg | updates/s=47.4 KB/update=337 request to answer 4.9
jpeg | updates/s=50.2 KB/update=338 request to answer 4.5
tight | updates/s=59.1 KB/update=493 request to answer 4.9
zrle | updates/s=59.5 KB/update=492 request to answer 4.8
draws tight | updates/s=55.9 differ=0 most=0
== full
zrle | updates/s=34.7 KB/update=1928 request to answer 0.3
tight | updates/s=36.1 KB/update=1771 request to answer 0.4
jpeg | updates/s=25.6 KB/update=1489 request to answer 4.9
jpeg | updates/s=25.4 KB/update=1486 request to answer 4.7
tight | updates/s=37.9 KB/update=1772 request to answer 0.4
zrle | updates/s=38.0 KB/update=1926 request to answer 0.3
draws tight | updates/s=33.6 differ=0 most=0
== video
zrle | updates/s=36.8 KB/update=6210 request to answer 0.7
tight | updates/s=32.9 KB/update=6207 request to answer 0.3
jpeg | updates/s=22.3 KB/update=269 request to answer 6.0
jpeg | updates/s=22.5 KB/update=270 request to answer 6.0
tight | updates/s=29.9 KB/update=6207 request to answer 0.3
zrle | updates/s=36.1 KB/update=6210 request to answer 0.3
draws tight | updates/s=30.0 differ=0 most=0
```

### And `libjpeg-turbo-rs`, from red, green and blue (9ee185f)

```
== text
zrle | updates/s=58.4 KB/update=529 request to answer 3.3
tight | updates/s=58.6 KB/update=500 request to answer 2.9
jpeg | updates/s=51.9 KB/update=496 request to answer 3.2
jpeg | updates/s=48.5 KB/update=500 request to answer 3.6
tight | updates/s=55.5 KB/update=505 request to answer 3.4
zrle | updates/s=55.2 KB/update=528 request to answer 3.0
draws tight | updates/s=51.4 differ=0 most=0
== desktop
zrle | updates/s=59.9 KB/update=498 request to answer 4.5
tight | updates/s=59.5 KB/update=490 request to answer 4.5
jpeg | updates/s=53.2 KB/update=335 request to answer 4.6
jpeg | updates/s=49.8 KB/update=340 request to answer 4.3
tight | updates/s=59.6 KB/update=490 request to answer 5.3
zrle | updates/s=59.9 KB/update=498 request to answer 5.0
draws tight | updates/s=57.9 differ=0 most=0
== full
zrle | updates/s=38.5 KB/update=1928 request to answer 0.3
tight | updates/s=40.1 KB/update=1772 request to answer 0.4
jpeg | updates/s=28.1 KB/update=1489 request to answer 4.8
jpeg | updates/s=28.3 KB/update=1489 request to answer 4.8
tight | updates/s=37.8 KB/update=1772 request to answer 0.3
zrle | updates/s=38.4 KB/update=1927 request to answer 0.3
draws tight | updates/s=31.8 differ=0 most=0
== video
zrle | updates/s=39.6 KB/update=6210 request to answer 0.3
tight | updates/s=34.3 KB/update=6207 request to answer 0.3
jpeg | updates/s=46.7 KB/update=270 request to answer 6.3
jpeg | updates/s=46.0 KB/update=270 request to answer 6.3
tight | updates/s=32.4 KB/update=6207 request to answer 0.3
zrle | updates/s=39.4 KB/update=6210 request to answer 0.7
draws tight | updates/s=30.6 differ=0 most=0
```

### And the pixels as they are in the frame (023b26e)

```
== text
zrle | updates/s=58.1 KB/update=529 request to answer 3.5
tight | updates/s=58.3 KB/update=502 request to answer 3.1
jpeg | updates/s=50.1 KB/update=496 request to answer 3.1
jpeg | updates/s=50.4 KB/update=502 request to answer 3.1
tight | updates/s=58.0 KB/update=504 request to answer 3.2
zrle | updates/s=57.6 KB/update=525 request to answer 3.1
draws tight | updates/s=53.0 differ=0 most=0
== desktop
zrle | updates/s=59.2 KB/update=491 request to answer 4.0
tight | updates/s=58.7 KB/update=496 request to answer 4.4
jpeg | updates/s=51.7 KB/update=335 request to answer 3.9
jpeg | updates/s=49.3 KB/update=335 request to answer 4.6
tight | updates/s=59.0 KB/update=497 request to answer 4.5
zrle | updates/s=55.9 KB/update=496 request to answer 4.6
draws tight | updates/s=55.2 differ=0 most=0
== full
zrle | updates/s=37.2 KB/update=1931 request to answer 0.3
tight | updates/s=39.0 KB/update=1768 request to answer 0.3
jpeg | updates/s=29.4 KB/update=1490 request to answer 4.8
jpeg | updates/s=29.2 KB/update=1491 request to answer 4.8
tight | updates/s=38.4 KB/update=1769 request to answer 0.3
zrle | updates/s=34.6 KB/update=1928 request to answer 0.4
draws tight | updates/s=30.8 differ=0 most=0
== video
zrle | updates/s=36.7 KB/update=6210 request to answer 0.7
tight | updates/s=32.2 KB/update=6207 request to answer 0.7
jpeg | updates/s=56.1 KB/update=269 request to answer 9.2
jpeg | updates/s=59.8 KB/update=270 request to answer 9.2
tight | updates/s=33.1 KB/update=6207 request to answer 0.7
zrle | updates/s=38.2 KB/update=6210 request to answer 0.7
draws tight | updates/s=29.1 differ=0 most=0
```

### Before, again

```
== text
zrle | updates/s=55.1 KB/update=535 request to answer 2.0
tight | updates/s=52.9 KB/update=493 request to answer 0.4
jpeg | updates/s=47.6 KB/update=491 request to answer 3.1
jpeg | updates/s=45.6 KB/update=500 request to answer 3.1
tight | updates/s=55.9 KB/update=494 request to answer 2.1
zrle | updates/s=57.7 KB/update=526 request to answer 2.5
draws tight | updates/s=47.8 differ=0 most=0
== desktop
zrle | updates/s=54.8 KB/update=456 request to answer 4.2
tight | updates/s=57.8 KB/update=471 request to answer 3.6
jpeg | updates/s=50.1 KB/update=318 request to answer 3.3
jpeg | updates/s=50.2 KB/update=320 request to answer 3.4
tight | updates/s=57.9 KB/update=472 request to answer 3.7
zrle | updates/s=59.3 KB/update=458 request to answer 4.3
draws tight | updates/s=51.0 differ=0 most=0
== full
zrle | updates/s=32.4 KB/update=1776 request to answer 0.3
tight | updates/s=32.1 KB/update=1686 request to answer 0.3
jpeg | updates/s=24.6 KB/update=1379 request to answer 4.7
jpeg | updates/s=26.0 KB/update=1381 request to answer 4.7
tight | updates/s=34.2 KB/update=1685 request to answer 0.3
zrle | updates/s=32.7 KB/update=1776 request to answer 0.3
draws tight | updates/s=29.1 differ=0 most=0
== video
zrle | updates/s=18.9 KB/update=5081 request to answer 0.3
tight | updates/s=19.0 KB/update=5416 request to answer 0.3
jpeg | updates/s=24.2 KB/update=270 request to answer 5.9
jpeg | updates/s=22.9 KB/update=269 request to answer 5.9
tight | updates/s=20.1 KB/update=5416 request to answer 0.3
zrle | updates/s=18.7 KB/update=5078 request to answer 0.3
draws tight | updates/s=17.9 differ=0 most=0
```
