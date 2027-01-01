# P5 stage 1 report: measurements and specifications

Date: 2027-01-01. Stage 1 has two pull requests; each adds its part here.

| Part | Status |
|---|---|
| 1. What the clients do, and where the time goes | **In part.** Clients recorded and everything measured that needs no Windows. Open: platform C, [below](#open-platform-c) |
| 2. Specifications | Not started |

# Part 1: measurements

## Result

1. **Guacamole still lists ZRLE and no Tight, with its default settings** (design §17 item 22). So the order of stages 3 and 5 stays. **But a connection can change it:** with the parameter `encodings` set to `tight zrle copyrect raw`, guacd lists Tight first and gives a JPEG quality. JPEG through Guacamole is therefore a matter of one setting, and ADR-024 is wrong where it rules it out.
2. **Only TigerVNC asks for the next update while the last one arrives.** noVNC and guacd ask when it is there.
3. **The conversion of the pixels is the longest step on the server that was measured**: 6.6 ms of a Full HD frame, although the format does not change. The hub's copies take 0.2 to 0.4 ms.
4. **The round trip limits the rate.** Without any limit of bandwidth, a round trip of 20 ms leaves about 30 updates a second, and 40 ms about 19. On a local network it does not matter.

## What the clients send

Recorded with `rfb-measure record` between the client and utsushi's networking, 1920×1080, all pixels changing 60 times a second. The records, cut after the first lines: [results/clients/](results/clients/).

| | TigerVNC 1.15.0 | noVNC 1.7.0 | guacd `8e9609e` with libvncclient 0.9.15 |
|---|---|---|---|
| Of ZRLE and Tight, in the client's order | Tight, ZRLE | Tight, ZRLE | **ZRLE only** |
| Compression level | 2 | 2 | 3 |
| JPEG quality | 8 | 6 | None |
| Pixel format | Keeps the server's | 32 bits, red first | The server's |
| Cursor, DesktopSize, Extended Key Event | Yes | Yes | Yes |
| ContinuousUpdates and Fence | Yes | Yes | No |
| LastRect | Yes | Yes | Only with Tight |
| Requests that are not incremental | The first | The first | The first |
| Asks again before the last update has arrived | **Yes**: 22 of 23 on a slow line | No: 0 of 19 | No: 1 of 17, the first |
| Changes its list or format later | No | No | No |

The slow line let 400 Mbit/s through, so an update took about 0.45 s.

- **guacd's parameters `compress-level` and `quality-level` do nothing.** With 1 and 8 it still sent level 3 and no quality. Its source (Apache-2.0) says why: `src/protocols/vnc/vnc.c` sets them after `rfbInitClient`, which has sent the list already. With `encodings=tight …` the quality is 5, whatever is set.
- TigerVNC with `-LowColorLevel=2` asks for 8 bits, and lists the quality all the same. So the rule of the instruction, §3.1, is needed: JPEG only with 16 or 32 bits.
- noVNC lists H.264 before Tight. Nothing follows from it, since utsushi does not offer it.
- TigerVNC ran from the Debian package on Linux, noVNC in Chromium 156, and guacd without the web application. That one does not speak VNC.

**For the specifications:** all three hint at a level of 2 or 3. And as TigerVNC asks early, a request that comes while an update is being sent has to be kept, as the instruction, §3.4, says.

## The measuring client

[tools/rfb-measure](../../tools/rfb-measure/README.md). It decodes Raw, CopyRect, ZRLE and Tight with JPEG.

Checked against a server that is not ours, TigerVNC's Xvnc 1.15, with one still picture of 73,716 colours: ZRLE and Tight without JPEG gave the same pixels as Raw, all of them. With JPEG at quality 8 the mean difference was 0.2 to 0.3 of 255.

Against utsushi with Raw, no picture differed from its reference.

## Where the time goes, without Windows

In the devcontainer (arm64, 8 cores), release build. Content `text`, every pixel changes. Milliseconds.

`rfb-measure bench`, median of 31:

| Step | 1920×1080 | 5760×2160 |
|---|---|---|
| A changed frame into the hub's | 0.25 | 1.6 |
| Copy of the hub's whole frame | 0.22 | 16 |
| Conversion to 32 bits, the server's own format | **6.6** | **70** |
| Conversion to 16 bits | 5.6 | 44 |

`rfb-measure serve --debug` with one client, from the log, over 3 s:

| Step | 1920×1080 | 5760×2160 |
|---|---|---|
| Hub, when nobody holds the frame | 0.3, at most 1.2 | 1.9, at most 6 |
| Hub, when a connection holds it, so that it is copied first | 17 (once) | 20, at most 55 (31 times) |
| A whole update, built in memory | 7.1, at most 37 | 80, at most 129 |
| Updates a second at the client | 60 | 9.9 |

- **The copy for a held frame** is cheap at 1920×1080 once its memory is there: the first took 17 ms, later ones about 1 ms. At 5760×2160 it took about 20 ms each time, under the lock of the hub. Fresh memory from the system would explain both; that was not looked into.
- Now a connection holds the frame only while it converts. In stage 2 it holds it while it sends. So with a slow client at 5760×2160 a copy of 20 ms comes once for each update, as the instruction, §3.4, expects.
- **Recommended for stage 2:** rows are copied as they are if the client's format is that of the server. TigerVNC and guacd use it. For ZRLE and Tight the conversion is another one, and is measured with them.

## The round trip

Raw, 1920×1080, content at 60 frames a second, on the loopback interface with about 4 Gbit/s. `--rtt-ms` delays the request. Updates a second, over 3 s:

| Round trip | Asks when the update is there | Asks when it begins to arrive |
|---|---|---|
| 0 ms | 60.4 | 60.3 |
| 10 ms | 50.9 | 57.5 |
| 20 ms | 28.9 | 32.6 |
| 40 ms | 18.5 | 18.9 |

- So 30 frames a second need a round trip well below 20 ms, or ContinuousUpdates, which guacd does not list. The targets of the instruction, §0, are for a local network, so nothing changes in P5.
- **Worth knowing for later:** a viewer over a VPN or the internet will not see 30 frames a second, however small the updates get.

## Changes in the product

Only log lines, so that C can be measured:

- The helper's line `capture summary` has the mean and the largest time, in microseconds, for reading a picture (`read_us`), drawing it into the frame (`draw_us`) and publishing it (`publish_us`).
- At the level `debug`, the lines of the service for each frame, each update and each reading of the section have `us`. That of a frame also says whether a connection held it (`held`).

## Open: platform C

Starting the stack on EC2 costs money, so the instruction asks the Owner first. To measure there, without and with a graphics card: capture, the copy into the section, the service's copy out of it, the hub and the conversion, at 1920×1080.
