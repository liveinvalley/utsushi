# P5: the pixels of a rectangle, before zlib

Date: 2027-01-02. Before a rectangle of Tight or ZRLE goes to zlib, its pixels are read from the frame as values in the client's format, looked at for a palette, and written as the bytes of the encoding. On platform C this took longer than zlib for text. This page says why, what was changed, and what was measured.

## Why it was slow

Measured on platform C (`g4dn.xlarge`, x64) with a throw-away program that calls the product's functions: a frame of 1920×1080 cut into its 17 pieces, one thread, median of 15, two runs.

| Step | ms |
|---|---|
| Reading the pixels as values | 4.3 to 5.6 |
| Looking for a palette | 0.1 to 2.9 |
| Writing three bytes for each value | 4.7 to 6.9 |

Two causes:

1. **Both loops took one pixel at a time.** Each added to a vector, and so asked at every pixel whether there was room. The x64 code of both had not one instruction that handles several pixels. Reading three single bytes of four is also what x64 without newer instructions cannot do for several pixels at once; arm64 can.
2. **Each rectangle asked for its memory anew**: about a megabyte for the values, the places and the bytes. On Windows, memory that is new costs when it is first written.

A trial on C, with the loops in another form and the vectors kept from piece to piece: reading 1.0 ms instead of 4.3 to 5.6, writing 2.3 ms instead of 4.7 to 5.3. The bytes were the same.

## What was changed

- **Reading** (`zrle::load`, for both encodings): room for all values is made once, and each row is written into its place by `load_row`, in two steps: the four bytes of a pixel are read as one word, and then the colours are moved to their places inside the word. Both steps are loops over two slices of known lengths. For formats whose channels have 255 as their largest value; the others go as before.
- **Writing three bytes for each value** (`Cut::put_all`, by `store3`): room is made once, and the bytes are written into it.
- **The memory is kept** (`tight::Room`): the values, the places and the bytes of Tight stay with the thread that encodes, from one rectangle to the next. `Ticket::tight` gives the bytes back when they are packed.

All of it is inside Verus, with the specifications of `load`, `put_all` and `tight::encode` as they were: what is sent is still proved to be the pixels of the frame. Nothing was moved out of the proof, and there is no proof escape. The bytes are the same as before for the four contents (a sum over all of them was compared), and the property test of Tight now encodes with a room that has been used.

## In the devcontainer

arm64, 8 cores, release build, `rfb-measure bench`: one frame of 1920×1080 through the product's way from the pieces to the bytes, median of 31, ms. Before is main at 5088bca, one run; now, two runs.

| | | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|---|
| Tight, one thread | Before | 10.1 | 10.8 | 18.7 | 11.7 |
| | **Now** | 7.7, 7.6 | 7.5, 7.5 | 16.7, 16.7 | 9.5, 9.4 |
| Tight, three threads | Before | 4.1 | 4.4 | 7.0 | 8.0 |
| | **Now** | 3.4, 3.5 | 3.4, 3.4 | 6.5, 6.4 | 7.4, 7.5 |
| Tight with JPEG, one thread | Before | 10.8 | 13.0 | 25.7 | 9.9 |
| | **Now** | 8.4, 8.3 | 9.2, 9.4 | 22.7, 24.1 | 9.8, 9.9 |
| Tight with JPEG, three threads | Before | 5.0 | 5.9 | 10.2 | 4.0 |
| | **Now** | 4.3, 4.2 | 4.7, 5.0 | 10.5, 10.1 | 4.2, 4.4 |
| ZRLE, one thread | Before | 10.2 | 9.8 | 20.5 | 9.0 |
| | **Now** | 8.1, 8.0 | 8.2, 8.4 | 17.7, 17.8 | 6.8, 6.9 |
| ZRLE, three threads | Before | 4.4 | 4.2 | 7.8 | 5.6 |
| | **Now** | 3.7, 3.8 | 3.8, 3.8 | 7.3, 7.1 | 5.1, 5.0 |

The steps alone, with the throw-away program (one thread, whole frame): reading and writing together 2.8 ms before, 1.1 ms now.

## On platform C

Not measured yet.
