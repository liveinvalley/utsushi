# P5 performance test procedure

For stage 7 of the [P5 instruction](../instructions/p5.md). Checks 1 to 5 run on platform C (Windows Server 2025 on EC2, with a graphics card), check 6 on a Windows 11 machine.

If a step does not work as written, note what happened and go on.

## Test plan

The checks have the numbers of stage 7. **✓ is for the Owner. S is run by the Implementer with a script.**

| # | Check | Where | Who | What it adds |
|---|---|---|---|---|
| 1 | Log in with each real client; one wrong password; four Guacamole sessions at once | C | ✓ | Real clients against the limits for connections that have not logged in, which only Guacamole has met, with one connection |
| 2 | The targets, and video | C | S | The exit criterion, in numbers |
| 3 | The pictures, by eye, in Guacamole, TigerVNC and noVNC | C | ✓ | Real decoders. The script unpacks with the same kind of code that the tests use |
| 4 | The overview beside a client that operates | C | ✓, numbers S | The drawn pointer with the real shapes of Windows; the work of five clients at once |
| 5 | Typing on a line of 2 Mbit/s | C | S | That input does not wait behind the picture |
| 6 | Lock, UAC, the IME, and scrolling at the highest resolution | B or A | ✓ | Windows 11 on a real machine with the helper's rights since P4, and the slowness that P1 found at 2880×1800 |

**Pass, for every check:**

- you see the effect named, or the numbers meet the limit named;
- nothing stays pressed: at the end of a check by hand, type `abc` into Notepad from the client, and it comes in lower case, without opening a menu;
- the log has no `closing` line for the connection. (`closed` is the normal end of a connection.)

**Stop and send the log if the lock screen or the UAC prompt takes no input** (check 6), **or if a wrong part stays in the picture** (check 3). For the latter take a screenshot first, and do not reconnect before it: a new connection gets a whole new picture.

## 1. Before you start

- **VNC is not encrypted.** On C everything goes through an encrypted tunnel of AWS. For check 6 use a home network and the throwaway account of section 4.
- **Client device**: the Windows PC of the earlier tests, with the TigerVNC viewer and Edge. The stack has its own Guacamole and noVNC.
- **Note only the time at the start of each check and what you see.** The rest is read from the log afterwards. The times in the log are UTC.

The content is a program of the repository, [rfb-measure](../../tools/rfb-measure/README.md). It covers the screen with pictures in which every pixel changes 60 times a second: `text` (a page of text and one of source code that scroll), `desktop` and `full` (windows, and a wallpaper with menus, that scroll) and `video` (like a photo that moves).

## 2. Platform C: prepare

**Done by the Implementer**, in the devcontainer. The stack costs about 1 USD an hour while it runs with the graphics card.

`<folder>` has `utsushi.exe` and `utsushi-helper.exe` of the newest successful CI run on `main` (artefact `utsushi-x64`; note the number), `rfb-measure.exe` cross-built by `scripts/xbuild.sh`, and `rfb-measure` for `x86_64-unknown-linux-gnu`.

```
cd tools/p4-ec2
./run.sh deploy gpu
./run.sh start
./run.sh guacamole ../../handover/p4-stage-6/guacamole-remote-ime-0.1.0.jar
./run.sh performance start <folder>
./run.sh passwords
```

- A new stack also needs `windows`, `novnc`, a larger disk and `gpu-driver`, in this order before `performance start` ([README](../../tools/p4-ec2/README.md)).
- `guacamole` is needed once, for the connections `utsushi, wrong password` and `utsushi overview`.
- `performance start` must end with **five** `listening` lines. It sets the log to `debug`, leaves the card the only screen, and adds the listener `overview`: a third of the size, one picture a second, view only.

Leave these running, each in a terminal of its own:

| Command | On the client device |
|---|---|
| `./run.sh forward` | `http://localhost:18080/guacamole/`, user `owner` |
| `./run.sh forward novnc` | `http://localhost:16080/vnc.html` |
| `./run.sh forward vnc` | TigerVNC to `localhost::15900` |

If a port does not answer, add it in the **Ports** panel of VS Code.

## 3. Platform C: the checks

Check 1 comes first. It signs `tester` in, which all others need.

### Check 1: each real client logs in

1. Guacamole: open the connection **`utsushi, wrong password`**. It must be refused. Close it at once, as Guacamole may try again by itself.
2. Within a minute open the connection `utsushi`. **Note about how many seconds it takes** until the picture comes: after a wrong password the next login from the same address waits, 1 s the first time and up to 30 s after several.
3. Sign in as `tester`, and leave the session open.
4. Open `utsushi` in **three more tabs** of the browser, as fast as you can. All four show the same picture. Type a letter into Notepad in each of them: it appears in all.
5. Close three of the tabs. Connect TigerVNC, then noVNC, and type a letter in each.

Log: `authentication failed`, then `delaying the challenge after failed authentications delay_ms=…`, then `authenticated`; five more `authenticated` in steps 4 and 5; **no** line `closed: it had not authenticated, and newer connections needed its place`, and none with `refused`. guacd is not in `trusted_sources` here, so all of its connections count as one address.

### Check 2: the targets (S)

Nobody else may be connected, so close the viewers first.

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

### Check 3: the pictures, by eye

For each of Guacamole (`utsushi`), TigerVNC and noVNC, **one after the other**, with that client alone connected:

1. In the devcontainer `./run.sh performance show full 40`. The content scrolls. Watch for 20 s: no stripe, block or wrong colour **that stays while the rest moves on**. A line across the picture where two frames meet is no fault.
2. Wait until it ends by itself. The desktop comes back. **No part of the moving picture may be left.**
3. `./run.sh performance show video 40`: the same. This is what goes as JPEG.
4. `./run.sh performance show still 40`: a page of text that stands still, only a small mark at its edge changes. At 100% zoom its letters must be **as sharp as those of Notepad**, with no grey haze around them.

With TigerVNC leave the setting **Allow JPEG compression** on. With noVNC leave the quality as it is.

Log: for each client one line `encodings list=[…]`. Tight is 7 and comes first for all three, and a quality level is among the numbers −32 to −23. If there is none, that client got no JPEG: note it, since step 4 then shows nothing about JPEG.

### Check 4: the overview

**By eye.**

1. Two windows of the browser side by side: the Guacamole connections `utsushi` and **`utsushi overview`**. The second is a third of the size and follows once a second.
2. In `utsushi` move the pointer slowly over the empty desktop, then over text in Notepad, then over the edge of its window. In the overview **the pointer is there, follows with each new picture, and changes its shape**: arrow, text beam, double arrow. It is no black box, and it leaves no copy of itself behind.
3. Type and drag a window in `utsushi` for some seconds. It feels no slower than without the overview.
4. Click and type in the overview: **nothing happens** in the session.

Log: `view begins` for the listener `overview`, `view ends` after its window is closed.

**In numbers (S).** Nobody else may be connected.

```
./run.sh performance overview
```

Four clients watch for 20 s, and one on the full picture draws and types for 10 s of them, with the content `text`.

| Line | Limit |
|---|---|
| `watches 1` to `4`, `between two updates`: the median | 1.0 s, within 50 ms |
| The same: the most | **1.5 s or less**. Each gets its picture every second; half a second is for a picture that is late once |
| `operates`, `updates/s` | **25 or more** |

### Check 5: a slow line (S)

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

### Put back (Implementer)

```
./run.sh save-log <file>
grep -E ' closing|Z ERROR|input was refused' <file>
./run.sh performance end
./run.sh deploy
./run.sh stop
```

The `grep` should print nothing, or `input was refused` followed in the log by `input is accepted again`. `performance end` must name the Microsoft Basic Display Adapter with `OK`: without it `t3.medium`, to which `deploy` goes back, has no screen.

## 4. Check 6: Windows 11

**Platform B is better**: there P1 saw the slow picture at 2880×1800. A will do if B is not at hand; its highest resolution goes into the record.

### Install

1. Steps 1 to 4 of the [P3 procedure, section 1](../p3/session-test-procedure.md#1-install-on-b-and-a), with the newest successful CI run on `main`, and `utsushi-arm64` for B or `utsushi-x64` for A. Remote Desktop is not needed. Copy `rfb-measure.exe` for that machine to `Downloads` too; the Implementer hands it over.
2. In the same Command Prompt as administrator:

   ```
   > C:\ProgramData\utsushi\utsushi.toml (
   echo [[listener]]
   echo name = 'console'
   echo bind = '0.0.0.0:5900'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['console']
   )
   sc.exe create utsushi binPath= "\"C:\Program Files\utsushi\utsushi.exe\" service --config C:\ProgramData\utsushi\utsushi.toml --log C:\ProgramData\utsushi\utsushi.log" start= demand
   netsh advfirewall firewall add rule name="utsushi P5" dir=in action=allow protocol=TCP localport=5900 profile=private program="C:\Program Files\utsushi\utsushi.exe"
   sc.exe start utsushi
   copy "%USERPROFILE%\Downloads\rfb-measure.exe" C:\Users\Public\
   net user utsushitest * /add
   net localgroup Administrators utsushitest /add
   ipconfig
   ```

   `net user` asks for the password of the **throwaway account** `utsushitest`. Invent one, with letters and digits only. On a Windows in another language the group `Administrators` may have another name.
3. At the machine itself sign out, and sign in as `utsushitest`. Set the **highest resolution** of the screen.
4. TigerVNC on the client device to `<ip>::5900`.

### The steps, all in the viewer

| # | Do | Expected |
|---|---|---|
| a | Start → the account picture → **Lock**. Then press a key, type the password, Enter | The lock screen appears, takes the keys, and the desktop comes back |
| b | Start, type `cmd`, right-click Command Prompt → **Run as administrator**. Click **Yes** | The prompt appears, and **Yes** works with one click |
| c | Click into the new window, type `whoami`, Enter. Close it | `…\utsushitest`: input reaches an elevated window |
| d | Notepad, the Japanese input language. Press Hankaku/Zenkaku, then `nihongo`, Space, Enter, Enter | `日本語`, by the IME of the server |
| e | Hankaku/Zenkaku, `abc`, Enter | `abc`: the IME is off |
| f | Open [this page](https://www.rfc-editor.org/rfc/rfc6143) in Edge, full screen, and scroll with the wheel for 20 s without a break | The text follows the wheel. Note: smooth, usable, or too slow to work with |
| g | In a Command Prompt `C:\Users\Public\rfb-measure.exe show --content text --size <width>x<height> --seconds 30`, with the resolution set | The text scrolls over the whole screen. When it ends, nothing of it is left |

For step b an administrator has only to click **Yes**; on C the prompt asked for a password. If the client's own IME reacts in step d, note it, and go on if the server gets the keys.

Limit for f: not "too slow to work with". Steps f and g have no limit in numbers, since the target is for 1920×1080. The log gives the numbers: `updates sent listener="console" updates=… bytes=… longest_encoding_us=…`.

Log for a and b: `helper desktop switched desktop=Winlogon`, then `desktop=Default`; no `input was refused` that is not followed by `input is accepted again`.

### Remove

Sign out `utsushitest`, sign in as yourself, set the old resolution. In a Command Prompt as administrator:

```
sc.exe stop utsushi
timeout /t 5
copy /y C:\ProgramData\utsushi\utsushi.log "%USERPROFILE%\Downloads\utsushi-p5.log"
sc.exe delete utsushi
netsh advfirewall firewall delete rule name="utsushi P5"
rmdir /s /q C:\ProgramData\utsushi
rmdir /s /q "C:\Program Files\utsushi"
del C:\Users\Public\rfb-measure.exe
net user utsushitest /delete
```

The folder of `utsushitest` stays in `C:\Users`. Settings → System → About → **Advanced system settings** → User Profiles removes it.

Hand over the log and the table below.

## 5. The record

```
# P5 performance tests

Platform C: instance type, graphics card, resolution … · client: instance type · date: … · utsushi from CI run …, commit …
Platform B/A: machine, edition, build, GPU, resolution and scaling, keyboard layout …
Client device: OS, Edge …; TigerVNC viewer …; noVNC 1.7.0

| # | Check | Time | Seen | Nothing pressed, no `closing` | Notes |
|---|---|---|---|---|---|
| 1 | Wrong password, then the right one | | refused: yes/no · seconds until the picture: | | |
| 1 | Four Guacamole tabs; TigerVNC; noVNC | | letters in all: yes/no | | |
| 3 | Guacamole | | full: · video: · still sharp: | | JPEG in the log: yes/no |
| 3 | TigerVNC | | full: · video: · still sharp: | | JPEG in the log: yes/no |
| 3 | noVNC | | full: · video: · still sharp: | | JPEG in the log: yes/no |
| 4 | Overview, by eye | | pointer there: · moves: · shapes: · takes no input: | | |
| 6 | Windows 11 | | a: b: c: d: e: f: g: | | client's IME reacted: yes/no |

| Check 2, updates/s, drawn (only received) | text | desktop | full | video |
|---|---|---|---|---|
| ZRLE | | | | |
| Tight | | | | |
| Tight with JPEG | | | | |
| Raw | | | | |

Pictures that differ: ZRLE … Tight … Raw …
Check 4, between two updates, median/95 %/most, for each of the four: … · the one that operates: … updates/s
Check 5, ms from the client to the window, median/95 %/most: without a limit … · at 2 Mbit/s … · broken …

Notes (anything unusual):
```

## 6. What this plan leaves out

- **The checks of P2 to P4 again** (several sessions, monitors, the clipboard, Ctrl+Alt+Del, `exclusive`). P5 changed how pictures are sent, and not these. The tests in CI cover them, and every check here uses the console session with a real client.
- **An RDP session**: its capture gives the same kind of frames. Its speed on C was measured in stage 1.
- **Other pixel formats** (8 and 16 bits, big-endian): proved (E-2, E-4), and tested over TCP with a decoder of our own. The three real clients ask for 32 bits.
- **A client without a pointer of its own on a listener that is not view only**: the picture is drawn by the same code as in check 4, and the choice is proved and tested over TCP.
- **More than one client at full size**, in numbers: measured in stage 5 with three ([results](results/C/way-e.md)); there is no target for it.
- **Check 2 on Windows 11**: the target is for C. Steps f and g of check 6 show whether the highest resolution is usable.
- **A slow line with a real client**: the server sees only how fast the data is taken, and the script gives it that.
