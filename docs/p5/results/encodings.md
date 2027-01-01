# Trial of the encodings

P5 stage 1, 2027-01-01. Devcontainer (arm64, 8 cores), release build, one thread, 1920×1080, every pixel encoded. What follows from it: [specifications](../specifications.md) §3.

**This is not platform C.** Its processor took about four times as long for copies and conversions ([baseline](C/baseline.md)) and 2.7 times for JPEG ([P4 review](../../p4/stage-7-report.md#jpeg-encoders)). Encoding took about twice as long there ([the same trial on C](C/encodings.md)). Use these figures to compare two ways with each other, not as the speed of the product.

## Tiles, zlib, pieces, scaling

`rfb-measure trial`. The times of the levels and of the pieces include the tiles. Medians.

```
1920x1080, one thread; KB = 1000 bytes; medians
text
  JPEG would take 0 of 510 cells; the rule takes 1.31 ms
  1/1 of the size: 9.73 ms
  1/3 of the size: 1.79 ms
  ZRLE, runs false: 4.56 ms, 4935 KB before zlib; solid, packed, raw, runs, palette runs: [102, 5, 403, 0, 0]
    level 1: 10.7 ms with the tiles, 549 KB
    level 2: 15.9 ms with the tiles, 423 KB
    level 3: 20.1 ms with the tiles, 400 KB
    level 6: 38.4 ms with the tiles, 382 KB
  ZRLE, runs true: 3.93 ms, 1254 KB before zlib; solid, packed, raw, runs, palette runs: [102, 0, 0, 367, 41]
    level 1: 10.0 ms with the tiles, 527 KB
  ZRLE, pieces of 1920x64, level 1: 10.5 ms, slowest 0.77 ms, 549 KB
  ZRLE, pieces of 1920x128, level 1: 10.6 ms, slowest 1.53 ms, 546 KB
  ZRLE, pieces of 1920x256, level 1: 10.1 ms, slowest 2.72 ms, 545 KB
  Tight, rectangles of 1920x64, level 1: 10.2 ms, slowest 0.73 ms, 556 KB
  Tight, rectangles of 512x64, level 1: 10.7 ms, slowest 0.30 ms, 532 KB
  Tight, rectangles of 256x64, level 1: 11.2 ms, slowest 0.18 ms, 539 KB
  Tight, rectangles of 64x64, level 1: 13.6 ms, slowest 0.07 ms, 557 KB
desktop
  JPEG would take 15 of 510 cells; the rule takes 1.56 ms
  1/1 of the size: 8.93 ms
  1/3 of the size: 1.91 ms
  ZRLE, runs false: 4.02 ms, 3017 KB before zlib; solid, packed, raw, runs, palette runs: [157, 121, 232, 0, 0]
    level 1: 8.3 ms with the tiles, 404 KB
    level 2: 12.2 ms with the tiles, 361 KB
    level 3: 15.9 ms with the tiles, 342 KB
    level 6: 27.7 ms with the tiles, 333 KB
  ZRLE, runs true: 3.90 ms, 598 KB before zlib; solid, packed, raw, runs, palette runs: [157, 0, 13, 90, 250]
    level 1: 6.8 ms with the tiles, 348 KB
  ZRLE, pieces of 1920x64, level 1: 7.7 ms, slowest 0.78 ms, 402 KB
  ZRLE, pieces of 1920x128, level 1: 7.5 ms, slowest 1.61 ms, 403 KB
  ZRLE, pieces of 1920x256, level 1: 7.4 ms, slowest 2.67 ms, 403 KB
  Tight, rectangles of 1920x64, level 1: 8.6 ms, slowest 1.02 ms, 427 KB
  Tight, rectangles of 512x64, level 1: 9.1 ms, slowest 0.41 ms, 405 KB
  Tight, rectangles of 256x64, level 1: 8.8 ms, slowest 0.23 ms, 392 KB
  Tight, rectangles of 64x64, level 1: 10.3 ms, slowest 0.18 ms, 383 KB
full
  JPEG would take 58 of 510 cells; the rule takes 3.40 ms
  1/1 of the size: 9.98 ms
  1/3 of the size: 1.96 ms
  ZRLE, runs false: 5.73 ms, 5718 KB before zlib; solid, packed, raw, runs, palette runs: [26, 19, 465, 0, 0]
    level 1: 23.1 ms with the tiles, 1728 KB
    level 2: 33.1 ms with the tiles, 1504 KB
    level 3: 50.9 ms with the tiles, 1422 KB
    level 6: 104.7 ms with the tiles, 1392 KB
  ZRLE, runs true: 8.11 ms, 2768 KB before zlib; solid, packed, raw, runs, palette runs: [26, 0, 56, 316, 112]
    level 1: 23.4 ms with the tiles, 1656 KB
  ZRLE, pieces of 1920x64, level 1: 21.6 ms, slowest 1.84 ms, 1726 KB
  ZRLE, pieces of 1920x128, level 1: 23.1 ms, slowest 3.31 ms, 1726 KB
  ZRLE, pieces of 1920x256, level 1: 21.0 ms, slowest 5.88 ms, 1726 KB
  Tight, rectangles of 1920x64, level 1: 21.0 ms, slowest 1.76 ms, 1630 KB
  Tight, rectangles of 512x64, level 1: 22.7 ms, slowest 0.61 ms, 1801 KB
  Tight, rectangles of 256x64, level 1: 21.9 ms, slowest 0.41 ms, 1732 KB
  Tight, rectangles of 64x64, level 1: 26.2 ms, slowest 0.28 ms, 1620 KB
video
  JPEG would take 510 of 510 cells; the rule takes 4.03 ms
  1/1 of the size: 9.96 ms
  1/3 of the size: 1.79 ms
  ZRLE, runs false: 4.68 ms, 6222 KB before zlib; solid, packed, raw, runs, palette runs: [0, 0, 510, 0, 0]
    level 1: 34.1 ms with the tiles, 5079 KB
    level 2: 102.6 ms with the tiles, 4917 KB
    level 3: 107.3 ms with the tiles, 4916 KB
    level 6: 118.7 ms with the tiles, 4911 KB
  ZRLE, runs true: 7.15 ms, 6204 KB before zlib; solid, packed, raw, runs, palette runs: [0, 0, 502, 8, 0]
    level 1: 38.4 ms with the tiles, 5085 KB
  ZRLE, pieces of 1920x64, level 1: 32.7 ms, slowest 2.29 ms, 5058 KB
  ZRLE, pieces of 1920x128, level 1: 34.8 ms, slowest 4.37 ms, 5075 KB
  ZRLE, pieces of 1920x256, level 1: 34.0 ms, slowest 8.47 ms, 5080 KB
  Tight, rectangles of 1920x64, level 1: 28.0 ms, slowest 1.87 ms, 5392 KB
  Tight, rectangles of 512x64, level 1: 29.3 ms, slowest 0.72 ms, 5201 KB
  Tight, rectangles of 256x64, level 1: 32.9 ms, slowest 0.61 ms, 5100 KB
  Tight, rectangles of 64x64, level 1: 36.0 ms, slowest 0.26 ms, 4813 KB
```

## The rule for JPEG

`rfb-measure trial --pictures …`: the cells of 64×64 that the rule takes.

| Picture | Taken |
|---|---|
| Windows with text ([check 6](../../p4/results/C/pictures/check-6.png)) | 0 of 494 |
| The same with a desktop in one quarter ([check 7](../../p4/results/C/pictures/check-7.png)) | 21 of 494 |
| The same ([check 9](../../p4/results/C/pictures/check-9.png)) | 3 of 260 |
| Lock screen, menus, wallpaper ([check 1](../../p4/results/C/pictures/gpu-check-1.png)) | 50 of 416 |
| The same ([check 9 with a graphics card](../../p4/results/C/pictures/gpu-check-9.png)) | 45 of 416 |
| A lock screen made smaller by the viewer ([x509plain](../../p4/results/C/pictures/x509plain.png)) | 14 of 80 |
| [dense.html](../../../tools/rfb-measure/content/dense.html) in Chromium: Japanese at 11 px without a gap, and text in which every word has another colour | **0 of 510** |
| Like a video: soft shapes, packed as JPEG at quality 15 and enlarged 1.5 times | 368 of 510 |
| The contents `text`, `desktop`, `full`, `video` | 0, 15, 58 and 510 of 510 |

The cells of checks 1 and 7 that a wider rule took (more than 256 colours) were looked at: all show the wallpaper, some with the icon or the label of a desktop icon on it.

Other limits, tried with a throw-away script (cells of the edges left out):

| Rule | `dense` (text), of 480 | Like a video, of 480 | Lock screen and wallpaper, of 375 |
|---|---|---|---|
| More than 256 colours | 240 | 480 | 219 |
| And fewer than 1/2 like a neighbour | **146** | 343 | 71 |
| And fewer than 1/4 | 0 | 26 | 23 |
| More than 1,024 colours, fewer than 1/2 | 7 | 343 | 62 |
| **More than 1,280 colours, fewer than 1/2** (the rule) | **0** | 343 | 49 |

Among the cells of text with fewer than 1/2, the most colours were 1,174.

## JPEG in parts

`jpeg-encoder` 0.7.1 in a throw-away program, without SIMD, the picture "like a video", quality 80, 4:2:0:

| Parts of | Time | Bytes |
|---|---|---|
| 64×64 | 10.0 ms | 458 KB |
| 512×64 | 8.9 ms | 180 KB |
| 1920×64 | 8.7 ms | 148 KB |
| 1920×1080 | 9.5 ms | 138 KB |

With 4:4:4 it took about 15 ms, and 209 KB in parts of 1920×64.
