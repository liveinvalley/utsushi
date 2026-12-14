# P1 client test procedure

For the Owner, stage 6 of the [P1 instruction](../instructions/p1.md). It runs on platform A (Windows 11 Pro x64) and platform B (Windows 11 arm64), in the console session, signed in as yourself. A is the Pro x64 machine that will also run the RDP part of the P0 procedure (the Home PC of P0 is not available, Owner, 2026-12-14).

So far only the CI check has run. On the GitHub runners `utsushi-solo` started, the test client received a frame, and the pointer moved. If a step does not work as written, note what happened and go on.

## Test plan (Owner decision, 2026-12-14)

The tests check the **server**. The clients are examples of independently written RFB implementations, not the subject. A check runs with a second client only in two cases: where the server takes a different path depending on what the client sends, or where a second, independently written reader of the server's output adds something. A check runs on both platforms only where the result depends on the machine. Everything else runs once, with TigerVNC.

- **Keyboard: two server paths.** A key arrives either as a QEMU Extended Key Event or as a keysym, and the two take different paths in the server:
  - an Extended Key Event uses the scancode;
  - a keysym goes through the table, through `VkKeyScanExW` while Ctrl, Alt or Win is held, or through `KEYEVENTF_UNICODE`.

  Guacamole sends keysyms only. TigerVNC and noVNC may send Extended Key Events. So check 4 runs with TigerVNC and with Guacamole. noVNC types once under the key log, which shows the path of every key (`key` or `extended key`). If noVNC takes no path that TigerVNC did not, it adds nothing.
- **Output: a second reader.** A lenient client may draw an update that the server built wrongly. So Guacamole watches checks 2 and 5 next to TigerVNC. Its RFB side is guacd (libvncclient, written in C), independent of TigerVNC (C++).
- **Platform.** Some results depend on the machine:
  - capture (DXGI on the machine's GPU and driver);
  - pointer coordinates (resolution and scaling);
  - the server's keyboard layout.

  So checks 2, 3 and 5 run on A and B. Check 4 runs on A only if A's keyboard layout differs from B's. The rest is the same code on both machines, and CI tests it on both architectures; it runs on B only:
  - check 1, password and delay;
  - check 6, several connections, and releasing what a closing connection held;
  - check 7, the record of what each client negotiates.
- **Not covered by any real client.** These rest on CI (`crates/utsushi/tests/net.rs`, x64 and arm64) and the proofs alone:
  - protocol versions 3.3 and 3.7;
  - 16-bit and big-endian pixel formats;
  - clients that do not list DesktopSize, Cursor or CopyRect.

  Check 7 records what the clients actually negotiate, so the results can state this from data.

This replaces "for each client" in stage 6 of the P1 instruction and the stage 6 go/no-go wording "for all three clients on A and B". Stage 7 reviews it.

| # | Check | B | A |
|---|---|---|---|
| 1 | Password and delay | TigerVNC | — |
| 2 | Picture | TigerVNC; Guacamole watching | TigerVNC; Guacamole watching |
| 3 | Pointer | TigerVNC | TigerVNC |
| 4 | Keyboard | TigerVNC, Guacamole, noVNC, under the key log (section 7) | only if A's layout differs: TigerVNC, Guacamole |
| 5 | Resolution change | TigerVNC and Guacamole at once | TigerVNC and Guacamole at once |
| 6 | Three connections; no stuck key or button | three TigerVNC viewers | — |
| 7 | Negotiation record; 8-bit colour | TigerVNC (full and low colour), Guacamole, noVNC | — |
| 8 | Keysym measurement | Guacamole, JIS and US layout (section 7) | — |

Do B first, then A.

## 0. Before you start

- The VNC clients run on **another device** on the same network (the "client device"). A viewer on the tested machine itself would show itself endlessly. The steps assume a Windows client device; noVNC and Guacamole run there in Docker.
- VNC is not encrypted: what you type travels in clear text over the network. Use a home network and a test password, and type nothing secret.
- Section 7 writes every key you press into a log. Delete that log afterwards.
- The executable is unsigned. If Smart App Control blocks it, note that and stop on that machine; do not switch Smart App Control off.
- `utsushi-solo` runs as you, so it cannot show or control the UAC prompt or the lock screen (that needs LocalSystem, which arrives in P2). Do not test them.

## 1. Client device (once)

1. **Docker.** Install Docker Desktop or Rancher Desktop.
   - With Rancher Desktop:
     - set Preferences → Container Engine to **dockerd (moby)**; with containerd, `docker compose` does not work;
     - switch Kubernetes off;
     - quit Docker Desktop if it is installed.
   - `docker context ls` must mark `rancher-desktop` or `default`.
2. **Compose folder.** Copy the folder `tools/client-test` of the repository to `C:\tools\client-test`. In that folder:

   ```
   copy .env.example .env
   copy home\user-mapping.example.xml home\user-mapping.xml
   ```

   In `home\user-mapping.xml` replace `GUAC_PASSWORD` (your choice, for logging in to Guacamole) and `VNC_PASSWORD` (the test password). `TESTED_IP` is set per machine (section 3).
3. **Images.** On some networks the connection to Docker Hub stalls now and then ("context deadline exceeded"). Fetch the images one at a time, each until it succeeds, in **PowerShell**:

   ```
   cd C:\tools\client-test
   do { docker pull guacamole/guacd:1.6.0@sha256:8974eaa9ba32f713daf311e7cc8cd7e4cdfba1edea39eed75524e78ef4b08f4f } until ($LASTEXITCODE -eq 0)
   do { docker pull guacamole/guacamole:1.6.0@sha256:f344085e618bb05e22b964b0208dbd06d3468275bac70206f93805245e067b40 } until ($LASTEXITCODE -eq 0)
   do { docker pull python:3.13-slim@sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7 } until ($LASTEXITCODE -eq 0)
   do { docker compose build } until ($LASTEXITCODE -eq 0)
   ```

4. **TigerVNC viewer.** Download `vncviewer64-1.16.2.exe` from the TigerVNC download page linked on <https://tigervnc.org> (SourceForge, folder `stable/1.16.2`). It is the stand-alone viewer and needs no installation. It has no scaling: a large remote screen is shown with scroll bars.
5. Record in the results:
   - the client device's OS and keyboard layout;
   - the browser and its version (`edge://version` or `chrome://version`);
   - the version of Docker Desktop or Rancher Desktop;
   - the version of the TigerVNC viewer.

## 2. Install on the tested machine

1. Set the network to **Private**: Settings → Network & internet → the connection → Network profile type → Private network. With Public, the firewall rule of step 4 does not apply and no client connects.
2. Record the machine:
   - edition, version and build (`winver`);
   - the GPU (Task Manager → Performance);
   - resolution and scaling (Settings → System → Display);
   - keyboard layout (Settings → Time & language → Language & region → the language's options → Keyboard layout).
3. Download `utsushi-solo` for the machine's architecture (CI artefacts `utsushi-solo-x64` and `utsushi-solo-arm64` of the newest successful run on `main`, for example `gh run download <run id> --name utsushi-solo-arm64 --dir solo-arm64` in the devcontainer). Copy `utsushi-solo.exe` to the `Downloads` folder of the tested machine. Open **Command Prompt** (not as administrator). Paste the commands below, with `test1234` replaced by a test password of up to 8 characters. Put no space before `>`: a space would become part of the password.

   ```
   mkdir "%USERPROFILE%\utsushi-solo"
   cd /d "%USERPROFILE%\utsushi-solo"
   copy "%USERPROFILE%\Downloads\utsushi-solo.exe" .
   echo test1234>password.txt
   ```

4. In a second Command Prompt **as administrator** (if you elevate with another account, replace `%USERPROFILE%` with your own profile folder):

   ```
   netsh advfirewall firewall add rule name="utsushi-solo P1" dir=in action=allow protocol=TCP localport=5900 profile=private program="%USERPROFILE%\utsushi-solo\utsushi-solo.exe"
   ```

   The output must be `Ok.`.
5. `ipconfig`: the `IPv4 Address` of the adapter in use. Below it is written `<ip>`.

## 3. Point the client device at the tested machine

In `C:\tools\client-test`, set **both**:

- `TESTED_IP=<ip>` in `.env`;
- `<param name="hostname">` in `home\user-mapping.xml` (`.env` does not reach this file).

Then `docker compose up -d`. A change to `user-mapping.xml` applies at the next Guacamole login: log out and in again.

## 4. Start the server

In the first Command Prompt, with `<P>` `A` or `B`:

```
utsushi-solo.exe --bind 0.0.0.0:5900 --password-file password.txt --log solo-<P>.log
```

It prints:

- a warning that VNC traffic is not encrypted (expected);
- `capture back end backend="dxgi"`;
- `listening`.

Then every 10 s it prints a line `last 10 s` with `frames`, `dirty_rects`, `move_rects` and `clients`. Every connection logs `connected` and, when it ends, `closed`; a connection the server ends logs `closing` with a reason. Leave the window open.

Connect once with each client to make sure they reach the server, then disconnect:

- **TigerVNC**: `<ip>::5900` (two colons: a port, not a display number), default options.
- **Guacamole**: `http://localhost:8080/guacamole/`, log in as `owner`, choose `utsushi-solo`.
- **noVNC** (B only): `http://localhost:6080/vnc.html`, *Connect*.

If none connects, check step 2.1 (Private), step 2.4 (`Ok.`) and the `--bind`. If only Guacamole fails, check the hostname in `user-mapping.xml`. `docker compose logs guacd --tail 20` shows why.

## 5. Checks 1 to 6

Open a new **Notepad** on the tested machine before each check that types.

**Check 1: password and delay (B, TigerVNC).**

1. Connect with a wrong password five times, as fast as you can. After the *n*-th failure the server delays the next connection by 1, 2, 4, 8, 16 s, counted from that failure. By hand the first two or three delays are over before you reconnect, so you feel the wait only from the fourth or fifth attempt.
2. Connect with the right password. The desktop appears, after the rest of the delay if one is left.

Pass:

- the client reports each failure;
- the log shows `authentication failed` five times, then `delaying the challenge after failed authentications` with `delay_ms` for every attempt that came within its delay, then `authenticated`;
- the waits match `delay_ms`.

Record the `delay_ms` values.

**Check 2: picture (A and B; TigerVNC, Guacamole watching).**

1. Connect TigerVNC and Guacamole at once, side by side, and note the time.
2. From TigerVNC, open a window, drag it around for 5 s, scroll a long web page for 5 s, and play a video for 10 s.

Pass:

- **both** clients follow, without lasting garbage (short tearing while dragging is fine);
- the `last 10 s` lines of that minute show frames.

Copy those lines into the results. `move_rects` above 0 means that desktop duplication reported moves, which reach the clients as CopyRect. A picture that is wrong in one client and right in the other is a result: note which.

**Check 3: pointer (A and B; TigerVNC).**

1. Click on the desktop.
2. Double-click a desktop icon.
3. Right-click the desktop (a menu appears).
4. Drag a window.
5. Scroll a long page with the wheel, up and down.
6. Move the pointer over Notepad's text area.

Pass:

- each action happens on the tested machine (that is the server's injection);
- the pointer in TigerVNC becomes the I-beam over Notepad (the server's cursor shape).

**Check 4: keyboard (B in section 7; A only if A's keyboard layout differs from B's, with TigerVNC and Guacamole).**

Switch the IME of the client device off. On the tested machine, leave it as you normally use it and note its state. Click into Notepad through the client and type:

1. `Hello, World! 123`, Enter
2. `!"#$%&'()=~|{}*+<>?_`, Enter
3. `@[];:,./\`, Enter

Then save with Ctrl+S, from the client, as `check4-<P>-tiger.txt` (`-guac`, `-novnc`) in Documents. Then try:

- BackSpace;
- the four arrow keys;
- Ctrl+A, Ctrl+C, move to the end, Ctrl+V (the text doubles).

Pass: the saved file holds what you typed, and BackSpace, the arrows and Ctrl+A/C/V work. What arrived is in the file; do not copy it by hand.

**Check 5: resolution change (A and B; TigerVNC and Guacamole at once).** Connect both. On the tested machine choose another resolution (Settings → System → Display → Display resolution → *Keep changes*), watch, then put it back.

| Client | Server log | Result |
|---|---|---|
| shows the new size correctly and stays connected | no `closing` for it | pass: the server sent DesktopSize and the client accepted it |
| disconnected | `closing` with `reason=frame size changed and the client did not list DesktopSize` | pass: the client did not list DesktopSize, and the server closed as specified |
| disconnected | no such `closing` | **server fault** |
| stays connected, but the picture is wrong or keeps the old size | — | **fault, server or client**: note what you saw |

**Check 6: three connections, no stuck key or button (B; three TigerVNC viewers).**

1. Start the viewer three times and connect all three. Click into Notepad and type `one` from the first, `two` from the second, `three` from the third. All three must arrive.
2. In the first viewer **hold Shift**, and while holding it close that viewer's window with the mouse. Then type `abc` from the second viewer: it must arrive in lower case. If it arrives as `ABC`, Shift is stuck: note it, and press and release Shift on the tested machine.
3. In a Command Prompt on the client device, enter the command below (the image name is that of the viewer you downloaded). Within the 10 s, press and **hold the left button** on the desktop in a viewer, and keep holding until the viewers disappear.

   ```
   timeout /t 10 & taskkill /f /im vncviewer64-1.16.2.exe
   ```

4. Connect a viewer again and click on the desktop: a normal click, with no selection rectangle that follows the pointer.

Pass:

- as above;
- the log shows `closed` for every viewer;
- the closing of a viewer that held a key or button changed nothing on the tested machine.

Stop the server with Ctrl+C. Keep `solo-<P>.log`; it contains no typed text.

## 6. Check 7: negotiation record and 8-bit colour (B)

At the debug level the server logs what each client chose. It also logs a line for every update, so run this on its own, briefly:

```
set UTSUSHI_LOG=debug
utsushi-solo.exe --bind 0.0.0.0:5900 --password-file password.txt --log negotiate-B.log
```

Connect, wait about 10 s, and disconnect, in turn with:

1. TigerVNC, default options.
2. TigerVNC with low colour:
   - Options → Compression;
   - untick *Auto select*;
   - Colour level *Low*; if the labels differ, note what you chose.

   During this connection, drag a window. Pass: the picture is right in coarse colours and follows.
3. Guacamole.
4. noVNC.

Stop the server, then reset the level:

```
set UTSUSHI_LOG=
```

Type nothing during this run. The log has a `pixel format` and an `encodings` line for every connection: what each client actually uses. This is what the "not covered" list in the test plan is checked against.

## 7. Check 4 on B and the keysym measurement, under the key log (B)

The key log records the path of every key: `key … keysym=…` (keysym path) or `extended key … scancode=…` (Extended Key Event path). Each connection has its own `id`.

```
utsushi-solo.exe --bind 0.0.0.0:5900 --password-file password.txt --log-keys --log keys.log
```

It prints a warning that the log contains typed text. Then, one client at a time, each with a new Notepad:

1. **TigerVNC**: check 4 (save `check4-B-tiger.txt`). Then press these keys once each: Hankaku/Zenkaku, Henkan, Muhenkan, Katakana/Hiragana, Eisu. If the IME of the tested machine turns on, click its indicator back to `A`.
2. **noVNC**: the same (save `check4-B-novnc.txt`).
3. **Guacamole**: check 4 (save `check4-B-guac.txt`). Then press, in a new line and once each, the keys of the JIS list below, in this order. If you press a wrong key, do not repeat it: note its number and go on.

   JIS keyboard, client input Japanese with the IME off (38 keys):
   1. Hankaku/Zenkaku
   2. Henkan
   3. Muhenkan
   4. Katakana/Hiragana
   5. Eisu (the Caps Lock key alone)
   6. Yen
   7. Ro (left of right Shift)
   8. to 16. Shift+1 to Shift+9
   17. Shift+`-`
   18. Shift+`^`
   19. Shift+Yen
   20. to 29. `-` `^` `@` `[` `;` `:` `]` `,` `.` `/`
   30. to 38. Shift with `@` `[` `;` `:` `]` `,` `.` `/` Ro

4. **Guacamole, US layout.** There is no US keyboard, so use the JIS keyboard with the US layout:
   - add English (United States) on the client device once: Settings → Time & language → Language & region → *Add a language*;
   - switch the input with Win+Space to *ENG US*;
   - reload the Guacamole page;
   - type the characters below in this order, aiming at the character, in a new line. The key in brackets is where it lies on the JIS keyboard.

   Record this as "JIS keyboard, US layout". Switch back with Win+Space afterwards. The 32 characters:
   1. `` ` `` (Hankaku/Zenkaku)
   2. `-`
   3. `=` (`^`)
   4. `[` (`@`)
   5. `]` (`[`)
   6. `\` (`]`)
   7. `;`
   8. `'` (`:`)
   9. `,`
   10. `.`
   11. `/`
   12. `~` (Shift+Hankaku/Zenkaku)
   13. to 22. Shift+1 to Shift+0: `!@#$%^&*()`
   23. `_` (Shift+`-`)
   24. `+` (Shift+`^`)
   25. `{` (Shift+`@`)
   26. `}` (Shift+`[`)
   27. `|` (Shift+`]`)
   28. `:` (Shift+`;`)
   29. `"` (Shift+`:`)
   30. `<` (Shift+`,`)
   31. `>` (Shift+`.`)
   32. `?` (Shift+`/`)

5. Stop the server. Hand over `keys.log` with the numbers you noted. The Implementer writes `docs/p1/keysyms.md` from it. Then delete it: `del keys.log`.

## 8. Clean up

On the tested machine, in an administrator Command Prompt:

```
netsh advfirewall firewall delete rule name="utsushi-solo P1"
```

Then delete `password.txt`. On the client device, after both platforms, in `C:\tools\client-test`:

- `docker compose down`;
- delete `.env` and `home\user-mapping.xml`.

## 9. Results

Hand over, per platform:

- the results below;
- `solo-<P>.log`;
- the `check4-<P>-*.txt` files.

For B also hand over `negotiate-B.log`, and `keys.log` (then delete it). The Implementer puts them into `docs/p1/results/<P>/`; the key log goes into `docs/p1/keysyms.md` only.

```
# P1 client tests, platform <A or B>

Machine: … (edition, build, x64/arm64, GPU, resolution and scaling, keyboard layout, IME) · date: … · utsushi-solo from CI run …
Client device: OS, keyboard layout, browser and version, Docker or Rancher Desktop version
Clients: TigerVNC viewer …; noVNC 1.7.0 (websockify 0.13.0); Guacamole 1.6.0 (guacd 1.6.0)
Test plan: Owner decision 2026-12-14 (client-test-procedure.md)

| # | Check | Clients | Result | Server log |
|---|---|---|---|---|
| 1 | Password and delay | TigerVNC | | delay_ms … |
| 2 | Picture | TigerVNC, Guacamole | | last 10 s below |
| 3 | Pointer, I-beam | TigerVNC | | — |
| 4 | Keyboard | … | | files check4-* |
| 5 | Resolution change | TigerVNC, Guacamole | | closing lines |
| 6 | Three connections, no stuck key or button | TigerVNC ×3 | | closed lines |
| 7 | Negotiation, low colour | all | | negotiate-B.log |

Check 2, `last 10 s` lines:

    …

Notes (anything unusual, errors in the server window):
```
