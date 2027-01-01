# P4 input test procedure

For the Owner, stage 6 of the [P4 instruction](../instructions/p4.md). It runs on platform C (Windows Server 2025 on EC2). A short part was planned for platform B (Windows 11 arm64), for want of a graphics card on C. An EC2 instance with one took it over, so B is no longer used.

So far the new input code has run on the CI runners and, with a script as the client, on C. If a step does not work as written, note what happened and go on.

## Test plan

The checks have the numbers of stage 6. **✓ is for the Owner. S was run by the Implementer with a script** ([results](results/C/results-scripted.md); [with a graphics card](results/C/results-gpu.md)).

| # | Check | C, `jis` | C, `us` | What it adds |
|---|---|---|---|---|
| 1 | Lock, then unlock by password | S | — | The secure desktop with the new rights of the helper, on a real graphics card |
| 2 | Guacamole: Japanese with the server's IME | ✓ | ✓ | The exit criterion by the product; the extension in a real Guacamole |
| 3 | Guacamole: the signs of the 38 keys | ✓ | ✓ | Keys and Unicode mixed, on both layouts |
| 4 | TigerVNC: Japanese keys and text | ✓ | — | The path by scan code, through the arbiter |
| 5 | Ctrl+Alt+Del | — | ✓ | Both paths of ADR-016 by the product, an unlock by scan code, and an RDP session |
| 6 | Two clients; `exclusive` | S | — | Counting and the takeover, with a loss of the network that nobody is told of |
| 7 | Swapped mouse buttons | S | — | The swap back, by the product |
| 8 | Clipboard: three clients, and 2 MB | — | ✓ | The clipboard of a signed-in user; the extended messages with real clients |
| 9 | UAC prompt, with a password | S | — | Input for processes of the High level and above (ADR-021), without and with a real graphics card |
| 10 | Passwords on the clipboard | S | — | Real marks, set by real programs |

The keyboard makes no difference for S.

**Pass, for every check:**

- you see the text or the effect named;
- nothing stays pressed: at the end of the check type `abc` into Notepad from the client, and it comes in lower case, without opening a menu;
- the log has no `closing` line for the connection. (`closed` is the normal end of a connection.)

**If the UAC prompt, the lock screen, the sign-in screen or an RDP session takes no input, stop there and send the log.** The helper runs with other rights since stage 4, and that would be the reason to take them back ([ADR-021](../decisions.md)).

## 0. Before you start

- **VNC is not encrypted**, but here everything goes through an encrypted tunnel of AWS.
- **Client device**: the Windows PC of the earlier tests, with its Japanese keyboard and the Microsoft IME, the TigerVNC viewer, the Microsoft client (`mstsc`), and Edge ([P1 procedure, section 1](../p1/client-test-procedure.md#1-client-device-once)). The stack has its own Guacamole and noVNC; Docker is not needed.
- No password is typed into a command line, except the VNC test password.
- **Note only the time at the start of each check and what you see.** The rest is read from the log afterwards. The times in the log are UTC.

Sections 1 to 3 and 6 were for platform B and are gone. The other numbers stay, so that references to them hold.

## 4. Platform C (EC2)

The user has the input languages English (US) and Japanese. The stack costs money while it exists.

### 4.1 Create the stack

In the devcontainer. `<run id>`: the newest successful CI run on `main`; note its number. Plan about an hour, mostly the installation of the Japanese language.

```
gh run download <run id> --name utsushi-x64 --dir handover/p4-stage-6/x64
gh run download 52495743482 -R liveinvalley/guacamole-remote-ime --name extension --dir handover/p4-stage-6
cd tools/p4-ec2
npm ci
./run.sh destroy
./run.sh deploy
./run.sh guacamole ../../handover/p4-stage-6/guacamole-remote-ime-0.1.0.jar
./run.sh novnc
./run.sh windows ../../handover/p4-stage-6/x64 jis
./run.sh passwords
```

- **`destroy` deletes an older stack with everything on it.**
- On 2026-12-31 the Implementer created the stack this way, with the build of CI run 52818824037, tried its commands, and ran the checks of 4.5. It is set to `jis`; KeePass and Chrome are on it. If that stack still exists and its build is the one to test, `./run.sh start` and `./run.sh passwords` are enough. A newer build: `./run.sh windows …` again; it takes some minutes then, as the language is installed. `./run.sh stop` between two days saves most of the cost.
- `guacamole` must print `checking for rfbClient.GotXCutTextUTF8... yes`, `HTTP 200`, and a line that names the extension `Remote IME`.
- `windows` ends with the log: four `listening` lines. `helper started` can come some seconds later (`./run.sh log`).

The gateway reaches utsushi inside the network of the stack; no port is open to the internet. The client device reaches it through these forwarded ports. Start each in a terminal of its own and leave it running:

| Command | On the client device |
|---|---|
| `./run.sh forward` | `http://localhost:18080/guacamole/`, user `owner`; connection `utsushi` for the console, `utsushi rdp` for the RDP session |
| `./run.sh forward novnc` | `http://localhost:16080/vnc.html`, the console (check 8) |
| `./run.sh forward vnc` | TigerVNC to `localhost::15900`, the console |
| `./run.sh forward vnc-rdp` | TigerVNC to `localhost::15901`, the RDP session (check 5) |
| `./run.sh forward rdp` | `mstsc /v:localhost:13389` (check 5) |

If a port does not answer, add it in the **Ports** panel of VS Code. `Test-NetConnection localhost -Port 13389` in PowerShell shows whether it does.

**Typing a password in TigerVNC.** The sign-in screen, the lock screen and the UAC prompt use the English layout, and TigerVNC sends the position of a key. So the signs in the passwords of `tester` and `admintester` are on these keys of the Japanese keyboard:

| Sign | `@` | `&` | `*` | `(` | `)` | `:` | `=` | `+` |
|---|---|---|---|---|---|---|---|---|
| Press | Shift+2 | Shift+7 | Shift+8 | Shift+9 | Shift+0 | Shift+`;` | `^` | Shift+`^` |

The eye symbol in the field shows what arrived. In Guacamole type them as printed on the keys.

### 4.2 With a Japanese keyboard (`jis`)

In Guacamole, connection `utsushi`, sign in as `tester`. Then `./run.sh keyboard` must say **type 7**. Switch the input language to Japanese with the mouse, once.

#### Check 2: Japanese with the server's IME, by Guacamole

The IME is switched **only with the keys of the client**, never with the mouse. The IME of the client device must not react: its symbol in the client's own taskbar stays as it is. Open Notepad in Guacamole and click into it.

| # | Press | Expected |
|---|---|---|
| a | Hankaku/Zenkaku, then wait 5 s | The server's IME goes on (`あ`) and **stays** on |
| b | `nihongo`, Space, Enter, Enter | `日本語` |
| c | `ka@ki`, Enter, Enter | `か＠き` |
| d | Muhenkan, `ka`, Enter, Enter | `カ` |
| e | Katakana/Hiragana, `ka`, Enter, Enter | `か` |
| f | Hankaku/Zenkaku twice, fast | On again: both presses count |
| g | Hankaku/Zenkaku, `abc`, Enter | IME off; `abc` |
| h | Henkan, `ka`, Enter, Enter | IME on; `か` |
| i | Hankaku/Zenkaku | IME off |

Do not hold Hankaku/Zenkaku: after about half a second it toggles again, a known limit of the extension. Henkan may also convert text next to the caret again; that is what the IME does with it.

If the Japanese keys do nothing at the server and the client's IME reacts instead, look in Guacamole's menu (Ctrl+Alt+Shift) whether **Use the IME of the remote computer** is there and on.

#### Check 3: the signs, by Guacamole

IME off at the server. In a new line of Notepad press these keys of the Japanese keyboard, in this order. They are the keys 6 to 38 of [keysyms.md](../p1/keysyms.md); 1 to 4 were in check 2, and 5 (Eisu) has no entry in the sample, so it would only be dropped.

1. Yen, Ro
2. Shift with `1` to `9`
3. Shift with `-`, `^`, Yen
4. `-` `^` `@` `[` `;` `:` `]` `,` `.` `/`
5. Shift with `@` `[` `;` `:` `]` `,` `.` `/` Ro

Expected, 33 characters:

```
\\!"#$%&'()=~|-^@[;:],./`{+*}<>?_
```

A Japanese font shows `\` as `¥`. If a sign is missing, press it once more alone: in P1 the client sent nothing for Shift+`]` in one run. Then compare a photo or a copy of the line with the expected one.

#### Check 4: TigerVNC, by scan code

TigerVNC to `localhost::15900`, a new Notepad, input language Japanese. This listener has no entries for the Japanese keys: an entry goes before the scan code, so only here do they go by scan code.

1. The steps a to i of check 2. The expected text is the same.
2. The line of check 3.

The client's IME may react to its own window while TigerVNC is in front; note it, and go on if the server gets the keys.

### 4.3 With a US keyboard (`us`)

```
./run.sh windows ../../handover/p4-stage-6/x64 us
```

It restarts Windows. The forwarded ports come back by themselves.

#### Checks 3 and 2 again

1. Guacamole, connection `utsushi`: sign in as `tester`. Then `./run.sh keyboard` must say **type 4**.
2. **Check 3 first**, with the input language English (US) (the symbol in the taskbar): the same keys, and the same 33 characters as in 4.2. Here many signs sit on other keys than on the client's keyboard.
3. Switch the input language to Japanese with the mouse, once. Do the steps a to i of **check 2**, with the keys only. In step c the `@` needs Shift on a US keyboard and is typed without it, so it goes as Unicode into the composition: `か@き` with a narrow `@` is right too. Note which one came.

#### Check 5: Ctrl+Alt+Del

**Do not press Ctrl+Alt+Del on the client device**: its own Windows takes it. Send it so:

- **Guacamole**: Ctrl+Alt+**End**;
- **TigerVNC**: the menu (Ctrl+Alt+M, in older versions F8) → **Send Ctrl-Alt-Del**.

Prepare, in the devcontainer:

```
./run.sh cad on
./run.sh sas on
```

`cad on` makes the sign-in and lock screens ask for Ctrl+Alt+Del. `sas on` sets `SoftwareSASGeneration` to 3, prints the old value (none on a new instance), and restarts utsushi, so the viewers have to connect again. It must end with `SoftwareSASGeneration is 3: Ctrl+Alt+Del can be sent`.

**a. At the sign-in screen of the console.**

1. Guacamole: sign `tester` out. The screen says "Press Ctrl+Alt+Delete to unlock". If it asks for the user at once, sign in and out once more.
2. Send Ctrl+Alt+Del **with Guacamole**. The fields for user and password appear. Sign in as `tester`.
3. Sign out, and do step 2 **with TigerVNC** (`localhost::15900`).

Log, each time: `Ctrl+Alt+Del session=… path=Console`.

**b. At the locked console.**

4. TigerVNC: Start → the account picture → **Lock**. Send Ctrl+Alt+Del, type the password. The desktop appears.

Log: `Ctrl+Alt+Del session=… path=Process`, `the Ctrl+Alt+Del process has ended`.

**c. In an RDP session.** Here the Microsoft client is used; so far only FreeRDP was tried, and its locked session showed the password field at once, without asking for Ctrl+Alt+Del.

5. `mstsc /v:localhost:13389`, user `.\rdptester`, with the password that `./run.sh passwords` prints. If it does not connect although the port answers, the client may go through an RD gateway. Then save these lines as an `.rdp` file and open it:

   ```
   full address:s:127.0.0.1:13389
   username:s:.\rdptester
   gatewayusagemethod:i:0
   gatewayprofileusagemethod:i:1
   prompt for credentials:i:1
   ```

   If that fails too, use `./run.sh rdp` instead, and note it.
6. TigerVNC to `localhost::15901` shows its desktop. Send Ctrl+Alt+Del in the viewer: the screen with **Lock**, **Sign out** and **Task Manager** comes up. This shows that it arrives.
7. Click **Lock** there, in the viewer. Note what the locked session shows: the request for Ctrl+Alt+Del, or the password field at once.
8. If it asks, send Ctrl+Alt+Del. Type the password in the viewer. The desktop appears.

Log: `Ctrl+Alt+Del session=… path=Process` for step 6, and `the desktop changed after Ctrl+Alt+Del after_ms=…`.

**About the log of all three:** if a screen asks for Ctrl+Alt+Del, it can already be on the desktop `Winlogon`. Then the log says that the desktop does not tell whether it had an effect (up to P4: `no change of the desktop within 2 s after Ctrl+Alt+Del`, although it worked). What you see decides.

Then `./run.sh cad off`, and sign in as `tester` at the console.

#### Switch on the detailed log for check 8

That a text was copied is in the log at the level `debug` only, with its length, never its content. This restarts utsushi; connect again.

```
./run.sh debug on
```

After a check, this shows its lines:

```
./run.sh save-log ../../handover/p4-stage-6/utsushi-C.log
grep -E 'text of|clipboard| closing| connected' ../../handover/p4-stage-6/utsushi-C.log | tail -n 30
```

#### Check 8: clipboard

The text, two lines with characters that Latin-1 lacks and one (`𠮷`) outside the basic plane:

```
日本語の一行目
二行目：𠮷野家のＡＢＣ①
```

It has **59 bytes** without a line end after the second line. Copy exactly that.

For each client, **one at a time**, the others disconnected. "On the server" means in the client's picture of it, in Notepad:

1. **TigerVNC**, `localhost::15900`:
   - *To the server:* copy the text in Notepad on the client device, click into the viewer, and press Ctrl+V in Notepad on the server.
   - *From the server:* on the server type `x` in front of the pasted text (a text that the service knows already is not sent again), mark both lines and copy them with Ctrl+C in the viewer. Paste into Notepad on the client device.
2. **noVNC**, `http://localhost:16080/vnc.html`. Its text goes through a field: open the clipboard symbol in the bar at the left.
   - *To the server:* paste the text into the field, click outside it, and paste on the server.
   - *From the server:* as with TigerVNC; the text appears in the field.
3. **Guacamole**, connection `utsushi`: as TigerVNC. If the text does not go over by itself, open the menu (Ctrl+Alt+Shift); its field **Clipboard** shows the text, and takes one.

Pass: both lines are right, with one line end between them and none added.

Log:

- to the server: `text of the client bytes=59 taken=true`, then `a client's text is on the clipboard bytes=59`;
- from the server: `clipboard changed bytes=60`, and in the connection `text of the session bytes=60 offer=Notify` (or `Provide`). **`offer=Plain` means that the client did not use the extended messages**; then the text has `?` in it. Note it.

**2 MB from TigerVNC.** The text is random, so that it stays above 1 MiB when packed.

4. On the client device, in **PowerShell**:

   ```
   $b = New-Object byte[] 1500000
   (New-Object Random).NextBytes($b)
   Set-Clipboard ([Convert]::ToBase64String($b))
   ```

5. Connect TigerVNC, click into the viewer and wait 10 s. Then type in Notepad on the server: the connection goes on. Copy a short text on the client device and paste it on the server: the clipboard still works.

Log: `a text of the client is too long; skipped bytes=…`, and no `closing`.

### 4.4 Put back and delete

```
./run.sh sas off
./run.sh save-log ../../handover/p4-stage-6/utsushi-C.log
grep -E ' closing|Z ERROR|input was refused|releasing what the last helper' ../../handover/p4-stage-6/utsushi-C.log
./run.sh destroy
```

`sas off` removes the value again, as it was on the new instance. If `sas on` printed an old value, set that one instead. **Look into the saved log before `destroy`**: the one on the server is deleted. The `grep` should print nothing, or `input was refused` followed in the log by `input is accepted again`.

Hand over the log and the table of section 5.

### 4.5 The checks that the Implementer runs

**Not for the Owner.** Run on 2026-12-31 with a script as the client: [results](results/C/results-scripted.md). The steps are for a repetition, with the script or by hand; they go before 4.4, with the detailed log on for check 10.

#### Check 6: two clients

The other client is a script on the Linux instance. One mouse cannot hold a button in one viewer and move in another.

**Counting.**

1. TigerVNC to `localhost::15900`. Open Notepad, **maximise it**, and type ten lines of any text.
2. In the devcontainer `./run.sh second-client button`. After some seconds the script presses the left button in the text and holds it for 40 s without moving. You see the caret jump.
3. Within these 40 s move the pointer over the text, with no button: the selection follows it. Click once in the text, and move again: a new selection starts where you clicked, and it **still follows**, although you have let go.
4. The script lets go, and its output appears. The selection jumps to the script's point; move again: it no longer follows.

**Takeover.** The script is cut off while it holds Shift.

5. Close the viewer. `./run.sh forward vnc-exclusive`, and TigerVNC to `localhost::15902`. Open an **empty** Notepad, and leave the caret in it.
6. `./run.sh second-client cut`. Touch nothing in the viewer until `X` appears in Notepad: the script now holds Shift, and is cut off 2 s later.
7. As soon as you see `X`, type slowly, about one letter each second, `abcdefghijklmnopqrst`.
8. **Expected:** the first letters do not arrive. About 10 s after the `X` they do, and **in lower case**: Shift was released before the first of them. Write down the text.
9. Wait until the script has ended (about 45 s).

Log: two `connected` lines for `listener="exclusive"`. The connection of the script ends later with `closed`, perhaps with an error: that is expected here.

#### Check 7: swapped mouse buttons

1. TigerVNC to `localhost::15900`. In it: Settings → Bluetooth & devices → Mouse → **Primary mouse button: Right**.
2. In the viewer:
   - a **left** click on Start opens it, and closes it again;
   - a **right** click on the desktop opens its menu;
   - drag with the left button over text in Notepad: it is selected.
3. Set the primary button back to **Left**, by a left click in the viewer, and click once more: the left button still works.

#### Check 9: UAC prompt, with a password

1. TigerVNC to `localhost::15900`, as `tester`, who is no administrator: Start, type `cmd`, right-click Command Prompt → **Run as administrator**. The prompt appears in the viewer. Note whether the desktop behind it is dimmed.
2. It asks for an administrator. It offers `Administrator`: scroll down in the prompt, **More choices**, `admintester`. Enter that password and click **Yes**.
3. **Click into the new window**, which may not have the focus, and type `whoami` in the viewer, Enter: `…\admintester`. Input reaches a window of an elevated program. Close it with a click on its X.

Log: `helper desktop switched desktop=Winlogon`, then `desktop=Default`; no `input was refused` that is not followed by `input is accepted again`.

#### Check 10: passwords on the clipboard

**Use invented passwords only.** If the check fails, they cross the network and land on the client's clipboard.

TigerVNC to `localhost::15900`. For each of the two programs:

1. On the server copy the word `before` in Notepad. Paste on the client device: `before`.
2. On the server copy the invented password:
   - **KeePass 2**, with its settings as installed (the portable ZIP from <https://keepass.info>, downloaded with Edge on the server; note the version): a new database with one entry, then right-click it → **Copy Password**;
   - **Chrome**, `chrome://password-manager`: add a password for `https://example.com`, open the entry, and copy it with the button beside the password. Windows may ask for the password of `tester`.
3. Paste on the server, to see that it is on the clipboard there. KeePass takes it away again after some seconds.
4. Paste on the client device: **not** the password. `before` or nothing are both right.
5. On the server copy the word `after`, and paste it on the client device: `after`. So texts still go over.

Edge sets no mark, and its passwords do go to the clients (note 1 of the results).

Log, for step 2: `the clipboard is not to be monitored`, then `clipboard changed bytes=0`, and **no** `text of the session` before the one of step 5.

## 5. The record

```
# P4 input tests, platform C

Machine: … (edition, build, x64/arm64, GPU, resolution and scaling, keyboard layout, IME) · date: … · utsushi from CI run …
Client device: OS, keyboard, Edge …; TigerVNC viewer …; noVNC 1.7.0
Guacamole: guacamole-server 8e9609e1dc15ff847f571a159e44398b59306a1f, guacamole-client b07bd5176e48a133335c2950f3a09e1aefe4150f, libvncclient 0.9.15 (GotXCutTextUTF8: yes/no), guacamole-remote-ime 0.1.0

| # | Check | Time | Seen | Nothing pressed, no `closing` | Notes |
|---|---|---|---|---|---|
| 2 | Server's IME (C, `jis`) | | a: b: c: d: e: f: g: h: i: | | client's IME reacted: yes/no |
| 3 | 33 signs (C, `jis`) | | the line as it came: | | |
| 4 | TigerVNC (C, `jis`) | | a: b: c: d: e: f: g: h: i: · the line: | | client's IME reacted: yes/no |
| 3 | 33 signs (C, `us`) | | the line as it came: | | |
| 2 | Server's IME (C, `us`) | | a: b: c: d: e: f: g: h: i: | | client's IME reacted: yes/no |
| 5 | Ctrl+Alt+Del (C) | | a Guacamole: · a TigerVNC: · b: · c unlocked: · c locked: | | locked RDP session asked for it: yes/no; client: mstsc/FreeRDP |
| 8 | Clipboard (C) | | TigerVNC to/from: · noVNC to/from: · Guacamole to/from: | | |
| 8 | 2 MB (C) | | connection stays: yes/no | | |

Notes (anything unusual):
```

## 7. What this plan leaves out

- **Platforms A and B**, by decision of the Owner (2026-12-31): the checks planned there run on C. Checks 1 and 9 passed there with an NVIDIA Tesla T4. Not seen with the new rights of the helper:
  - Windows 11 on a real machine, with its IME;
  - a graphics card on arm64, graphics of Intel or AMD, and a card that drives a real monitor;
  - the UAC question to an administrator, who has only to click **Yes**. It is on the same desktop as the prompt for a password.
- **Checks 1 and 9 on the graphics card with Guacamole**: a script was the client. The unlock with a real client is part of check 5, without the card.
- **An unlock by scan code on a real graphics card, and checks 2 to 8 and 10 on Windows 11**: the code of utsushi is the same as on C, and CI runs its tests on Windows 11 arm64.
- **Checks 6, 7, 9 and 10 with a real client**: the server sees only its messages and the state of the network, and the script gives it both.
- **`first`, `view_only`, `shared_flag`**: tested over TCP on Linux; the client makes no difference (instruction, stage 6).
- **User Account Control turned off**: no check planned (stage 4 report).
- **A text over 1 MiB that packs to less**: the unpacking stops by proof (X-1), and a fuzz target covers it. The 2 MB of check 8 go through the other branch, the one that closed the connection until P3.
