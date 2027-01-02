# P5: LastRect for large updates with JPEG

Date: 2027-01-02. For a client that lists LastRect (−224), a large update with JPEG allowed is sent without the number of its rectangles: the pieces are cut and encoded while the rest of the frame is still looked at, and a marker ends the update ([ADR-029](../../decisions.md#adr-029-lastrect-for-large-updates-with-jpeg), specifications §4.2). This page compares the same server with a client that lists LastRect and one that does not.

## How it was measured

`rfb-measure serve` and `rfb-measure client` on one machine, release build. The source draws 1,000 frames a second, so that the server sets the pace and not the source. Tight with JPEG, quality 8, 1920×1080, every pixel changes with every frame. The client asks again when an update has arrived whole, and draws what it gets. Two runs of 3 s each, in turn.

```
rfb-measure serve --listen 127.0.0.1:15977 --password-file <file> --content <kind> --rate 1000
rfb-measure client --address 127.0.0.1:15977 --password-file <file> --encoding jpeg --seconds 3 [--last-rect]
```

The times are medians, from the moment the client sends its request:

- **First byte**: the message of the update begins. With LastRect this says little, since it can leave before any pixel is encoded.
- **First rectangle**: the first rectangle with pixels has arrived whole.
- **End**: the update has arrived whole and is drawn.

## In the devcontainer

arm64. Both runs are given.

| | | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|---|
| First byte, ms | With the number | 1.0, 1.0 | 1.1, 1.1 | 1.9, 2.0 | 2.4, 2.6 |
| | **LastRect** | 0.2, 0.2 | 0.3, 0.3 | 0.3, 0.3 | 0.2, 0.2 |
| First rectangle, ms | With the number | 1.8, 1.9 | 1.8, 1.8 | 2.8, 2.8 | 3.0, 3.1 |
| | **LastRect** | **1.2, 1.2** | **1.2, 1.2** | **1.6, 1.7** | **1.3, 1.4** |
| End, ms | With the number | 7.6, 7.8 | 7.8, 7.9 | 18.3, 18.4 | 8.3, 8.6 |
| | **LastRect** | 7.2, 7.2 | 7.9, 8.0 | 17.4, 17.5 | 6.8, 7.3 |
| Updates a second | With the number | 129, 127 | 125, 126 | 53.9, 53.2 | 116, 114 |
| | **LastRect** | 137, 138 | 124, 122 | 56.7, 57.2 | **144, 131** |

- **The first rectangle arrives 0.6 to 1.7 ms earlier** in every content.
- **`video` gains 15 to 25% in updates a second, `text` and `full` about 6%**; `desktop` does not change. The search and the encoding now share the threads from the start, where the encoding waited for the search before.
- With the source at 60 frames a second the server is faster than the source in the devcontainer, and both kinds of client get 60 updates a second.
- A client that draws and compares (`--content`) found no picture of `text` that differed. With JPEG the others differ by the loss of JPEG, as before.

## On platform C

Not measured yet.
