# P5 stage 1, platform C: encoding, and sending meanwhile

Date: 2027-01-01. EC2, Tokyo, `g4dn.xlarge`: Windows Server 2025, Xeon Platinum 8259CL, 2.5 GHz, 4 processors. Release build, cross-built from the branch `p5/stage-1-specifications`. The programs ran by Systems Manager, one after the other, once the machine had been less than 4% busy for 15 s. utsushi had no client. The graphics card has no part in this.

What follows from it: [specifications](../../specifications.md) §3, §4.5 and §11. The same `trial` in the devcontainer: [encodings.md](../encodings.md).

## Tiles, zlib, pieces, scaling

`rfb-measure trial`. One thread, every pixel encoded. The times of the levels and of the pieces include the tiles.

```
1920x1080, one thread; KB = 1000 bytes; medians
text
  JPEG would take 0 of 510 cells; the rule takes 2.59 ms
  1/1 of the size: 36.23 ms
  1/3 of the size: 6.42 ms
  ZRLE, runs false: 7.71 ms, 4935 KB before zlib; solid, packed, raw, runs, palette runs: [102, 5, 403, 0, 0]
    level 1: 21.8 ms with the tiles, 549 KB
    level 2: 35.2 ms with the tiles, 423 KB
    level 3: 42.5 ms with the tiles, 400 KB
    level 6: 72.1 ms with the tiles, 382 KB
  ZRLE, runs true: 9.46 ms, 1254 KB before zlib; solid, packed, raw, runs, palette runs: [102, 0, 0, 367, 41]
    level 1: 21.7 ms with the tiles, 527 KB
  ZRLE, pieces of 1920x64, level 1: 21.0 ms, slowest 1.47 ms, 549 KB
  ZRLE, pieces of 1920x128, level 1: 21.0 ms, slowest 2.91 ms, 546 KB
  ZRLE, pieces of 1920x256, level 1: 20.8 ms, slowest 5.43 ms, 545 KB
  Tight, rectangles of 1920x64, level 1: 18.7 ms, slowest 1.32 ms, 556 KB
  Tight, rectangles of 512x64, level 1: 20.3 ms, slowest 0.51 ms, 532 KB
  Tight, rectangles of 256x64, level 1: 21.8 ms, slowest 0.29 ms, 539 KB
  Tight, rectangles of 64x64, level 1: 28.9 ms, slowest 0.10 ms, 557 KB
desktop
  JPEG would take 15 of 510 cells; the rule takes 2.61 ms
  1/1 of the size: 36.11 ms
  1/3 of the size: 6.36 ms
  ZRLE, runs false: 6.74 ms, 3017 KB before zlib; solid, packed, raw, runs, palette runs: [157, 121, 232, 0, 0]
    level 1: 17.0 ms with the tiles, 404 KB
    level 2: 27.5 ms with the tiles, 361 KB
    level 3: 32.1 ms with the tiles, 342 KB
    level 6: 50.3 ms with the tiles, 333 KB
  ZRLE, runs true: 8.10 ms, 598 KB before zlib; solid, packed, raw, runs, palette runs: [157, 0, 13, 90, 250]
    level 1: 15.4 ms with the tiles, 348 KB
  ZRLE, pieces of 1920x64, level 1: 17.5 ms, slowest 1.76 ms, 402 KB
  ZRLE, pieces of 1920x128, level 1: 16.8 ms, slowest 3.47 ms, 403 KB
  ZRLE, pieces of 1920x256, level 1: 16.4 ms, slowest 5.74 ms, 403 KB
  Tight, rectangles of 1920x64, level 1: 16.7 ms, slowest 1.97 ms, 427 KB
  Tight, rectangles of 512x64, level 1: 17.7 ms, slowest 0.91 ms, 405 KB
  Tight, rectangles of 256x64, level 1: 17.9 ms, slowest 0.58 ms, 392 KB
  Tight, rectangles of 64x64, level 1: 22.1 ms, slowest 0.21 ms, 383 KB
full
  JPEG would take 58 of 510 cells; the rule takes 7.02 ms
  1/1 of the size: 36.18 ms
  1/3 of the size: 6.33 ms
  ZRLE, runs false: 8.88 ms, 5718 KB before zlib; solid, packed, raw, runs, palette runs: [26, 19, 465, 0, 0]
    level 1: 48.5 ms with the tiles, 1728 KB
    level 2: 77.4 ms with the tiles, 1504 KB
    level 3: 102.7 ms with the tiles, 1422 KB
    level 6: 188.4 ms with the tiles, 1392 KB
  ZRLE, runs true: 17.36 ms, 2768 KB before zlib; solid, packed, raw, runs, palette runs: [26, 0, 56, 316, 112]
    level 1: 51.8 ms with the tiles, 1656 KB
  ZRLE, pieces of 1920x64, level 1: 46.8 ms, slowest 3.47 ms, 1726 KB
  ZRLE, pieces of 1920x128, level 1: 47.0 ms, slowest 6.75 ms, 1726 KB
  ZRLE, pieces of 1920x256, level 1: 47.3 ms, slowest 12.88 ms, 1726 KB
  Tight, rectangles of 1920x64, level 1: 39.9 ms, slowest 2.91 ms, 1630 KB
  Tight, rectangles of 512x64, level 1: 46.0 ms, slowest 1.19 ms, 1801 KB
  Tight, rectangles of 256x64, level 1: 48.5 ms, slowest 0.67 ms, 1732 KB
  Tight, rectangles of 64x64, level 1: 56.0 ms, slowest 0.25 ms, 1620 KB
video
  JPEG would take 510 of 510 cells; the rule takes 8.74 ms
  1/1 of the size: 36.17 ms
  1/3 of the size: 6.41 ms
  ZRLE, runs false: 6.54 ms, 6222 KB before zlib; solid, packed, raw, runs, palette runs: [0, 0, 510, 0, 0]
    level 1: 77.2 ms with the tiles, 5079 KB
    level 2: 232.6 ms with the tiles, 4917 KB
    level 3: 238.9 ms with the tiles, 4916 KB
    level 6: 261.9 ms with the tiles, 4911 KB
  ZRLE, runs true: 11.14 ms, 6204 KB before zlib; solid, packed, raw, runs, palette runs: [0, 0, 502, 8, 0]
    level 1: 81.9 ms with the tiles, 5085 KB
  ZRLE, pieces of 1920x64, level 1: 76.0 ms, slowest 4.61 ms, 5058 KB
  ZRLE, pieces of 1920x128, level 1: 75.6 ms, slowest 9.09 ms, 5075 KB
  ZRLE, pieces of 1920x256, level 1: 75.9 ms, slowest 18.15 ms, 5080 KB
  Tight, rectangles of 1920x64, level 1: 63.9 ms, slowest 3.89 ms, 5392 KB
  Tight, rectangles of 512x64, level 1: 67.7 ms, slowest 1.15 ms, 5201 KB
  Tight, rectangles of 256x64, level 1: 73.0 ms, slowest 0.63 ms, 5100 KB
  Tight, rectangles of 64x64, level 1: 83.7 ms, slowest 0.22 ms, 4813 KB
```

## Encoding and sending

`rfb-measure overlap`. A frame is encoded and goes through TCP to a reader in the same program, which answers when it has all of it. The time runs from the beginning of the encoding to that answer. The reader does not unpack.

- **With a speed, the line is a calculation**: each piece counts as arrived when a line of that speed would have carried it. Round trips and lost packets are not in it.
- **"In turns"** is one thread that encodes a piece, writes it, and goes on. The system takes the bytes into its buffer, so they travel while the next piece is encoded.
- **"Encode while sending"** has one thread that encodes and one that writes, with at most two pieces held, as in the specifications §4.1.
- **"Pieces apart"**: several threads each pack a piece without regard to the others. Written in order, the pieces are one valid zlib stream. The program checks that at each start with one frame of each content, by unpacking them as one stream with `miniz_oxide`.

```
ZRLE, 1920x1080, level 1, pieces of 1920x64; 4 processors
milliseconds until the reader has the frame, median and largest of 11
text, no limit, runs false
  encode all, then send                        22.2   22.4   544 KB
  piece by piece, in turns                     21.8   22.7   544 KB
  encode while sending                         21.6   21.8   544 KB
  the same, tiles on a thread of their own     18.5   18.8   544 KB
  pieces apart, 1 threads                      19.8   22.6   544 KB
  pieces apart, 2 threads                      13.1   14.6   544 KB
  pieces apart, 3 threads                       9.5   10.4   544 KB
  pieces apart, 4 threads                       8.3    8.4   544 KB
text, no limit, runs true
  encode all, then send                        23.8   24.2   522 KB
  piece by piece, in turns                     23.4   26.5   522 KB
  encode while sending                         22.9   23.4   522 KB
  the same, tiles on a thread of their own     16.0   16.9   522 KB
  pieces apart, 1 threads                      21.8   23.2   523 KB
  pieces apart, 2 threads                      14.2   15.7   523 KB
  pieces apart, 3 threads                      10.4   11.3   523 KB
  pieces apart, 4 threads                       9.2    9.4   523 KB
text, 1000 Mbit/s, runs false
  encode all, then send                        26.5   26.7   544 KB
  piece by piece, in turns                     22.5   22.7   544 KB
  encode while sending                         22.1   22.5   544 KB
  the same, tiles on a thread of their own     19.3   19.6   544 KB
  pieces apart, 1 threads                      20.5   20.7   544 KB
  pieces apart, 2 threads                      13.8   14.9   544 KB
  pieces apart, 3 threads                      10.4   10.8   544 KB
  pieces apart, 4 threads                       9.4   10.4   544 KB
text, 100 Mbit/s, runs false
  encode all, then send                        65.5   66.0   544 KB
  piece by piece, in turns                     44.7   45.4   544 KB
  encode while sending                         44.8   45.6   544 KB
  the same, tiles on a thread of their own     45.1   45.7   544 KB
  pieces apart, 1 threads                      44.8   45.6   544 KB
  pieces apart, 2 threads                      44.7   45.7   544 KB
  pieces apart, 3 threads                      44.9   46.2   544 KB
  pieces apart, 4 threads                      45.2   46.2   544 KB
desktop, no limit, runs false
  encode all, then send                        19.7   20.1   456 KB
  piece by piece, in turns                     19.0   19.6   456 KB
  encode while sending                         18.8   19.4   456 KB
  the same, tiles on a thread of their own     15.0   16.0   456 KB
  pieces apart, 1 threads                      17.2   18.3   456 KB
  pieces apart, 2 threads                      11.7   13.0   456 KB
  pieces apart, 3 threads                       8.6    9.3   456 KB
  pieces apart, 4 threads                       7.9    8.3   456 KB
desktop, no limit, runs true
  encode all, then send                        18.5   19.0   399 KB
  piece by piece, in turns                     18.1   18.4   399 KB
  encode while sending                         18.0   18.4   399 KB
  the same, tiles on a thread of their own     13.9   14.7   399 KB
  pieces apart, 1 threads                      16.7   16.9   400 KB
  pieces apart, 2 threads                      10.4   12.3   400 KB
  pieces apart, 3 threads                       8.3    9.1   400 KB
  pieces apart, 4 threads                       7.4    7.7   400 KB
desktop, 1000 Mbit/s, runs false
  encode all, then send                        22.5   23.7   456 KB
  piece by piece, in turns                     19.8   20.7   456 KB
  encode while sending                         19.5   23.0   456 KB
  the same, tiles on a thread of their own     15.6   16.8   456 KB
  pieces apart, 1 threads                      18.2   18.5   456 KB
  pieces apart, 2 threads                      12.4   13.9   456 KB
  pieces apart, 3 threads                      10.0   10.4   456 KB
  pieces apart, 4 threads                       9.1    9.3   456 KB
desktop, 100 Mbit/s, runs false
  encode all, then send                        54.5   56.5   456 KB
  piece by piece, in turns                     38.0   39.3   456 KB
  encode while sending                         38.2   39.6   456 KB
  the same, tiles on a thread of their own     36.6   38.3   456 KB
  pieces apart, 1 threads                      37.5   39.0   456 KB
  pieces apart, 2 threads                      36.3   38.0   456 KB
  pieces apart, 3 threads                      36.4   38.0   456 KB
  pieces apart, 4 threads                      36.7   38.1   456 KB
full, no limit, runs false
  encode all, then send                        50.6   53.2   1747 KB
  piece by piece, in turns                     48.4   48.8   1747 KB
  encode while sending                         47.7   48.0   1747 KB
  the same, tiles on a thread of their own     43.7   44.5   1747 KB
  pieces apart, 1 threads                      44.0   44.2   1747 KB
  pieces apart, 2 threads                      29.7   32.3   1747 KB
  pieces apart, 3 threads                      20.5   21.3   1747 KB
  pieces apart, 4 threads                      17.8   18.2   1747 KB
full, no limit, runs true
  encode all, then send                        55.3   56.9   1679 KB
  piece by piece, in turns                     52.9   54.5   1679 KB
  encode while sending                         52.6   53.9   1679 KB
  the same, tiles on a thread of their own     43.0   44.8   1679 KB
  pieces apart, 1 threads                      49.3   52.3   1685 KB
  pieces apart, 2 threads                      33.3   35.7   1685 KB
  pieces apart, 3 threads                      23.1   24.8   1685 KB
  pieces apart, 4 threads                      19.9   20.7   1685 KB
full, 1000 Mbit/s, runs false
  encode all, then send                        63.0   64.0   1747 KB
  piece by piece, in turns                     49.1   49.9   1747 KB
  encode while sending                         48.6   49.4   1747 KB
  the same, tiles on a thread of their own     44.9   45.8   1747 KB
  pieces apart, 1 threads                      44.9   45.8   1747 KB
  pieces apart, 2 threads                      31.8   33.3   1747 KB
  pieces apart, 3 threads                      22.3   23.0   1747 KB
  pieces apart, 4 threads                      20.2   20.8   1747 KB
full, 100 Mbit/s, runs false
  encode all, then send                       188.5  190.0   1747 KB
  piece by piece, in turns                    141.2  142.1   1747 KB
  encode while sending                        141.2  142.7   1747 KB
  the same, tiles on a thread of their own    141.9  143.0   1747 KB
  pieces apart, 1 threads                     141.2  142.2   1747 KB
  pieces apart, 2 threads                     141.2  142.3   1747 KB
  pieces apart, 3 threads                     141.4  143.2   1747 KB
  pieces apart, 4 threads                     142.2  143.2   1747 KB
```
