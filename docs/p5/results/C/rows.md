# P5: the row comparison of the search, in a form that x64 does many pixels at once

Date: 2027-01-02. The search for pictures (`pieces::is_picture`, specifications §3.3) compares each row of a cell with itself and with the row above. The rule and its answers are unchanged. What changed is how the row is compared ([ADR-028](../../../decisions.md#adr-028-the-row-comparison-of-the-search-is-outside-verus)).

## Why

On platform C the search was about seven times slower than in the devcontainer, while zlib and JPEG were 2.7 times slower ([the search made faster](search.md), "about 2.5 ms"). The reason is in the machine code: written with an index, as Verus needs it, the compiler for x64 compares one pixel at a time. Thirteen ways of writing the loop with an index were compiled for x64 without special flags (SSE2), and none came out as operations on many pixels at once. Written over groups of four bytes (`as_chunks`, iterators, a sum without `if`) it does, on x64 and on arm64. Verus has no rules for that form.

So the comparison of one row is plain Rust in `utsushi-fb/src/rows.rs`, about ten lines without `unsafe`, behind the trait `pieces::Rows`. The proved code around it limits the count to the width of the cell, so no proof rests on it. The test `is_picture_is_the_rule` compares it with the rule row by row; nine mistakes put into the new code on purpose were all found by it.

In the library compiled for x64, `Chunks::alike` has 93 instructions, 4 of them `pcmpeqd`, and no call that panics.

## The search alone

One frame of 1920×1080, 510 cells, release build, median of 101 runs, ms. A throw-away program that calls `pieces::pictures` for the whole frame, on one thread, or shared by rows of cells among two or three. Both variants ran twice, in turn; where the two runs differ, both are given.

Platform C (`g4dn.xlarge`, Xeon Platinum 8259CL, 4 processors on 2 cores, Windows Server 2025):

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| Cells that are pictures | 0 | 15 | 58 | 510 |
| Before, one thread | 2.98 | 3.3 | 6.1 | 8.8 |
| **Now, one thread** | **0.94, 0.97** | **1.4, 1.5** | **3.7** | **7.2** |
| Before, two threads | 1.7 | 1.9 | 3.3 | 4.9 |
| Now, two threads | 0.64 | 0.9 | 2.0 | 4.0 |
| Before, three threads | 2.1 | 2.2 | 3.6, 3.7 | 4.9 |
| Now, three threads | 0.7 | 0.9 | 2.0 | 3.8 |

The devcontainer (arm64):

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| Before, one thread | 1.06 | 1.1, 1.3 | 2.6 | 4.1, 4.3 |
| **Now, one thread** | 0.36, 0.65 | 0.6 | 1.8, 2.0 | 3.7 |
| Before, three threads | 0.6 | 0.7 | 1.15 | 1.8 |
| Now, three threads | 0.4 | 0.45 | 0.9 | 1.6 |

- **On C, a frame of text is looked at in a third of the time**, and `full` in 60%. What is left in `full` and `video` is the count of colours, which this change does not touch.
- In the devcontainer the page of 2027-01-01 has 0.41 ms for `text` before this change, measured with another throw-away program; here the same code needs 1.06. Why they differ was not examined. The rows above are from one program and one session.

## With the server, on C

Console 1920×1080, every pixel changes 60 times a second; the client on a `t3.large` in the same network, Tight with JPEG, quality 8, it only receives; three runs of 4 s for each content. Before (main at 2690afa), now, before again, now again.

From the request to the first byte, median of each run, ms:

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| Before | 3.3, 4.0, 3.5 | 4.6, 5.3, 4.9 | 4.6, 4.6, 4.6 | 10.0, 10.1, 10.1 |
| **Now** | 3.1, 3.5, 2.8 | 4.7, 4.2, 4.7 | **3.3, 3.3, 3.3** | 10.2, 10.4, 10.1 |
| Before again | 3.5, 3.8, 4.3 | 4.7, 4.6, 4.8 | 4.6, 4.6, 4.6 | 9.4, 9.5, 9.6 |
| **Now again** | 3.9, 4.8, 4.7 | 4.7, 4.4, 4.3 | **3.3, 3.4, 3.3** | 10.4, 9.2, 9.9 |

Updates a second:

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| Before | 54.1, 52.8, 53.2 | 54.1, 54.9, 51.7 | 29.5, 30.9, 29.1 | 60.1, 60.0, 60.0 |
| Now | 56.9, 56.0, 52.6 | 57.3, 57.0, 57.1 | 31.7, 31.4, 29.9 | 56.6, 56.8, 60.0 |
| Before again | 50.3, 52.1, 55.0 | 52.1, 51.9, 55.1 | 30.1, 30.8, 30.9 | 60.0, 60.0, 59.9 |
| Now again | 52.0, 53.4, 57.8 | 54.0, 57.6, 57.0 | 29.4, 31.3, 30.0 | 60.1, 56.6, 59.9 |

- **`full`: the first byte leaves 1.3 ms earlier**, in every run.
- `text`, `desktop` and `video`: the runs of one variant differ as much as the variants. In `video` the count of colours is what takes the time before the first byte.
- **The updates a second do not change** beyond what two runs of one variant differ. `desktop` may have gained 2 or 3; that is not certain.
- Every picture of Tight without JPEG was the same as its reference (`differ=0`) in all sixteen runs, and the log had no `closing`, no `ERROR` and no refused input.
