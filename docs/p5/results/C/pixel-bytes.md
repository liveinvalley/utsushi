# P5 stage 5: the bytes of the pixels, written faster

Date: 2027-01-01. `Cut::put_all` writes pixel values as the bytes of a CPIXEL, a TPIXEL or of red, green and blue. Tight, ZRLE and the pixels for JPEG all go through it. What it writes and what it promises are unchanged. What changed: it has one loop for each length of a pixel (1, 2, 3 or 4 bytes), so that no loop asks for the length and the byte order at every value.

The contract of `put_all` is the same as before and is proved for the four loops. A throw-away program summed all bytes of Tight, ZRLE and the pixels for JPEG, for four contents and three formats, before and after: the sums are the same (the last column below).

## In the devcontainer

arm64, release build, one frame of 1920×1080 cut into pieces as the server does, one thread, median of 15 runs, ms. `rgb`: `tight::rgb`; then `tight::encode` and `zrle::encode` for a client with 32 bits (little-endian), 32 bits (big-endian, blue first) and 16 bits a pixel. No zlib and no JPEG is in these times.

Before:

```
text: rgb 5.66 ms | 32 little: Tight 5.52, ZRLE 5.65 | 32 big, blue first: Tight 6.10, ZRLE 4.86 | 16: Tight 6.88, ZRLE 6.49 | sum of all bytes 17236c31568dde55
desktop: rgb 5.82 ms | 32 little: Tight 6.88, ZRLE 5.01 | 32 big, blue first: Tight 6.78, ZRLE 5.01 | 16: Tight 7.09, ZRLE 5.86 | sum of all bytes fc50c8ab955bbce2
full: rgb 5.85 ms | 32 little: Tight 5.91, ZRLE 6.16 | 32 big, blue first: Tight 5.90, ZRLE 6.32 | 16: Tight 6.87, ZRLE 7.51 | sum of all bytes a78b8ed4167a7d00
video: rgb 5.86 ms | 32 little: Tight 5.96, ZRLE 6.00 | 32 big, blue first: Tight 6.00, ZRLE 5.33 | 16: Tight 5.97, ZRLE 6.72 | sum of all bytes a24d2f8f6efc04ae
```

Now:

```
text: rgb 2.45 ms | 32 little: Tight 2.74, ZRLE 3.08 | 32 big, blue first: Tight 2.76, ZRLE 3.03 | 16: Tight 3.54, ZRLE 3.86 | sum of all bytes 17236c31568dde55
desktop: rgb 2.45 ms | 32 little: Tight 4.41, ZRLE 3.57 | 32 big, blue first: Tight 4.41, ZRLE 3.51 | 16: Tight 5.37, ZRLE 4.45 | sum of all bytes fc50c8ab955bbce2
full: rgb 2.45 ms | 32 little: Tight 2.49, ZRLE 3.19 | 32 big, blue first: Tight 2.51, ZRLE 3.12 | 16: Tight 3.54, ZRLE 4.65 | sum of all bytes a78b8ed4167a7d00
video: rgb 2.45 ms | 32 little: Tight 2.50, ZRLE 2.82 | 32 big, blue first: Tight 2.51, ZRLE 2.78 | 16: Tight 3.30, ZRLE 3.58 | sum of all bytes a24d2f8f6efc04ae
```

**About 5.8 ms become about 2.5 ms** where the pixels go as they are (`full`, `video`), and 6.8 become 3.5 ms with 16 bits. What is left is reading the frame into values, about 1.3 ms, and the writing itself, about 1.1 ms.

## On platform C

`g4dn.xlarge` (Xeon Platinum 8259CL, 4 processors), Windows Server 2025. The same program as above, built for x64, each variant twice in turn:

```
-- real-old
text: rgb 13.11 ms | 32 little: Tight 12.98, ZRLE 11.60 | 32 big, blue first: Tight 13.36, ZRLE 11.23 | 16: Tight 13.37, ZRLE 12.43 | sum of all bytes 17236c31568dde55
desktop: rgb 12.23 ms | 32 little: Tight 13.49, ZRLE 11.25 | 32 big, blue first: Tight 11.88, ZRLE 10.18 | 16: Tight 13.42, ZRLE 12.77 | sum of all bytes fc50c8ab955bbce2
full: rgb 10.77 ms | 32 little: Tight 10.29, ZRLE 12.33 | 32 big, blue first: Tight 10.32, ZRLE 11.01 | 16: Tight 12.83, ZRLE 13.67 | sum of all bytes a78b8ed4167a7d00
video: rgb 10.22 ms | 32 little: Tight 10.13, ZRLE 12.69 | 32 big, blue first: Tight 10.03, ZRLE 10.72 | 16: Tight 12.18, ZRLE 12.47 | sum of all bytes a24d2f8f6efc04ae
-- real-new
text: rgb 11.85 ms | 32 little: Tight 11.84, ZRLE 9.64 | 32 big, blue first: Tight 12.06, ZRLE 10.13 | 16: Tight 12.00, ZRLE 11.36 | sum of all bytes 17236c31568dde55
desktop: rgb 10.91 ms | 32 little: Tight 12.21, ZRLE 9.86 | 32 big, blue first: Tight 10.83, ZRLE 9.86 | 16: Tight 12.71, ZRLE 12.18 | sum of all bytes fc50c8ab955bbce2
full: rgb 9.40 ms | 32 little: Tight 8.99, ZRLE 10.31 | 32 big, blue first: Tight 8.94, ZRLE 10.06 | 16: Tight 11.36, ZRLE 12.61 | sum of all bytes a78b8ed4167a7d00
video: rgb 8.88 ms | 32 little: Tight 8.64, ZRLE 9.51 | 32 big, blue first: Tight 8.64, ZRLE 9.37 | 16: Tight 10.78, ZRLE 11.08 | sum of all bytes a24d2f8f6efc04ae
-- real-old
text: rgb 9.89 ms | 32 little: Tight 12.91, ZRLE 11.49 | 32 big, blue first: Tight 13.62, ZRLE 13.14 | 16: Tight 13.26, ZRLE 14.58 | sum of all bytes 17236c31568dde55
desktop: rgb 12.37 ms | 32 little: Tight 12.47, ZRLE 12.21 | 32 big, blue first: Tight 12.12, ZRLE 10.96 | 16: Tight 13.25, ZRLE 12.92 | sum of all bytes fc50c8ab955bbce2
full: rgb 10.31 ms | 32 little: Tight 10.37, ZRLE 12.62 | 32 big, blue first: Tight 10.27, ZRLE 11.33 | 16: Tight 12.57, ZRLE 13.85 | sum of all bytes a78b8ed4167a7d00
video: rgb 9.92 ms | 32 little: Tight 10.00, ZRLE 12.50 | 32 big, blue first: Tight 10.03, ZRLE 10.48 | 16: Tight 12.15, ZRLE 12.47 | sum of all bytes a24d2f8f6efc04ae
-- real-new
text: rgb 11.61 ms | 32 little: Tight 11.77, ZRLE 9.66 | 32 big, blue first: Tight 9.01, ZRLE 12.99 | 16: Tight 11.84, ZRLE 13.48 | sum of all bytes 17236c31568dde55
desktop: rgb 10.92 ms | 32 little: Tight 11.15, ZRLE 12.18 | 32 big, blue first: Tight 11.15, ZRLE 11.41 | 16: Tight 12.35, ZRLE 12.73 | sum of all bytes fc50c8ab955bbce2
full: rgb 8.94 ms | 32 little: Tight 8.93, ZRLE 11.08 | 32 big, blue first: Tight 8.92, ZRLE 10.84 | 16: Tight 11.34, ZRLE 13.02 | sum of all bytes a78b8ed4167a7d00
video: rgb 8.60 ms | 32 little: Tight 8.66, ZRLE 9.69 | 32 big, blue first: Tight 8.61, ZRLE 9.66 | 16: Tight 10.80, ZRLE 11.14 | sum of all bytes a24d2f8f6efc04ae
```

**On C the gain is about a tenth**: `rgb` of `video` from 10.1 to 8.7 ms, Tight of `full` from 10.3 to 9.0 ms. With the change these loops run 3.5 times slower there than in the devcontainer, while zlib and JPEG run 2.7 times slower there. So on x64 something else holds them back; it is not the question for the length that this change removes.

Updates a second, console 1920×1080, every pixel changes 60 times a second, the client on a `t3.large` in the same network, it only receives; for each content ZRLE, Tight, Tight with JPEG, and the three again in the other order, 4 s each. Both variants were built from the same commit but for this change. The order was now, before, now:

```
== new1 text
zrle | updates/s=52.0
tight | updates/s=54.9
jpeg | updates/s=45.8
jpeg | updates/s=48.9
tight | updates/s=55.3
zrle | updates/s=56.2
== new1 desktop
zrle | updates/s=58.8
tight | updates/s=56.1
jpeg | updates/s=49.4
jpeg | updates/s=50.4
tight | updates/s=57.7
zrle | updates/s=59.2
== new1 full
zrle | updates/s=31.4
tight | updates/s=35.0
jpeg | updates/s=26.9
jpeg | updates/s=26.8
tight | updates/s=33.0
zrle | updates/s=33.5
== new1 video
zrle | updates/s=18.4
tight | updates/s=20.7
jpeg | updates/s=25.8
jpeg | updates/s=25.8
tight | updates/s=20.8
zrle | updates/s=19.2
== old text
zrle | updates/s=52.2
tight | updates/s=50.3
jpeg | updates/s=47.8
jpeg | updates/s=47.5
tight | updates/s=53.3
zrle | updates/s=53.3
== old desktop
zrle | updates/s=57.8
tight | updates/s=56.1
jpeg | updates/s=49.2
jpeg | updates/s=49.2
tight | updates/s=53.1
zrle | updates/s=57.5
== old full
zrle | updates/s=29.5
tight | updates/s=34.0
jpeg | updates/s=24.6
jpeg | updates/s=24.6
tight | updates/s=33.4
zrle | updates/s=31.1
== old video
zrle | updates/s=17.3
tight | updates/s=19.6
jpeg | updates/s=23.9
jpeg | updates/s=24.1
tight | updates/s=19.5
zrle | updates/s=18.1
== new2 text
zrle | updates/s=52.2
tight | updates/s=52.2
jpeg | updates/s=48.4
jpeg | updates/s=48.1
tight | updates/s=51.7
zrle | updates/s=52.3
== new2 desktop
zrle | updates/s=59.3
tight | updates/s=56.7
jpeg | updates/s=49.0
jpeg | updates/s=49.2
tight | updates/s=56.1
zrle | updates/s=59.1
== new2 full
zrle | updates/s=33.4
tight | updates/s=34.5
jpeg | updates/s=27.2
jpeg | updates/s=25.6
tight | updates/s=33.7
zrle | updates/s=33.6
== new2 video
zrle | updates/s=18.8
tight | updates/s=19.6
jpeg | updates/s=23.5
jpeg | updates/s=23.5
tight | updates/s=19.8
zrle | updates/s=18.9
```

**No gain can be claimed for the updates a second on C.** The first round with the change is ahead of the round without it by 1 to 2 updates a second in `full` and `video`, but the second round with the change is not: the rounds of one variant differ as much as the variants. The log had no `closing`, no `ERROR` and no refused input.
