# rfb-measure

Measures utsushi as a VNC client, and records what other clients send (P5, stage 1). Never shipped.

| Command | Does |
|---|---|
| `show` | Windows: shows the content on the first screen, over everything else, at 1920×1080 |
| `serve` | The content through utsushi's own networking, without Windows: everything but the capture and the section |
| `client` | Connects, asks for updates, draws them, and gives rates, sizes and times |
| `record` | Stands between a client and a server, and writes what the client sends and when. Keys are not named |
| `bench` | Times of single steps, without a network |
| `overlap` | How long a frame takes to reach a reader: encoded and then sent, sent while the next piece is encoded, and packed on several threads |
| `trial` | What each kind of tile, level of zlib and size of a piece costs and saves, by a trial encoder. With `--pictures`: how many cells of PNG files the JPEG rule takes |

Without arguments it prints the options.

**The content** is moving pictures of which every pixel is known. Each frame has a stamp with its number and the time at which it was drawn. So `client --content <kind>` compares each picture with what it has to be, and says how old it was when it was drawn. That age is right only if both programs run on the same machine.

| Kind | Picture | Moves by |
|---|---|---|
| `text` | A page of text beside a page of source code, with coloured edges as ClearType has them | 16 lines a frame |
| `desktop`, `full` | Two pictures of P4 stage 6: windows, and a wallpaper with menus | 16 lines a frame |
| `video` | Like a photo, made up | 16 pixels a frame, both ways |
| `still` | `text`, and only the stamp changes | – |

## On one machine

```
printf secret12 > password
rfb-measure serve --listen 127.0.0.1:5990 --password-file password --content text
rfb-measure client --address 127.0.0.1:5990 --password-file password --encoding raw --content text
```

- `--rtt-ms` holds each request back, as a longer way to the server would.
- `--ahead` asks again as soon as an update begins to arrive.
- `--no-draw` reads everything and draws nothing, so that the client does not limit the rate.
- `--type 4` clicks into the middle and then types the time of day four times a second, as a space and four digits. `show` reads it, and says at its end how long the keys took from the client to the window. Right only if the clocks of both machines agree.
- `--last-rect` puts LastRect on the list: the server may then send the pieces of a large update with JPEG while it still looks at the rest. The second line of times says when the first rectangle with pixels had arrived and when the update ended, both from the request.

## Recording a client

```
rfb-measure record --listen 127.0.0.1:6001 --to 127.0.0.1:5990 [--mbit 400]
```

Then connect the client to port 6001. `--mbit` makes the way to the client slow, so that one can see whether it asks again before an update has arrived. Guacamole's side of VNC is guacd, which [clients/guacd.py](clients/guacd.py) drives without the web application.
