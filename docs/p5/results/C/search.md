# P5 stage 5: the search for pictures, faster with the same answers

Date: 2027-01-01. `pieces::is_picture` decides for each cell of 64×64 whether it goes as JPEG (specifications §3.3). The rule is unchanged. What changed is how it is computed:

- The pixels are compared where they are in the frame, a row at a time, without `&&`. Before, each pixel was copied into a list and compared there.
- It stops as soon as the first half of the rule is settled **either way**: also when the rows that are left could no longer make half of the pixels alike.
- The colours are counted from the frame, and only for cells that pass the first half.

A test compares it with the rule written down plainly, for cells near both limits, and row by row (`is_picture_is_the_rule`). Nine mistakes put in on purpose were all found by it.

## In the devcontainer

arm64, release build, one frame of 1920×1080, 510 cells, median of 21 runs, ms (a throw-away program that calls `pieces::pictures`):

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| Cells that are pictures | 0 | 15 | 58 | 510 |
| Before, one thread | 2.0 | 2.4 | 5.6 | 5.8 |
| **Now, one thread** | **0.41** | **0.61** | **1.70** | **3.39** |
| Before, three threads | 1.0 | 1.0 | 2.2 | 2.3 |
| Now, three threads | 0.36 | 0.41 | 0.87 | 1.41 |

What is left in `video` is the count of colours, about 2.6 ms.

## On platform C

`g4dn.xlarge` (Xeon Platinum 8259CL, 4 processors, Tesla T4), Windows Server 2025, console 1920×1080, every pixel changes 60 times a second; the client on a `t3.large` in the same network. Both variants were built from the same commit but for `pieces.rs`. Tight with JPEG, quality 8; the client only receives, two runs of 4 s.

| | | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|---|
| From the request to the first byte, median, ms | Before | 3.7 | 3.9, 4.0 | 6.6 | 9.0 |
| | **Now** | **2.9** | 3.1, 3.4 | **4.5** | **6.0** |
| Updates a second | Before | 46.5, 45.8 | 46.6, 47.5 | 23.4, 24.7 | 22.2, 23.2 |
| | Now | 45.2, 47.5 | 43.6, 47.9 | 24.5, 26.0 | 24.9, 23.6 |

- **The first byte leaves 0.8 to 3 ms earlier.** The updates a second gain about 5% in `full` and `video`; in `text` and `desktop` the two runs of one variant differ more than the variants.
- `full` with the old variant again, after all others: 6.6 and 6.7 ms, 24.8 and 24.5 updates a second. So the machine had not changed meanwhile.
- **About 2.5 ms before the first byte are not the search**: `text` has no picture and needs 0.4 ms of search on one thread in the devcontainer, yet 2.9 ms pass. Handing out larger parts of the search (192 cells instead of 64) did not help: 3.2 ms in `text`, 4.8 in `full`, 6.7 in `video`. Where that time goes is not known yet.
- No picture of Tight without JPEG differed from its reference, and the log had no `closing`, no `ERROR` and no refused input.

All output: updates a second, then `request to answer` and `arrival` as median, 95% and most, in ms.

### Before

```
== old full
receives zrle | updates/s=28.1 rects/update=17.0 KB/update=1777 request to answer 0.3/1.4/223.5 arrival 32.7/37.0/38.2
receives tight | updates/s=31.6 rects/update=17.0 KB/update=1685 request to answer 0.3/4.4/215.8 arrival 29.2/31.6/34.4
receives jpeg | updates/s=23.4 rects/update=90.1 KB/update=1382 request to answer 6.6/7.2/207.9 arrival 33.9/35.9/40.2
receives jpeg | updates/s=24.7 rects/update=90.3 KB/update=1383 request to answer 6.6/7.2/8.1 arrival 33.9/35.3/36.6
receives tight | updates/s=33.5 rects/update=17.0 KB/update=1688 request to answer 0.3/1.5/8.1 arrival 29.4/31.2/33.9
receives zrle | updates/s=32.6 rects/update=17.0 KB/update=1777 request to answer 0.3/1.7/5.5 arrival 30.2/31.9/34.3
draws zrle | updates/s=22.6 rects/update=17.0 KB/update=1778 request to answer 0.4/0.7/173.9 arrival 39.0/40.7/41.0 differ=0 most=0
draws tight | updates/s=28.6 rects/update=17.0 KB/update=1685 request to answer 0.3/0.9/1.6 arrival 31.4/33.0/34.7 differ=0 most=0
draws jpeg | updates/s=18.6 rects/update=90.0 KB/update=1384 request to answer 6.6/7.2/183.7 arrival 34.7/36.1/36.8 differ=75 most=41
== old desktop
receives zrle | updates/s=58.5 rects/update=17.0 KB/update=458 request to answer 3.7/6.9/14.3 arrival 13.2/15.6/17.0
receives tight | updates/s=55.8 rects/update=17.0 KB/update=469 request to answer 2.3/8.9/11.9 arrival 15.3/18.0/19.4
receives jpeg | updates/s=46.6 rects/update=33.7 KB/update=319 request to answer 4.0/11.3/21.9 arrival 15.4/17.9/20.0
receives jpeg | updates/s=47.5 rects/update=33.8 KB/update=318 request to answer 3.9/11.2/17.9 arrival 15.2/17.5/19.6
receives tight | updates/s=54.2 rects/update=17.0 KB/update=469 request to answer 3.0/11.6/22.7 arrival 14.6/16.9/19.2
receives zrle | updates/s=55.0 rects/update=17.0 KB/update=456 request to answer 3.7/6.6/246.8 arrival 13.2/15.5/18.4
draws zrle | updates/s=47.8 rects/update=17.0 KB/update=459 request to answer 0.3/1.4/4.8 arrival 17.3/18.6/29.6 differ=0 most=0
draws tight | updates/s=48.7 rects/update=17.0 KB/update=471 request to answer 0.3/2.5/4.8 arrival 16.6/18.7/20.8 differ=0 most=0
draws jpeg | updates/s=32.3 rects/update=33.7 KB/update=317 request to answer 3.6/3.9/10.2 arrival 16.3/18.7/19.7 differ=130 most=49
== old video
receives zrle | updates/s=19.5 rects/update=17.0 KB/update=5079 request to answer 0.3/0.6/1.1 arrival 50.8/53.6/55.5
receives tight | updates/s=19.9 rects/update=17.0 KB/update=5419 request to answer 0.3/0.4/191.0 arrival 47.5/49.9/50.9
receives jpeg | updates/s=22.2 rects/update=17.0 KB/update=269 request to answer 9.0/9.3/198.4 arrival 34.0/35.1/37.4
receives jpeg | updates/s=23.2 rects/update=17.0 KB/update=270 request to answer 9.0/9.3/9.8 arrival 34.0/35.2/35.8
receives tight | updates/s=20.9 rects/update=17.0 KB/update=5418 request to answer 0.3/0.4/1.6 arrival 47.6/50.2/50.6
receives zrle | updates/s=19.5 rects/update=17.0 KB/update=5079 request to answer 0.3/1.0/1.6 arrival 51.1/53.1/53.7
draws zrle | updates/s=17.0 rects/update=17.0 KB/update=5079 request to answer 0.3/0.4/0.9 arrival 55.2/57.7/61.9 differ=0 most=0
draws tight | updates/s=18.6 rects/update=17.0 KB/update=5415 request to answer 0.3/1.2/1.8 arrival 50.3/52.7/54.4 differ=0 most=0
draws jpeg | updates/s=18.5 rects/update=17.0 KB/update=270 request to answer 9.1/9.4/38.8 arrival 34.6/36.4/39.9 differ=74 most=12
== old text
receives zrle | updates/s=56.2 rects/update=17.0 KB/update=533 request to answer 2.0/9.1/12.9 arrival 15.5/17.6/18.8
receives tight | updates/s=53.3 rects/update=17.0 KB/update=496 request to answer 0.3/9.3/12.4 arrival 16.6/18.3/20.5
receives jpeg | updates/s=46.5 rects/update=17.0 KB/update=490 request to answer 3.7/10.7/12.1 arrival 16.6/18.6/19.5
receives jpeg | updates/s=45.8 rects/update=17.0 KB/update=499 request to answer 3.7/10.1/21.5 arrival 16.7/18.9/20.6
receives tight | updates/s=53.7 rects/update=17.0 KB/update=496 request to answer 0.3/8.3/11.7 arrival 16.6/18.3/19.5
receives zrle | updates/s=56.4 rects/update=17.0 KB/update=526 request to answer 0.4/7.8/12.7 arrival 15.9/17.4/18.7
draws zrle | updates/s=44.7 rects/update=17.0 KB/update=528 request to answer 0.3/1.6/166.6 arrival 17.9/19.2/20.1 differ=0 most=0
draws tight | updates/s=46.9 rects/update=17.0 KB/update=498 request to answer 0.3/3.3/6.4 arrival 17.4/19.2/20.9 differ=0 most=0
draws jpeg | updates/s=39.2 rects/update=17.0 KB/update=499 request to answer 3.6/5.5/169.9 arrival 17.6/19.7/20.4 differ=0 most=0
```

### Now

```
== new full
receives zrle | updates/s=30.6 rects/update=17.0 KB/update=1779 request to answer 0.3/1.4/5.7 arrival 31.7/36.3/38.2
receives tight | updates/s=31.8 rects/update=17.0 KB/update=1686 request to answer 0.4/1.0/208.1 arrival 29.3/31.3/33.5
receives jpeg | updates/s=24.5 rects/update=90.4 KB/update=1382 request to answer 4.5/5.0/226.8 arrival 34.0/36.6/37.4
receives jpeg | updates/s=26.0 rects/update=90.4 KB/update=1386 request to answer 4.5/4.9/5.3 arrival 34.1/36.1/37.1
receives tight | updates/s=33.7 rects/update=17.0 KB/update=1685 request to answer 0.2/1.2/4.7 arrival 29.2/31.2/33.9
receives zrle | updates/s=32.7 rects/update=17.0 KB/update=1778 request to answer 0.2/1.3/4.1 arrival 30.1/31.8/33.0
draws zrle | updates/s=24.1 rects/update=17.0 KB/update=1778 request to answer 0.3/1.5/2.0 arrival 38.3/40.0/40.4 differ=0 most=0
draws tight | updates/s=28.8 rects/update=17.0 KB/update=1685 request to answer 0.3/0.4/1.7 arrival 31.1/33.6/36.2 differ=0 most=0
draws jpeg | updates/s=20.4 rects/update=90.2 KB/update=1383 request to answer 4.5/4.8/5.1 arrival 34.8/36.8/37.3 differ=82 most=41
== new desktop
receives zrle | updates/s=58.1 rects/update=17.0 KB/update=457 request to answer 3.8/6.5/27.9 arrival 13.0/15.7/18.6
receives tight | updates/s=56.2 rects/update=17.0 KB/update=470 request to answer 2.4/9.1/13.9 arrival 14.8/17.0/22.5
receives jpeg | updates/s=43.6 rects/update=33.6 KB/update=320 request to answer 3.4/12.3/259.0 arrival 15.4/18.4/23.5
receives jpeg | updates/s=47.9 rects/update=33.9 KB/update=318 request to answer 3.1/10.4/28.2 arrival 15.5/17.8/20.6
receives tight | updates/s=57.1 rects/update=17.0 KB/update=470 request to answer 2.4/7.9/14.1 arrival 15.0/17.7/19.1
receives zrle | updates/s=55.6 rects/update=17.0 KB/update=456 request to answer 4.2/6.1/254.9 arrival 12.5/14.7/16.6
draws zrle | updates/s=48.1 rects/update=17.0 KB/update=459 request to answer 0.3/1.2/1.7 arrival 17.2/18.6/24.3 differ=0 most=0
draws tight | updates/s=48.7 rects/update=17.0 KB/update=470 request to answer 0.3/3.2/20.1 arrival 16.4/18.4/20.1 differ=0 most=0
draws jpeg | updates/s=33.3 rects/update=33.8 KB/update=317 request to answer 2.9/3.5/4.0 arrival 16.1/18.5/20.8 differ=134 most=49
== new video
receives zrle | updates/s=19.1 rects/update=17.0 KB/update=5079 request to answer 0.3/0.5/1.3 arrival 51.9/54.5/55.4
receives tight | updates/s=20.8 rects/update=17.0 KB/update=5419 request to answer 0.3/0.4/1.0 arrival 48.0/49.7/51.2
receives jpeg | updates/s=24.9 rects/update=17.0 KB/update=270 request to answer 6.0/6.2/6.9 arrival 34.2/35.5/36.8
receives jpeg | updates/s=23.6 rects/update=17.0 KB/update=270 request to answer 6.0/6.2/217.4 arrival 34.1/35.3/37.9
receives tight | updates/s=20.9 rects/update=17.0 KB/update=5416 request to answer 0.3/0.4/1.5 arrival 47.5/50.0/52.2
receives zrle | updates/s=18.0 rects/update=17.0 KB/update=5080 request to answer 0.3/0.6/211.8 arrival 52.1/55.0/57.8
draws zrle | updates/s=16.3 rects/update=17.0 KB/update=5079 request to answer 0.3/0.6/1.3 arrival 57.6/60.1/66.2 differ=0 most=0
draws tight | updates/s=18.5 rects/update=17.0 KB/update=5416 request to answer 0.3/1.0/1.5 arrival 50.4/53.1/54.2 differ=0 most=0
draws jpeg | updates/s=19.7 rects/update=17.0 KB/update=269 request to answer 6.1/6.2/6.3 arrival 34.9/36.0/37.0 differ=79 most=12
== new text
receives zrle | updates/s=55.9 rects/update=17.0 KB/update=533 request to answer 1.7/7.9/12.1 arrival 15.8/18.0/19.6
receives tight | updates/s=50.4 rects/update=17.0 KB/update=498 request to answer 0.3/8.9/233.3 arrival 16.7/18.5/20.4
receives jpeg | updates/s=45.2 rects/update=17.0 KB/update=489 request to answer 2.9/9.5/226.3 arrival 16.5/18.4/19.7
receives jpeg | updates/s=47.5 rects/update=17.0 KB/update=499 request to answer 2.9/9.6/13.3 arrival 16.4/18.7/20.5
receives tight | updates/s=53.8 rects/update=17.0 KB/update=496 request to answer 0.3/8.0/11.9 arrival 16.8/18.9/20.0
receives zrle | updates/s=54.9 rects/update=17.0 KB/update=525 request to answer 1.6/9.6/23.7 arrival 15.7/17.8/18.9
draws zrle | updates/s=44.6 rects/update=17.0 KB/update=529 request to answer 0.3/1.8/190.5 arrival 18.0/19.3/20.5 differ=0 most=0
draws tight | updates/s=46.6 rects/update=17.0 KB/update=498 request to answer 0.3/3.5/10.4 arrival 17.4/19.9/21.4 differ=0 most=0
draws jpeg | updates/s=40.0 rects/update=17.0 KB/update=499 request to answer 2.8/5.7/166.3 arrival 17.7/19.6/20.9 differ=0 most=0
```

### Before, again

```
== old full
receives zrle | updates/s=29.1 rects/update=17.0 KB/update=1779 request to answer 0.3/1.1/211.1 arrival 31.8/36.0/36.9
receives tight | updates/s=33.8 rects/update=17.0 KB/update=1685 request to answer 0.3/1.8/8.6 arrival 28.9/30.8/31.6
receives jpeg | updates/s=24.8 rects/update=90.2 KB/update=1386 request to answer 6.6/7.0/7.6 arrival 33.6/35.7/36.8
receives jpeg | updates/s=24.5 rects/update=90.4 KB/update=1382 request to answer 6.7/7.1/7.4 arrival 34.0/36.2/37.4
receives tight | updates/s=33.2 rects/update=17.0 KB/update=1684 request to answer 0.2/1.6/9.8 arrival 29.5/31.6/33.8
receives zrle | updates/s=32.1 rects/update=17.0 KB/update=1778 request to answer 0.3/1.5/5.5 arrival 30.4/32.9/37.2
draws zrle | updates/s=23.2 rects/update=17.0 KB/update=1778 request to answer 0.3/1.1/161.1 arrival 38.0/39.5/41.6 differ=0 most=0
draws tight | updates/s=27.1 rects/update=17.0 KB/update=1684 request to answer 0.3/1.5/162.6 arrival 31.7/34.3/36.5 differ=0 most=0
draws jpeg | updates/s=18.6 rects/update=90.2 KB/update=1384 request to answer 6.6/7.2/139.0 arrival 35.2/37.3/38.7 differ=75 most=41
```
