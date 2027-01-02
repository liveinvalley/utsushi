# P5 stage 5, platform C: after way E, three encodings at once and the shared search for pictures

Date: 2027-01-01. The machine, the client and the content are those of [tight.md](tight.md): `g4dn.xlarge`, console 1920×1080 on the Tesla T4, the client on a `t3.large` in the same network, log at the level `debug`, every pixel changes 60 times a second.

**Build:** release, cross-built from commit deba4ce (pull request 105), without a patch. SHA-256 of `utsushi.exe` begins with 17A1338453A86B66.

Updates a second. Without drawing: the mean of two runs of 5 s. With drawing, where every pixel is compared: one run of 4 s.

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| ZRLE | 45.5 | 53.5 | 28.5 | 17.2 |
| Tight | 49.5 | 52.0 | 30.7 | 19.1 |
| Tight with JPEG, quality 8 | 42.8 | 40.6 | 19.5 | 21.0 |
| ZRLE, the client draws | 40.9 | 41.7 | **20.5** | 15.7 |
| Tight, the client draws | 46.2 | 42.9 | 25.7 | 17.9 |
| Tight with JPEG, the client draws | 37.0 | 27.4 | 16.1 | 17.7 |

- No picture of ZRLE or Tight differed from its reference. With JPEG the mean difference was 0.06 of 255 in `desktop`, 0.19 in `full` and 2.15 in `video`.
- The log had no `ERROR` line.
- The stack ran for about 16 minutes, below 1 USD. Everything was put back; both instances are stopped.

Below, `request to answer` and `arrival` are median, 95% and most, in ms. After the two rounds: three clients at the same time, one line for each; then the runs that draw and compare.

## `text`

```
warm | updates/s=23.3 | KB/update=530 request to answer 0.2/3.6/859.8 arrival 23.8/26.8/27.8
ZRLE | updates/s=44.9 | KB/update=530 request to answer 0.4/8.2/243.4 arrival 18.4/24.3/29.5
Tight | updates/s=50.5 | KB/update=495 request to answer 0.3/8.6/221.1 arrival 16.7/19.6/20.3
JPEG | updates/s=44.0 | KB/update=497 request to answer 4.6/9.9/14.0 arrival 16.9/19.5/21.9
JPEG | updates/s=41.6 | KB/update=495 request to answer 4.7/10.4/229.8 arrival 16.9/20.1/22.7
Tight | updates/s=48.5 | KB/update=495 request to answer 0.5/9.5/226.7 arrival 16.4/19.8/26.1
ZRLE | updates/s=46.1 | KB/update=531 request to answer 0.5/11.9/234.9 arrival 17.3/20.2/30.3
three clients
ZRLE | updates/s=17.7 | KB/update=525 request to answer 0.3/47.8/58.9 arrival 41.1/59.8/70.7
ZRLE | updates/s=17.6 | KB/update=525 request to answer 0.5/44.7/54.8 arrival 42.8/56.5/61.1
ZRLE | updates/s=17.1 | KB/update=525 request to answer 0.5/48.0/59.7 arrival 44.3/59.9/66.1
Tight | updates/s=20.7 | KB/update=493 request to answer 0.3/21.4/250.2 arrival 40.0/56.5/63.4
Tight | updates/s=20.3 | KB/update=494 request to answer 0.3/25.7/246.5 arrival 41.9/54.8/58.2
Tight | updates/s=20.2 | KB/update=492 request to answer 0.3/16.1/258.0 arrival 43.4/55.7/64.6
JPEG | updates/s=16.8 | KB/update=495 request to answer 16.7/26.4/223.0 arrival 38.9/50.2/58.1
JPEG | updates/s=16.9 | KB/update=496 request to answer 15.6/24.4/237.3 arrival 39.1/53.1/56.9
JPEG | updates/s=16.8 | KB/update=496 request to answer 18.2/25.9/227.3 arrival 38.3/48.4/59.5
drawing and comparing
zrle 1920x1080 seconds=4.0 updates/s=40.9 pictures/s=40.9 of 57.1 rects/update=17.0 KB/update=5 pictures that differ=0 most=0 mean of those=0.00
tight 1920x1080 seconds=4.0 updates/s=46.2 pictures/s=46.2 of 59.4 rects/update=17.0 KB/update=4 pictures that differ=0 most=0 mean of those=0.00
jpeg 1920x1080 seconds=4.0 updates/s=37.0 pictures/s=37.0 of 60.2 rects/update=17.0 KB/update=4 pictures that differ=0 most=0 mean of those=0.00
```

## `desktop`

```
warm | updates/s=48.4 | KB/update=461 request to answer 0.4/7.6/238.2 arrival 16.2/19.1/19.3
ZRLE | updates/s=53.5 | KB/update=454 request to answer 0.4/7.7/228.1 arrival 15.9/18.2/21.3
Tight | updates/s=53.3 | KB/update=466 request to answer 0.3/7.6/224.6 arrival 16.0/18.5/19.8
JPEG | updates/s=41.2 | KB/update=317 request to answer 4.6/9.3/223.2 arrival 18.1/20.8/22.7
JPEG | updates/s=40.0 | KB/update=318 request to answer 4.7/10.2/242.6 arrival 18.0/20.9/23.9
Tight | updates/s=50.6 | KB/update=466 request to answer 0.5/9.8/235.1 arrival 16.1/19.1/20.7
ZRLE | updates/s=53.5 | KB/update=454 request to answer 0.3/7.6/222.2 arrival 15.9/18.2/19.9
three clients
ZRLE | updates/s=22.8 | KB/update=460 request to answer 0.4/11.9/222.8 arrival 38.3/51.2/55.4
ZRLE | updates/s=23.8 | KB/update=458 request to answer 0.3/8.2/218.4 arrival 36.5/49.7/55.6
ZRLE | updates/s=22.2 | KB/update=456 request to answer 0.3/9.5/212.5 arrival 39.5/54.9/75.2
Tight | updates/s=22.5 | KB/update=468 request to answer 0.4/12.5/220.4 arrival 38.6/50.3/63.3
Tight | updates/s=22.7 | KB/update=467 request to answer 0.4/15.4/221.1 arrival 38.0/51.0/70.1
Tight | updates/s=22.9 | KB/update=468 request to answer 0.4/10.2/217.0 arrival 38.4/49.1/53.7
JPEG | updates/s=17.5 | KB/update=316 request to answer 14.0/26.3/216.0 arrival 38.8/50.3/55.3
JPEG | updates/s=16.9 | KB/update=318 request to answer 15.2/25.4/215.9 arrival 39.5/50.9/65.1
JPEG | updates/s=17.9 | KB/update=316 request to answer 14.2/21.9/216.9 arrival 38.4/46.9/51.4
drawing and comparing
zrle 1920x1080 seconds=4.0 updates/s=41.7 pictures/s=41.4 of 56.6 rects/update=17.0 KB/update=4 pictures that differ=0 most=0 mean of those=0.00
tight 1920x1080 seconds=4.0 updates/s=42.9 pictures/s=42.9 of 59.6 rects/update=17.0 KB/update=4 pictures that differ=0 most=0 mean of those=0.00
jpeg 1920x1080 seconds=4.0 updates/s=27.4 pictures/s=27.4 of 57.0 rects/update=33.8 KB/update=3 pictures that differ=110 most=49 mean of those=0.06
```

## `full`

```
warm | updates/s=26.4 | KB/update=1779 request to answer 0.3/1.5/241.7 arrival 32.9/35.2/35.7
ZRLE | updates/s=28.3 | KB/update=1777 request to answer 0.3/1.9/219.2 arrival 33.0/36.3/37.6
Tight | updates/s=30.6 | KB/update=1687 request to answer 0.4/5.1/223.0 arrival 30.2/33.3/35.5
JPEG | updates/s=19.5 | KB/update=1381 request to answer 7.5/7.9/190.5 arrival 41.7/44.2/46.2
JPEG | updates/s=19.5 | KB/update=1382 request to answer 7.4/8.1/214.6 arrival 41.9/44.0/45.5
Tight | updates/s=30.7 | KB/update=1685 request to answer 0.3/2.0/218.7 arrival 30.3/33.2/37.8
ZRLE | updates/s=28.6 | KB/update=1778 request to answer 0.3/1.2/217.5 arrival 32.8/35.6/37.5
three clients
ZRLE | updates/s=10.8 | KB/update=1778 request to answer 0.4/8.1/225.5 arrival 82.5/106.6/116.3
ZRLE | updates/s=10.7 | KB/update=1777 request to answer 0.3/6.7/195.9 arrival 86.6/112.9/119.7
ZRLE | updates/s=10.5 | KB/update=1778 request to answer 0.4/9.0/204.2 arrival 87.6/107.1/120.5
Tight | updates/s=12.0 | KB/update=1684 request to answer 0.4/7.5/228.9 arrival 78.3/94.5/102.5
Tight | updates/s=11.7 | KB/update=1686 request to answer 0.3/7.8/211.1 arrival 80.9/101.9/107.2
Tight | updates/s=11.7 | KB/update=1683 request to answer 0.3/5.5/203.4 arrival 83.3/96.9/98.5
JPEG | updates/s=8.4 | KB/update=1384 request to answer 20.4/28.0/182.6 arrival 94.0/101.7/108.5
JPEG | updates/s=8.5 | KB/update=1384 request to answer 19.1/26.7/194.2 arrival 92.6/107.2/109.2
JPEG | updates/s=8.6 | KB/update=1380 request to answer 19.7/26.8/191.7 arrival 91.2/100.1/105.6
drawing and comparing
zrle 1920x1080 seconds=4.0 updates/s=20.5 pictures/s=20.5 of 54.4 rects/update=17.0 KB/update=1 pictures that differ=0 most=0 mean of those=0.00
tight 1920x1080 seconds=4.0 updates/s=25.7 pictures/s=25.7 of 54.9 rects/update=17.0 KB/update=1 pictures that differ=0 most=0 mean of those=0.00
jpeg 1920x1080 seconds=4.0 updates/s=16.1 pictures/s=16.1 of 60.2 rects/update=90.4 KB/update=1 pictures that differ=65 most=41 mean of those=0.19
```

## `video`

```
warm | updates/s=15.6 | KB/update=5078 request to answer 0.4/1.7/223.7 arrival 56.2/62.1/64.7
ZRLE | updates/s=17.0 | KB/update=5079 request to answer 0.3/1.6/211.4 arrival 56.0/59.6/62.3
Tight | updates/s=19.3 | KB/update=5415 request to answer 0.3/0.5/1.9 arrival 51.3/55.7/59.4
JPEG | updates/s=21.0 | KB/update=270 request to answer 9.8/10.5/231.9 arrival 35.5/37.9/38.9
JPEG | updates/s=21.0 | KB/update=270 request to answer 9.8/10.7/221.8 arrival 35.8/37.8/39.4
Tight | updates/s=18.8 | KB/update=5418 request to answer 0.3/0.6/213.9 arrival 50.4/54.4/59.9
ZRLE | updates/s=17.3 | KB/update=5078 request to answer 0.3/1.3/191.4 arrival 55.3/58.5/61.0
three clients
ZRLE | updates/s=6.5 | KB/update=5079 request to answer 0.4/5.1/211.1 arrival 141.5/177.0/219.5
ZRLE | updates/s=6.6 | KB/update=5079 request to answer 0.3/8.7/155.7 arrival 140.3/184.2/204.1
ZRLE | updates/s=6.2 | KB/update=5080 request to answer 0.3/0.7/159.0 arrival 157.7/181.5/208.6
Tight | updates/s=7.3 | KB/update=5417 request to answer 0.3/5.8/174.1 arrival 132.5/164.4/170.6
Tight | updates/s=6.9 | KB/update=5416 request to answer 0.3/10.7/168.9 arrival 136.3/174.2/193.3
Tight | updates/s=7.1 | KB/update=5416 request to answer 0.4/8.6/156.7 arrival 133.8/169.4/197.5
JPEG | updates/s=7.9 | KB/update=270 request to answer 35.5/49.0/207.0 arrival 90.0/116.2/137.8
JPEG | updates/s=7.5 | KB/update=270 request to answer 35.4/46.1/218.7 arrival 88.0/120.9/126.8
JPEG | updates/s=7.9 | KB/update=270 request to answer 37.9/50.4/200.9 arrival 86.6/102.5/108.9
drawing and comparing
zrle 1920x1080 seconds=4.0 updates/s=15.7 pictures/s=15.7 of 56.5 rects/update=17.0 KB/update=5 pictures that differ=0 most=0 mean of those=0.00
tight 1920x1080 seconds=4.0 updates/s=17.9 pictures/s=17.9 of 57.4 rects/update=17.0 KB/update=5 pictures that differ=0 most=0 mean of those=0.00
jpeg 1920x1080 seconds=4.0 updates/s=17.7 pictures/s=17.7 of 58.2 rects/update=17.0 KB/update=2 pictures that differ=71 most=12 mean of those=2.15
```
