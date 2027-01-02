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

Not measured with the implementation: real operations on C (the table of "What a real screen does" is of the trial), and the time of the hub for a frame on C.

## What was not measured

- A real client over a slow line. The connection that is behind was the client of `rfb-measure` with its request held back.
- The finder on x64 with a small change: the times on C are of frames that change nearly everywhere.
- Why the finder takes about twice as long in the product's path as alone. Taken for the wider frame and the threads that encode beside it.
