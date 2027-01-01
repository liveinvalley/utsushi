# P5 stage 3, platform C: ZRLE

Date: 2027-01-01. Windows Server 2025 on EC2, Tokyo, `g4dn.xlarge`: Xeon Platinum 8259CL, 2.5 GHz, 4 processors, Tesla T4. Console 1920×1080; the Basic Display Adapter was disabled, and the listener had `monitor = "primary"`. The second machine: `t3.large`, Linux, the same network. Build: release, cross-built from 914bc07 (`p5/stage-3-zrle`), log at the level `debug`. Every pixel of the content changes in every frame, 60 times a second.

How to read the output: [baseline.md](baseline.md).

## 10 seconds, client on the second machine

`show` on the console, and `rfb-measure client --encoding zrle --seconds 10` on the second machine; the second run of each content with `--ahead`, which asks for the next update as soon as one begins to arrive, as TigerVNC does.

```
shown text
1920x1080 seconds=10.0 updates/s=28.7 pictures/s=28.7 of 58.6 rects/update=17.0 KB/update=529 Mbit/s=121
ms, median/95 %/most: request to answer 0.3/0.6/205.9, arrival 33.8/36.4/38.9, of it drawing 14.7/15.6/16.0, age of the picture 93.0/100.0/104.0
1920x1080 seconds=10.0 updates/s=29.6 pictures/s=29.6 of 60.0 rects/update=17.0 KB/update=531 Mbit/s=126
ms, median/95 %/most: request to answer 33.0/36.5/223.6, arrival 33.0/36.3/39.3, of it drawing 15.0/16.1/24.5, age of the picture 93.0/101.0/122.0
shown desktop
1920x1080 seconds=10.0 updates/s=30.6 pictures/s=30.6 of 58.5 rects/update=17.0 KB/update=456 Mbit/s=112
ms, median/95 %/most: request to answer 0.2/1.0/207.6, arrival 31.7/34.2/37.5, of it drawing 14.1/14.7/16.3, age of the picture 100.0/109.0/125.0
1920x1080 seconds=10.0 updates/s=32.4 pictures/s=32.4 of 59.7 rects/update=17.0 KB/update=455 Mbit/s=118
ms, median/95 %/most: request to answer 30.9/34.0/36.8, arrival 30.9/34.0/36.8, of it drawing 14.2/14.8/15.8, age of the picture 100.0/109.0/125.0
```

## All kinds of content

`run.sh measure <content> <encoding>` (client on the same machine, 10 s), then `run.sh measure-remote <encoding>` (second machine, 8 s).

```
=== text zrle
1920x1080 seconds=10.0 updates/s=20.6 pictures/s=20.6 of 54.3 rects/update=17.0 KB/update=531 Mbit/s=88
ms, median/95 %/most: request to answer 0.1/1.2/490.2, arrival 41.9/48.3/56.3, of it drawing 18.6/20.7/23.3, age of the picture 97.0/120.0/172.0
pictures that differ=0 most=0 mean of those=0.00
processors: 4; busy, in processors:
  utsushi 1.17
  utsushi-helper 0.40
  MsMpEng 0.29
  rfb-measure 0.24
  svchost 0.18
  dwm 0.07
  sppsvc 0.07
  System 0.04
  WmiPrvSE 0.03
microseconds, from the log: number, median, 95 %, most
  section read: 546 1494 1747 9232
  frame .*held=false: 340 1626 2117 3835
  frame .*held=true: 205 8844 11412 19048
  update : 207 39449 44020 48692
  helper, mean/most: publishes=353 rects=353 moves_as_damage=0 refused_inputs=0 retried_releases=0 wait_us=3095/16623 read_us=4705/19352 draw_us=1624/3936 publish_us=1537/9812
-- from the Linux instance
1920x1080 seconds=8.0 updates/s=28.4 pictures/s=28.4 of 58.2 rects/update=17.0 KB/update=530 Mbit/s=121
ms, median/95 %/most: request to answer 0.2/0.7/210.9, arrival 33.6/37.8/44.5, of it drawing 15.2/15.8/18.4, age of the picture 82.0/91.0/119.0
=== desktop zrle
1920x1080 seconds=10.0 updates/s=25.8 pictures/s=25.8 of 58.7 rects/update=17.0 KB/update=455 Mbit/s=94
ms, median/95 %/most: request to answer 0.1/1.1/177.2, arrival 34.2/37.3/39.0, of it drawing 15.6/17.2/18.1, age of the picture 82.0/92.0/105.0
pictures that differ=0 most=0 mean of those=0.00
processors: 4; busy, in processors:
  utsushi 1.23
  utsushi-helper 0.47
  rfb-measure 0.29
  dwm 0.06
  System 0.03
microseconds, from the log: number, median, 95 %, most
  section read: 595 1518 1744 2668
  frame .*held=false: 336 1600 1802 2684
  frame .*held=true: 259 8376 8786 10249
  update : 260 32288 35483 36881
  helper, mean/most: publishes=307 rects=307 moves_as_damage=0 refused_inputs=0 retried_releases=0 wait_us=2658/14358 read_us=4390/16071 draw_us=1702/2608 publish_us=1574/2264
-- from the Linux instance
1920x1080 seconds=8.0 updates/s=30.1 pictures/s=30.0 of 58.2 rects/update=17.0 KB/update=453 Mbit/s=109
ms, median/95 %/most: request to answer 0.3/0.8/209.4, arrival 31.8/35.9/40.5, of it drawing 14.1/14.7/15.1, age of the picture 81.0/90.0/102.0
=== full zrle
1920x1080 seconds=10.1 updates/s=13.0 pictures/s=13.0 of 58.4 rects/update=17.0 KB/update=1777 Mbit/s=185
ms, median/95 %/most: request to answer 0.1/0.9/172.7, arrival 71.8/76.3/77.9, of it drawing 36.9/39.7/41.2, age of the picture 128.0/137.0/140.0
pictures that differ=0 most=0 mean of those=0.00
processors: 4; busy, in processors:
  utsushi 1.18
  utsushi-helper 0.50
  rfb-measure 0.22
  dwm 0.07
  System 0.04
microseconds, from the log: number, median, 95 %, most
  section read: 599 1472 1615 2275
  frame .*held=false: 468 1617 1720 2600
  frame .*held=true: 131 8533 9351 12798
  update : 132 68382 72638 73526
  helper, mean/most: publishes=61 rects=61 moves_as_damage=0 refused_inputs=0 retried_releases=0 wait_us=3188/3835 read_us=4862/13524 draw_us=1525/1779 publish_us=1410/1690
-- from the Linux instance
1920x1080 seconds=8.0 updates/s=15.3 pictures/s=15.3 of 58.1 rects/update=17.0 KB/update=1778 Mbit/s=218
ms, median/95 %/most: request to answer 0.3/0.4/173.6, arrival 63.6/66.6/70.7, of it drawing 31.8/32.6/37.8, age of the picture 122.0/128.0/131.0
=== video zrle
1920x1080 seconds=10.0 updates/s=9.0 pictures/s=9.0 of 59.3 rects/update=17.0 KB/update=5079 Mbit/s=364
ms, median/95 %/most: request to answer 0.1/0.2/1.6, arrival 107.9/114.1/126.0, of it drawing 44.4/47.4/49.1, age of the picture 160.0/168.0/175.0
pictures that differ=0 most=0 mean of those=0.00
processors: 4; busy, in processors:
  utsushi 1.16
  utsushi-helper 0.44
  rfb-measure 0.25
  dwm 0.09
  System 0.03
microseconds, from the log: number, median, 95 %, most
  section read: 608 1449 1578 2178
  frame .*held=false: 517 1576 1671 2445
  frame .*held=true: 91 8080 8669 11568
  update : 91 102708 109115 120111
  helper, mean/most: publishes=421 rects=421 moves_as_damage=0 refused_inputs=0 retried_releases=0 wait_us=2164/3603 read_us=3814/16540 draw_us=1550/2274 publish_us=1411/2058
-- from the Linux instance
1920x1080 seconds=8.1 updates/s=9.7 pictures/s=9.7 of 58.2 rects/update=17.0 KB/update=5078 Mbit/s=394
ms, median/95 %/most: request to answer 0.3/0.7/144.1, arrival 101.4/106.1/109.6, of it drawing 40.8/41.3/41.9, age of the picture 150.0/160.0/164.0
=== text raw
1920x1080 seconds=10.0 updates/s=51.8 pictures/s=51.8 of 58.8 rects/update=4.0 KB/update=8294 Mbit/s=3435
ms, median/95 %/most: request to answer 0.1/1.2/181.2, arrival 12.5/15.5/30.1, of it drawing 1.7/2.0/2.3, age of the picture 63.0/73.0/86.0
pictures that differ=0 most=0 mean of those=0.00
processors: 4; busy, in processors:
  utsushi 0.99
  utsushi-helper 0.46
  rfb-measure 0.29
  System 0.09
  dwm 0.06
microseconds, from the log: number, median, 95 %, most
  section read: 594 1685 2149 2639
  frame .*held=false: 367 1616 2086 2544
  frame .*held=true: 226 10470 11911 12675
  update : 519 6758 8195 9648
  helper, mean/most: publishes=167 rects=167 moves_as_damage=0 refused_inputs=0 retried_releases=0 wait_us=2847/14656 read_us=4898/16140 draw_us=1886/2684 publish_us=1752/2648
-- from the Linux instance
1920x1080 seconds=8.0 updates/s=45.0 pictures/s=45.0 of 58.3 rects/update=4.0 KB/update=8294 Mbit/s=2984
ms, median/95 %/most: request to answer 0.2/2.2/214.2, arrival 18.5/28.9/38.4, of it drawing 1.6/2.8/3.2, age of the picture 76.0/89.0/101.0
=== text zrle
1920x1080 seconds=10.0 updates/s=22.6 pictures/s=22.6 of 57.6 rects/update=17.0 KB/update=530 Mbit/s=96
ms, median/95 %/most: request to answer 0.1/1.1/204.0, arrival 39.1/44.3/53.6, of it drawing 18.2/20.5/21.4, age of the picture 97.0/108.0/142.0
pictures that differ=0 most=0 mean of those=0.00
processors: 4; busy, in processors:
  utsushi 1.22
  utsushi-helper 0.41
  rfb-measure 0.26
  dwm 0.08
  MsMpEng 0.06
  svchost 0.06
  System 0.05
  sppsvc 0.04
microseconds, from the log: number, median, 95 %, most
  section read: 584 1519 1921 2537
  frame .*held=false: 356 1697 2424 3411
  frame .*held=true: 228 8687 9915 17798
  update : 228 37057 41022 51275
  helper, mean/most: publishes=506 rects=506 moves_as_damage=0 refused_inputs=0 retried_releases=0 wait_us=2429/22215 read_us=4011/23910 draw_us=1584/2957 publish_us=1505/2754
-- from the Linux instance
1920x1080 seconds=8.0 updates/s=28.8 pictures/s=28.8 of 58.2 rects/update=17.0 KB/update=533 Mbit/s=123
ms, median/95 %/most: request to answer 0.2/1.2/207.7, arrival 33.1/36.4/40.6, of it drawing 14.7/15.6/16.0, age of the picture 94.0/102.0/126.0
```

## The encoder alone

`rfb-measure bench`, nothing else running; milliseconds, median and largest of 31.

```
1920x1080 rows into new memory: 12.46 13.10
1920x1080 rows into memory that is there: 0.74 1.38
1920x1080 conversion to 32 bits: 13.16 13.68
1920x1080 conversion to 16 bits: 19.76 20.38
5760x2160 rows into new memory: 80.91 85.98
5760x2160 rows into memory that is there: 9.41 9.51
1920x1080 ZRLE, text, 32 bits: 25.6 25.8, of it tiles 12.9; 549 KB
1920x1080 ZRLE, text, 16 bits: 23.5 24.8, of it tiles 12.8; 384 KB
1920x1080 ZRLE, desktop, 32 bits: 21.6 21.7, of it tiles 12.3; 402 KB
1920x1080 ZRLE, desktop, 16 bits: 19.6 19.9, of it tiles 13.8; 216 KB
1920x1080 ZRLE, full, 32 bits: 48.2 50.6, of it tiles 13.1; 1726 KB
1920x1080 ZRLE, full, 16 bits: 29.4 31.4, of it tiles 14.1; 646 KB
1920x1080 ZRLE, video, 32 bits: 74.6 76.7, of it tiles 12.0; 5058 KB
1920x1080 ZRLE, video, 16 bits: 62.2 63.2, of it tiles 12.0; 2346 KB
```
