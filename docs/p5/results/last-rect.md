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

`g4dn.xlarge` (4 virtual processors, x64), console 1920×1080, the product's server; the content is drawn on the screen 60 times a second (`run.sh performance show <kind> 150`), and every pixel changes. The client runs on a `t3.large` in the same network and only receives (`--no-draw`), Tight with JPEG, quality 8. One server; a client with the number and one with LastRect in turn, three runs of 4 s each:

```
rfb-measure client --address <C>:5903 --password-file <file> --encoding jpeg --seconds 4 --no-draw [--last-rect]
```

| | | `text` | `desktop` | `full` | `video` |
|---|---|---|---|---|---|
| First byte, ms | With the number | 4.5, 5.2, 5.3 | 5.4, 5.6, 5.1 | 3.4, 3.4, 3.4 | 10.2, 10.5, 10.4 |
| | **LastRect** | 4.0, 4.0, 4.2 | 4.4, 4.3, 4.1 | 0.2, 0.3, 0.3 | 5.6, 5.9, 5.1 |
| First rectangle, ms | With the number | 6.4, 7.2, 7.2 | 6.8, 6.9, 6.6 | 5.0, 5.0, 4.9 | 11.1, 11.5, 11.4 |
| | **LastRect** | **6.3, 6.2, 6.3** | **6.1, 6.0, 6.0** | **3.1, 3.2, 3.0** | **7.5, 7.8, 7.1** |
| End, ms | With the number | 16.6, 16.6, 16.8 | 17.0, 16.7, 16.6 | 29.5, 29.5, 29.4 | 16.5, 16.6, 16.6 |
| | **LastRect** | 16.6, 17.2, 16.9 | 16.7, 16.6, 16.8 | 28.5, 28.4, 28.6 | 16.6, 16.6, 16.6 |
| Updates a second | With the number | 58.1, 55.3, 58.3 | 57.1, 58.5, 59.3 | 32.0, 33.5, 31.8 | 60.1, 60.0, 60.0 |
| | **LastRect** | 58.9, 56.4, 54.5 | 58.2, 55.6, 58.1 | 33.3, 34.8, 34.6 | 56.3, 60.0, 56.6 |

- **The first rectangle arrives earlier: `video` by about 4 ms, `full` by 1.9 ms, `desktop` by 0.7 ms**, in every run. For `text` it is 0.1 to 1 ms, and the runs with the number differ among themselves by as much.
- **`full` ends 1 ms earlier, and gets about 34 updates a second instead of about 32.5.** The other contents end with the next frame of the screen, 16.6 ms, with and without LastRect: there the screen sets the pace, and the updates a second do not change beyond what the runs differ.
- In `text`, `desktop` and `video` the first byte is not at once with LastRect either: the request waits for the next frame of the screen. In `full` a frame is always there, and the first byte leaves after 0.2 to 0.3 ms.
- **The server of main (bc7733b) with the same client** answers with the number whether LastRect is listed or not, and the times are those of "with the number" above: first rectangle of `full` 4.9, 5.1, 4.8 ms, of `video` 11.5, 11.0, 11.6 ms.
- A client that draws and compares every pixel, with LastRect listed: Tight without JPEG, which is not left open, `differ=0` in all four contents; with JPEG `text` `differ=0`, and the others differ by the loss of JPEG, as much as on main (`most` 49, 41, 12 on both).
- The log of the new server had no line with `closing`, `ERROR` or a refused input. After the round with the server of main the search found one line: a summary of the capture with `refused_inputs=0`, so nothing was refused there either.

The output, first the new server (number, LastRect in turn), then the server of main (number, LastRect, number). "request to answer" is the first byte:

```
271A7D1A943D78E0 rfb-measure.exe
 78A5602879804D8D utsushi-helper.exe
 0AF6AF44BD1ED8AA utsushi.exe
== new text
number | updates/s=58.1 rects/update=17.0 KB/update=503 request to answer 4.5 first rectangle 6.4 request to end 16.6 
--last-rect | updates/s=58.9 rects/update=17.0 KB/update=498 request to answer 4.0 first rectangle 6.3 request to end 16.6 
number | updates/s=55.3 rects/update=17.0 KB/update=497 request to answer 5.2 first rectangle 7.2 request to end 16.6 
--last-rect | updates/s=56.4 rects/update=17.0 KB/update=503 request to answer 4.0 first rectangle 6.2 request to end 17.2 
number | updates/s=58.3 rects/update=17.0 KB/update=503 request to answer 5.3 first rectangle 7.2 request to end 16.8 
--last-rect | updates/s=54.5 rects/update=17.0 KB/update=498 request to answer 4.2 first rectangle 6.3 request to end 16.9 
draws jpeg lastrect | updates/s=53.9 differ=0 most=0 
draws tight lastrect | updates/s=59.1 differ=0 most=0 
== new desktop
number | updates/s=57.1 rects/update=34.1 KB/update=337 request to answer 5.4 first rectangle 6.8 request to end 17.0 
--last-rect | updates/s=58.2 rects/update=34.2 KB/update=336 request to answer 4.4 first rectangle 6.1 request to end 16.7 
number | updates/s=58.5 rects/update=34.3 KB/update=336 request to answer 5.6 first rectangle 6.9 request to end 16.7 
--last-rect | updates/s=55.6 rects/update=34.1 KB/update=336 request to answer 4.3 first rectangle 6.0 request to end 16.6 
number | updates/s=59.3 rects/update=34.2 KB/update=339 request to answer 5.1 first rectangle 6.6 request to end 16.6 
--last-rect | updates/s=58.1 rects/update=34.2 KB/update=338 request to answer 4.1 first rectangle 6.0 request to end 16.8 
draws jpeg lastrect | updates/s=38.3 differ=116 most=49 
draws tight lastrect | updates/s=57.5 differ=0 most=0 
== new full
number | updates/s=32.0 rects/update=90.4 KB/update=1490 request to answer 3.4 first rectangle 5.0 request to end 29.5 
--last-rect | updates/s=33.3 rects/update=90.2 KB/update=1489 request to answer 0.2 first rectangle 3.1 request to end 28.5 
number | updates/s=33.5 rects/update=90.5 KB/update=1490 request to answer 3.4 first rectangle 5.0 request to end 29.5 
--last-rect | updates/s=34.8 rects/update=90.2 KB/update=1489 request to answer 0.3 first rectangle 3.2 request to end 28.4 
number | updates/s=31.8 rects/update=90.3 KB/update=1488 request to answer 3.4 first rectangle 4.9 request to end 29.4 
--last-rect | updates/s=34.6 rects/update=90.4 KB/update=1489 request to answer 0.3 first rectangle 3.0 request to end 28.6 
draws jpeg lastrect | updates/s=25.1 differ=76 most=41 
draws tight lastrect | updates/s=33.3 differ=0 most=0 
== new video
number | updates/s=60.1 rects/update=17.0 KB/update=269 request to answer 10.2 first rectangle 11.1 request to end 16.5 
--last-rect | updates/s=56.3 rects/update=17.0 KB/update=270 request to answer 5.6 first rectangle 7.5 request to end 16.6 
number | updates/s=60.0 rects/update=17.0 KB/update=270 request to answer 10.5 first rectangle 11.5 request to end 16.6 
--last-rect | updates/s=60.0 rects/update=17.0 KB/update=269 request to answer 5.9 first rectangle 7.8 request to end 16.6 
number | updates/s=60.0 rects/update=17.0 KB/update=270 request to answer 10.4 first rectangle 11.4 request to end 16.6 
--last-rect | updates/s=56.6 rects/update=17.0 KB/update=269 request to answer 5.1 first rectangle 7.1 request to end 16.6 
draws jpeg lastrect | updates/s=42.9 differ=129 most=12 
draws tight lastrect | updates/s=30.9 differ=0 most=0 
log lines with closing, ERROR or refused: 0
271A7D1A943D78E0 rfb-measure.exe
 E11C1F5F709682ED utsushi-helper.exe
 5C9871E1BE6A69B9 utsushi.exe
== main text
number | updates/s=58.9 rects/update=17.0 KB/update=503 request to answer 4.3 first rectangle 6.5 request to end 16.6 
--last-rect | updates/s=54.3 rects/update=17.0 KB/update=504 request to answer 5.0 first rectangle 7.1 request to end 16.9 
number | updates/s=58.6 rects/update=17.0 KB/update=498 request to answer 5.9 first rectangle 7.7 request to end 16.6 
draws jpeg lastrect | updates/s=52.2 differ=0 most=0 
draws tight lastrect | updates/s=57.7 differ=0 most=0 
== main desktop
number | updates/s=58.9 rects/update=34.2 KB/update=337 request to answer 4.8 first rectangle 6.5 request to end 16.6 
--last-rect | updates/s=55.7 rects/update=34.3 KB/update=337 request to answer 4.9 first rectangle 6.5 request to end 16.7 
number | updates/s=54.9 rects/update=34.3 KB/update=336 request to answer 5.2 first rectangle 6.7 request to end 16.7 
draws jpeg lastrect | updates/s=37.8 differ=114 most=49 
draws tight lastrect | updates/s=57.1 differ=0 most=0 
== main full
number | updates/s=33.5 rects/update=90.4 KB/update=1489 request to answer 3.3 first rectangle 4.9 request to end 29.8 
--last-rect | updates/s=31.5 rects/update=90.5 KB/update=1489 request to answer 3.3 first rectangle 5.1 request to end 29.7 
number | updates/s=31.6 rects/update=90.7 KB/update=1490 request to answer 3.3 first rectangle 4.8 request to end 29.9 
draws jpeg lastrect | updates/s=24.3 differ=73 most=41 
draws tight lastrect | updates/s=30.8 differ=0 most=0 
== main video
number | updates/s=60.0 rects/update=17.0 KB/update=270 request to answer 10.4 first rectangle 11.5 request to end 16.6 
--last-rect | updates/s=56.9 rects/update=17.0 KB/update=270 request to answer 10.1 first rectangle 11.0 request to end 16.5 
number | updates/s=56.8 rects/update=17.0 KB/update=270 request to answer 10.5 first rectangle 11.6 request to end 16.6 
draws jpeg lastrect | updates/s=36.5 differ=110 most=12 
draws tight lastrect | updates/s=30.2 differ=0 most=0 
log lines with closing, ERROR or refused: 1
```
