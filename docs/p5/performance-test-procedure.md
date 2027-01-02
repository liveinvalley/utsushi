# P5 performance test procedure

For stage 7 of the [P5 instruction](../instructions/p5.md). Checks 1 to 5 run on platform C (Windows Server 2025 on EC2, with a graphics card), check 6 on platform B (Windows 11 arm64).

**Nearly everything runs by script.** The Owner looks at the pictures that the scripts save, and does check 6 on B: three scripts and one look through TigerVNC.

If a step does not work as written, note what happened and go on.

## Test plan

The checks have the numbers of stage 7. **S is run by the Implementer with a script. ✓ is for the Owner.**

| # | Check | Where | Who | How it is judged | What it adds |
|---|---|---|---|---|---|
| 1 | guacd logs in: a wrong password, the right one, four sessions at once | C | S | The server's log, and the content, which counts the input of all four | A real client against the limits for connections that have not logged in, which only Guacamole has met, with one connection |
| 2 | The targets, and video | C | S | Rates, and every pixel compared | The exit criterion, in numbers |
| 3 | The pictures in TigerVNC, noVNC and Guacamole, which run without a screen | C | S, pictures ✓ | What each client has decoded, compared with the frame that it has to be | Real decoders. The other scripts unpack with the same kind of code that the tests use |
| 4 | The overview beside a client that operates | C | S, pictures ✓ | Where the overview differs once the pointer is at a place; rates | The drawn pointer with the real shapes of Windows; the work of five clients at once |
| 5 | Typing on a line of 2 Mbit/s | C | S | How long a key takes to the window | That input does not wait behind the picture |
| 6 | Lock, UAC, the IME, and the content at the highest resolution | B | script ✓, one look ✓ | What Windows says: the desktop that has the input, files that the windows write, every pixel compared | Windows 11 on a real machine with the helper's rights since P4, the build for arm64, and the slowness that P1 found at 2880×1800 |

**Pass, for every check:**

- the numbers meet the limit named;
- the log has no `closing` line for the connection. (`closed` is the normal end of a connection.)

**What the Owner does:**

| When | What | Time |
|---|---|---|
| After checks 3 and 4 | Looks at the pictures of [section 4](#4-the-pictures-owner) | 5 minutes |
| Check 6 | `install.cmd`, sign in, `check.cmd`, 20 s of scrolling through TigerVNC, `remove.cmd` | 20 minutes |

## 1. Before you start

- **VNC is not encrypted.** On C everything stays inside the network of the stack. For check 6 use a home network and the throwaway account that `install.cmd` makes.
- The times in the log are UTC.

The content is a program of the repository, [rfb-measure](../../tools/rfb-measure/README.md). It covers the screen with pictures in which every pixel changes 60 times a second: `text` (a page of text and one of source code that scroll), `desktop` and `full` (windows, and a wallpaper with menus, that scroll), `video` (like a photo that moves) and `still` (the page of text, which stands still). Each frame has a stamp with its number, so a picture of any client can be compared with the frame that it has to be.

## 2. Platform C: prepare (Implementer)

In the devcontainer. The stack costs about 1 USD an hour while it runs with the graphics card.

`<folder>` has `utsushi.exe` and `utsushi-helper.exe` of the newest successful CI run on `main` (artefact `utsushi-x64`; note the number), `rfb-measure.exe` cross-built by `scripts/xbuild.sh`, and `rfb-measure` for `x86_64-unknown-linux-gnu`.

```
cd tools/p4-ec2
./run.sh deploy gpu
./run.sh start
./run.sh guacamole
./run.sh novnc
./run.sh performance start <folder>
./run.sh performance clients-install
./run.sh performance sign-in
```

- A new stack also needs `windows`, a larger disk and `gpu-driver`, in this order before `performance start` ([README](../../tools/p4-ec2/README.md)).
- `performance start` must end with **five** `listening` lines. It sets the log to `debug`, leaves the card the only screen, and adds the listener `overview`: a third of the size, one picture a second, view only.
- `clients-install` puts the TigerVNC viewer and a Chromium without a screen on the Linux instance, and names their versions. Note them.
- `sign-in` types the name and the password of `tester` into the sign-in screen, through utsushi. It must end with a line of `query user` that has `tester` and `Active`. If not, sign in by hand: `./run.sh forward vnc`, TigerVNC to `localhost::15900`, and `./run.sh passwords`.

Nobody else may be connected during the checks.

## 3. Platform C: the checks (Implementer)

### Check 1: guacd logs in

```
./run.sh performance login
```

guacd is the part of Guacamole that speaks VNC; the script talks to it as the web application does. It connects with a wrong password, then with the right one, then opens three more sessions. Each of the four types the time once, and the content counts what arrived.

| Line | Limit |
|---|---|
| `wrong password:` | `refused` |
| `seconds until the picture=` | Noted. After one wrong password the next login from the same address waits 1 s |
| `sessions at once with pictures:` | `4 of 4` |
| `times typed=` | **4**, `broken=0` |
| Log: `authentication failed` | 1 |
| Log: `delaying the challenge after failed authentications delay_ms=…` | 1 or more |
| Log: `authenticated` | 4 |
| Log: `closed: it had not authenticated, and newer connections needed its place`, or `refused` | **None** |

guacd is not in `trusted_sources` here, so all of its connections count as one address.

### Check 2: the targets

```
./run.sh performance targets
```

It takes about six minutes. For each kind of content and each encoding there are two runs: one in which the client draws and compares every pixel (10 s), and one in which it only receives (5 s). The client is the Linux instance, in the same network.

| Line | Limit |
|---|---|
| `updates/s`, drawn and compared; `zrle` and `tight`; `text`, `desktop` and `full` | **25 or more** |
| `pictures that differ`, `zrle`, `tight` and `raw` | **0** |
| All others: `video`, `jpeg`, `raw`, only received | Noted, no limit |

**Known before the run:** on 2027-01-01 `full` had 25.7 with Tight and 20.5 with ZRLE, and the rest met the limit ([results](results/C/way-e.md)). Without drawing, ZRLE had 28.5. A miss of ZRLE with `full` is therefore expected. It goes into the record as a miss, with both numbers, and the review decides what it means.

The lines `updates sent listener="plain" …` of the log give the same from the server's side, and `capture summary` what the capture delivered.

### Check 3: the pictures in real clients

```
./run.sh performance clients
```

It takes about 20 minutes: three clients, each with `full`, `video` and `still`. Each client runs on the Linux instance without a screen: the TigerVNC viewer on a screen that exists only in memory, and noVNC and Guacamole in Chromium. Their settings are those they come with, so JPEG is allowed.

For each run the content moves for 30 s while the client is connected, and then **holds its last frame**. The script takes the pixels that the client has decoded, at their own size, and compares them with that frame. Then the content goes, and the script compares the client's desktop with that of a client without loss.

| Line | Limit |
|---|---|
| `saved …-held.png` and `saved …-after.png` | Both there: the client showed the held frame, and then the desktop |
| `held frame`, `still`: `pixels that differ=` | **0** for TigerVNC and noVNC: text goes without loss, so it is as sharp as on the screen |
| `held frame`, `full` and `video`: `by more than 10 on average=` | **0**: no cell of 64×64 is from another frame |
| `desktop afterwards`: `by more than 10 on average=` | **0**: nothing of the content is left |
| Log: `encodings list=[…]` | Has 7 (Tight), and a number from −32 to −23 (a JPEG quality). Without one, that client got no JPEG: note it |
| Log: ` closing` | None |

- **What a loss looks like in numbers:** in the devcontainer, with the server's own encoders, a JPEG part was off by 2.9 on average in the worst cell with TigerVNC (quality 8) and by 5.2 with noVNC (quality 6). A cell of another frame is off by far more.
- **Guacamole draws through guacd, which packs the picture again for the browser**, and may do so with a loss. So `still` may differ there by a little, and the limit is the one of `full`. **If Guacamole misses a limit and the other two do not, note the numbers and look at its pictures**: the first run on C has to show what guacd's own loss is.
- A client that takes a desktop clock's change between the two pictures of `desktop afterwards` shows one cell that differs. Run that client again: `./run.sh performance clients novnc still`.

### Check 4: the overview

```
./run.sh performance pointer
./run.sh performance overview
```

**`pointer`.** A Notepad window is put at a known place. One client moves the pointer to the empty desktop, to the text of Notepad and to the right edge of its window, and away again. Another client takes the picture of the overview each time.

| Line | Limit |
|---|---|
| `Windows shows at …:` | `arrow`, then `text beam`, then `double arrow, left and right`: the test itself is right |
| `desktop`, `text`, `edge`: `pixels that differ=` | **More than 0**, in a box of at most 16×16: the pointer is there, at its place |
| The same lines: `shape=` | **Three different numbers** |
| `back where it was`: `pixels that differ=` | **0**: the pointer leaves no copy of itself |
| After `typed into the overview`: the report of the content | **No** line `times typed`: the overview takes no input |

`elsewhere=` counts the pointer's first place, which is empty in the later pictures, and anything else that changed.

**`overview`.** Four clients watch for 20 s, and one on the full picture draws and types for 10 s of them, with the content `text`.

| Line | Limit |
|---|---|
| `watches 1` to `4`, `between two updates`: the median | 1.0 s, within 50 ms |
| The same: the most | **1.5 s or less**. Each gets its picture every second; half a second is for a picture that is late once |
| `operates`, `updates/s` | **25 or more** |

Log: `view begins` for the listener `overview`, `view ends` after the clients have gone.

### Check 5: a slow line

```
./run.sh performance slow-line
```

A client types the time of day four times a second while `full` runs, and the window says how long each took to arrive. First without a limit, 10 s. Then through a line of 2 Mbit/s, 20 s, where one update takes about 7 s.

The line `times typed=… ms from the client to the window, median/95 %/most`, of the slow line against the one without a limit:

| | Limit |
|---|---|
| The 95% value | **At most 100 ms more** |
| The most | **Less than 1 s**, a seventh of one update |
| `broken` | 0 |
| `typed` | 70 or more of about 80, so that keys went on arriving all the time |

The times need two clocks that agree. Both instances take theirs from AWS; a difference is in both lines and cancels out. Only the way to the client is slow, as the picture goes there.

### Put back

```
./run.sh performance pictures <folder for the pictures>
./run.sh save-log <file>
grep -E ' closing|Z ERROR|input was refused' <file>
./run.sh performance end
./run.sh deploy
./run.sh stop
```

The `grep` should print nothing, or `input was refused` followed in the log by `input is accepted again`. `performance end` must name the Microsoft Basic Display Adapter with `OK`: without it `t3.medium`, to which `deploy` goes back, has no screen.

Hand the folder with the pictures to the Owner. It is not committed.

## 4. The pictures (Owner)

The scripts have judged these pictures by numbers. Two things are left to the eye, because a person sees them at once and a number does not:

| Pictures | Look for |
|---|---|
| `pointer-desktop-enlarged.png`, `pointer-text-enlarged.png`, `pointer-edge-enlarged.png` | The pointer of the overview, eight times as large: **an arrow, a text beam and a double arrow**, with their own outlines. Not a black box |
| `tigervnc-still-held.png`, `novnc-still-held.png`, `guacamole-still-held.png`, at 100% | The letters are **as sharp as those of Notepad**, with no grey haze around them |
| The other `…-held.png`, one glance each | No stripe or block that does not belong to the picture |

## 5. Check 6: Windows 11 on platform B

The machine that connects needs only the TigerVNC viewer. Everything else runs on B itself: **the client of the script is a program on B that connects to utsushi on B**, and sends what a viewer on another machine would send.

### Install

1. Set the network to **Private**. Record the machine: edition, version and build (`winver`); GPU; resolution and scaling; keyboard layout.
2. The Implementer hands over a folder with `utsushi.exe` and `utsushi-helper.exe` (artefact `utsushi-arm64` of the newest successful CI run on `main`), `rfb-measure.exe` for arm64, and the files of [tools/p5-windows11](../../tools/p5-windows11/README.md). Copy it to B.
3. Right-click **`install.cmd`** → **Run as administrator**. It asks for a test VNC password, and then twice for a password of the **throwaway account `utsushitest`**: invent one, **small letters and digits only**. It must end with a line that has `listening`, and it names the address of the machine.
4. Sign out, and sign in as `utsushitest` at the machine itself. Set the **highest resolution** of the screen.

### The script

Double-click **`C:\Users\Public\utsushi-check\check.cmd`**. It asks for the password of `utsushitest`. Then **do not touch the keyboard or the mouse** for about two minutes: the screen locks and unlocks, a UAC prompt comes and goes, Notepad opens, and text scrolls over the whole screen three times.

| Line | What the script did | Pass |
|---|---|---|
| `a` | Locked the screen. Through utsushi: a key, the password, Enter | The input was on another desktop while locked, and on `Default` afterwards |
| `b` | Asked for an elevated window. Through utsushi: Alt+Y, the key of **Yes** | An elevated process ran |
| `c` | Through utsushi: `abc`, Enter, into that elevated window | The window got `abc` |
| `d` | Opened Notepad. Through utsushi: Hankaku/Zenkaku, `nihongo`, Space, Enter, Enter | Notepad saved `日本語`: by the IME of the server |
| `e` | Through utsushi: Hankaku/Zenkaku, `abc`, Enter | `abc`: the IME is off again |
| `keys` | Asked Windows for Shift, Control, Alt and the Windows keys | None is down |
| `g` | The content `text` at the resolution that is set, 18 s, three times: ZRLE and Tight drawn and compared, Tight only received | `pictures that differ=0`. The rates are noted; they have no limit, since the target is for 1920×1080 |

Each line says `PASS` or `FAIL`. **If `a` fails, the screen stays locked:** unlock it by hand; the script has stopped. If a UAC prompt stays on the screen, answer **No** by hand.

### One look through TigerVNC

On the other machine, TigerVNC to `<address>::5900`.

| # | Do | Expected |
|---|---|---|
| f | Open [this page](https://www.rfc-editor.org/rfc/rfc6143) in Edge, full screen, and scroll with the wheel for 20 s without a break | The text follows the wheel. Note: smooth, usable, or too slow to work with |

Limit: not "too slow to work with". At the end type `abc` into Notepad from the viewer: it comes in lower case, without opening a menu.

### Remove

Sign out `utsushitest`, sign in as yourself, set the old resolution. Right-click **`remove.cmd`** → **Run as administrator**. It leaves `utsushi-p5.log` and `utsushi-p5-result.txt` in your `Downloads` folder. Hand both over.

Log for `a` and `b`: `helper desktop switched desktop=Winlogon`, then `desktop=Default`; no `input was refused` that is not followed by `input is accepted again`. For `g` and `f`: `updates sent listener="console" updates=… bytes=… longest_encoding_us=…`, the server's own numbers.

## 6. The record

```
# P5 performance tests

Platform C: instance type, graphics card, resolution … · client: instance type · date: … · utsushi from CI run …, commit …
Clients on the Linux instance: TigerVNC viewer … · Chromium … · noVNC 1.7.0 · Guacamole of ADR-020
Platform B: machine, edition, build, GPU, resolution and scaling, keyboard layout … · TigerVNC viewer … on …

Check 1: wrong password … · seconds until the picture … · sessions … of 4 · times typed … broken … · log: failed … delayed … authenticated … taken away or refused …

| Check 2, updates/s, drawn (only received) | text | desktop | full | video |
|---|---|---|---|---|
| ZRLE | | | | |
| Tight | | | | |
| Tight with JPEG | | | | |
| Raw | | | | |

Pictures that differ: ZRLE … Tight … Raw …

| Check 3 | full: cells off by more than 10, largest average | video | still: pixels that differ | desktop afterwards | JPEG in the log | Owner: sharp, nothing wrong |
|---|---|---|---|---|---|---|
| TigerVNC | | | | | | |
| noVNC | | | | | | |
| Guacamole | | | | | | |

Check 4, pointer: Windows shows … · desktop: pixels … box … shape … · text: … · edge: … · back: … · typed into the overview: … · Owner, the three shapes: …
Check 4, between two updates, median/95 %/most, for each of the four: … · the one that operates: … updates/s
Check 5, ms from the client to the window, median/95 %/most: without a limit … · at 2 Mbit/s … · broken …
Check 6: a … b … c … d … e … keys … · g, ZRLE: … updates/s, differ … · Tight: … · Tight, only received: … · f (Owner): …

Notes (anything unusual):
```

## 7. What this plan leaves out

- **The checks of P2 to P4 again** (several sessions, monitors, the clipboard, Ctrl+Alt+Del, `exclusive`). P5 changed how pictures are sent, and not these. The tests in CI cover them.
- **An RDP session**: its capture gives the same kind of frames. Its speed on C was measured in stage 1.
- **Other pixel formats** (8 and 16 bits, big-endian): proved (E-2, E-4), and tested over TCP with a decoder of our own. The three real clients ask for 32 bits.
- **A client without a pointer of its own on a listener that is not view only**: the picture is drawn by the same code as in check 4, and the choice is proved and tested over TCP.
- **More than one client at full size**, in numbers: measured in stage 5 with three ([results](results/C/way-e.md)); there is no target for it.
- **Check 2 on Windows 11**: the target is for C. Line `g` and step f of check 6 show whether the highest resolution is usable.
- **A slow line with a real client**: the server sees only how fast the data is taken, and the script gives it that.

**What the scripts do not see**, and what stands for it:

| Not seen | Instead |
|---|---|
| The browser of a person: Edge on Windows | Chromium, which has the same engine, on Linux |
| The Windows build of the TigerVNC viewer | Its Linux build, from the same source, on C; the Windows build in step f on B |
| A wrong part that is there only while the picture moves, and gone in the held frame | Every pixel changes with each frame, so such a part is replaced at once. Check 2 compares every picture while it moves, with our own decoder |
| Whether the pointer's shape is the right one | The three shapes differ, and Windows names them; the Owner looks at the three pictures |
| A click on **Yes** of the UAC prompt with the pointer | The key Alt+Y goes the same way into the same desktop. P4 clicked it on C |
| The network between two machines, on B | Step f. The rates of `g` are from one machine that runs both programs, so they may be lower than from another machine; the log has the server's own times |
| A real machine with Windows 11 for x64 | Platform A is not at hand. x64 runs on C, Windows 11 on B |
| What the input method of the viewer's machine does | Nothing: it belongs to the client |
