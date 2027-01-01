# P5 stage 6 report: test procedure

Date: 2027-01-01. Implementer: AI coding assistant.

## Status

**For the Owner's approval**, which is the exit criterion of this stage: [performance-test-procedure.md](performance-test-procedure.md).

The commands for the numbers of check 4 and for check 5 have run on C and met their limits; `performance targets` and the new connections of Guacamole have not run there yet, [see below](#a-first-run-on-platform-c).

## Done

- **The procedure** for the six checks of stage 7: 1, 3, 4 and 6 for the Owner, 2, 5 and the numbers of 4 by script.
- **[rfb-measure](../../tools/rfb-measure/README.md)**: a client that draws nothing, the time between two updates, and the time a key takes from the client to a window.
- **The stack**: `./run.sh performance` prepares the machine, shows the content, runs the three checks by script, and puts everything back. Port 5904 is open to the Linux instance, for the listener `overview`. Guacamole has the connections `utsushi, wrong password` and `utsushi overview`, and lists Tight first.
- **The measurement of stage 5 after its last changes**, on platform C: [results](results/C/way-e.md).

## To decide with the approval

The instruction leaves these open. The procedure sets them:

| What | Set to | Why |
|---|---|---|
| What counts as the rate of check 2 | The client that draws and compares every pixel | A client has to draw. The rate without drawing is noted beside it |
| Content for the target | `text`, `desktop` and `full` | Screen content that changes all the time. `full` is the hardest: a wallpaper that scrolls |
| Overview, "every second" | Median 1.0 s, most 1.5 s | One picture may be late once |
| Input on the slow line | 95% at most 100 ms later than without a limit, none as late as 1 s | One update takes about 7 s there, so waiting behind it would show at once |
| Windows 11 | Platform B, A as the second choice | P1 saw the slow picture on B, at 2880×1800 |

**A miss is expected in check 2**: ZRLE with `full`, 20.5 updates a second where 25 are asked for. Tight has 25.7 there, just above. Without drawing they have 28.5 and 30.7. So part of it is the client, which draws one rectangle after the other.

## Checks

| What | Result |
|---|---|
| The Linux part of `performance`, against `rfb-measure serve` on this machine | All four modes run and print what the procedure names |
| A line of 2 Mbit/s, on this machine | One update of `full` takes 6.7 s, and keys are sent all the while |
| `npx tsc --noEmit`, `npx cdk diff` | No error; only the range of ports changes, 5900–5903 to 5900–5904 |
| `bash -n` for both scripts | Pass |
| `cargo test --workspace`, `cargo fmt`, `clippy` for Linux and Windows x64 | Pass |
| `performance start`, `show`, `overview`, `slow-line` and `end` on C | Run, [see below](#a-first-run-on-platform-c) |
| `performance targets` on C; the new connections of Guacamole | **Not run** |

No code of utsushi has changed, so the proofs are those of stage 5.

## A first run on platform C

2027-01-01, `g4dn.xlarge` and `t3.large`, with the build of pull request 107 (six encoded rectangles held). It is a trial of the commands, and not the record of stage 7.

| Check | Result | Limit |
|---|---|---|
| 4, between two updates, for each of the four | Median 999 to 1,001 ms, most 1,012 ms | 1.0 s; 1.5 s |
| 4, the one that operates, `text` with Tight, drawn | 48.2 updates/s | 25 |
| 5, a key from the client to the window, 95%, without a limit and at 2 Mbit/s | 28 ms, 17 ms | 100 ms more |
| 5, the most at 2 Mbit/s | 18 ms, while an update takes 6.7 s | 1 s |
| 5, broken, typed at 2 Mbit/s | 0, 106 | 0, 70 |

So input does not wait behind the picture.

**Corrected after it:** `measure-install` failed while content was still shown, and left the service stopped. Now it ends the content first. The correction ran once.

```
-- watches 1
640x360 seconds=20.0 updates/s=1.0 pictures/s=0.0 of ? rects/update=6.0 KB/update=134 Mbit/s=1
ms, median/95 %/most: request to answer 989.4/993.6/994.4, arrival 11.5/16.9/17.3, of it drawing 2.6/2.8/3.0, age of the picture -, between two updates 999.4/1009.2/1011.3
-- watches 2
640x360 seconds=20.0 updates/s=1.0 pictures/s=0.0 of ? rects/update=6.0 KB/update=134 Mbit/s=1
ms, median/95 %/most: request to answer 988.0/991.1/994.6, arrival 13.5/17.7/21.1, of it drawing 2.5/2.8/3.5, age of the picture -, between two updates 1000.0/1006.2/1012.3
-- watches 3
640x360 seconds=20.0 updates/s=1.0 pictures/s=0.0 of ? rects/update=6.0 KB/update=134 Mbit/s=1
ms, median/95 %/most: request to answer 987.5/990.2/991.1, arrival 14.4/17.2/17.7, of it drawing 2.6/3.0/3.3, age of the picture -, between two updates 1000.4/1006.4/1008.0
-- watches 4
640x360 seconds=20.0 updates/s=1.0 pictures/s=0.0 of ? rects/update=6.0 KB/update=134 Mbit/s=1
ms, median/95 %/most: request to answer 989.0/992.8/993.5, arrival 12.2/15.3/16.3, of it drawing 2.6/3.0/3.2, age of the picture -, between two updates 1000.9/1007.9/1007.9
-- operates
1920x1080 seconds=10.0 updates/s=48.2 pictures/s=46.7 of 55.7 rects/update=16.9 KB/update=480 Mbit/s=185
ms, median/95 %/most: request to answer 0.4/7.3/16.1, arrival 18.5/22.2/42.0, of it drawing 11.4/12.2/15.0, age of the picture 68.0/88.0/98.0, between two updates 20.1/28.2/45.5
1920x1080 frames/s=59.1
times typed=38 broken=0 ms from the client to the window, median/95 %/most: 12.0/20.0/24.0
```

```
-- typing, without a limit
1920x1080 seconds=10.0 updates/s=32.1 pictures/s=0.0 of ? rects/update=16.8 KB/update=1606 Mbit/s=413
ms, median/95 %/most: request to answer 0.3/7.2/209.0, arrival 30.6/34.0/40.2, of it drawing 0.0/0.0/0.0, age of the picture -, between two updates 31.2/37.6/209.0
1920x1080 frames/s=58.8
times typed=38 broken=0 ms from the client to the window, median/95 %/most: 11.0/28.0/32.0
-- typing, at 2 Mbit/s
1920x1080 seconds=20.1 updates/s=0.1 pictures/s=0.0 of ? rects/update=18.0 KB/update=1656 Mbit/s=2
ms, median/95 %/most: request to answer 0.5/1.7/1.7, arrival 6710.4/6747.8/6747.8, of it drawing 0.0/0.0/0.0, age of the picture -, between two updates 6710.9/6748.3/6748.3
1920x1080 frames/s=60.0
times typed=106 broken=0 ms from the client to the window, median/95 %/most: 11.0/17.0/18.0
```

## Next

Stage 7. Its first step tries `performance targets` and the connections of Guacamole.
