# P5: `zlib-rs` for the encodings

Date: 2027-01-01. [ADR-026](../../decisions.md#adr-026-zlib-rs-packs-the-encodings): the encodings are packed by `zlib-rs` 0.6.10 instead of `miniz_oxide` 0.9.1, and the data of a rectangle that does not shrink is stored.

## The libraries alone

A throw-away program: one frame of 1920×1080 of `rfb-measure`'s contents, cut into 17 pieces and made into the bytes of Tight as the server does (6,220 KB), then each piece packed by a packer of its own with a sync flush. Median of 11 runs, one thread, release build. `zlib-rs` with its features `std` and `rust-allocator`. "A byte by itself needs": the entropy of the bytes, which is what codes without repetitions can reach.

Devcontainer, arm64:

```
== video: 6220 KB before zlib; a byte by itself needs 7.08 bits
  miniz_oxide level 1: 24.8 ms, 5391 KB
  miniz_oxide level 2: 102.7 ms, 5351 KB
  zlib-rs level 0, stored: 0.4 ms, 6221 KB
  zlib-rs level 1, quick: 49.5 ms, 6383 KB
  zlib-rs level 2, fast: 74.7 ms, 5404 KB
  zlib-rs level 3, medium: 101.7 ms, 5404 KB
  zlib-rs level 1, Huffman only: 34.0 ms, 5453 KB
  zlib-rs level 1, runs only: 33.9 ms, 5433 KB
  zlib-rs level 2, runs only: 35.2 ms, 5433 KB
  zlib-rs level 2, fixed codes: 62.8 ms, 6193 KB
== full: 6220 KB before zlib; a byte by itself needs 6.81 bits
  miniz_oxide level 1: 16.5 ms, 1635 KB
  miniz_oxide level 2: 25.2 ms, 1424 KB
  zlib-rs level 0, stored: 0.4 ms, 6221 KB
  zlib-rs level 1, quick: 12.5 ms, 1719 KB
  zlib-rs level 2, fast: 19.6 ms, 1494 KB
  zlib-rs level 3, medium: 24.9 ms, 1391 KB
  zlib-rs level 1, Huffman only: 38.0 ms, 4698 KB
  zlib-rs level 1, runs only: 28.0 ms, 3990 KB
  zlib-rs level 2, runs only: 28.9 ms, 3990 KB
  zlib-rs level 2, fixed codes: 19.3 ms, 1621 KB
== text: 6220 KB before zlib; a byte by itself needs 2.13 bits
  miniz_oxide level 1: 5.7 ms, 498 KB
  miniz_oxide level 2: 10.3 ms, 361 KB
  zlib-rs level 0, stored: 0.4 ms, 6221 KB
  zlib-rs level 1, quick: 3.9 ms, 503 KB
  zlib-rs level 2, fast: 5.7 ms, 369 KB
  zlib-rs level 3, medium: 7.8 ms, 351 KB
  zlib-rs level 1, Huffman only: 30.9 ms, 1687 KB
  zlib-rs level 1, runs only: 7.4 ms, 643 KB
  zlib-rs level 2, runs only: 7.4 ms, 643 KB
  zlib-rs level 2, fixed codes: 6.4 ms, 430 KB
```

Platform C, `g4dn.xlarge` (Xeon Platinum 8259CL), Windows Server 2025, x64:

```
== video: 6220 KB before zlib; a byte by itself needs 7.08 bits
  miniz_oxide level 1: 68.9 ms, 5391 KB
  miniz_oxide level 2: 235.3 ms, 5351 KB
  zlib-rs level 0, stored: 1.0 ms, 6221 KB
  zlib-rs level 1, quick: 104.8 ms, 6383 KB
  zlib-rs level 2, fast: 169.3 ms, 5404 KB
  zlib-rs level 3, medium: 196.6 ms, 5404 KB
  zlib-rs level 1, Huffman only: 56.2 ms, 5453 KB
  zlib-rs level 1, runs only: 72.0 ms, 5433 KB
  zlib-rs level 2, runs only: 69.3 ms, 5433 KB
  zlib-rs level 2, fixed codes: 149.3 ms, 6193 KB
== full: 6220 KB before zlib; a byte by itself needs 6.81 bits
  miniz_oxide level 1: 37.4 ms, 1635 KB
  miniz_oxide level 2: 62.5 ms, 1424 KB
  zlib-rs level 0, stored: 1.1 ms, 6221 KB
  zlib-rs level 1, quick: 24.4 ms, 1719 KB
  zlib-rs level 2, fast: 42.4 ms, 1494 KB
  zlib-rs level 3, medium: 53.9 ms, 1391 KB
  zlib-rs level 1, Huffman only: 61.2 ms, 4698 KB
  zlib-rs level 1, runs only: 58.0 ms, 3990 KB
  zlib-rs level 2, runs only: 58.1 ms, 3990 KB
  zlib-rs level 2, fixed codes: 41.9 ms, 1621 KB
== text: 6220 KB before zlib; a byte by itself needs 2.13 bits
  miniz_oxide level 1: 14.3 ms, 498 KB
  miniz_oxide level 2: 27.6 ms, 361 KB
  zlib-rs level 0, stored: 1.0 ms, 6221 KB
  zlib-rs level 1, quick: 8.1 ms, 503 KB
  zlib-rs level 2, fast: 13.2 ms, 369 KB
  zlib-rs level 3, medium: 17.3 ms, 351 KB
  zlib-rs level 1, Huffman only: 47.3 ms, 1687 KB
  zlib-rs level 1, runs only: 14.3 ms, 643 KB
  zlib-rs level 2, runs only: 14.3 ms, 643 KB
  zlib-rs level 2, fixed codes: 12.7 ms, 430 KB
```

- **Level 1 of `zlib-rs` is a third faster than that of `miniz_oxide` for `text` and `full`**, with 1 and 5% more bytes.
- **For `video` it is slower and the data grows**: its level 1 ("quick") has the fixed codes of the format. From level 2 on it builds codes, and needs 2.5 times as long as `miniz_oxide`'s level 1 for the same size.
- "Huffman only" and "runs only" are strategies of zlib. They build codes and look for no repetitions. A stream cannot change to them through the safe interface of `zlib-rs`.
- **Level 0 stores**: 1 ms, and 1 KB more than the data.

## The server's encoders, before and after

Devcontainer, arm64, `rfb-measure bench`, release build: a frame of 1920×1080 cut, encoded and packed as the server does, on one and on three threads; median and largest of 31, ms; then the bytes of the frame. No socket is in it.

Before (`miniz_oxide`, commit 2160eac):

```
1920x1080 text, ZRLE, 1 threads: 11.7 14.5, of it cutting 0.0; 549 KB
1920x1080 text, ZRLE, 3 threads: 4.6 6.6, of it cutting 0.0; 549 KB
1920x1080 text, Tight, each piece alone (C, D, E), 1 threads: 11.2 13.4, of it cutting 0.0; 499 KB
1920x1080 text, Tight, each piece alone (C, D, E), 3 threads: 4.5 6.7, of it cutting 0.0; 499 KB
1920x1080 text, Tight, each piece alone, and JPEG, 1 threads: 12.7 14.4, of it cutting 1.4; 499 KB
1920x1080 text, Tight, each piece alone, and JPEG, 3 threads: 5.6 8.0, of it cutting 0.7; 499 KB
1920x1080 desktop, ZRLE, 1 threads: 9.9 10.8, of it cutting 0.0; 402 KB
1920x1080 desktop, ZRLE, 3 threads: 4.1 6.9, of it cutting 0.0; 402 KB
1920x1080 desktop, Tight, each piece alone (C, D, E), 1 threads: 11.7 15.0, of it cutting 0.0; 424 KB
1920x1080 desktop, Tight, each piece alone (C, D, E), 3 threads: 4.7 6.1, of it cutting 0.0; 424 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 1 threads: 14.7 18.5, of it cutting 1.6; 306 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 3 threads: 6.3 8.8, of it cutting 0.7; 306 KB
1920x1080 full, ZRLE, 1 threads: 22.3 26.1, of it cutting 0.0; 1726 KB
1920x1080 full, ZRLE, 3 threads: 8.8 13.7, of it cutting 0.0; 1726 KB
1920x1080 full, Tight, each piece alone (C, D, E), 1 threads: 21.5 23.8, of it cutting 0.0; 1636 KB
1920x1080 full, Tight, each piece alone (C, D, E), 3 threads: 7.9 10.3, of it cutting 0.0; 1636 KB
1920x1080 full, Tight, each piece alone, and JPEG, 1 threads: 31.7 37.0, of it cutting 3.0; 1334 KB
1920x1080 full, Tight, each piece alone, and JPEG, 3 threads: 12.4 16.1, of it cutting 1.2; 1334 KB
1920x1080 video, ZRLE, 1 threads: 34.4 38.4, of it cutting 0.0; 5058 KB
1920x1080 video, ZRLE, 3 threads: 13.7 26.3, of it cutting 0.0; 5058 KB
1920x1080 video, Tight, each piece alone (C, D, E), 1 threads: 30.0 34.7, of it cutting 0.0; 5393 KB
1920x1080 video, Tight, each piece alone (C, D, E), 3 threads: 11.3 16.2, of it cutting 0.0; 5393 KB
1920x1080 video, Tight, each piece alone, and JPEG, 1 threads: 25.6 29.0, of it cutting 4.6; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 3 threads: 10.8 20.9, of it cutting 1.8; 270 KB
```

Now (`zlib-rs`, and stored what does not shrink):

```
1920x1080 text, ZRLE, 1 threads: 10.2 12.9, of it cutting 0.0; 545 KB
1920x1080 text, ZRLE, 3 threads: 4.2 6.1, of it cutting 0.0; 545 KB
1920x1080 text, Tight, each piece alone (C, D, E), 1 threads: 9.9 13.7, of it cutting 0.0; 504 KB
1920x1080 text, Tight, each piece alone (C, D, E), 3 threads: 4.0 7.6, of it cutting 0.0; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 1 threads: 11.7 14.3, of it cutting 1.3; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 3 threads: 5.1 8.2, of it cutting 0.6; 504 KB
1920x1080 desktop, ZRLE, 1 threads: 9.7 11.9, of it cutting 0.0; 435 KB
1920x1080 desktop, ZRLE, 3 threads: 4.1 7.0, of it cutting 0.0; 435 KB
1920x1080 desktop, Tight, each piece alone (C, D, E), 1 threads: 10.9 13.5, of it cutting 0.0; 446 KB
1920x1080 desktop, Tight, each piece alone (C, D, E), 3 threads: 4.5 6.4, of it cutting 0.0; 446 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 1 threads: 14.1 18.9, of it cutting 1.5; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 3 threads: 6.4 8.1, of it cutting 0.7; 321 KB
1920x1080 full, ZRLE, 1 threads: 21.3 23.5, of it cutting 0.0; 1874 KB
1920x1080 full, ZRLE, 3 threads: 7.9 12.9, of it cutting 0.0; 1874 KB
1920x1080 full, Tight, each piece alone (C, D, E), 1 threads: 18.9 21.6, of it cutting 0.0; 1721 KB
1920x1080 full, Tight, each piece alone (C, D, E), 3 threads: 6.9 10.7, of it cutting 0.0; 1721 KB
1920x1080 full, Tight, each piece alone, and JPEG, 1 threads: 28.3 38.4, of it cutting 3.1; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 3 threads: 11.5 15.3, of it cutting 1.3; 1437 KB
1920x1080 video, ZRLE, 1 threads: 9.6 11.9, of it cutting 0.0; 6208 KB
1920x1080 video, ZRLE, 3 threads: 5.6 6.3, of it cutting 0.0; 6208 KB
1920x1080 video, Tight, each piece alone (C, D, E), 1 threads: 10.9 14.4, of it cutting 0.0; 6206 KB
1920x1080 video, Tight, each piece alone (C, D, E), 3 threads: 7.9 8.7, of it cutting 0.0; 6206 KB
1920x1080 video, Tight, each piece alone, and JPEG, 1 threads: 27.6 37.1, of it cutting 5.5; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 3 threads: 10.8 15.0, of it cutting 2.1; 270 KB
```

- `text` and `full` without JPEG: about a tenth faster on one thread; the bytes of `desktop` and `full` grow by 5 to 9%.
- **`video` without JPEG: 34 ms become 10 ms on one thread, and 5.1 MB become 6.2 MB**: it is stored.
- With JPEG, `video` has nothing for zlib, and is unchanged.

The gain of the whole encoder is smaller here than that of the library alone on C, since zlib is a smaller part of the time on arm64. On C, with the server: [results/C/libraries.md](C/libraries.md).
