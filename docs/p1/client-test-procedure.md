# P1 client test procedure

For the Owner, stage 6 of the [P1 instruction](../instructions/p1.md). Do sections 1 to 8 on platform A (Windows 11 x64) and platform B (Windows 11 arm64), in the console session, signed in as yourself. Platform A may be the Windows 11 Home PC: P1 needs no RDP.

Only the CI check has been run so far: on the GitHub runners `utsushi-solo` started, the test client received a frame and moved the pointer. No real VNC client has been tried. If a step does not work as written, note what happened and go on.

## 0. Before you start

- The VNC clients run on **another device** on the same network (the "client device"). A viewer on the tested machine itself would show itself endlessly.
- VNC is not encrypted: what you type travels in clear text over the network. Use a home network, a test password, and type nothing secret during the tests.
- Section 7 (keysyms) writes every key you press into the log. Delete that log afterwards (section 8).
- The executable is unsigned. If Smart App Control blocks it, note that and stop on that machine; do not switch Smart App Control off.
- `utsushi-solo` runs as you, so it cannot show or control the UAC prompt or the lock screen (they need LocalSystem, which arrives in P2). Do not test them.
- Set the network of the tested machine to **Private** (Settings → Network & internet → the connection → Private network).

## 1. Install

1. Download `utsushi-solo`, for example in the devcontainer. Use the newest successful CI run on `main`:

   ```
   gh run list --workflow CI --branch main --limit 3
   gh run download <run id> --name utsushi-solo-x64 --dir solo-x64
   gh run download <run id> --name utsushi-solo-arm64 --dir solo-arm64
   ```

2. Copy the `utsushi-solo.exe` for the machine's architecture to the `Downloads` folder of the tested machine.
3. Open **Command Prompt** (not as administrator). Paste, replacing `test1234` with a test password of up to 8 characters:

   ```
   mkdir "%USERPROFILE%\utsushi-solo"
   cd /d "%USERPROFILE%\utsushi-solo"
   copy "%USERPROFILE%\Downloads\utsushi-solo.exe" .
   echo test1234>password.txt
   ```

   There is no space before `>`: a space would become part of the password.

4. Allow the port in the firewall. Open a second Command Prompt **as administrator** and paste (if you elevate with another account, replace `%USERPROFILE%` with your own profile folder, e.g. `C:\Users\you`):

   ```
   netsh advfirewall firewall add rule name="utsushi-solo P1" dir=in action=allow protocol=TCP localport=5900 profile=private program="%USERPROFILE%\utsushi-solo\utsushi-solo.exe"
   ```

   The output must be `Ok.`. Close the administrator prompt.

5. Find the machine's address: `ipconfig`, the `IPv4 Address` of the network adapter in use. Below it is written `<ip>`.

## 2. Start the server

In the first Command Prompt (in `%USERPROFILE%\utsushi-solo`):

```
utsushi-solo.exe --bind 0.0.0.0:5900 --password-file password.txt --log solo-<platform>.log
```

with `<platform>` `A` or `B`. It prints a warning that VNC traffic is not encrypted (expected, because the address is not loopback), then `capture back end backend="dxgi"`, `desktop duplication created` and `listening`. Leave the window open; every 10 s it prints a line `last 10 s` with `frames`, `dirty_rects` and `move_rects`.

Ctrl+C stops it. If it exits by itself, copy the last lines into the results.

## 3. Install the clients

Record each version in the results (section 9).

- **TigerVNC viewer**: from <https://tigervnc.org> (GitHub releases), `vncviewer` for the client device. Version: the title of the connection dialog, or `vncviewer -h`. Connect to `<ip>::5900` (two colons: a port, not a display number). In *Options*, leave everything at the default.
- **noVNC**: noVNC talks WebSocket, `utsushi-solo` plain TCP, so it needs its proxy (websockify). On a Linux or macOS client device with Python 3 and Git:

  ```
  git clone --depth 1 https://github.com/novnc/noVNC.git
  cd noVNC
  git describe --tags --always    # the version to record
  ./utils/novnc_proxy --vnc <ip>:5900 --listen 6080
  ```

  The first start downloads websockify. Open `http://localhost:6080/vnc.html` in a browser on the same device, choose *Connect*, enter the password. Record the browser and its version too.
- **Guacamole**: `tools/guacamole/` has a Docker Compose file for the client device: guacd and the web application 1.6.0, no database, one user and one connection. You need Docker (Docker Desktop on Windows or macOS, Docker Engine on Linux) and a copy of the repository (or just the folder `tools/guacamole`) on the client device.

  ```
  cd tools/guacamole
  cp home/user-mapping.example.xml home/user-mapping.xml
  ```

  Edit `home/user-mapping.xml` and replace `GUAC_PASSWORD` (your choice, for logging in to Guacamole), `TESTED_IP` (`<ip>`) and `VNC_PASSWORD` (the test password). Then:

  ```
  docker compose up -d
  ```

  Open `http://localhost:8080/guacamole/` in a browser on the client device, log in as `owner`, and choose the connection `utsushi-solo`. The versions to record are guacd 1.6.0 and web application 1.6.0, and the browser with its version. If the page does not appear, `docker compose logs guacamole` shows why; note the last lines. The setup has not been tried yet: the Guacamole manual says that the image refuses to start without an authentication mechanism and names only databases and LDAP, while file authentication (`user-mapping.xml`) is always on. If it refuses, note the message and use another installation. Afterwards: `docker compose down`, and delete `home/user-mapping.xml`.

  If you use an existing Guacamole instead, add a connection: protocol **VNC**, hostname `<ip>`, port `5900`, password the test password, everything else at the default. Record the versions of guacd and the web application (shown in its *Settings*).

## 4. Checks 1 to 5, one client at a time

Do this for TigerVNC, then noVNC, then Guacamole. For each client open **Notepad** on the tested machine first. After each check write the result into the table of section 9: **pass**, **fail** (with what happened), or **n/a**.

**Check 1: password and delay.**

1. Connect with a **wrong** password. The client must report a failed authentication.
2. Connect again at once with a wrong password. The server log shows `delaying the challenge after failed authentications` with `delay_ms` about 1000; the client waits about 1 s before it asks for the password (some clients ask first and then wait).
3. A third wrong attempt at once: about 2 s (`delay_ms` about 2000).
4. Connect with the **right** password. Wait out the delay if one is logged. The desktop appears.

(guacd connects from the Guacamole server, so all Guacamole users share its address and its delay. This is intended, design §13.)

**Check 2: picture.** Note the time, then: open a window, drag it around for 5 s, scroll a long web page for 5 s, play a video for 10 s. The client must follow without lasting garbage (short tearing while dragging is fine). Copy the `last 10 s` lines of that minute from the server window into the results; `move_rects` above 0 means desktop duplication reported moves (design §17 item 7).

**Check 3: pointer.** In the client: click on the desktop, double-click a desktop icon, right-click the desktop (menu appears), drag a file or a window, scroll a long page with the wheel up and down. Then move the pointer over the text area of Notepad: in clients that show the remote cursor shape it becomes the I-beam (TigerVNC and noVNC do; note what Guacamole does).

**Check 4: keyboard.** Click into Notepad through the client and type, from the client device's keyboard:

1. `Hello, World! 123`
2. the shifted symbols `!"#$%&'()=~|{}*+<>?_`
3. `@[];:,./\`
4. Enter, BackSpace, the four arrow keys
5. Ctrl+A, Ctrl+C, then move to the end and Ctrl+V

Write down exactly what arrived for 1 to 3 (copy it from Notepad), and whether 4 and 5 worked. Note the client device's keyboard layout (JIS or US) and OS. Switch the IME of the client device off; on the tested machine, leave it as you normally use it and note its state.

**Check 5: resolution change.** On the tested machine: Settings → System → Display → Display resolution, choose another resolution, *Keep changes*. The client must follow the new size, or be disconnected if it does not support DesktopSize; note which. Put the resolution back afterwards (the client follows again).

## 5. Check 6: three clients at once

1. Connect TigerVNC, noVNC and Guacamole at the same time (all three windows open on the client device, or on several devices).
2. Click into Notepad and type a word from each client in turn: `tiger`, `novnc`, `guac`. All three must arrive.
3. In TigerVNC press and **hold Shift**, and while holding it close the TigerVNC window with the mouse. Then type `abc` from noVNC: it must arrive in lower case. If it arrives as `ABC`, Shift is stuck: note it, and press and release Shift on the tested machine.
4. The same with **holding the left mouse button**: in noVNC press and hold on the desktop, and close the browser tab with Ctrl+W on the client device. A click from Guacamole must then behave normally (no selection rectangle that follows the pointer).

## 6. Leave the server and look at the log

Stop the server with Ctrl+C. Keep `solo-<platform>.log`; it contains no typed text (keys are logged only with `--log-keys`).

## 7. Keysym measurement (Guacamole, one platform is enough)

1. Start the server with the key log, on a log of its own:

   ```
   utsushi-solo.exe --bind 0.0.0.0:5900 --password-file password.txt --log-keys --log keys.log
   ```

   It prints a warning that the log contains typed text.
2. Connect with Guacamole from a client device with a **Japanese (JIS) keyboard**. Click into Notepad. Press each key below once, slowly, and write down the order you pressed them in:
   - Hankaku/Zenkaku, Henkan, Muhenkan, Katakana/Hiragana, Eisu (Caps Lock), Yen (`¥`), Ro (`\` / `_` next to right Shift)
   - every key of the top row with Shift: `!"#$%&'()` `=~|`
   - every symbol key on the right-hand side, without and with Shift: `-^@[;:],./` and `=~` `` ` `` `{+*}<>?_`
3. Disconnect, then the same from a client device with a **US keyboard** (same keys where they exist; US has no Japanese keys, so only the symbols).
4. Stop the server. In `keys.log`, each key is a line `key down=true keysym=0x…`, then `down=false`, or `extended key … scancode=0x…`. Copy those lines, with which key you pressed, into `docs/p1/keysyms.md` (template below), with the client OS, browser and keyboard layout.
5. Delete the key log: `del keys.log`.

Template for `docs/p1/keysyms.md`:

```
# Keysyms sent by Guacamole (P1 stage 6)

Platform: … · guacd … · Guacamole web application … · server keyboard layout: …

## Client 1: JIS keyboard
Client OS: … · browser: … · client keyboard layout: …

| Key pressed | Shift | keysym down | keysym up | Extended Key Event (scancode) | What appeared in Notepad |
|---|---|---|---|---|---|
| Hankaku/Zenkaku | no | | | | |

## Client 2: US keyboard
…
```

## 8. Clean up

```
del "%USERPROFILE%\utsushi-solo\keys.log"
```

In an administrator Command Prompt:

```
netsh advfirewall firewall delete rule name="utsushi-solo P1"
```

Keep `solo-A.log` and `solo-B.log` for the results; delete `password.txt` when you are done with both platforms.

## 9. Results

Create `docs/p1/results/<platform>/results.md` (`A` or `B`) from this template, and put the server log next to it as `solo.log`. Pull request, or give the files to the Implementer.

```
# P1 client tests, platform <A or B>

Machine: … (edition, build, x64/arm64, GPU) · date: … · utsushi-solo from CI run …
Client device(s): OS, keyboard layout …

| Client | Version | Browser |
|---|---|---|
| TigerVNC viewer | | — |
| noVNC | | |
| Guacamole (guacd / web application) | | |

| # | Check | TigerVNC | noVNC | Guacamole |
|---|---|---|---|---|
| 1 | Password; delay about 1 s, then 2 s | | | |
| 2 | Picture follows (window, drag, scroll, video) | | | |
| 3 | Pointer: click, double-click, right-click, drag, wheel; I-beam cursor | | | |
| 4 | Keyboard: what arrived (below) | | | |
| 5 | Resolution change: follows / disconnected | | | |
| 6 | Three at once; no stuck Shift or button | (one row for all three) | | |

Check 2, `last 10 s` lines:

    …

Check 4, what arrived, per client:

    TigerVNC:  …
    noVNC:     …
    Guacamole: …

Notes (anything unusual, errors in the server window):
```
