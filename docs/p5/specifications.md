# P5 specifications

Version 1.9 (2027-01-02). Version 1.9 widens F-10: what has not changed is no damage, a frame may be described without a move, and a move must leave fewer cells than have changed (§13.2; ADR-030 as revised); the Owner asked for it on 2027-01-02. Version 1.8 changes F-3 and adds F-10 for the moves that the hub finds by comparing frames (§13; [ADR-030](../decisions.md#adr-030-moves-found-by-comparing-frames)); the Owner asked for it on 2027-01-02. Version 1.7 leaves the number of rectangles open for a client that takes LastRect, if the update is large and may have JPEG: the pieces are sent while the rest is still looked at (U-1, §4.2; [ADR-029](../decisions.md#adr-029-lastrect-for-large-updates-with-jpeg)); the Owner asked for it on 2027-01-02. Version 1.6 gives JPEG the pixels as they are in the frame: `tight::frame_pixels` and the trait `tight::Jpeg` (§9; [ADR-027](../decisions.md#adr-027-libjpeg-turbo-rs-makes-the-jpeg)); the Owner asked for it on 2027-01-01. Version 1.5 packs with `zlib-rs` and stores what does not shrink (§3.1, §4.3; [ADR-026](../decisions.md#adr-026-zlib-rs-packs-the-encodings)); the Owner asked for it on 2027-01-01. Version 1.4 holds six encoded rectangles instead of three (U-3, §4.3, §4.5); the Owner approved it on 2027-01-01. Version 1.3 has three encodings at once instead of two, way E for Tight, and the search for pictures on several threads (§3.3, §4.1, §4.5, §8); the Owner approved these three on 2027-01-01. Version 1.1, with the measurements on platform C and §4.5, was approved by the Owner on 2027-01-01. Version 1.2 is that of stage 5: several pieces of a connection are encoded at once, ZRLE is packed apart, and the text of Tight reads all four streams and their resets ([ADR-025](../decisions.md#adr-025-several-encodings-at-once-and-the-zlib-streams)). The Owner asked for these on 2027-01-01 and accepts their text by merging that pull request. Stage 2 added what it built to §1, §4.2, §7 and §9, and changed no rule. Stage 3 wrote the bodies and proofs of E-1 and E-4, and stage 4 those of W-1, W-2 and W-5; it added three functions to `view.rs`, and says in §8 how a View takes its place.

This document maps each property of the [P5 instruction](../instructions/p5.md) §4 to its formal text and says how the text expresses the words. It also gives the rules that stage 1 had to settle, each with its measurement (§3), how an update is sent (§4), the Views (§5), the pointer (§6), the helper's memory (§7) and the threads (§8). The formal text is in the code; where this document and the code differ, the code is what gets approved.

"Measured" refers to [results/encodings.md](results/encodings.md), from the devcontainer, unless it says "on C": [results/C/encodings.md](results/C/encodings.md). Encoding takes about twice as long on C.

## 1. What is fixed by approval

As in the [P3 specifications](../p3/specifications.md) §1: public types and signatures, `requires` and `ensures`, every `open spec fn`, the statements of lemmas, the constants, and every method of a trait. Not fixed: bodies, proofs, private fields, `closed spec fn` bodies.

The new text stood beside the code of stage 1. The product uses it from the stage that the table names.

| Module | Holds | Bodies and proofs in |
|---|---|---|
| `utsushi-rfb/src/update.rs` | U-1, U-2 | Here; in use from stage 2 |
| `utsushi-rfb/src/outbox.rs` | U-3, U-4 | Here (the trial of §10); in use from stage 2; written anew in stage 5 |
| `utsushi-rfb/src/order.rs` | U-4: what a client reads of each stream | Stage 5 |
| `utsushi-rfb/src/server.rs` | U-2 for the rectangles without compression; the other messages | Stage 2 |
| `utsushi-rfb/src/packing.rs` | The packing trait; U-4, the packer's half | Here; zlib behind it in stage 3 |
| `utsushi-fb/src/encoding.rs` | E-3 | Here; in use from stage 3 |
| `utsushi-fb/src/wire.rs` | PIXEL, CPIXEL and TPIXEL | Definitions only |
| `utsushi-fb/src/pieces.rs` | E-4 | Stage 3, with the JPEG rule; JPEG in use from stage 5 |
| `utsushi-fb/src/zrle.rs` | E-1 | Stage 3 |
| `utsushi-fb/src/tight.rs` | E-2, the JPEG trait | Stage 5 (`write_length`: here) |
| `utsushi-fb/src/scale.rs` | W-1, W-2 | Stage 4 |
| `utsushi-fb/src/view.rs` | W-3 | Here (the trial of §10); in use from stage 4 |
| `utsushi-fb/src/pace.rs` | W-4 | Here; in use from stage 4 |
| `utsushi-fb/src/pointer.rs` | W-5 | Stage 4 |
| `utsushi-fb/src/damage.rs` | F-3 as changed in version 1.8 | With version 1.8 |
| `utsushi-fb/src/found.rs` | F-10 as changed in version 1.9 | With version 1.9 |
| `utsushi-os/src/helper/spare.rs` | The helper's memory (§7) | Here; in use from stage 2 |

`scripts/verify.sh` proves every module; since stage 5 none has the mark `proofs-pending-modules`.

### 1.1 Beyond the instruction

The formal text needed answers that the instruction does not give. **These were approved with this document:**

| # | Point | Where |
|---|---|---|
| 1 | The rule for JPEG: by cells of 64×64 on a grid of the frame, by the number of colours **and** by how many pixels are like their neighbours | §3.3 |
| 2 | The client's level 0 to 3 becomes level 1 of zlib, 4 to 6 level 2, 7 to 9 level 3. It is taken when the stream begins and stays. *Version 1.5:* but the data of a rectangle that does not shrink is stored | §3.1 |
| 3 | The run-length kinds of ZRLE: **left out at first**, but the formal decoder reads them. If stage 3 needs the gain, they can be added without a new approval | §3.2 |
| 4 | A piece of ZRLE or Tight is at most 2048×64, cut on a grid of the frame. Raw keeps its strips of 2 MiB | §3.4 |
| 5 | Tight uses one of its four streams. *Version 1.2:* the text covers all four and their resets; the server uses two for pieces without JPEG (version 1.3) | §3.2, §4.5 |
| 6 | A rectangle with more than 1 MiB after zlib closes the connection. That cannot happen with a zlib that works; the limit is there so that nothing rests on it | §4.3 |
| 7 | The pointer is drawn at full size and scaled with the picture. A colour pointer is mixed by its alpha | §6 |
| 8 | `utsushi-rfb` depends on `utsushi-fb`, for the constants and the lengths of Tight | – |
| 9 | The helper keeps one buffer, the longest of the last picture | §7 |

## 2. What the encodings mean

E-1 and E-2 say that what was written, **read as the specification says**, gives the pixels of the frame. So the formal text is a decoder, and not a description of our encoder:

- `wire.rs` says which bytes a pixel has: PIXEL for every format that `validate` takes, CPIXEL for ZRLE, TPIXEL for Tight. F-5 states only how many bytes come out; these definitions also state the values.
- CPIXEL has 3 bytes if the pixel has 32 bits, a depth of at most 24, and all channels lie in the lower or in the upper 3 bytes. If both hold, the lower ones are taken; the RFC does not say which.
- TPIXEL has 3 bytes, red first, if the pixel has 32 bits, a depth of 24 and 8 bits for each channel.
- `zrle::reads` reads tile after tile, and nothing may be left over. It knows all kinds of the RFC.
- `tight::reads` reads the kinds that utsushi writes: fill, palette, copy, on any of the four streams. `stream_of`, `resets` and `filtered` say what the control byte means.

What the real decoders make of it is shown by check 3 of stage 7. That our reading of the specifications is right is also supported by the measuring client: its decoder, written from the same documents, gave the same pixels as Raw with TigerVNC's server ([report](stage-1-report.md#the-measuring-client)).

## 3. The rules that were open

### 3.1 The level of zlib

Measured, 1920×1080, every pixel, with the tiles:

| Level | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| 1 | 11 ms, 549 KB | 8 ms, 404 KB | 23 ms, 1.7 MB | 34 ms, 5.1 MB |
| 2 | 16 ms, 423 KB | 12 ms, 361 KB | 33 ms, 1.5 MB | 103 ms, 4.9 MB |
| 3 | 20 ms, 400 KB | 16 ms, 342 KB | 51 ms, 1.4 MB | 107 ms, 4.9 MB |
| 6 | 38 ms, 382 KB | 28 ms, 333 KB | 105 ms, 1.4 MB | 119 ms, 4.9 MB |

- **Level 1 is the default.** The three clients send 2 or 3 on their own, without anyone having asked for it, so 0 to 3 mean level 1. On C it takes 22 ms for `text`, 17 for `desktop`, 49 for `full` and 77 for `video`.
- **4 to 6 mean level 2, and 7 to 9 level 3**: a user who asks for it gets up to 27% less. On C, level 2 takes 35 ms for `text`, so 30 frames a second are out of reach with it.
- **No hint leads above 3**: for screen content, level 6 takes about twice as long and saves 2 to 5% more.

The level of a stream is set when it begins, with the first rectangle that needs it. No client of the recordings changed its list later.

**Version 1.5: `zlib-rs`, and what does not shrink is stored** ([ADR-026](../decisions.md#adr-026-zlib-rs-packs-the-encodings)). The table above and the times on C are those of `miniz_oxide`, which packed until then. With `zlib-rs` 0.6.10, one frame as Tight, each piece packed by itself, on C ([all numbers](results/zlib-rs.md)):

| Level | `text` | `full` | `video` |
|---|---|---|---|
| 1 | 8.1 ms, 503 KB | 24.4 ms, 1.7 MB | stored: 1.0 ms, 6.2 MB |
| 2 | 13.2 ms, 369 KB | 42.4 ms, 1.5 MB | |
| 3 | 17.3 ms, 351 KB | 53.9 ms, 1.4 MB | |

- The levels keep their numbers and their meaning for a client: 1 is the default, 2 and 3 are smaller and slower.
- **The data of a rectangle that does not shrink is stored** (level 0 of zlib), at every level. It is asked of a sample of the data: eight runs of 512 bytes at even distances, packed at level 1. If the result is not shorter than the sample, the data is stored. Data of less than 8,192 bytes is not asked and is packed. Level 1 of `zlib-rs` uses the fixed codes of the format, so data without repetitions grows with it and takes the longest: `video` 105 ms and 6.4 MB on C.
- So the level of a stream no longer stays in the strict sense: it is the stream's own or 0, rectangle by rectangle. A reader of zlib sees no difference.

### 3.2 The kinds of tiles

Level 1, without and with the two run-length kinds:

| | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|
| Without | 10.7 ms, 549 KB | 8.3 ms, 404 KB | 23.1 ms, 1,728 KB | 34.1 ms, 5,079 KB |
| With | 10.0 ms, 527 KB | 6.8 ms, 348 KB | 23.4 ms, 1,656 KB | 38.4 ms, 5,085 KB |
| On C, without | 21.8 ms | 17.0 ms | 48.5 ms | 77.2 ms |
| On C, with | 21.7 ms | 15.4 ms | 51.8 ms | 81.9 ms |

**They save bytes, but hardly any time**: 4 to 14% of the bytes for screen content, nothing for video. On C they are 9% faster for `desktop`, 7% slower for `full`, and the same for `text`. Against it stand two more kinds to prove. **Recommended:** stage 3 begins without them. `zrle::reads` reads them already, so adding them changes a body and a proof, and no approved text.

For Tight one palette for each piece is as good as one for each cell of 64×64 (556 against 557 KB, 427 against 383, 1,630 against 1,620), and 17 to 25% faster. Which stream the zlib data of Tight goes through: §4.5.

### 3.3 What goes as JPEG

**A cell of 64×64 goes as JPEG if fewer than half of its pixels have the colour of the pixel to their left or above, and it has more than 1,280 colours** (`pieces::is_picture`).

- **The number of colours alone does not tell text from pictures.** Half of the cells of `text` have more than 256 colours, from the coloured edges of ClearType.
- What tells them apart is that text has a background: neighbours are alike. In ordinary text that held for 70% of the pixels or more. Japanese text at 11 pixels without any gap, and text with another colour for each word, came down to 29%; there the number of colours decides.
- **Result:** no cell of text was taken, in Windows pictures, in `text`, or in that hard case. Of something like a compressed and enlarged video 72% was, of the made-up photo all. In pictures of a desktop only the wallpaper.
- **What is lost:** a label that lies directly on a wallpaper can go as JPEG with it. Dark or blurred video can stay without loss, and is then larger.
- It costs 1.3 to 4 ms for a whole frame (2.6 to 8.7 on C), and only for clients that get JPEG. *Stage 5:* the proved code took longer, 13 to 20 ms on C until the first byte was sent. Since version 1.3 it stops at the row where half of the cell's pixels are like a neighbour, and the rows of cells are shared among threads (`pieces::pictures`). `pieces_with` takes what they found. *After stage 5:* it compares the pixels where they are, a row at a time, and also stops once the rest of the cell could no longer make it text; the answers are the same, and a whole frame takes 0.4 to 3.4 ms on one thread in the devcontainer instead of 2.0 to 5.8 ([measured](results/C/search.md)).
- The cells lie on a grid of the frame. So it does not depend on the damage whether a part of the screen looks sharp.

Neighbours in a row that go as JPEG become one rectangle of up to 2048×64: in parts of 64×64 a picture took 458 KB, in rows 148 KB, and as a whole 138 KB.

**Quality and colours** (stage 5; `utsushi-rfb/src/jpeg.rs`). The client's level 0 to 9 becomes the quality 15 to 96 of the standard's tables, in steps of 9: 69 for level 6, 87 for level 8. From level 8 on colours have the full resolution (4:4:4), below it half of it each way (4:2:0). The community specification leaves both to the server. They are ours and not copied from another server.

No property rests on `is_picture`. Its arguments show that it depends on the pixels of the cell only; what it answers is tested.

### 3.4 The pieces

ZRLE, level 1, pieces as wide as the frame:

| Height | `full`, all | Slowest piece | Bytes |
|---|---|---|---|
| 64 | 21.6 ms | 1.8 ms | 1,726 KB |
| 128 | 23.1 ms | 3.3 ms | 1,726 KB |
| 256 | 21.0 ms | 5.9 ms | 1,726 KB |
| 1080 | 23.1 ms | – | 1,728 KB |

**Small pieces cost nothing**, on C neither (46.8 to 48.5 ms; the slowest piece of 64 rows 3.5 ms). So a piece is one row of cells: at most 2048 wide, the limit of Tight, and 64 high. That gives 17 pieces for 1920×1080 and 102 for 5760×2160, and between two of them the client's messages are read and the next piece is encoded while one is written.

If the pieces are more than an update can count, which needs more than 65,516 of them, JPEG is given up first, and then one rectangle around all of them is sent (`pieces`).

Raw keeps its strips of 2 MiB (F-9), 4 for 1920×1080.

## 4. Updates

### 4.1 The course of an update

```
 connection: fixes the list of rectangles ──▶ Running::begin  (writes the number)
       │
       ├─▶ next_header ─▶ Outbox::lend ─▶ thread that encodes ─▶ Outbox::take_back ─┐
       │                                                                           │
       └── writes Outbox::first ─▶ Outbox::written ◀───── at most 6 held ◀──────────┘
                    reads the client's messages all the time
```

- The list has the acknowledgement of the scan codes, the size, the pointer, the moves and the pieces, in that order, as today.
- **A new pixel format, a new list of encodings and a new request count from the next update on.** The running one keeps what it began with. TigerVNC asks again while an update arrives, so a request that comes in the meantime is kept.
- **Each rectangle has a slot** in the `Outbox`, opened by `lend` in the order of the list. Three may be with threads at once, and come back in any order; they are written in the order of the slots.
- **For a client that takes JPEG, threads look at every pixel of the damage first** (§3.3), about 64 cells at a time and as many at once as encodings, each in its turn (§8). Then the damage is cut and the list is fixed.
- The update keeps its frame (`Arc`) until its last piece is encoded, and no other.
- In stage 2 the rows of Raw are copied as they are if the client's format is the server's. That is a matter of the body; F-5 stays.

### 4.2 U-1 and U-2

`Running::begin` takes the list of headers, announces its length, and refuses a list that a `u16` cannot count. `next_header` gives each header once, in order, and `None` after the last. So the number is right whatever is in the list. There are at most 3 + 16 + 65,516 rectangles, which just fits.

**Left open** (version 1.7). For a client that lists LastRect (−224), `Running::begin_open` announces 65,535, which the extension reads as "until the marker". `add` takes one more header as long as the list is open, and `close` ends it with the marker, a header of LastRect at no place and without size; both refuse the marker as an ordinary rectangle, and `begin_open` refuses a list that has one. `wf` carries that an open list has no marker, and that a closed one ends with it and has no other (`ends_with_marker`, `lemma_closed`). `next_header` is as before, so the marker is written last, once, like any rectangle: `bare_rectangle` builds it and `body_ok` asks for an empty body. That the client has listed LastRect is for the caller to know, as with the Cursor.

It is used for one kind of update only: Tight with JPEG allowed, and damage of more than two pieces (2 × 2048 × 64 pixels). There the cells have to be looked at before the damage can be cut (§3.3), and with a number to announce nothing could be sent before all were. Now the rectangles that are known (pointer, moves) go first; each part of the search is cut as soon as it comes back (`pieces_with` on the damage inside its rows of cells) and encoded before more is looked at; the marker follows the last. Such an update counts as large (§4.5): each piece begins its zlib stream anew. Smaller damage is announced with its number as before, so typing keeps its stream.

`body_ok` says for each encoding what has to follow its header. For ZRLE that is a length and as many bytes; for Tight what the control byte, the filter and the palette ask for (`tight_ok`).

Which body is given to which header is a matter of the code that puts them together, in `utsushi`, which Verus does not see. `Ticket::zrle` and `Ticket::tight` build the whole rectangle from the header, and their `ensures` say `rectangle_ok`; for Tight that joins E-2 and the lengths. `jpeg_rectangle` does so for JPEG. For the others, `server.rs` does the same since stage 2: `bare_rectangle`, `copy_rectangle`, `cursor_rectangle` and `raw_rectangle` build the whole rectangle, and their `ensures` say `rectangle_ok`: the header, and a body for which `body_ok` holds. They give `None` if header and body do not fit, and the connection ends.

### 4.3 U-3 and U-4

**The packing trait** (`packing::Pack`) promises four things of zlib:

1. what it has read and what it has given, as sequences that only grow;
2. that one step gives at most 16 KiB;
3. that after `Done` all that it has read can be unpacked from what it has given;
4. (version 1.2) that a packer which began apart (`begin_apart`) gives no zlib header and refers to nothing before it. So what it gives can be read after anything else that was flushed, in any stream that has begun.

That the bytes are valid zlib is not in it; tests unpack them. Every limit is ours: `packing::pack` stops beyond 1 MiB. A piece has at most 524,320 bytes before zlib.

**U-4** is `Outbox::in_order`, and `order::valid` inside it. The log has one item for each rectangle of the connection, those in work included, and every item fits what the client has read of its stream before it. There are three ways to fit:

- **It begins** the stream, from a new packer: nothing has come before, or the rectangle resets the stream.
- **It follows:** the stream is all that one packer has given, and this is what the same packer gave next.
- **It is apart:** the stream has begun, and the data stands by itself. After it nobody can follow.

What was written are the first items of the log, and the slots have the rest. It holds after every operation, also while several rectangles are in work (`lemma_answered`: what comes for one changes nothing about those after it). There is no operation that drops a rectangle: one that was encoded is written, or the connection ends. If a packer fails, no rectangle comes back, and the connection ends.

**U-3** is `Outbox::bounded`: six rectangles (two before version 1.2, three before version 1.4) of at most 2 MiB and 4 KiB, those in work included, since `lend` opens a slot only while there is room. A pointer shape that is longer is not sent; Windows' are far below.

**Version 1.5:** the trait and its four promises are unchanged; `zlib-rs` stands behind it. It has zlib's own rule: a call that leaves room in its buffer has flushed. A call that has nothing left to do reads and writes nothing, and that is `Done` too. Tests unpack what it gives with `miniz_oxide`: streams of packed and stored rectangles in turn, with one packer and with packers that began apart.

**A finding for stage 3** (about the packer until version 1.4)**:** with `miniz_oxide`, a call that leaves room in its buffer has not always flushed. After a call that filled the buffer, the next one may give only what was left over. With zlib's own rule ("there is room, so it is done") the end of a rectangle stayed behind in the packer, and the client would have waited for it. The test in `outbox.rs` has a packer that does it right, and failed with the other one.

### 4.4 E-3 and E-4

`encoding::choose` is a function of the client's list and the bits of its pixels. The first of Tight and ZRLE in the list is used, Raw if there is neither. JPEG needs a quality level, and 16 or 32 bits. If there are several hints of a kind, the last one counts.

`pieces` covers the damage exactly, each piece within the limits. As with F-9, "without overlap" holds for the pieces of one rectangle of the damage (`partition`). Two rectangles of the damage may overlap, as they may today.

### 4.5 Sending while encoding, and more threads

Asked by the Owner on 2027-01-01. Measured on C: the time until a reader has the whole frame, ZRLE, level 1, in ms.

| | `text`, no limit | `text`, 1 Gbit/s | `text`, 100 Mbit/s | `full`, 1 Gbit/s |
|---|---|---|---|---|
| Encode all, then send | 22.2 | 26.5 | 65.5 | 63.0 |
| Piece by piece, one thread in turns | 21.8 | 22.5 | 44.7 | 49.1 |
| **Encode the next piece while one is written (§4.1)** | 21.6 | 22.1 | 44.8 | 48.6 |
| The same, tiles on a thread before the one of zlib | 18.5 | 19.3 | 45.1 | 44.9 |
| Pieces packed apart, 2 threads | 13.1 | 13.8 | 44.7 | 31.8 |
| Pieces packed apart, 3 threads | 9.5 | 10.4 | 44.9 | 22.3 |

- **Sending has to begin before all is encoded.** That saves 3 to 14 ms at 1 Gbit/s, and 17 to 47 at 100 Mbit/s, `desktop` included. Both ways of sending piece by piece do it.
- **A second thread for it gains almost nothing more**, less than 1 ms: the system's send buffer already carries one piece while the next is encoded. §4.1 keeps it all the same. The encoding is on another thread anyway, and the input of the client is read meanwhile. It costs one more rectangle held, and U-3 is proved with it. It is not a means to reach the speed.
- **On a slow line the bytes decide**, whatever the threads do.
- **What makes encoding faster is packing pieces apart**: two threads take about 40% less time, three 55%. Each piece then begins without what came before, and ends with a flush; in order they are still the one stream that the RFC asks for. For whole frames the bytes stayed the same within 1%. For many small rectangles they would grow; that was not measured.

**Recommended in version 1.1, and replaced below: stay with §4.1, and keep "packed apart" in reserve.**

- For the target, text that scrolls, one thread is likely enough (§11).
- It takes changes to text that is approved here: the promise of `Pack` about one stream, `Outbox::lend`, which gives the streams to one thread, and "one encoding at a time for each connection" in the instruction §3.4.
- C has 4 processors, and the capture and the other connections need them too. In these measurements they were idle.

**Versions 1.2 to 1.4, stage 5** (Owner, 2027-01-01; the alternatives A to E and their measurements are in [ADR-025](../decisions.md#adr-025-several-encodings-at-once-and-the-zlib-streams)):

- **A connection may have three encodings at once** (`AT_ONCE` in `sending.rs`; two in version 1.2). The second and the third begin only if a processor is free at that moment, under the limit of §8 for all connections together. So it never makes another connection wait for its turn longer than one piece.
- **It may hold six encoded rectangles** (`MAX_HELD`; version 1.4), twice as many as are in work. With JPEG the pieces differ much in size, and small ones that are done wait for a large one before them. With room for three only, the threads waited too ([ADR-025](../decisions.md#adr-025-several-encodings-at-once-and-the-zlib-streams)).
- **ZRLE:** the first piece of a connection begins the stream, and every other one is packed apart. None of them can use history, also in small updates: one that did would point into what its packer has not seen.
- **Tight, way E:** in a large update each piece without JPEG begins stream 1 anew, so they are in work at once. In a small one they go on with stream 0, one at a time, and use its history. An update is large if its pieces without JPEG have more than 2048×64 pixels together, the most of one piece. JPEG needs no stream. If the encoder refuses a picture, the piece begins stream 3 anew. In version 1.2 all went through stream 0.
- **`need` in `sending.rs` is the one place that decides this.** `Outbox::lend` takes any of the ways of ADR-025, in any order, and resets a stream where that is needed. So another way is a change of `need` alone.

## 5. Views

### 5.1 The two forms

| | **A hub whose source is the hub of the session** | Views inside the hub of the session |
|---|---|---|
| Damage | F-3 and F-4 serve it unchanged: for the session's hub a View is one more connection | The hub needs a second kind of client, with its own state and proofs |
| The lock of the session's hub | Held only for taking the frame, as for any connection | Held while every View is scaled: 6.4 ms for 1/3 on C. All connections of the session and the capture wait for it |
| A slow View | Costs one more copy of the frame, as a slow connection does (4 ms on C) | Holds up all |
| Memory | The scaled picture twice, in the View and in its hub: 2 MB for 1/3 of 1920×1080 | Once |
| Threads | One for each View | None |

**Recommended: the first**, as the instruction has it. It adds a thread and a small copy, and leaves what is proved alone.

A View exists only for what the session's hub does not give: a scale above 1, an interval, or a drawn pointer. A client that operates at full size and lists Cursor uses the session's hub directly, as now.

### 5.2 W-1 to W-3

`scale::view_of` says what a View shows: the part of the frame that belongs to its monitor, with the pointer on it, each pixel the rounded mean of its block. It is a function of the frame and the pointer alone.

- **W-1:** `scaled`, `mean` (a half is rounded up), `block_of`. `blocks_inside` says that a block lies inside the part, that it is not empty, and that each pixel lies in exactly one.
- **W-2:** the `ensures` of `scale_damage`.
- **W-3** has two halves:
  - `lemma_events`: by F-4, what is pending for the View leads from the frame that it took last to the frame now, whatever events there were and however many. So the frame differs only under the destinations of the moves and the damage.
  - `Shared::refresh`: if the View showed the earlier frame, and the frame has changed only there, it shows the frame now, with the pointer as it is now. What it returns covers every pixel of the View that changed, which is what F-4 asks of the source of the View's own hub.

A change of the size, or of the place of the monitor, makes a new picture (`Shared::new`). Moves become damage in a View.

### 5.3 W-4

`Pace::turn` decides at a given time whether the View is drawn, waits, or rests. In interval mode it is drawn **if and only if** something has changed and `ms` have passed since it was last drawn, or the size has changed. So it also does not wait longer than it has to: after a quiet time, a change is shown at once. `lemma_apart` says the same for a whole run.

### 5.4 The life of a View

- The `Screen` of a session has a list of its Views by key (monitor, scale, update mode, pointer drawn). It does not keep them alive. Each connection that shows one does.
- **The last user goes:** the View is told to stop, and its thread is woken. It gives up its place in the session's hub and ends. A user who comes at that moment gets a new View.
- **The session goes:** the binding of the listener changes, and its connections move, as today. Each lets go of the View with its seat, in the order of the P3 instruction §3.3. So the View ends by the first rule. Until then it shows the last frame.
- **The View's thread holds no reference that keeps the View alive.** Otherwise it would never end.
- The placeholder has the size that the listener showed last, which is the scaled one.

Whether a client lists Cursor is known only after its first `SetEncodings`. So the View is chosen when the client first asks for an update, and again if its list changes that answer.

A View at full size (an interval, or a drawn pointer) copies the rows. Taking the mean of blocks of one pixel would cost 36 ms on C, against about 4 for a copy. Stage 4 does that in the body of `scale::draw`.

## 6. The pointer

`pointer::with_pointer` is the frame with the pointer on it. Under the shape, `drawn` does what Windows does:

| Shape | The pixel becomes |
|---|---|
| Monochrome | AND with the first mask, then XOR with the second. So the text cursor inverts what is under it |
| Colour | Shape and screen, mixed by the alpha |
| Masked colour | The shape, or screen XOR shape where the mask says so |

The shape sent as Cursor to a client that operates cannot do that; F-7 and its approximations stay for it.

- **W-5:** `with_pointer` changes no pixel that is not under the shape. `pointer_damage` says that, with the pointer moved or changed, no pixel outside its old and its new place differs. `refresh` adds both places to the damage.
- A hidden pointer, or a shape that is not complete, is `None`.
- It is drawn first and scaled then. At 1/3 a pointer of 32×32 is about 11 pixels high; check 4 of stage 7 shows whether one still sees it.

`(x, y)` is the corner of the shape, as desktop duplication gives it.

## 7. The helper's memory

Decided by the Owner on 2027-01-01, after the measurement: on C, new memory for each picture takes about 11 of the 17 ms of reading it.

- `Spare` keeps **one** buffer: the longest of the last picture. `take` gives it out, empty; `keep` takes a picture that is drawn.
- The longest rectangle of the next picture gets it (`largest`). In the usual case, one large rectangle or a whole picture, that is all there is to gain. Short buffers come from memory that the process already has.
- **No more than one picture is kept**, and a whole picture replaces whatever was there.
- The approved text of `capture.rs` stays: `read_rect` gets the buffer as one more argument, `read_all` passes it on, and `nothing_lost` holds as before. `read_rect` and `read_all` are private. `Capture::next` gets `&mut Spare`, which is the one public signature that changes.

Each output has its own capture thread, and so its own `Spare`. A picture is drawn on the same thread, so nothing is shared.

## 8. Threads

New are the threads that encode, and one for each View.

```
 pump of the session ──S──▶ session's hub ◀──S── thread of a View ──V──▶ hub of the View
                                 ▲                                            ▲
                                 S                                            V
                                 │                                            │
                            connections ◀──── one of the two ────▶ connections
                                 │  ▲
                    ticket, frame │  │one rectangle
                                 ▼  │
                          threads that encode
```

S and V are the locks of the two hubs.

| Who | Waits for | Holds while it waits |
|---|---|---|
| Pump | The section of the helper; S | Nothing |
| View | A wake-up or the time; S; V | At no time two locks. While it draws, a frame (`Arc`), no lock |
| Connection | Its client, its hub's wake-up, a rectangle that is being encoded; S or V for a moment | Its frame and its place. No lock |
| A thread that encodes | Nothing. It has all it needs when it begins: the frame, the header, and a ticket with the packer if it goes on with one | Nothing that another thread waits for with a lock |
| The list of Views | Its lock; inside it, S for a moment, to register a new View. As built in stage 4, a View takes its place on its own thread instead, so nothing is waited for inside this lock | – |

**No edge closes a cycle.** A thread that encodes waits for nobody, so it always ends. The waits for locks go in one direction: list of Views, then S, or V alone. No thread that has S or V asks for another lock. A View waits for the session's hub and never the other way round: the pump wakes a View and goes on. And a client that does not read holds up only its own connection, which holds three rectangles and one frame.

- **At most as many encodings at once as there are processors, less one**, and at least one. The others wait in the order in which they came. A connection has at most three at a time, all but the first only if a processor is free, and gives up its turn after each piece. The search for pictures counts as encoding. So a large update does not keep the others waiting, and one processor is left for the capture.
- If a connection ends while its piece is being encoded, the result is thrown away together with the ticket.
- On a move, what the client holds is released at once, as today, whatever is being sent.

## 9. Properties

| Id | Formal text |
|---|---|
| U-1 | `Running::begin`, `next_header`; left open: `begin_open`, `add`, `close`, `ends_with_marker` |
| U-2 | `body_ok`, `tight_ok`; `rectangle_ok` and the five functions of `server.rs`; `Ticket::zrle`, `Ticket::tight`; `tight::write_length` |
| U-3 | `Outbox::bounded`; `packing::pack` |
| U-4 | `Pack`; `packing::pack`; `order::valid`; `Done::is_for`; `Outbox::in_order`, `awaits` |
| E-1 | `zrle::encode`, `zrle::reads`, `cpixel_wire` |
| E-2 | `tight::encode`, `tight::reads`, `through`, `tpixel_wire`; `write_length`, `length_read`; `tight::frame_pixels` for JPEG (`tight::rgb` until version 1.5) |
| E-3 | `encoding::choose`; the last `ensures` of `pieces` and of `pieces_with` |
| E-4 | `pieces`, `pieces_with`, `cut`, `partition`, `pieces_partition` |
| W-1 | `scaled`, `scale::draw`, `blocks_inside` |
| W-2 | `scale_damage` |
| W-3 | `Shared::shows`, `new`, `refresh`; `lemma_events` |
| W-4 | `Pace::turn`, `lemma_apart` |
| W-5 | `with_pointer`, `pointer_damage`, `place` |
| F-3 (version 1.8) | `ConnectionDamage::on_frame`, `frame_step`, `queued_ok`, `pending_at` |
| F-10 | `found::check`, `found_ok`; `lemma_found_is_an_event` |

## 10. The trial bodies

This is the state of stage 1. The names `Stream::pack` and the two streams of the first bullet are those of then.

The instruction asks for U-4 and W-3, as the contracts likeliest to contradict themselves. Both have whole bodies, and Verus proves them:

- **U-4:** `packing.rs` and `outbox.rs`. A test runs them with `miniz_oxide` behind the trait, both streams mixed, from 1 byte to the largest piece, and unpacks each rectangle as it comes. It found the trap of §4.3.
- **W-3:** `view.rs`, on the contracts of `scale.rs` and `pointer.rs`. Those still have no bodies. The proof rests on `blocks_inside`, which is proved; so are `pointer_damage`, `pieces_partition` and `write_length`. These four lie in modules with the mark of pending proofs, so they were checked by hand, and `scripts/verify.sh` checks them only from stages 3 to 5 on.

To see that no proof passes because its assumptions contradict each other, `assert(false)` was put at the end of `refresh`, `Shared::new`, `Stream::pack`, `take_back` and `written`. Each time Verus refused it.

E-3, W-4, U-1 and the helper's memory had short bodies, so they are written and proved as well. Not tried: E-1, E-2, E-4, W-1 and W-2.

## 11. What the text does not say

- **That zlib and JPEG are valid**, and that data packed apart can be read in the middle of a stream (point 4 of §4.3). Tests unpack them with another implementation.
- **That the connection follows the order of §4.1.** `utsushi` is not verified. It gets its streams and headers from verified code, and tests over TCP look at the rest.
- **Anything about speed.** On C, encoding and sending `text` takes about 22 ms on one thread, of the 33 that a frame has. **So 30 frames a second are in reach for text that scrolls, which is the target, and not certain**: the trial encoder stands for the real one, the client has to unpack and draw, and the capture works at the same time. For `full` (49 ms) about 20 a second are the most on one thread. Stage 3 measures it, and stops to report if the target is missed. What is left then is §4.5.
- **That a move is found, or the best one.** The marks and the votes (`marks.rs`, not verified) propose a distance; F-10 says what holds for what `check` gives, whatever the distance. When the finder rests (ADR-030, item 2) is decided there too: a resting finder calls `check` without a distance, so F-10 holds for what it gives. Tests find the moves of scrolled and dragged content.
- **That the hub gives `check` its copy and the new frame.** `utsushi` is not verified; tests over TCP compare what a client shows with the source, for a connection that is in step and one that is behind.
- **What a JPEG part looks like.** §3.3 has the quality; a test bounds the mean difference.

## 12. Proposed addition to ADR-024

Recorded in [decisions.md](../decisions.md) with this pull request: Guacamole lists Tight, with a JPEG quality, if the connection has the parameter `encodings` set to `tight zrle copyrect raw`. Nothing changes in utsushi. [configuration.md](../configuration.md#pictures-through-guacamole) has the hint since stage 5.

## 13. Moves found by comparing frames (version 1.8)

[ADR-030](../decisions.md#adr-030-moves-found-by-comparing-frames); measured in [results/frame-comparison.md](results/frame-comparison.md).

### 13.1 F-3, changed

The P1 instruction's words were: no queued move has a source that intersected pending damage when it was queued. That kept a client in step, and it is why a connection that is behind got no copy at all: its damage lies where the next move starts. The property that matters is F-4, and it holds for a wider rule.

| Version 1.1 ([P1 specifications](../p1/specifications.md) §3.1) | Version 1.8 | Strength |
|---|---|---|
| `queued_ok`: the source is not empty, source and destination lie inside the frame, and the source has no pixel in common with the damage before the call or with the destinations of the earlier moves of the call that were not queued | `queued_ok(m, size)`: the source is not empty, source and destination lie inside the frame | Weaker on purpose: the source may touch damage |
| – | `frame_step`, new clause: for each queued move and each pixel of its source that `pending_at` holds for, the damage after the call covers the pixel where the move takes it. `pending_at`: the pixel is covered by the damage before the call, or by the destination of an earlier move of the call that was not queued | New: what replaces the clause above |
| The old queue is a prefix of the new one; it grows by the moves at the indices `queued`, strictly increasing; the damage before and the dirty rectangles are covered after; the destination of a move not queued is covered | Same | Same |
| F-4: `in_sync` is ensured by `on_frame` for any event that describes the frame | Same text, proved anew (`lemma_queue_step`) | Same |

`on_frame` queues a move if the queue has room (16), the move is not empty and it lies inside the frame. It then adds to the damage, for each rectangle of the pending damage, the part inside the move's source, moved with it.

Why F-4 still holds: a client applies the moves in order and then takes the damage from the server's frame. A pixel that was damage and lay in the source of a later move is copied to the destination with its old content; there it is damage again, so the client takes it from the frame.

### 13.2 F-10: what is found describes the frame

Changed in version 1.9: a cell that has not changed is no damage, with a move and without one; the move is optional; the move must leave fewer cells than have changed.

`found::check(prev, cur, dirty, distance)` gives what `cur` has changed against `prev`: a move or none, the damage left, and the number of cells that have changed. It gives nothing only if the frames do not fit. `found_ok(prev, cur, dirty, m, left)` is what it ensures:

- if there is a move, its source is not empty, and source and destination lie inside the frame of `prev`;
- every rectangle of `left` lies inside that frame;
- for every pixel of the frame outside `left`: if there is a move and its destination covers the pixel, its four bytes in `cur` are those of `prev` at the pixel of the source that the move brings there; if not, no rectangle of `dirty` covers it, or its four bytes in `cur` are those of `prev` at the same place.

`lemma_found_is_an_event` ties it to F-4 and F-8: if `cur` differs from `prev` only under `dirty`, then `cur` differs from `prev` after the move, if there is one, only under `left`, which is `changed_only_in`, the premise that `in_sync` and `FrameCopy::apply` ask of a frame event. So the hub may give the move, if there is one, and `left` to its copy and to the connections in the place of no move and `dirty`.

`check` works on cells of 64×16 pixels (`CELL_W`, `CELL_H`) on a grid of the frame. It takes `prev` smaller than `cur`, as the hub's copy is when the source's frame is cut. A cell under a dirty rectangle that does not equal `prev` in place has changed. A changed cell that equals `prev` at the distance has moved, and the move is the rectangle around the moved cells. It is given if the distance is not (0, 0), at least 4 cells have moved, the source of the rectangle lies in the frame, and fewer cells are left as damage than have changed. The damage left with a move is every cell under its destination that does not equal `prev` at the distance, and the changed cells outside it. Without a move it is the changed cells, cut to the dirty rectangles. The damage is one rectangle for each run of cells in a row of cells; a run with the same columns as one in the row above makes that one taller.

All of it is verified, also the comparison of one row of bytes (`same_bytes`): no file of it is in `verus-coverage-allowlist.txt`. `marks.rs`, which proposes the distance, is in that list, as `rows.rs` (ADR-028).

A property test (`f10_what_is_found_describes_the_frame`) states F-10 with a reference of its own over frames of up to 400×130 pixels, with a distance and without one.

### 13.3 The connection

A connection that lists CopyRect sends the queued moves as CopyRect whose source and destination lie in the part of the frame that it shows, up to the first that does not; the places in the rectangles count from that part. The destinations of the others are sent as pixels. For a connection that shows the whole frame these are all queued moves, as before. `utsushi` is not verified: the test `a_move_inside_a_part_stays_a_copy` has an update with three moves of which the second comes from the other output and the third copies what the second brought, and it fails if the third stays a copy.
