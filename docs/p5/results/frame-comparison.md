# P5: moves found by comparing frames

Date: 2027-01-02. Desktop Duplication reports no move rectangles (design §7.1), so a scrolled page or a dragged window goes to the client as pixels although CopyRect is in the product. This page records the trials of finding the move by comparing the new frame with the one before, and what [ADR-030](../../decisions.md#adr-030-moves-found-by-comparing-frames) rests on. Nothing of the trials is in the repository: they were throw-away programs and a throw-away copy of the product.

## What was tried

1. **The move.** Every place of a frame whose four pixels in a row mix to a value below a limit, and that are not one colour, is a mark: about one place in 64, and the same content has the same marks wherever it lies. The marks of the changed rows of the new frame are looked up among the marks of the frame before; each pair that is found votes for the distance between them, in both directions. The distance with the most votes is the candidate.
2. **One copy.** The frame is cut into cells of 64×16. A changed cell that is, pixel for pixel, the frame before at that distance has moved. One rectangle around the moved cells is the copy; a cell in it that is not the moved frame before is sent as pixels after the copy, changed or not. The copy is used when it saves at least four cells and more than twice as many as it adds.
3. **A connection that is behind.** Today a move whose source touches pending damage is not queued, and its destination becomes damage (F-3). The other rule, "split" below: the move is queued all the same, and the damage inside its source is added again where the move takes it.

A first trial looked only for vertical moves, by rows of 64 pixels: it found as many pixels moved, but as 50 to 70 copies an update, where a connection queues 16.

## What a real screen does

Platform C (`g4dn.xlarge`, screen 1280×800), Tight, the client of `rfb-measure` with the finder built in, on the Linux machine of the same network. Each operation for about ten seconds; the updates that changed more than 2% of the screen are counted. Pixels sent are in percent of the screen for each update. "Every second" is a connection that takes an update for every second such change, followed by simulation on the same updates.

| Operation | Every update: no copy → one copy | Every second: rule of today / split | Every third: rule of today / split |
|---|---|---|---|
| Web page, arrow key down | 11.8 → 2.9 | 13.3 / 4.8 | 18.9 / 6.7 |
| Web page, wheel | 22.1 → 5.8 | 23.9 / 10.8 | 33.1 / 16.5 |
| Notepad, wheel | 11.2 → 4.0 | 12.2 / 6.9 | 13.4 / 9.7 |
| Folder, wheel | 6.1 → 4.1 | 7.8 / 7.3 | 10.6 / 10.5 |
| Web page partly under another window, wheel | 18.0 → 11.2 | 22.6 / 18.1 | 27.3 / 24.0 |
| Web page, scrollbar dragged | 34.7 → 17.3 | 41.6 / 33.3 | 43.6 / 44.3 |
| Folder window dragged | 15.4 → 8.6 | 21.8 / 14.7 | 29.0 / 21.8 |
| Notepad window dragged | 9.1 → 6.5 | 13.9 / 12.1 | 20.1 / 16.7 |
| Web page, Page Down | 22.2 → 21.0 | 36.6 / 36.7 | 34.7 / 34.7 |
| Typing (as a control) | 1.9 → 1.8 | 2.8 / 2.8 | 3.7 / 3.7 |

An update had one copy and 7 to 14 rectangles of pixels after it. Dragged windows gave moves in both directions, such as (100, −58). A jump of a whole page gains nothing, and neither does a scrollbar dragged by another distance each time once the connection is behind.

## In the product's path

A copy of the product at c89f205 with the finder in the hub, where a frame arrives: the move goes to `FrameCopy::apply` and to each connection's damage as a move of the source would. A file chose between no finder, the rule of today and the split rule, so one build gave all columns. The split rule was written without its proof. A connection that shows one output of a frame with two kept a move that lies inside its output; the product of today turns every move into damage there, and the machine had such a frame (2720×1080, the connection showing 1920×1080 of it).

Platform C, `rfb-measure client --no-draw`, 4 seconds, two runs; the contents of `rfb-measure show` at 1920×1080, which scroll by the same distance with every frame, the best case for the finder. "End" is the time from the request to the end of the update.

| Content | Encoding | Updates a second | KB an update | End, ms |
|---|---|---|---|---|
| `text` | Tight and JPEG | 38 to 45 → 57 | 505 → 14 | 21 to 25 → 16.6 |
| `desktop` | Tight and JPEG | 57 → 57 | 336 → 9 | 16.6 → 16.6 |
| `full` | Tight and JPEG | 33 to 35 → 57 | 1,490 → 40 | 28.5 → 16.6 |
| `full` | Tight | 43 to 44 → 57 | 1,771 → 48 | 22.3 → 16.6 |
| `video` | Tight | 37 → 57 | 6,207 → 397 | 27 → 16.6 |
| `video` | Tight and JPEG | 60 → 57 to 60 | 270 → 30 | 16.6 → 16.6 |

The first rectangle with pixels arrived later (for `text` about 15.7 ms after the request instead of about 8): the server now waits for the next frame, and the copy comes first. Whether that is all of it was not measured on its own. The client that draws found no pixel that differs, in every setting.

### A connection that is behind

The same, with the client's request held back by 30 or 50 ms (`--rtt-ms`). KB an update and the time to the end.

Platform C:

| Content | Encoding | Held back | No finder | Rule of today | Split |
|---|---|---|---|---|---|
| `text` | Tight | 30 ms | 504 KB, 41 ms | 508 KB, 42 ms | 23 KB, 33 ms |
| `text` | Tight | 50 ms | 500 KB, 61 ms | 513 KB, 67 ms | 34 KB, 53 ms |
| `full` | Tight and JPEG | 30 ms | 1,489 KB, 58 ms | 1,626 KB, 61 ms | 72 KB, 34 ms |
| `full` | Tight and JPEG | 50 ms | 1,489 KB, 79 ms | 1,476 KB, 82 ms | 107 KB, 57 ms |
| `full` | Tight | 30 ms | 1,772 KB, 51 ms | 1,779 KB, 51 ms | 79 KB, 33 ms |
| `video` | Tight | 30 ms | 6,207 KB, 57 ms | 6,851 KB, 63 ms | 817 KB, 45 ms |
| `video` | Tight | 50 ms | 6,207 KB, 76 ms | 6,939 KB, 84 ms | 1,193 KB, 66 ms |

The devcontainer (arm64), `rfb-measure serve` and `client` on one machine, Tight:

| Content | Held back | No finder | Rule of today | Split |
|---|---|---|---|---|
| `text` | 30 ms | 497 KB, 48 ms | 502 KB, 45 ms | 25 KB, 34 ms |
| `full` | 30 ms | 1,771 KB, 48 ms | 1,778 KB, 46 ms | 86 KB, 35 ms |
| `full` | 50 ms | 1,769 KB, 75 ms | 1,777 KB, 67 ms | 125 KB, 57 ms |
| `video` | 30 ms | 6,207 KB, 49 ms | 6,549 KB, 40 ms | 742 KB, 37 ms |

With the rule of today a connection that is behind gains nothing. Without a delay the two rules gave the same numbers. The client that draws found no pixel that differs under either rule.

## The time of finding

One frame of 1920×1080, one thread, the marks and the votes; generated contents, each frame against the one before.

| | Devcontainer (arm64) | Platform C (x64) |
|---|---|---|
| First trial: marks of both frames made anew, a key of two 64-bit products, a hash table | 5.7 to 9.2 ms | 15 to 23 ms |
| Marks kept row by row and read again only for changed rows; a key of one 32-bit product and sums, in loops that take many pixels at once; a table of fixed size | 1.1 to 1.8 | 3.4 to 4.8 |
| 1. And resting after three frames without a copy, trying every eighth frame; on a content without a move, with the check | 2.2 → 0.5 | 4.6 → 1.35 |
| 2. And fewer rows: the table of every fourth row, votes from 4 rows of 16 | 0.56 to 0.87 | 1.6 to 2.1 |
| 3. And only the changed columns of a row; a window of 22% of the screen | 0.94 → 0.52 | 2.5 → 1.3 |
| 4. And AVX2, chosen when running | — | 3.6 → 3.05, 4.8 → 4.6 |
| Two threads instead of one | 0.9 to 1.4 | 2.0 to 2.9 |

The check of the cells takes 0.4 to 0.6 ms more in the devcontainer and 1.4 to 2.2 on C. (5.) On two threads it was not faster in the devcontainer and little on C (1.7 → 1.6, 2.1 → 1.5). (6.) In the product's path the finder runs on the thread that takes the frame, beside the threads that encode; there it took 9.7 to 11.5 ms a frame on C for the frame of 2720×1080 with everything changing in 1920×1080 of it, 6.7 to 7.5 with only the changed columns, 3.8 to 5 with fewer rows too, and 3.7 to 4.4 on two threads.

On the real operations above (1280×800, on the Linux machine) the marks and votes of an update took 0.3 to 1.7 ms with all rows, and 0.2 to 1.1 with only the changed columns.

### 7. On the GPU

A compute shader of Direct3D 11 on platform C (Tesla T4), 1920×1080, with both frames already on the GPU; sending a frame there takes 1.8 ms.

| | GPU | Software (WARP) | CPU |
|---|---|---|---|
| Which cells are not the frame before, moved | 0.8 ms | 9.4 ms | 1.2 to 2.2 ms |
| The keys of every place, brought back | 2.4 to 2.6 | 25 | 1.1 to 1.9 (with the marks and votes) |

GPU and CPU gave the same cells and the same keys.

### Fewer rows on a real screen

The same real updates given to the finder with all rows and to the others at once (platform C, second run; the first run lost more: 11 of 20 for the folder and 9 of 24 for Notepad with 4 rows of 16). "Lost" are updates where all rows found a copy and the other did not.

| Operation | Copies with all rows | Only the changed columns | And 4 rows of 16 | The same, but all rows when under a quarter of the screen changed |
|---|---|---|---|---|
| Web page, arrow key down | 12 | 0 lost | 0 | 0 |
| Web page, wheel | 24 | 0 | 0 | 0 |
| Web page, Page Down | 3 | 0, 1 more | 1 | 1 |
| Web page, scrollbar dragged | 15 | 0 | 2; pixels left 21.8% → 28.8% | 2; 21.8% → 28.8% |
| Folder, wheel | 24 | 3, 1 more | 8; 5.0% → 6.7% | 1; 5.0% → 5.1% |
| Folder window dragged | 4 | 0 | 0 | 0 |
| Notepad, wheel | 20 | 0, 4 more | 2; 5.9% → 7.8% | 0, 4 more |
| Notepad window dragged | 6 | 1 | 1 | 1 |
| Notepad, typing | 0 | 0, 1 more | 0 | 0, 2 more |
| Console, output running | 3 | 0 | 1 | 1 |

With fewer rows, scrolled text in a small window is missed; taking all rows for small changes mends that, and a dragged scrollbar stays worse.

## The implementation

The pull request that follows ADR-030: the check of the distance proved (`utsushi-fb/src/found.rs`, F-10), the marks and votes in `marks.rs`, the finder in the hub of a session, the rule of the queue changed (F-3), and the moves kept for a connection that shows one output. Only the changed columns are read, and the finder rests (ideas 1 and 3); one thread.

The devcontainer (arm64), `rfb-measure serve` and `client` on one machine at 1920×1080, 4 seconds each, main (99ef5a6) → the pull request. The client draws. KB an update, and the time from the request to the end of the update (median):

| Content | Encoding | In step | Request held back 30 ms |
|---|---|---|---|
| `text` | Tight | 500 KB, 16.7 ms → 13 KB, 16.6 ms | 498 KB, 45 ms → 23 KB, 34 ms |
| `text` | Tight and JPEG | 500 KB → 13 KB | 502 KB, 47 ms → 23 KB, 35 ms |
| `desktop` | Tight | 494 KB → 13 KB | 497 KB, 47 ms → 19 KB, 33 ms |
| `desktop` | Tight and JPEG | 339 KB → 9 KB | 337 KB, 47 ms → 15 KB, 34 ms |
| `full` | Tight | 1,772 KB → 48 KB | 1,773 KB, 50 ms → 86 KB, 35 ms |
| `full` | Tight and JPEG | 1,490 KB → 38 KB | 1,489 KB, 49 ms → 77 KB, 38 ms |
| `video` | Tight | 6,207 KB → 387 KB | 6,207 KB, 48 ms → 749 KB, 38 ms |
| `video` | Tight and JPEG | 270 KB → 29 KB | 270 KB, 48 ms → 59 KB, 36 ms |

In step, both gave 60 updates a second and ended 16.6 ms after the request: this machine keeps the pace of the source without the finder too. Held back, the updates a second rose from 19 to 22 to 25 to 30. The first rectangle with pixels of `text`, `desktop` and `full` came 14 to 15 ms after the request instead of 4 to 11, as in the trial. A client that draws and compares (`--content`, Tight, 3 seconds) found no picture that differs, for the four contents, before and after.

The time that the hub takes for one frame (`frame` in the log with `--debug`: finding and copying; before, copying alone), Tight, one client:

| Content | main, median / 95% | The pull request, median / 95% |
|---|---|---|
| `text` | 0.37 / 0.84 ms | 3.55 / 5.66 ms |
| `full` | 0.30 / 0.89 | 4.31 / 6.24 |
| `video` | 0.31 / 1.04 | 2.93 / 4.35 |

These frames change everywhere and move with every frame, so this is the most that finding costs here. The longest single frame took 16 to 36 ms: the first after a client came or after a rest, when the marks of the whole frame before are made and their room is taken. While nobody is registered the hub does not look.

Platform C (x64, 2 cores), the server of main (99ef5a6) → of the pull request, `rfb-measure show` at 1920×1080 in a frame of 2720×1080 with two outputs, the connection showing one; `rfb-measure client --no-draw` on the Linux machine, 4 seconds each. Updates a second, KB an update, and the time from the request to the end of the update (median):

| Content | Encoding | In step | Request held back 30 ms |
|---|---|---|---|
| `text` | Tight | 56.4, 503 KB, 16.7 ms → 56.6, 14 KB, 16.7 ms | 24.1, 497 KB, 41 ms → 28.6, 23 KB, 33 ms |
| `text` | Tight and JPEG | 59.0, 504 KB, 16.8 → 56.8, 14 KB, 16.7 | 23.3, 499 KB, 43 → 28.5, 24 KB, 33 |
| `text` | ZRLE | 58.4, 524 KB, 16.7 → 56.4, 14 KB, 16.5 | – |
| `desktop` | Tight | 56.8, 494 KB, 16.6 → 56.8, 12 KB, 16.6 | 24.2, 496 KB, 41 → 28.7, 21 KB, 33 |
| `desktop` | Tight and JPEG | 56.1, 336 KB, 16.6 → 57.1, 9 KB, 16.6 | 23.9, 334 KB, 42 → 28.6, 14 KB, 33 |
| `full` | Tight | 42.8, 1,773 KB, 22.2 → 60.2, 47 KB, 16.6 | 19.3, 1,771 KB, 52 → 29.5, 79 KB, 34 |
| `full` | Tight and JPEG | 35.6, 1,488 KB, 27.9 → 56.9, 40 KB, 16.5 | 17.3, 1,493 KB, 58 → 26.6, 74 KB, 35 |
| `full` | ZRLE | 41.6, 1,928 KB, 23.4 → 60.4, 44 KB, 16.6 | – |
| `video` | Tight | 36.0, 6,207 KB, 27.6 → 56.5, 398 KB, 16.6 | 16.5, 6,208 KB, 58 → 22.7, 791 KB, 46 |
| `video` | Tight and JPEG | 56.5, 270 KB, 16.6 → 60.1, 30 KB, 16.7 | 22.5, 270 KB, 43 → 28.2, 57 KB, 34 |
| `video` | ZRLE | 40.0, 6,210 KB, 24.4 → 56.9, 395 KB, 16.6 | – |

This is what the trial gave. `text` with Tight and JPEG had 59 updates a second before, where the trial's run had 38 to 45; the other numbers before are those of the trial's runs. The first rectangle with pixels came 15 to 16 ms after the request instead of 5 to 9 for `text`, `desktop` and `full`. A client that draws and compares (Tight, 3 seconds) found no picture that differs, for the four contents, before and after. The summary line of the server counted a found move for every frame (576 of 576 in 10 s). The log of the new server had no line with `closing` or `ERROR`.

### Real operations with the implementation

Platform C, the real screen of 1280×800 (a second output exists; the connection shows the first), the operations of "What a real screen does" driven by the same script, each for about ten seconds, Tight, the client in step. Counted on the client, which only receives: the KB of all updates of the operation, and for the updates that sent or copied more than 2% of the screen, how many had a copy and the pixels sent as pixels in percent of the screen.

| Operation | main (99ef5a6) | The implementation (1d9242f) | Without the rest | With the three changes below |
|---|---|---|---|---|
| Web page, arrow key down | 1,859 KB; 0 of 20; 64% | 1,428 KB; 8 of 21; 45% | 541 KB; 15 of 17; 21% | 177 KB; 12 of 14; 5% |
| Web page, wheel | 3,104 KB; 0 of 31; 82% | 2,373 KB; 20 of 33; 54% | 1,742 KB; 32 of 33; 40% | 598 KB; 24 of 25; 15% |
| Web page, Page Down | 1,108 KB; 0 of 8; 66% | 1,097 KB; 7 of 9; 56% | 800 KB; 9 of 10; 50% | 353 KB; 5 of 7; 27% |
| Web page, scrollbar dragged | 3,441 KB; 0 of 25; 76% | 2,224 KB; 22 of 25; 47% | 1,359 KB; 19 of 22; 48% | 589 KB; 9 of 14; 27% |
| Web page partly under another window, wheel | 3,043 KB; 0 of 35; 64% | 1,895 KB; 23 of 30; 48% | 1,554 KB; 29 of 31; 43% | 777 KB; 23 of 24; 23% |
| Folder, wheel | 1,067 KB; 0 of 29; 27% | 713 KB; 27 of 28; 16% | 723 KB; 27 of 28; 17% | 165 KB; 11 of 26; 3% |
| Folder window dragged | 387 KB; 0 of 14; 21% | 767 KB; 0 of 14; 38% | 625 KB; 14 of 15; 26% | 194 KB; 2 of 18; 6% |
| Notepad, wheel | 431 KB; 0 of 28; 18% | 499 KB; 26 of 30; 13% | 503 KB; 27 of 28; 14% | 264 KB; 17 of 24; 8% |
| Notepad window dragged | 1,161 KB; 0 of 21; 45% | 939 KB; 17 of 21; 31% | 990 KB; 19 of 21; 34% | 213 KB; 4 of 12; 12% |
| Typing (as a control) | 296 KB; 0 of 46; 6% | 310 KB; 0 of 47; 6% | 487 KB; 44 of 45; 7% | 90 KB; 0 of 3; 5% |

The runs are not the same updates: the script is the same, the screen is not to the pixel. The two runs of main, in step and held back, gave 387 and 681 KB for the dragged folder and 296 and 443 KB for typing, so a difference of that size says little. The last column was measured on another article of the same site than the first three (a click of the script had followed a link); "without the rest" measured again on that article gave 539, 1,811, 1,039, 1,302 and 1,617 KB for the five operations on the web page.

With the request held back by 30 ms, main → the implementation, KB of the operation: 1,781 → 1,161; 3,117 → 2,042; 968 → 1,115; 2,526 → 2,383; 2,784 → 1,650; 922 → 729; 681 → 536; 525 → 479; 1,027 → 955; 443 → 461.

**The implementation gains much less on a real screen than the trial said**, for three reasons that the server's log showed (a copy of the product that logs, for each frame it looks at, the pixels under the dirty rectangles, the pixels of the cells that differ from the frame before, and the pixels left after the move):

1. **The dirty rectangles say more than has changed.** Over all operations they held 136 million pixels, and the cells that differ from the frame before 51 million; 332 of 924 frames had no cell that differs. A scrolled page is reported as one rectangle, and the columns at its sides that stay are in it. The trial counted as changed what differed in the client's own picture; the implementation takes the dirty rectangles. So under the move every cell of those columns is damage, and outside it every cell under a dirty rectangle.
2. **The rest comes too early.** A frame with a small change (the clock, the pointer over the taskbar) counts as a frame without a move, so the finder rests before the scrolling begins and then looks at one frame in eight: 8 of 21 updates with a copy for the arrow key.
3. **A move of a few blank cells is taken.** Four cells of one colour equal the frame before at any distance. While typing, 44 of 45 updates had such a copy, with more damage than without it (10 KB an update instead of 6).

The last column is a trial of three changes in a copy of the product, without proofs: (a) a cell under a dirty rectangle that equals the frame before where it is counts as not changed: it is no damage outside the move and does not count as moved, also when no move is found; (b) a move is taken if the damage after it has fewer pixels than the changed cells; (c) no rest. Its server logged for the frames with more than 2% of the screen under dirty rectangles:

| Operation | Frames, with a move | Under dirty rectangles | Cells that differ | Sent as pixels |
|---|---|---|---|---|
| Web page, arrow key down | 36, 12 | 36.7% of the screen | 18.0% | 2.9% |
| Web page, wheel | 53, 24 | 53.4% | 22.1% | 7.6% |
| Web page, Page Down | 29, 10 | 25.3% | 7.9% | 7.4% |
| Web page, scrollbar dragged | 40, 15 | 43.6% | 15.2% | 11.0% |
| Web page partly under another window, wheel | 56, 23 | 44.0% | 17.1% | 11.4% |
| Folder, wheel | 49, 11 | 17.9% | 2.6% | 2.4% |
| Folder window dragged | 43, 3 | 19.4% | 2.9% | 2.8% |
| Notepad, wheel | 48, 17 | 13.5% | 8.2% | 4.6% |
| Notepad window dragged | 41, 4 | 25.5% | 4.9% | 3.6% |
| Typing | 68, 0 | 7.0% | 1.4% | 1.4% |

These are near the numbers of the trial (2.9% and 5.8% for the first two). The dragged windows have few moves here: the frames in which the window moved were few among those that the pointer's path over the taskbar made.

The time of the hub for a frame during these operations (`frame` and the trial's line in the log):

| | Median | 95% | Most |
|---|---|---|---|
| main | 0.02 ms | 0.70 | 4.2 |
| The implementation, frames without a move | 0.03 | 4.15 | 6.7 |
| The implementation, frames with a move | 2.95 | 7.18 | 9.7 |
| Without the rest, frames without a move | 0.27 | 0.85 | 3.6 |
| Without the rest, frames with a move | 1.01 | 5.91 | 10.2 |
| With the three changes, all frames | 0.28 to 0.39 | 0.5 to 3.1 | – |

For the generated contents in the frame of 2720×1080, where everything changes in 1920×1080 of it, the hub of the implementation took 9.5 ms a frame (median; 95%: 11.5).

The generated contents gave the same with the three changes in the devcontainer (`text` 11 KB, `full` 47 KB, `video` 394 KB an update at 60 updates a second, no picture that differs); they were not measured on C.

Not measured then: the three changes one by one; a rest that counts only frames large enough for a move; the three changes with a request held back. The next section has the rest.

### The rest

Changes (a) and (b) were then written with their proofs (F-10 as of version 1.9 of the specifications), and the rule for the rest was chosen by measurement on C on 2027-01-02. One build, made outside the repository from the branch, read the rule from a file:

- **as first accepted:** a frame without a move counts, whatever its size; after three the finder rests, gives the dirty rectangles as they are, and looks at every eighth frame;
- **counted:** the same, but a frame counts only if at least 4 cells have changed;
- **cells:** as counted, and a resting finder gives the changed cells;
- **no rest;**
- **large:** a frame counts only if at least half of the cells have changed; a resting finder gives the changed cells. This is the rule of the revision, but for one point: in the trial a resting finder counted only frames with at least half of the cells under dirty rectangles towards the eighth; the product counts frames with at least 4.

The same ten operations on the screen of 1280×800, Tight, the client in step (`SIZES=1 rfb-measure client --encoding tight --seconds 18 --no-draw`, the scratch client). KB of all updates of the operation; in brackets the updates with a copy and the updates over 2% of the screen:

| Operation | As first accepted | Counted | Cells | No rest | Large |
|---|---|---|---|---|---|
| Web page, ↓ key 12 times | 475 (11/14) | 642 (6/14) | 146 (12/14) | 668 (9/16); 146 (12/14); 145 (12/14) | 639 (8/15); 144 (12/14) |
| Web page, wheel | 1,462 (14/26) | 1,968 (13/29) | 1,324 (10/25) | 502 (24/26); 513 (24/26); 507 (24/25) | 507 (24/25); 493 (23/24) |
| Web page, Page Down | 943 (2/8) | 1,081 (2/9) | 697 (2/7) | 668 (5/7); 683 (5/7); 658 (5/5) | 683 (5/7); 672 (5/7) |
| Web page, scrollbar dragged | 1,524 (16/21) | 961 (17/20) | 1,017 (17/20) | 825 (14/16); 1,033 (18/21); 969 (16/19) | 958 (14/17); 973 (17/20) |
| Web page behind two windows, wheel | 1,562 (13/27) | 1,578 (19/29) | 871 (23/25) | 674 (24/25); 771 (25/25); 714 (25/25) | 715 (25/25); 667 (24/24) |
| Folder, wheel | 604 (17/27) | 477 (24/28) | 409 (17/26) | 313 (22/26); 353 (25/26); 326 (20/26) | 363 (25/26); 171 (8/26) |
| Folder window dragged | 563 (0/15) | 110 (1/10) | 139 (0/10) | 134 (2/11); 202 (5/11); 191 (4/13) | 212 (5/11); 178 (4/10) |
| Notepad, wheel | 448 (21/26) | 503 (8/26) | 302 (12/27) | 180 (23/24); 141 (22/25); 154 (24/25) | 142 (24/24); 147 (24/24) |
| Notepad window dragged | 980 (1/17) | 901 (1/15) | 199 (1/10) | 152 (4/8); 169 (5/10); 185 (5/11) | 172 (5/10); 168 (5/12) |
| Typing | 287 (0/39) | 286 (0/41) | 82 (0/3) | 84 (0/3); 67 (0/3); 71 (1/3) | 56 (1/3); 74 (2/3) |
| **All ten** | **8,848** | **8,507** | **5,186** | **4,200; 4,078; 3,920** | **4,447; 3,687** |

main before the finder sent 15,897 KB for the ten (above). The ↓ key gives about 145 KB or about 640, with every rule: the page was in one of two states. Without it the three runs without a rest give 3,532, 3,932 and 3,775 KB and the two of the large rule 3,808 and 3,543.

A content without a move: `film`, added to the scratch `rfb-measure show`, is another cut of the photo of `video` in other colours in every frame, 1920×1080 in the frame of 2720×1080. Tight, in step; the finder's time is from a line that the trial build logged for each frame:

| Rule | Finder, mean a frame | Of a frame that looks | Updates a second | Request to end |
|---|---|---|---|---|
| Counted | 2.5; 2.6; 2.6 ms | 20; 19; 16 ms (after a rest the marks of both frames are made anew) | 28.5; 30.6; 31.5 | 32.6; 30.2; 29.3 ms |
| As first accepted | 2.4 | 19 | 33.3 | 28.7 |
| No rest | 9.1; 11.0; 11.5 | 8.7; 10.6; 10.4 | 35.5; 35.2; 31.8 | 26.9; 27.8; 30.2 |
| Cells | 2.7 | 0.24 while resting | 36.9 | 24.3 |
| Large | 3.6; 2.8 | 0.24 while resting | 38.0; 38.2 | 24.3; 24.1 |

`text`, `full` and `video`, which scroll, gave the same with every rule: 57 to 64 updates a second, 11 to 12, 46 to 48 and 362 to 389 KB an update, the update at its end after 16.3 to 16.7 ms.

So the rest is worth its cost only for a content that changes nearly everywhere and does not move, and a frame that is not such a content must not count towards it. On a real screen the finder's time was small with every rule (median 0.04 to 0.43 ms a frame, 95% 0.6 to 4.5 ms); without a rest the 95% were lower, because no marks are made anew.

Not found out: why the updates of `film` come faster when the resting finder gives the changed cells than when it gives the dirty rectangle, which holds the same pixels.

### The revision as implemented

The branch with the revision of ADR-030 (items 1 and 2) against main (39be793: the implementation as first accepted), both with the build settings of ADR-031 and ADR-032, on C on 2027-01-02. Each was installed twice, in the order main, branch, branch, main.

The ten operations, as above (KB; updates with a copy and updates over 2% of the screen):

| Operation | main | The revision |
|---|---|---|
| Web page, ↓ key 12 times | 528 (11/16); 711 (9/17) | 145 (12/14); 147 (12/14) |
| Web page, wheel | 2,165 (19/31); 2,558 (14/32) | 507 (24/25); 695 (24/26) |
| Web page, Page Down | 947 (6/8); 1,114 (7/9) | 680 (5/7); 696 (3/7) |
| Web page, scrollbar dragged | 2,273 (17/25); 2,001 (21/23) | 955 (16/19); 958 (16/19) |
| Web page behind two windows, wheel | 1,695 (27/30); 2,504 (27/35) | 766 (25/25); 721 (24/25) |
| Folder, wheel | 920 (14/28); 840 (23/29) | 348 (25/26); 378 (26/27) |
| Folder window dragged | 1,310 (16/25); 1,564 (4/23) | 205 (5/12); 182 (5/11) |
| Notepad, wheel | 398 (27/30); 309 (25/27) | 150 (24/25); 152 (24/24) |
| Notepad window dragged | 1,045 (10/21); 984 (15/20) | 183 (5/12); 187 (5/10) |
| Typing | 385 (2/47); 412 (3/47) | 72 (0/3); 70 (1/3) |
| **All ten** | **11,666; 12,997** | **4,011; 4,186** |

The time of the hub for a frame during the ten operations (`frame` in the log): median 0.04 ms, 95% 3.7 ms, most 8.4 ms with main; median 0.35 to 0.36 ms, 95% 2.9 ms, most 8.8 ms with the revision. Over the about 950 frames of a run that is 0.8 s with either.

The generated contents, 1920×1080 in the frame of 2720×1080 (`rfb-measure client --seconds 5 --no-draw`; `film` from the scratch `rfb-measure show`). Updates a second, KB an update, request to end; first and second time:

| Content | | main | The revision |
|---|---|---|---|
| `film` | Tight | 30.9, 6,220 KB, 31.1 ms; 29.7, 6,010, 32.7 | 37.7, 6,134, 24.6; 39.0, 6,104, 24.1 |
| | Tight with JPEG | 46.6, 1,120, 20.3; 45.1, 1,152, 21.6 | 47.4, 1,141, 20.5; 48.4, 1,123, 20.5 |
| | Tight, held back 30 ms | 17.4, 6,221, 57.2; 17.2, 5,864, 57.5 | 18.5, 6,202, 52.1; 17.4, 5,917, 56.3 |
| `text` | Tight | 69.8, 12, 16.2; 63.0, 14, 16.5 | 67.0, 11, 16.3; 68.6, 11, 16.0 |
| | Tight, held back 30 ms | 29.8, 25, 33.3; 29.7, 25, 33.3 | 29.8, 25, 32.8; 29.7, 25, 32.9 |
| `full` | Tight | 62.7, 45, 16.5; 66.3, 43, 16.3 | 67.3, 41, 16.4; 67.8, 42, 16.4 |
| | Tight with JPEG | 61.2, 39, 16.5; 67.6, 35, 16.3 | 67.0, 34, 16.3; 67.4, 35, 16.5 |
| | Tight, held back 30 ms | 29.7, 81, 33.3; 29.8, 83, 33.3 | 29.1, 92, 33.7; 29.1, 92, 33.8 |
| `video` | Tight | 66.8, 350, 16.4; 65.5, 363, 16.1 | 65.2, 359, 16.5; 65.1, 361, 16.5 |
| | Tight with JPEG | 61.6, 29, 16.5; 71.1, 26, 16.3 | 65.0, 29, 16.4; 64.1, 29, 16.5 |
| | Tight, held back 30 ms | 24.0, 759, 41.6; 23.6, 779, 43.3 | 25.3, 709, 36.8; 26.0, 730, 35.3 |

The client counts more than 60 updates a second where an update brought less than a whole frame; the time from the request to the end says that the pace is that of the screen.

The time of the hub for a frame of these contents (median of the frames for which it did not have to copy its frame first):

| Content | main | The revision |
|---|---|---|
| `text` | 6.3; 6.2 ms | 7.3; 7.3 |
| `full` | 8.1; 8.1 | 8.8; 8.8 |
| `video` | 9.0; 8.2 | 8.7; 9.0 |
| `film` | 1.7; 1.6 | 1.9; 1.9 |

The revision compares each changed cell with the frame before in place before it compares it at the distance, which costs up to 1 ms for a frame that changes everywhere. For `film` nearly half of the frames found the frame before still in use by an encoder and copied it first (10 to 11 ms with either build); the log of the second time with main held only 217 frames of `film`.

`full` with the request held back sends 92 KB an update instead of 81 to 83; the devcontainer shows the same (95 instead of 80), and why was not looked at. The update ends at the same time.

In the devcontainer (arm64, `rfb-measure serve` and `client` on one machine, Tight, 1920×1080, both builds with ADR-032): `text` 11 KB an update instead of 13, `desktop` 10 instead of 13, `full` 47 and 47, `video` 383 instead of 388, all at 60 updates a second; no picture differs from what the server drew.

## What was not measured

- A real client over a slow line. The connection that is behind was the client of `rfb-measure` with its request held back.
- The finder on x64 with a small change: the times on C are of frames that change nearly everywhere.
- Why the finder takes about twice as long in the product's path as alone. Taken for the wider frame and the threads that encode beside it.
