# P1 client tests, platform B

**Machine:**

- Windows 11 Pro 26H2, build 26300.1625.1, arm64.
- GPU: Qualcomm Adreno X1-85.
- Resolution 2880×1800 at 125 %.
- Keyboard layout: Japanese (106/109 keys).

Date: 2026-12-21 · utsushi-solo from CI run 48672041424.

**Client device:** Windows 11 Pro 26H2, JIS keyboard, Edge 158.0.4370.61, Docker in Rancher Desktop.

**Clients:**

- TigerVNC viewer 1.16.2;
- noVNC 1.7.0 (websockify 0.13.0);
- Guacamole 1.6.0 (guacd 1.6.0).

Test plan: Owner decision 2026-12-14 ([client-test-procedure.md](../../client-test-procedure.md)).

The server logs are [solo.log](solo.log) (checks 1 to 6) and [negotiate.log](negotiate.log) (check 7). negotiate.log has its per-frame and per-update debug lines removed. The key log went into [keysyms.md](../../keysyms.md) and was deleted.

The capture back end was `dxgi` (`DuplicateOutput1`) for the whole run. Smart App Control did not block the executable. The server ran to the end. Both resolution changes (one by the Owner before check 2, one in check 5) went through `DXGI_ERROR_ACCESS_LOST`, re-creation and `capture recovered` within 0.2 s.

| # | Check | Clients | Result | Evidence |
|---|---|---|---|---|
| 1 | Password and delay | TigerVNC | pass | log, below |
| 2 | Picture | TigerVNC, Guacamole | pass, both followed | Owner; ran at 1600×900, below |
| 3 | Pointer, I-beam | TigerVNC | pass | Owner |
| 4 | Keyboard | TigerVNC, noVNC, Guacamole | pass | `check4-B-*` files against the key log, below |
| 5 | Resolution change | TigerVNC, Guacamole | pass, both followed | log, below |
| 6 | Three connections, no stuck key or button | TigerVNC ×3 | pass | log, below |
| 7 | Negotiation, low colour | all | pass | negotiate.log, below |

## Check 1

The failures:

- Six failed attempts (connections 5 to 10).
- Then a success (connection 11).
- An earlier failure, connection 1, was cleared by the success of connection 2.

Every attempt that came within its delay was held for the right time:

| Failure | At | Delay owed | Next connection at | Logged `delay_ms` | Expected |
|---|---|---|---|---|---|
| 2 | 02:59:35.578 | 2 s | 02:59:36.934 | 633 | 644 |
| 3 | 02:59:42.597 | 4 s | 02:59:45.004 | 1573 | 1593 |
| 4 | 02:59:51.286 | 8 s | 02:59:52.811 | 6461 | 6475 |
| 6 | 03:01:20.999 | 30 s (cap) | 03:01:25.163 | 25828 | 25836 |

The few milliseconds less are the time from `connected` to the delay check. Failure 5 (03:00:04.609, 16 s owed) was followed only 73 s later, so no delay. Connection 11 authenticated after its wait.

## Check 2

The Owner lowered the resolution from 2880×1800 to 1600×900 before this check because the picture was slow. At 2880×1800 a full frame is 20 MB of Raw (the only pixel encoding in P1). With TigerVNC and Guacamole connected (03:04:43 to 03:06:50) the `last 10 s` lines were:

    03:04:48 frames=27 dirty_rects=42 move_rects=0 clients=2
    03:04:58 frames=147 dirty_rects=255 move_rects=0 clients=2
    03:05:08 frames=67 dirty_rects=244 move_rects=0 clients=2
    03:05:18 frames=1 dirty_rects=4 move_rects=0 clients=2
    03:05:28 frames=0 dirty_rects=0 move_rects=0 clients=2
    03:05:38 frames=0 dirty_rects=0 move_rects=0 clients=2
    03:05:48 frames=29 dirty_rects=66 move_rects=0 clients=2
    03:05:58 frames=226 dirty_rects=708 move_rects=0 clients=2
    03:06:08 frames=238 dirty_rects=458 move_rects=0 clients=2
    03:06:18 frames=562 dirty_rects=1167 move_rects=0 clients=2
    03:06:28 frames=621 dirty_rects=860 move_rects=0 clients=2
    03:06:38 frames=614 dirty_rects=739 move_rects=0 clients=2
    03:06:48 frames=615 dirty_rects=735 move_rects=0 clients=2

`move_rects` was 0 in every log of the day. Desktop duplication on this GPU reported no moves, so no client received CopyRect on B.

Copying the lines from the tested machine to the client device did not work. That is expected: P1 has no clipboard; the server drops client cut text and sends none.

## Check 4

TigerVNC and noVNC sent every key as a QEMU Extended Key Event. The (keysym, scancode) pairs of the two are identical, so noVNC takes no server path that TigerVNC did not. Guacamole sent keysyms only. The Japanese keys are in [keysyms.md](../../keysyms.md).

- **noVNC and Guacamole:** the files hold exactly what each client sent.
  - In noVNC the Owner typed `.` and `,` in the wrong order. The key log shows the same order, so this is input, not the server.
- **TigerVNC:** `check4-B-tiger.txt` has `.,` in line 3, but TigerVNC sent `,` (scancode 0x33) before `.` (0x34).
  - The same scancodes from noVNC came out in the order sent.
  - The file was last modified at 07:31, long after the TigerVNC session (03:39 to 03:45).
  - So it is the file that was changed afterwards, not the server: the Owner confirmed the file was saved again later, probably by mistake.
- BackSpace, the arrows and Ctrl+A/C/V worked in all three: Extended Key Events, and keysyms with Ctrl held, through `VkKeyScanExW`.

## Check 5

During the change at 03:24:31 TigerVNC (connection 16) and Guacamole (connection 17) were connected. The resolution went to 1366×768 and stayed there for the rest of the run. Both followed and neither got a `closing` line. Both had listed DesktopSize (check 7), so the server sent DesktopSize, and both clients accepted it. No real client exercised the close branch for clients without DesktopSize: that stays with CI.

## Check 6

The three TigerVNC viewers were connections 16, 18 and 19. Both ways of ending a connection occurred:

- Connection 16 was closed with Shift held: `closed` (a normal close).
- Connections 18 and 19 were killed with the button held: `closed error=… (os error 10054)` (a reset).

Nothing stayed pressed after either. Connection 20 clicked normally.

## Check 7

| Client | Pixel format | Encodings listed that the server uses |
|---|---|---|
| TigerVNC, default | none sent: the server's 32 bpp, shifts 16/8/0 | Raw, CopyRect, Cursor, DesktopSize, QEMU Extended Key Event |
| TigerVNC, colour level Low | 8 bpp, depth 6, max 3/3/3, shifts 4/2/0 | the same |
| Guacamole (guacd) | 32 bpp, shifts 16/8/0 | the same |
| noVNC | 32 bpp, shifts **0/8/16** (red and blue swapped against the server's) | the same |

**What this means for coverage:**

- **Pixel formats.** Three formats reached real clients:
  - the server's own (TigerVNC, Guacamole);
  - 8-bit 2-2-2 (TigerVNC, low colour; the picture was right, in coarse colours);
  - 32-bit with red and blue swapped (noVNC; the colours looked natural, Owner).

  16-bit and big-endian formats rest on CI alone.
- **Protocol version.** The log does not record the version each client chose, so whether 3.3 or 3.7 was used by any client is not known. They rest on CI.
- **Encodings.** Every client listed CopyRect, Cursor and DesktopSize. So no real client took the server's paths for clients without them.
- **guacd and the Extended Key Event.** guacd lists QEMU Extended Key Event (-258), but Guacamole sent keysyms only (check 4).
- **Shared flag.** TigerVNC sends shared = false, noVNC and Guacamole true. Several TigerVNC viewers stayed connected together (check 6), as P1 treats every connection as shared.

## Findings for stage 7

1. **Japanese keys from Guacamole are dropped.**
   - The keysym path has no entry for the Japanese function keysyms.
   - Guacamole sent `Hiragana` (0xff25); the server logged `keysym not mapped; dropped`.
   - So the IME cannot be switched from Guacamole. Extended Key Event clients switch it through the scancode.
2. **Guacamole repeats keys it never sees released.**
   - For the first Japanese key the browser delivered no key-up. Guacamole then sent down/up pairs every 50 ms for 47 s (927 pairs), until the next key.
   - Dropped, this is harmless. If the keysym is ever mapped to an IME toggle, these repeats would toggle the IME 20 times a second. The mapping must allow for that.
3. **The Windows key from Guacamole is dropped.** Edge reports it as `Meta`, and Guacamole sends `Meta_L` (0xffe7). The server maps `Super_L`/`Super_R` (0xffeb/0xffec) but not `Meta_L`/`Meta_R`.
4. **Yen and Ro are the same keysym from Guacamole** (0x5c). The server cannot tell them apart and types U+005C for both.
5. **Raw only is slow at 2880×1800.** The Owner had to lower the resolution for check 2.
6. **No real client received CopyRect on B** (`move_rects` = 0 throughout). Platform A may show moves.
