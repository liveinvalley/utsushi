# P5 stage 1 report: measurements and specifications

Date: 2027-01-01. Stage 1 has two pull requests; each adds its part here.

| Part | Status |
|---|---|
| 1. What the clients do, and where the time goes | **Done** |
| 2. Specifications | **Done**, approved by the Owner on 2027-01-01 |

# Part 1: measurements

## Result

1. **Guacamole still lists ZRLE and no Tight, with its default settings** (design §17 item 22). So the order of stages 3 and 5 stays. **But a connection can change it:** with the parameter `encodings` set to `tight zrle copyrect raw`, guacd lists Tight first and gives a JPEG quality. So JPEG through Guacamole needs one setting of the connection. ADR-024 does not know this yet.
2. **Only TigerVNC asks for the next update while the last one arrives.** noVNC and guacd ask when it is there.
3. **With Raw, 1920×1080 on C reaches 20 updates a second with a graphics card and 17 without one.** Two steps take most of the time, and neither is the capture itself:
   - **The conversion of the pixels: 30 ms** for each frame and client, although the format does not change.
   - **New memory for each picture in the helper: about 11 of the 17 ms** that reading it takes. The graphics card is done after 2 ms. Copying into memory that is there already takes 0.7 ms.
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

- **guacd's parameters `compress-level` and `quality-level` do nothing.** With 1 and 8 it still sent level 3 and no quality. Its source (Apache-2.0) says why: `src/protocols/vnc/vnc.c` sets them after `rfbInitClient`, which has sent the list already. With `encodings=tight …` and `quality-level` 8 it sent quality 5.
- TigerVNC with `-LowColorLevel=2` asks for 8 bits, and lists the quality all the same. So the rule of the instruction, §3.1, is needed: JPEG only with 16 or 32 bits.
- noVNC lists H.264 before Tight. Nothing follows from it, since utsushi does not offer it.
- TigerVNC ran from the Debian package on Linux, noVNC in Chromium 156, and guacd without the web application. That one does not speak VNC.

**For the specifications:** all three hint at a level of 2 or 3. And as TigerVNC asks early, a request that comes while an update is being sent has to be kept, as the instruction, §3.4, says.

## The measuring client

[tools/rfb-measure](../../tools/rfb-measure/README.md). It decodes Raw, CopyRect, ZRLE and Tight with JPEG.

Checked against a server that is not ours, TigerVNC's Xvnc 1.15, with one still picture of 73,716 colours: ZRLE and Tight without JPEG gave the same pixels as Raw, all of them. With JPEG at quality 8 the mean difference was 0.2 to 0.3 of 255.

Against utsushi with Raw, no picture differed from its reference.

## Where the time goes, without Windows

The devcontainer shows the steps of the service; platform C, [below](#platform-c), shows them all.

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

## Platform C

Raw, 1920×1080, every pixel changes. All output: [results/C/baseline.md](results/C/baseline.md). Milliseconds; the helper's are means, the service's are medians.

| Step | Thread | Graphics card (`g4dn.xlarge`) | None (`t3.medium`, RDP session) |
|---|---|---|---|
| Until the pixels are in memory | Helper, capture | 2.3 | Not measured apart |
| Reading them out, with the step above | The same | 16.9 | 28 |
| Into the frame of all outputs | The same | 1.7 | 1.9 |
| Into the section | The same | 1.6 | 2.1 |
| Out of the section | Hub | 1.4 | 1.8 |
| Into the hub's frame, nobody holds it | Hub | 1.8 | 1.7 |
| The same, a connection holds it | Hub, under its lock | 8.3, in half of the frames | 7.7, in 3 of 10 |
| **Conversion, the whole update in memory** | Connection | **30** | **42** |
| Until it has arrived, same machine | | 11 | 11 |
| Until it has arrived, second machine | | 17 | 16 |
| **Updates a second at the client** | | **19.6** (18.2 from the second machine) | **16.6** (17.5) |
| Pictures a second that the content drew | | 59 | 16 |
| Age of a picture when it is there | | 124 | 152 |

On the console of `t3.medium`, which has 800×600 only, the client got 25.6 updates a second of the 29.5 that were drawn.

What follows from it:

- **The helper can deliver about 45 pictures a second now** (20 ms for each), the connection about 24 before the network. So the connection is what has to get faster first, and the targets of the instruction, §0, leave it 33 ms for everything, the encoding included.
- **Recommended for stage 2: the helper keeps its memory for the pictures.** By the bench, 11.5 ms of a frame become 0.7 ms. It is not in the instruction. It changes `read_rect` in the verified `utsushi-os/src/helper/capture.rs`, so the formal text of that function has to be looked at, and it belongs into the specifications of part 2.
- **Also new memory:** the update of 8.3 MB that is built for each client. Sending piece by piece (§3.4) ends that.
- **A copy of the hub's frame for a connection that holds it** costs 4 ms at 1920×1080 and 26 ms at 5760×2160 by the bench; the whole step took 8 ms. It is bearable, as §3.4 assumes.
- **On `t3.medium` the target of 30 is not in reach for reasons outside utsushi too**: the session drew only 16 pictures a second.
- **Not known: why a picture is 124 ms old.** The steps add up to about 70 ms. A part is waiting: the age counts from the moment at which the content began to draw, and its four buffers hold up to three frames. Stage 3 measures again, and only differences between two runs of the same content should be compared.

The processor is the same in both machines, and slow: the same bench took a quarter of the time in the devcontainer.

**No fault of utsushi was seen in the pictures.** At first some were put together from two frames; that came from the measuring content ([how it was found](results/C/baseline.md#pictures-put-together-from-two-frames)).

## Not measured

- Several clients at once, and the three other kinds of content: with Raw, neither the size nor the work depends on the content.
- 5760×2160 on Windows, but for the bench.
- utsushi with `UTSUSHI_LOG=debug` against the normal level. The runs had `debug`, which adds a few lines for each frame.

## Costs

The stack ran for less than an hour, of that about half an hour as `g4dn.xlarge`: below 1 USD by the price in the [README](../../tools/p4-ec2/README.md). Afterwards: back to `t3.medium`, the configuration and the log level as before, both instances stopped.

# Part 2: specifications

[specifications.md](specifications.md), version 1.1. Its §1.1 lists the points beyond the instruction that are approved with it.

## Result

1. **The formal text of all properties of §4 is written.** U-1 to U-4, E-3, W-3 and W-4 and the helper's memory already have bodies, and Verus proves them. E-1, E-2, E-4, W-1, W-2 and W-5 have specifications only.
2. **The open rules are settled by measurement** ([results/encodings.md](results/encodings.md)): the levels of zlib, the kinds of tiles, the rule for JPEG, the pieces.
3. **The number of colours does not tell text from pictures**, as had been assumed: half of the cells of a page of text with ClearType have more than 256. The rule also looks at neighbours.
4. **A trap in `miniz_oxide`** was found by the trial of U-4 ([§4.3](specifications.md#43-u-3-and-u-4)). It would have shown as rectangles whose end comes late.
5. **On C, 30 frames a second are in reach for scrolling text, and not certain.** Encoding and sending a frame takes 22 ms on one thread, of 33 ([results/C/encodings.md](results/C/encodings.md)). A full desktop with a wallpaper takes 49 ms, so about 20 a second. Stage 3 measures the whole way.
6. **Encoding while sending** ([§4.5](specifications.md#45-sending-while-encoding-and-more-threads)): sending has to begin before all is encoded, and the specifications have that. A thread of its own for it gains less than 1 ms more. What does help is packing pieces on several threads: 40% less time with two. It stays in reserve, since it changes approved text.

## Changes

- New modules, none in use by the product yet: the table in [specifications §1](specifications.md#1-what-is-fixed-by-approval). `utsushi-rfb` now depends on `utsushi-fb`.
- `proofs-pending-modules` of `utsushi-fb`: `pieces`, `pointer`, `scale`, `tight`, `zrle`. All other modules are still proved.
- `rfb-measure trial` and `overlap`, and `content/dense.html`, the hard case for the JPEG rule.
- ADR-024 has the addition on Guacamole.

## Checks

- `scripts/verify.sh`: no errors. `check-verus-coverage.sh`, `check-proof-escapes.sh`, `cargo deny check`, clippy and `cargo fmt`: clean.
- Tests of the workspace on Linux: 355 passed, 0 failed.
- The trial proofs are not empty: `assert(false)` was refused in all five places ([§10](specifications.md#10-the-trial-bodies)).

## Not done

- The figures for C are from a trial encoder on an idle machine, without capture and without a client that unpacks.
- The JPEG figures come from a throw-away program, since the crate enters the repository only in stage 5.
- "Like a video" is made up. No real video was tried; stage 7 does it with check 2.
