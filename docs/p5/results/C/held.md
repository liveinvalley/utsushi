# P5 stage 5: room for six encoded rectangles instead of three

Date: 2027-01-01. `MAX_HELD` in `utsushi-rfb/src/outbox.rs` says how many rectangles of a connection may be encoded and not yet written. Three are encoded at once in both variants.

**Why.** With JPEG `full` was slower than without, although the work is about the same. One frame on one thread in the devcontainer, ms (a throw-away program that calls the product's functions, median of 15):

| `full`, 1920×1080 | ms |
|---|---|
| Looking for pictures | 5.6 |
| The pictures, 11% of the area, as JPEG | 2.8 |
| The same pixels through zlib | 4.0 |
| The rest through zlib | 18.5 |
| Everything through zlib, without JPEG | 19.5 |

But JPEG makes about 90 rectangles out of 17, of very different sizes, and they are written in their order. Small ones that were done filled the three places behind a large one, and the threads had nothing to do.

## In the devcontainer

arm64, 8 cores, release build, `rfb-measure serve --content full` and `client --encoding jpeg --no-draw --seconds 3`, two runs each. The source gives 60.

| Places | Updates/s | From the first byte to the last, median, ms |
|---|---|---|
| 3 | 46.6, 47.4 | 18.1, 17.9 |
| **6** | 59.9, 59.8 | 12.6, 12.6 |
| 16 | 60.0, 60.2 | 12.2, 12.0 |
| 3, without JPEG | 60.3, 60.3 | 9.8, 9.5 |

## On platform C

`g4dn.xlarge` (Xeon Platinum 8259CL, 4 processors, Tesla T4), Windows Server 2025, console 1920×1080, every pixel changes 60 times a second; the client on a `t3.large` in the same network. Both variants were built from the same commit but for the constant. Log at the level `debug`.

Updates a second. Receives: the mean of two runs of 4 s (`full` with three places: four runs). Draws: every pixel compared, one run (`full` with three places: two).

| | Places | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|---|
| **Tight with JPEG, receives** | 3 | 43.9 | 39.7 | 18.9 | 21.4 |
| | **6** | 43.8 | **45.0** | **24.0** | 21.4 |
| Tight with JPEG, draws | 3 | 38.7 | 29.2 | 16.0 | 17.8 |
| | 6 | 38.9 | 30.1 | 18.9 | 17.9 |
| Tight, receives | 3 | 49.9 | 51.1 | 29.1 | 19.3 |
| | 6 | 48.2 | 53.6 | 32.6 | 19.1 |
| ZRLE, receives | 3 | 49.8 | 55.9 | 27.5 | 18.1 |
| | 6 | 49.6 | 57.4 | 31.7 | 17.6 |
| Tight, draws | 3 | 43.8 | 44.6 | 25.5 | 17.3 |
| | 6 | 43.6 | 46.8 | 26.9 | 17.2 |
| ZRLE, draws | 3 | 43.3 | 46.3 | 22.9 | 16.2 |
| | 6 | 43.0 | 45.1 | 22.9 | 15.7 |

- **With JPEG `full` gains 27% and `desktop` 13%.** `text` and `video` have 17 rectangles of one size, and stay as they were.
- Without JPEG `full` gains about 12 to 15%. Less certain: with three places single runs of it lay between 26.2 and 30.9.
- All else differs by at most 5%, which is as much as single runs of one variant do.
- No picture of ZRLE or Tight differed from its reference.
- JPEG still makes `full` slower on a fast line, 24.0 against 32.6. About 7 ms of that pass before the first byte, while the whole frame is searched.
- The log had no `closing`, no `ERROR` and no refused input.

**Left out:** the first run of `full` with six places, at once after the programs had been replaced. All encodings were slower in it, ZRLE and Tight too, and became faster from run to run. Something else used the processors; it was not looked for. Afterwards they were idle, and the run was repeated. The output is at the end.

All output: updates a second, then `request to answer` and `arrival` as median, 95% and most, in ms.

### Three places, `full`

```
receives zrle | updates/s=27.8 rects/update=17.0 KB/update=1775 request to answer 0.3/1.5/9.1 arrival 34.9/39.7/41.1
receives tight | updates/s=30.9 rects/update=17.0 KB/update=1685 request to answer 0.3/2.5/11.9 arrival 31.6/34.2/34.8
receives jpeg | updates/s=18.5 rects/update=90.1 KB/update=1383 request to answer 6.8/9.1/212.8 arrival 43.9/48.1/49.4
receives jpeg | updates/s=18.8 rects/update=90.8 KB/update=1381 request to answer 7.0/8.1/9.3 arrival 46.2/49.9/52.8
receives tight | updates/s=26.6 rects/update=17.0 KB/update=1681 request to answer 0.7/6.7/26.2 arrival 35.7/40.6/45.8
receives zrle | updates/s=26.2 rects/update=17.0 KB/update=1776 request to answer 0.7/1.9/8.2 arrival 37.2/40.0/40.7
draws zrle | updates/s=22.0 rects/update=17.0 KB/update=1776 request to answer 0.3/1.3/185.8 arrival 39.8/42.1/44.2 differ=0 most=0
draws tight | updates/s=24.2 rects/update=17.0 KB/update=1684 request to answer 0.4/1.5/5.0 arrival 37.7/40.7/41.8 differ=0 most=0
draws jpeg | updates/s=15.7 rects/update=89.7 KB/update=1385 request to answer 6.8/7.6/124.1 arrival 45.2/47.9/49.3 differ=63 most=41
```

### Three places, `full`, again after all others

```
receives zrle | updates/s=26.4 rects/update=16.8 KB/update=1681 request to answer 0.3/13.8/51.0 arrival 36.6/41.2/42.4
receives tight | updates/s=29.1 rects/update=17.0 KB/update=1617 request to answer 0.3/7.1/50.6 arrival 33.1/36.6/39.2
receives jpeg | updates/s=19.3 rects/update=86.5 KB/update=1318 request to answer 7.0/8.3/65.2 arrival 44.6/47.5/49.1
receives jpeg | updates/s=19.0 rects/update=91.1 KB/update=1388 request to answer 7.0/7.9/8.6 arrival 45.4/48.4/50.9
receives tight | updates/s=29.9 rects/update=17.0 KB/update=1619 request to answer 0.3/4.5/52.7 arrival 32.3/35.8/36.9
receives zrle | updates/s=29.6 rects/update=17.7 KB/update=1780 request to answer 0.2/1.6/4.4 arrival 33.2/36.4/38.7
draws zrle | updates/s=23.7 rects/update=17.8 KB/update=1782 request to answer 0.3/1.4/1.9 arrival 38.6/40.5/44.4 differ=0 most=0
draws tight | updates/s=26.7 rects/update=17.7 KB/update=1690 request to answer 0.4/1.0/1.7 arrival 33.8/36.9/38.8 differ=0 most=0
draws jpeg | updates/s=16.2 rects/update=91.6 KB/update=1384 request to answer 7.0/7.4/7.9 arrival 44.5/47.4/49.1 differ=65 most=41
```

### Three places, `desktop`

```
receives zrle | updates/s=56.6 rects/update=17.0 KB/update=458 request to answer 0.3/7.9/20.8 arrival 16.0/18.1/19.2
receives tight | updates/s=51.7 rects/update=17.0 KB/update=470 request to answer 0.3/7.9/17.4 arrival 17.3/20.0/20.8
receives jpeg | updates/s=39.6 rects/update=33.9 KB/update=321 request to answer 3.7/7.7/222.4 arrival 19.8/22.4/24.6
receives jpeg | updates/s=39.8 rects/update=33.9 KB/update=319 request to answer 3.8/7.5/219.9 arrival 19.6/22.0/23.6
receives tight | updates/s=50.4 rects/update=17.0 KB/update=471 request to answer 0.3/7.9/15.5 arrival 17.7/20.8/24.1
receives zrle | updates/s=55.2 rects/update=17.0 KB/update=455 request to answer 0.3/8.6/11.5 arrival 16.0/18.1/19.5
draws zrle | updates/s=46.3 rects/update=17.0 KB/update=458 request to answer 0.3/2.5/13.7 arrival 17.7/19.3/20.7 differ=0 most=0
draws tight | updates/s=44.6 rects/update=17.0 KB/update=473 request to answer 0.3/4.0/6.1 arrival 18.2/20.7/21.5 differ=0 most=0
draws jpeg | updates/s=29.2 rects/update=34.2 KB/update=321 request to answer 3.7/4.4/4.8 arrival 19.5/22.2/23.9 differ=117 most=49
```

### Three places, `text`

```
receives zrle | updates/s=51.0 rects/update=17.0 KB/update=535 request to answer 0.3/8.1/18.9 arrival 17.6/19.5/20.5
receives tight | updates/s=50.2 rects/update=17.0 KB/update=495 request to answer 0.2/7.5/10.2 arrival 18.1/20.5/23.6
receives jpeg | updates/s=43.8 rects/update=17.0 KB/update=491 request to answer 3.7/8.7/11.5 arrival 18.2/20.9/21.8
receives jpeg | updates/s=43.9 rects/update=17.0 KB/update=497 request to answer 3.7/7.8/10.9 arrival 18.3/20.5/24.2
receives tight | updates/s=49.5 rects/update=17.0 KB/update=499 request to answer 0.4/7.3/9.6 arrival 18.0/20.6/22.0
receives zrle | updates/s=48.6 rects/update=17.0 KB/update=527 request to answer 0.3/8.3/231.9 arrival 17.4/19.3/19.9
draws zrle | updates/s=43.3 rects/update=17.0 KB/update=527 request to answer 0.3/3.0/163.3 arrival 18.4/20.1/21.1 differ=0 most=0
draws tight | updates/s=43.8 rects/update=17.0 KB/update=497 request to answer 0.4/2.9/6.0 arrival 18.9/21.2/22.1 differ=0 most=0
draws jpeg | updates/s=38.7 rects/update=17.0 KB/update=499 request to answer 3.6/4.9/7.1 arrival 19.1/21.1/22.4 differ=0 most=0
```

### Three places, `video`

```
receives zrle | updates/s=18.0 rects/update=17.0 KB/update=5079 request to answer 0.2/0.6/1.7 arrival 55.3/58.1/60.4
receives tight | updates/s=19.4 rects/update=17.0 KB/update=5418 request to answer 0.3/0.4/1.6 arrival 51.2/54.0/56.0
receives jpeg | updates/s=20.9 rects/update=17.0 KB/update=270 request to answer 9.2/9.6/205.3 arrival 36.3/37.7/41.5
receives jpeg | updates/s=21.8 rects/update=17.0 KB/update=270 request to answer 9.3/9.7/14.2 arrival 36.4/39.3/44.1
receives tight | updates/s=19.1 rects/update=17.0 KB/update=5417 request to answer 0.3/1.6/4.5 arrival 51.6/54.9/56.0
receives zrle | updates/s=18.1 rects/update=17.0 KB/update=5080 request to answer 0.3/0.5/0.9 arrival 55.2/58.4/59.4
draws zrle | updates/s=16.2 rects/update=17.0 KB/update=5077 request to answer 0.3/0.9/1.6 arrival 58.2/61.8/63.7 differ=0 most=0
draws tight | updates/s=17.3 rects/update=17.0 KB/update=5417 request to answer 0.3/0.9/38.7 arrival 53.9/56.1/57.3 differ=0 most=0
draws jpeg | updates/s=17.8 rects/update=17.0 KB/update=270 request to answer 9.3/9.7/9.9 arrival 36.8/39.2/44.4 differ=72 most=12
```

### Six places, `full`

```
receives zrle | updates/s=31.6 rects/update=17.0 KB/update=1778 request to answer 0.2/2.9/5.8 arrival 31.1/33.1/34.8
receives tight | updates/s=32.5 rects/update=17.0 KB/update=1686 request to answer 0.2/3.7/7.6 arrival 30.0/32.6/34.1
receives jpeg | updates/s=24.0 rects/update=90.4 KB/update=1385 request to answer 6.8/7.3/15.3 arrival 34.8/36.7/38.2
receives jpeg | updates/s=24.0 rects/update=90.4 KB/update=1384 request to answer 6.8/7.2/7.5 arrival 34.9/37.3/37.9
receives tight | updates/s=32.7 rects/update=17.0 KB/update=1684 request to answer 0.3/3.7/6.4 arrival 30.0/32.5/33.9
receives zrle | updates/s=31.7 rects/update=17.0 KB/update=1779 request to answer 0.2/1.1/5.1 arrival 31.2/33.3/34.4
draws zrle | updates/s=22.9 rects/update=17.0 KB/update=1779 request to answer 0.3/1.2/157.3 arrival 38.5/40.5/43.2 differ=0 most=0
draws tight | updates/s=26.9 rects/update=17.0 KB/update=1687 request to answer 0.3/0.7/187.9 arrival 31.7/34.2/36.3 differ=0 most=0
draws jpeg | updates/s=18.9 rects/update=90.2 KB/update=1383 request to answer 6.8/7.3/8.2 arrival 36.0/37.9/39.6 differ=76 most=41
```

### Six places, `desktop`

```
receives zrle | updates/s=57.3 rects/update=17.0 KB/update=457 request to answer 3.4/9.3/17.6 arrival 13.6/16.5/18.4
receives tight | updates/s=53.4 rects/update=17.0 KB/update=468 request to answer 1.9/10.5/13.1 arrival 15.8/17.9/20.7
receives jpeg | updates/s=45.7 rects/update=33.9 KB/update=319 request to answer 3.9/11.2/18.5 arrival 16.3/19.2/21.7
receives jpeg | updates/s=44.2 rects/update=34.4 KB/update=322 request to answer 4.3/12.1/30.1 arrival 16.1/18.8/22.7
receives tight | updates/s=53.7 rects/update=17.0 KB/update=469 request to answer 1.6/10.4/20.6 arrival 15.6/18.2/20.9
receives zrle | updates/s=57.4 rects/update=17.0 KB/update=457 request to answer 3.2/8.2/13.8 arrival 13.9/16.7/18.4
draws zrle | updates/s=45.1 rects/update=17.0 KB/update=456 request to answer 0.3/1.4/201.3 arrival 17.6/18.8/20.1 differ=0 most=0
draws tight | updates/s=46.8 rects/update=17.0 KB/update=470 request to answer 0.3/3.4/6.2 arrival 17.3/19.8/21.0 differ=0 most=0
draws jpeg | updates/s=30.1 rects/update=34.1 KB/update=318 request to answer 3.8/4.3/156.5 arrival 17.0/20.0/20.8 differ=121 most=49
```

### Six places, `text`

```
receives zrle | updates/s=49.2 rects/update=17.0 KB/update=537 request to answer 0.5/10.7/229.6 arrival 16.5/18.5/19.8
receives tight | updates/s=47.5 rects/update=17.0 KB/update=490 request to answer 0.3/9.3/229.4 arrival 17.2/19.3/23.3
receives jpeg | updates/s=43.8 rects/update=17.0 KB/update=498 request to answer 3.8/10.6/17.7 arrival 17.4/19.6/22.3
receives jpeg | updates/s=43.8 rects/update=17.0 KB/update=495 request to answer 3.8/10.5/26.9 arrival 17.4/19.8/21.8
receives tight | updates/s=48.9 rects/update=17.0 KB/update=492 request to answer 1.6/9.1/12.0 arrival 17.1/19.6/21.5
receives zrle | updates/s=50.0 rects/update=17.0 KB/update=536 request to answer 0.4/11.0/18.3 arrival 16.9/19.3/21.2
draws zrle | updates/s=43.0 rects/update=17.0 KB/update=528 request to answer 0.3/2.9/165.0 arrival 18.5/20.4/27.3 differ=0 most=0
draws tight | updates/s=43.6 rects/update=17.0 KB/update=493 request to answer 0.3/3.3/11.4 arrival 18.6/21.5/22.7 differ=0 most=0
draws jpeg | updates/s=38.9 rects/update=17.0 KB/update=498 request to answer 3.8/5.8/9.0 arrival 18.7/21.3/23.6 differ=0 most=0
```

### Six places, `video`

```
receives zrle | updates/s=18.1 rects/update=17.0 KB/update=5078 request to answer 0.3/1.3/2.5 arrival 54.8/57.8/59.4
receives tight | updates/s=19.0 rects/update=17.0 KB/update=5416 request to answer 0.3/0.7/2.3 arrival 52.0/55.3/57.7
receives jpeg | updates/s=21.4 rects/update=17.0 KB/update=270 request to answer 9.4/9.7/208.5 arrival 35.4/36.7/37.1
receives jpeg | updates/s=21.3 rects/update=17.0 KB/update=269 request to answer 9.4/9.9/203.5 arrival 35.7/37.0/37.4
receives tight | updates/s=19.2 rects/update=17.0 KB/update=5417 request to answer 0.4/0.9/2.0 arrival 51.5/55.1/57.9
receives zrle | updates/s=17.0 rects/update=17.0 KB/update=5079 request to answer 0.5/1.3/197.8 arrival 55.9/58.6/59.4
draws zrle | updates/s=15.7 rects/update=17.0 KB/update=5080 request to answer 0.4/0.4/1.2 arrival 60.3/64.0/65.2 differ=0 most=0
draws tight | updates/s=17.2 rects/update=17.0 KB/update=5417 request to answer 0.3/1.3/1.9 arrival 54.6/58.1/60.1 differ=0 most=0
draws jpeg | updates/s=17.9 rects/update=17.0 KB/update=269 request to answer 9.5/10.0/10.7 arrival 36.6/38.1/38.7 differ=72 most=12
```

### Left out: six places, `full`, the first run

```
receives zrle | updates/s=18.1 rects/update=17.0 KB/update=1776 request to answer 0.3/1.8/4.5 arrival 54.8/61.5/66.1
receives tight | updates/s=17.7 rects/update=17.0 KB/update=1685 request to answer 0.2/8.1/9.2 arrival 54.9/63.9/67.4
receives jpeg | updates/s=11.3 rects/update=90.5 KB/update=1382 request to answer 16.0/23.7/30.2 arrival 72.9/80.3/90.4
receives jpeg | updates/s=14.0 rects/update=91.1 KB/update=1376 request to answer 14.3/25.9/33.4 arrival 61.0/66.8/72.7
receives tight | updates/s=21.0 rects/update=17.0 KB/update=1686 request to answer 0.3/4.1/17.5 arrival 47.1/57.9/62.3
receives zrle | updates/s=20.5 rects/update=17.0 KB/update=1775 request to answer 0.4/2.7/8.1 arrival 49.7/58.1/60.0
draws zrle | updates/s=22.8 rects/update=17.0 KB/update=1777 request to answer 0.3/1.8/2.7 arrival 38.5/58.8/63.7 differ=0 most=0
draws tight | updates/s=26.9 rects/update=17.0 KB/update=1687 request to answer 0.3/0.9/161.3 arrival 32.0/34.7/36.4 differ=0 most=0
draws jpeg | updates/s=18.7 rects/update=90.8 KB/update=1382 request to answer 6.9/7.5/8.2 arrival 36.5/38.4/40.0 differ=75 most=41
```
