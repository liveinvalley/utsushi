# P5: `libjpeg-turbo-rs` for JPEG

Date: 2027-01-01. [ADR-027](../../decisions.md#adr-027-libjpeg-turbo-rs-makes-the-jpeg): JPEG comes from `libjpeg-turbo-rs` 0.10.3 instead of `jpeg-encoder` 0.7.1. This is the first of two steps: the library is changed, and it still gets red, green and blue as before. The second step will give it the pixels of the frame as they are.

## The libraries alone, on platform C

`g4dn.xlarge` (Xeon Platinum 8259CL), Windows Server 2025, x64, one thread, release build, a throw-away program: the pieces of one frame of 1920×1080 that the server sends as JPEG, quality 87 of the standard's tables (the client's level 8). "now": what the server did, conversion to red, green and blue and then `jpeg-encoder`. The pictures were unpacked by `zune-jpeg`; "mean difference" and "most" compare them with the frame, in steps of a channel.

```
== desktop: 8 JPEG pieces, 0.06 megapixels
4:4:4 now (to RGB, jpeg-encoder): 2.01 ms; 23 KB, mean difference 2.14, most 49
4:4:4 jpeg-encoder from BGRA: 1.64 ms; 23 KB, mean difference 2.14, most 49
4:4:4 libjpeg-turbo-rs from BGRX: 0.98 ms (of it copying rows 0.09); 23 KB, mean difference 2.14, most 49
4:2:0 now (to RGB, jpeg-encoder): 1.45 ms; 19 KB, mean difference 2.82, most 113
4:2:0 jpeg-encoder from BGRA: 1.05 ms; 19 KB, mean difference 2.82, most 113
4:2:0 libjpeg-turbo-rs from BGRX: 0.86 ms (of it copying rows 0.04); 19 KB, mean difference 2.65, most 87
== full: 35 JPEG pieces, 0.24 megapixels
4:4:4 now (to RGB, jpeg-encoder): 6.80 ms; 80 KB, mean difference 1.57, most 39
4:4:4 jpeg-encoder from BGRA: 5.56 ms; 80 KB, mean difference 1.57, most 39
4:4:4 libjpeg-turbo-rs from BGRX: 2.90 ms (of it copying rows 0.05); 80 KB, mean difference 1.57, most 39
4:2:0 now (to RGB, jpeg-encoder): 4.65 ms; 64 KB, mean difference 2.30, most 123
4:2:0 jpeg-encoder from BGRA: 3.54 ms; 64 KB, mean difference 2.30, most 123
4:2:0 libjpeg-turbo-rs from BGRX: 2.20 ms (of it copying rows 0.04); 64 KB, mean difference 2.12, most 91
== video: 17 JPEG pieces, 2.07 megapixels
4:4:4 now (to RGB, jpeg-encoder): 51.61 ms; 269 KB, mean difference 2.15, most 12
4:4:4 jpeg-encoder from BGRA: 42.28 ms; 269 KB, mean difference 2.15, most 12
4:4:4 libjpeg-turbo-rs from BGRX: 18.39 ms (of it copying rows 0.00); 269 KB, mean difference 2.15, most 12
4:2:0 now (to RGB, jpeg-encoder): 35.82 ms; 213 KB, mean difference 2.26, most 22
4:2:0 jpeg-encoder from BGRA: 26.15 ms; 213 KB, mean difference 2.26, most 22
4:2:0 libjpeg-turbo-rs from BGRX: 15.30 ms (of it copying rows 0.00); 208 KB, mean difference 2.21, most 22
```

- **`video`, 4:4:4: 51.6 ms become 18.4 ms**, from the pixels of the frame. With the conversion that the first step keeps (about 10 ms on C), it is about 29 ms.
- **The pictures are the same**: the same bytes in length and the same differences at 4:4:4. At 4:2:0 they are a little closer to the frame and 2% shorter.

## The server's encoder, before and after

Devcontainer, arm64, `rfb-measure bench`, release build: a frame of 1920×1080 cut, encoded and packed as the server does, Tight with JPEG, quality level 8; median and largest of 31, ms; then the bytes of the frame. No socket is in it.

Before (`jpeg-encoder`):

```
1920x1080 text, Tight, each piece alone, and JPEG, 1 threads: 11.2 13.1, of it cutting 1.3; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 2 threads: 6.5 8.3, of it cutting 0.8; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 3 threads: 5.3 8.3, of it cutting 0.6; 504 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 1 threads: 14.0 17.6, of it cutting 1.5; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 2 threads: 7.7 11.1, of it cutting 0.9; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 3 threads: 6.0 7.6, of it cutting 0.7; 321 KB
1920x1080 full, Tight, each piece alone, and JPEG, 1 threads: 27.7 33.5, of it cutting 3.1; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 2 threads: 15.2 16.7, of it cutting 1.7; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 3 threads: 11.0 13.5, of it cutting 1.2; 1437 KB
1920x1080 video, Tight, each piece alone, and JPEG, 1 threads: 26.7 28.6, of it cutting 5.2; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 2 threads: 15.0 16.4, of it cutting 3.0; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 3 threads: 10.8 17.3, of it cutting 2.1; 270 KB
```

Now (`libjpeg-turbo-rs`, from red, green and blue):

```
1920x1080 text, Tight, each piece alone, and JPEG, 1 threads: 11.1 13.9, of it cutting 1.3; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 2 threads: 6.5 8.0, of it cutting 0.8; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 3 threads: 5.4 7.9, of it cutting 0.6; 504 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 1 threads: 13.7 19.4, of it cutting 1.5; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 2 threads: 7.4 9.7, of it cutting 0.9; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 3 threads: 5.7 9.3, of it cutting 0.7; 321 KB
1920x1080 full, Tight, each piece alone, and JPEG, 1 threads: 26.6 31.4, of it cutting 2.9; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 2 threads: 13.9 15.8, of it cutting 1.6; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 3 threads: 10.9 12.5, of it cutting 1.1; 1437 KB
1920x1080 video, Tight, each piece alone, and JPEG, 1 threads: 13.2 15.6, of it cutting 4.7; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 2 threads: 7.2 7.9, of it cutting 2.6; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 3 threads: 5.2 7.4, of it cutting 1.8; 270 KB
```

- **`video`: 26.7 ms become 13.2 ms on one thread**, and 10.8 become 5.2 ms on three. The bytes are the same.
- `text`, `desktop` and `full` have little or no JPEG and change little.

Through a connection in the devcontainer (`rfb-measure serve` and `client --encoding jpeg --content`), the client's `differ` and `most`: for `full` 90 and 41 before, 91 and 41 now; for `video` 92 and 12 before, 91 and 12 now.

## The second step: the pixels as they are in the frame

The trait `tight::Jpeg` takes four bytes a pixel, as a frame has them, and `tight::frame_pixels` copies the rows of the rectangle for it. No conversion to red, green and blue is left.

The library alone, devcontainer, arm64, a throw-away program: the 17 strips of a frame of `video`, quality 87, median of 15, one thread. The library has several names for pixels of four bytes:

```
video 4:4:4: to red, green, blue 1.14 ms; a copy of the rows 0.17; from RGB 3.82 ms, 269 KB; from BGRX 9.13 ms, 269 KB; from BGRA 3.45 ms, 269 KB; from RGBX 9.15 ms, 269 KB;
video 4:2:0: to red, green, blue 1.14 ms; a copy of the rows 0.18; from RGB 1.91 ms, 207 KB; from BGRX 6.75 ms, 208 KB; from BGRA 2.24 ms, 207 KB; from RGBX 6.71 ms, 208 KB;
```

- **`Bgra` with the copy of the rows (0.2 ms) is the fastest at both kinds of colour**: red, green and blue need 1.1 ms for the conversion first.
- **`Bgrx`, which names the same pixels, takes more than twice as long.** So the server says `Bgra`. A test shows that the fourth byte changes no byte of the picture.

The server's encoder, `rfb-measure bench` as above. The first step:

```
1920x1080 text, Tight, each piece alone, and JPEG, 1 threads: 11.1 13.9, of it cutting 1.3; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 2 threads: 6.5 8.0, of it cutting 0.8; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 3 threads: 5.4 7.9, of it cutting 0.6; 504 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 1 threads: 13.7 19.4, of it cutting 1.5; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 2 threads: 7.4 9.7, of it cutting 0.9; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 3 threads: 5.7 9.3, of it cutting 0.7; 321 KB
1920x1080 full, Tight, each piece alone, and JPEG, 1 threads: 26.6 31.4, of it cutting 2.9; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 2 threads: 13.9 15.8, of it cutting 1.6; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 3 threads: 10.9 12.5, of it cutting 1.1; 1437 KB
1920x1080 video, Tight, each piece alone, and JPEG, 1 threads: 13.2 15.6, of it cutting 4.7; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 2 threads: 7.2 7.9, of it cutting 2.6; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 3 threads: 5.2 7.4, of it cutting 1.8; 270 KB
```

The second step:

```
1920x1080 text, Tight, each piece alone, and JPEG, 1 threads: 10.9 17.1, of it cutting 1.3; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 2 threads: 6.4 9.7, of it cutting 0.8; 504 KB
1920x1080 text, Tight, each piece alone, and JPEG, 3 threads: 5.0 8.1, of it cutting 0.6; 504 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 1 threads: 13.4 22.0, of it cutting 1.5; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 2 threads: 7.6 13.7, of it cutting 1.0; 321 KB
1920x1080 desktop, Tight, each piece alone, and JPEG, 3 threads: 6.0 7.6, of it cutting 0.8; 321 KB
1920x1080 full, Tight, each piece alone, and JPEG, 1 threads: 26.2 29.4, of it cutting 2.9; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 2 threads: 14.0 16.4, of it cutting 1.6; 1437 KB
1920x1080 full, Tight, each piece alone, and JPEG, 3 threads: 11.0 13.9, of it cutting 1.1; 1437 KB
1920x1080 video, Tight, each piece alone, and JPEG, 1 threads: 10.3 13.4, of it cutting 4.7; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 2 threads: 5.9 6.3, of it cutting 2.5; 270 KB
1920x1080 video, Tight, each piece alone, and JPEG, 3 threads: 4.5 6.4, of it cutting 1.8; 270 KB
```

- **`video`: 13.2 ms become 10.3 ms on one thread** (of it 4.7 ms the search for pictures), 5.2 become 4.5 ms on three. Before both steps: 26.7 and 10.8 ms.

On C, with the server: [results/C/libraries.md](C/libraries.md). `video` with JPEG went from 23 to 58 updates a second.
