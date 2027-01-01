# P5 stage 3 report: ZRLE

Date: 2027-01-01. Branch: `p5/stage-3-zrle`. Role: Implementer.

## Status

Exit criterion: `scripts/verify.sh` and the tests pass in the container and in CI, and both Windows jobs are green. All passes in the container ([below](#checks)); CI runs on the pull request.

**The target of the instruction, §0, is met for text that scrolls and for windows**, with ZRLE, on C with a graphics card: 28.7 and 30.6 updates a second over 10 s, where 25 count as met. A full screen with a wallpaper (`full`) reaches 15, and does not meet it. [Below](#measured-on-platform-c).

## Done

- **Clients that list ZRLE get it**, piece by piece, with one zlib stream for the whole life of the connection. It goes on over moves between sessions and changes of the pixel format.
- **E-1 proved** (`utsushi-fb/src/zrle.rs`): what is written, read as RFC 6143 says, gives exactly the pixels of the frame in the client's format. A tile is solid, has a packed palette if that is shorter, or is raw.
- **E-4 proved** (`utsushi-fb/src/pieces.rs`), and both modules are out of `proofs-pending-modules`.
- **E-3 and U-4**, proved in stage 1, are in use.

**No approved text changed.** `channel` in `pixel.rs`, a private function, now also says which value it gives.

## To know

- **A client that lists Tight and ZRLE gets ZRLE until stage 5.** TigerVNC and noVNC list Tight first. The server takes Tight out of the list before it chooses, since it cannot write it yet.
- **The rule for JPEG (`is_picture`) is written already**, which was planned for stage 5. `pieces` calls it, and Verus proves the module only as a whole. Nothing in the product uses it yet.
- As the specifications say (§3.2), the two run-length kinds are left out.

## Measured on platform C

`g4dn.xlarge`, console 1920×1080, every pixel changes 60 times a second, client on a second machine in the same network. All output: [results/C/zrle.md](results/C/zrle.md).

| | `text` | `desktop` | `full` | `video` | `text` with Raw |
|---|---|---|---|---|---|
| **Updates a second** | **28.7** | **30.6** | 15.3 | 9.7 | 45.0 |
| The same, client asks ahead | 29.6 | 32.4 | – | – | – |
| Client on the same machine | 20.6 and 22.6 | 25.8 | 13.0 | 9.0 | 51.8 |
| Mbit/s | 121 | 112 | 218 | 394 | 2,984 |
| Encoding one update, client on the same machine, median | 37 to 39 ms | 32 ms | 68 ms | 103 ms | 7 ms |
| Encoding alone, nothing else running | 25.6 ms | 21.6 ms | 48.2 ms | 74.6 ms | – |
| The trial of stage 1, alone | 21.8 ms | 17.0 ms | 48.5 ms | 77.2 ms | – |

`text` and `desktop` with ZRLE ran for 10 s, the others for 8 s on the second machine; all with the client on the same machine for 10 s.

- **The margin is small**, 3.7 updates a second for `text`. Encoding is the limit: the capture delivers more, and the network had room.
- **On the same machine the client takes processor time away from the encoder**: unpacking and drawing `text` takes it 18 ms for each update. That is why `text` stays below 25 there. The target speaks of the local network.
- **Under load encoding takes about half as long again** as alone. The four processors are probably two cores with two threads each, which capture, desktop and encoder share; that was not looked into.
- **The gain of stage 2, with Raw:** 45 updates a second instead of 18.2 on the second machine, 51.8 instead of 19.6 on the same one. The helper reads a picture in 4 to 5 ms instead of 17, so keeping the memory (specifications §7) does what it was meant to do.
- **Raw is faster than ZRLE where the network carries 3 Gbit/s.** On 1 Gbit/s it has no more than 15 updates a second.
- No picture differed from its reference. That was checked with the client on the same machine, in all six runs.

**`full` stops at 15**, where stage 1 expected about 20. Two things can change that, neither part of this stage: packing pieces apart on two threads (specifications §4.5, needs an approval), and JPEG for the wallpaper (stage 5), for clients that take it.

Costs: the stack ran for about 16 minutes, below 1 USD. Afterwards: back to `t3.medium`, configuration, display adapter and log level as before, both instances stopped.

## Measured in the devcontainer

arm64, 8 cores, release build. The processor of C takes about twice as long.

**Encoding alone**, 1920×1080, every pixel, level 1, one thread, median of 31 (`rfb-measure bench`). The trial is that of stage 1:

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| Time | 11.7 ms | 9.4 ms | 22.5 ms | 35.7 ms |
| The trial | 10.7 ms | 8.3 ms | 23.1 ms | 34.1 ms |
| Of it the tiles | 5.9 ms | 5.1 ms | 5.9 ms | 5.9 ms |
| Bytes | 549 KB | 402 KB | 1,726 KB | 5,058 KB |

So the proved encoder is as fast as the trial, within 13%, and writes as much.

**From the source to the client**, one client, every pixel changes 60 times a second, 5 s, one run each (`rfb-measure serve` and `client`):

| | `text` | `desktop` | `full` | `video` | `text`, 5760×2160 |
|---|---|---|---|---|---|
| Updates a second | 60.1 | 60.0 | 32.5 | 23.1 | 10.1 |
| Age of the picture when it is drawn, median | 16 ms | 14 ms | 39 ms | 51 ms | 106 ms |
| KB for each update | 528 | 457 | 1,777 | 5,078 | 3,208 |
| With Raw | 8,294 KB | 8,294 KB | 8,294 KB | 8,294 KB | 49,767 KB |

- No picture differed from its reference.
- The source gives no more than 60 pictures a second, so `text` and `desktop` have room left.
- **Here ZRLE is slower than Raw for very large frames**: 10 updates a second against 35 at 5760×2160 (stage 2), over the loopback, where bytes cost nothing. On a network of 1 Gbit/s, Raw has no more than 2.5.

```
rfb-measure serve --listen 127.0.0.1:5990 --password-file pw --content text --size 1920x1080
rfb-measure client --address 127.0.0.1:5990 --password-file pw --encoding zrle --content text --seconds 5
```

## Tests

| What | Where |
|---|---|
| E-1 through a decoder written for the test, for every format that `validate` takes, 1 to 20 colours, and rectangles of up to three tiles | `e1_zrle_reads_back` (`utsushi-fb`) |
| The pieces lie on the grid of the frame; too many become those of one rectangle; photo and text are told apart | `pieces.rs` |
| Over TCP: six pixel formats on one connection, with its one stream, more than 60 random changes, CopyRect, and Raw in between | `zrle_reconstructs_the_frame_in_every_pixel_format` (`net.rs`) |
| The client's list decides | `the_list_decides_on_the_encoding` (`net.rs`) |
| The encoder in any format, for any part of a frame, read back | Fuzz target `zrle`, in `scripts/fuzz.sh` |

- **The test client unpacks with another zlib than the product's**, as the instruction, §4.4, asks: `flate2` with `zlib-rs`. Both are dependencies of the tests only.
- The first run of the property test failed through a mistake in its decoder, not in the encoder: it took the lowest byte as unused if `max` has no bit there. With a `max` such as 2, smaller values do. The specification looks at the shift, which is right.
- To see that the proofs are not empty, `assert(false)` was put at the end of 11 functions of the two modules. Verus refused all of them.

## Checks

In the devcontainer, on the code of this pull request:

| What | Result |
|---|---|
| `scripts/verify.sh` | Passes: 596 items in `utsushi-os`, 359 in `utsushi-rfb`, 256 in `utsushi-ipc`, 328 in `utsushi-fb` (without `pointer`, `scale` and `tight`), 0 errors. `utsushi-session` has not changed since stage 2 (115). Kani: 5 harnesses, 0 failures |
| `scripts/check-proof-escapes.sh`, `scripts/check-verus-coverage.sh` | Pass |
| `cargo test --workspace` | 364 passed, 0 failed |
| The property test of E-1 with 3,000 cases; the fuzz target `zrle` for 60 s | No failure |
| `cargo fmt`, `clippy` for Linux and for Windows, `cargo deny check`, also for `fuzz/` | Pass |

## Next

1. **Recommended: go on without packing pieces apart.** The target is met, and it would take one more of the four processors of C for each client that gets a picture. Stage 5 measures again with Tight and JPEG.
2. Stage 4, Views.
