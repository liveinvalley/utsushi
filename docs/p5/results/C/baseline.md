# P5 stage 1, platform C: baseline with Raw

Date: 2027-01-01. Windows Server 2025 on EC2, Tokyo. Processor of both types: Xeon Platinum 8259CL, 2.5 GHz. Build: release, cross-built from the branch `p5/stage-1-measurements`, log at the level `debug`. Content `text` of [rfb-measure](../../../../tools/rfb-measure/README.md): every pixel changes in every frame.

Commands: `run.sh measure-install <folder>`, `run.sh measure text raw <size> <user>` and `run.sh measure-remote raw <port>` of [tools/p4-ec2](../../../../tools/p4-ec2/README.md).

The output, as it came. `pictures/s=a of b`: the client saw `a` new pictures a second, the content drew `b`. Helper times cover the 10 s summaries that fell into the run.

## With a graphics card: `g4dn.xlarge` (4 processors, Tesla T4), console 1920×1080

The Basic Display Adapter was disabled, and the listener had `monitor = "primary"`.

```
1920x1080 seconds=10.0 updates/s=19.6 pictures/s=19.6 of 58.6 rects/update=4.0 KB/update=8294 Mbit/s=1299
ms, median/95 %/most: request to answer 34.2/41.2/185.4, arrival 10.7/12.8/21.0, of it drawing 1.6/2.0/2.1, age of the picture 124.0/141.0/159.0
pictures that differ=0 most=0 mean of those=0.00
processors: 4; busy, in processors:
  utsushi 0.95
  utsushi-helper 0.81
  rfb-measure 0.26
  System 0.07
  dwm 0.07
microseconds, from the log: number, median, 95 %, most
  section read: 398 1401 2109 3747
  frame .*held=false: 207 1849 3634 4191
  frame .*held=true: 191 8279 9983 11269
  update : 197 30455 35916 38868
  helper, mean/most: publishes=383 rects=384 moves_as_damage=0 refused_inputs=0 retried_releases=0 wait_us=2322/17350 read_us=16858/31440 draw_us=1711/3997 publish_us=1575/3443
-- from the Linux instance
1920x1080 seconds=8.0 updates/s=18.2 pictures/s=18.2 of 58.0 rects/update=4.0 KB/update=8294 Mbit/s=1211
ms, median/95 %/most: request to answer 36.0/41.2/228.2, arrival 16.7/18.6/29.7, of it drawing 1.7/3.3/4.5, age of the picture 107.0/126.0/139.0
```

`rfb-measure bench`:

```
milliseconds, median and largest of 31
1920x1080 copy of the hub's frame: 4.27 4.38
1920x1080 a changed frame into the hub's: 0.67 0.86
1920x1080 rows into new memory: 11.47 12.71
1920x1080 rows into memory that is there: 0.66 1.13
1920x1080 conversion to 32 bits: 24.98 25.68
1920x1080 conversion to 16 bits: 18.31 18.70
5760x2160 copy of the hub's frame: 26.10 26.85
5760x2160 a changed frame into the hub's: 9.91 16.39
5760x2160 rows into new memory: 77.44 80.33
5760x2160 rows into memory that is there: 9.02 14.91
5760x2160 conversion to 32 bits: 161.72 167.12
5760x2160 conversion to 16 bits: 116.48 118.38
```

## Without one: `t3.medium` (2 processors), RDP session 1920×1080 of FreeRDP

The console of this machine has no size but 800×600, so the session of an RDP client stands in. "From the Linux instance" comes from a second run.

```
1920x1080 seconds=10.0 updates/s=16.6 pictures/s=12.9 of 16.1 rects/update=3.9 KB/update=6449 Mbit/s=856
ms, median/95 %/most: request to answer 48.5/83.8/105.9, arrival 11.0/29.8/43.8, of it drawing 1.7/2.3/6.4, age of the picture 152.0/220.0/238.0
pictures that differ=0 most=0 mean of those=0.00
processors: 2; busy, in processors:
  utsushi 0.70
  utsushi-helper 0.37
  svchost 0.26
  rfb-measure 0.07
microseconds, from the log: number, median, 95 %, most
  section read: 130 1816 2596 11674
  frame .*held=false: 93 1735 2496 4186
  frame .*held=true: 37 7655 12816 14111
  update : 167 41581 51367 86475
  helper, mean/most: publishes=111 rects=111 moves_as_damage=0 refused_inputs=0 retried_releases=0 read_us=28458/57870 draw_us=1924/3729 publish_us=2106/17177
-- from the Linux instance
1920x1080 seconds=8.0 updates/s=17.5 pictures/s=13.8 of 32.6 rects/update=4.0 KB/update=6533 Mbit/s=916
ms, median/95 %/most: request to answer 50.8/71.6/96.7, arrival 16.4/20.0/32.9, of it drawing 1.7/3.2/4.0, age of the picture 159.0/184.0/208.0
```

## Without one: `t3.medium`, console 800×600

```
800x600 seconds=10.0 updates/s=25.6 pictures/s=24.2 of 29.5 rects/update=1.0 KB/update=1920 Mbit/s=393
ms, median/95 %/most: request to answer 30.6/59.6/72.1, arrival 2.1/3.1/17.1, of it drawing 0.4/0.6/1.0, age of the picture 47.0/67.0/112.0
pictures that differ=0 most=0 mean of those=0.00
processors: 2; busy, in processors:
  utsushi 0.22
  utsushi-helper 0.13
  dwm 0.08
  WindowsTerminal 0.05
  rfb-measure 0.04
microseconds, from the log: number, median, 95 %, most
  section read: 257 313 344 487
  frame .*held=false: 255 294 351 503
  frame .*held=true: 2 1587 2916 2916
  update : 257 6152 9482 10024
  helper, mean/most: publishes=225 rects=225 moves_as_damage=0 refused_inputs=0 retried_releases=0 read_us=5161/30335 draw_us=379/575 publish_us=335/556
-- from the Linux instance
800x600 seconds=8.0 updates/s=26.5 pictures/s=25.5 of 28.3 rects/update=1.0 KB/update=1920 Mbit/s=407
ms, median/95 %/most: request to answer 28.2/58.0/87.2, arrival 4.0/6.6/18.5, of it drawing 0.4/0.5/0.6, age of the picture 57.0/86.0/104.0
```

## Pictures put together from two frames

With the first versions of `rfb-measure show`, 3 to 8 of about 200 pictures had their lower part from an earlier frame. To see where that came from, a helper that is not in the repository compared the number at the top and at the bottom right after the picture had been read from Windows. For the frames 1565 and 1634 they differed already there (bottom: 1563 and 1632), so **utsushi did not cause it**: the content drew into a buffer that Windows was still giving out. Three other cases, 12 to 16 rows at the lower edge, lay below the row that this helper compared. With four buffers instead of two, about 2,500 pictures had no difference.
