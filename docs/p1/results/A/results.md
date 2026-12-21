# P1 client tests, platform A

- Machine: Windows 11 Pro 26H2, build 26300.10251, x64, GPU Intel Iris Xe Graphics, 1920×1080 at 100 %, keyboard layout Japanese (106/109 keys).
- Date: 2026-12-21. utsushi-solo from CI run 48672041424.
- Client device: Windows 11 Pro 26H2, JIS keyboard, Edge 158.0.4370.61, Docker in Rancher Desktop.
- Clients: TigerVNC viewer 1.16.2; Guacamole 1.6.0 (guacd 1.6.0).
- Test plan: Owner decision 2026-12-14 ([client-test-procedure.md](../../client-test-procedure.md)). A runs only the checks that depend on the machine: 2, 3 and 5. Check 4 was skipped, because A's keyboard layout is the same as B's.
- Server log: [solo.log](solo.log).

Capture used `dxgi` (`DuplicateOutput1`) throughout. Smart App Control did not block the executable, and the server ran to the end.

| # | Check | Clients | Result | Evidence |
|---|---|---|---|---|
| 2 | Picture | TigerVNC, Guacamole | pass, both followed | Owner; log below |
| 3 | Pointer | TigerVNC | actions pass; I-beam invisible: fail, then **pass after the fix** (retest below) | Owner, photos (not committed); retest log below |
| 4 | Keyboard | — | skipped: same layout as B | — |
| 5 | Resolution change | TigerVNC, Guacamole | pass, both followed both ways | log below |

## Check 2

TigerVNC and Guacamole were connected together from 08:01:41 to 08:11:03. The `last 10 s` lines of the busiest minute:

    08:06:18 frames=197 dirty_rects=302 move_rects=0 clients=2
    08:06:28 frames=209 dirty_rects=347 move_rects=0 clients=2
    08:06:38 frames=394 dirty_rects=435 move_rects=0 clients=2
    08:06:48 frames=413 dirty_rects=451 move_rects=0 clients=2
    08:06:58 frames=469 dirty_rects=509 move_rects=0 clients=2
    08:07:08 frames=603 dirty_rects=625 move_rects=0 clients=2
    08:07:18 frames=416 dirty_rects=442 move_rects=0 clients=2
    08:07:28 frames=413 dirty_rects=460 move_rects=0 clients=2
    08:07:38 frames=327 dirty_rects=534 move_rects=0 clients=2
    08:07:48 frames=38 dirty_rects=44 move_rects=0 clients=2

`move_rects` was 0 in every line of the run, as on B and in every P0 run. No real client received CopyRect in P1.

## Check 3

Over Notepad's text area the tested machine showed a clear black I-beam. TigerVNC showed nothing: the cursor shape changed, but the I-beam was drawn white on Notepad's white background. On B (Adreno, 125 %) the I-beam was visible.

The log records neither the shape type nor the pixels, so the cause is inferred from the conversion rules in `utsushi-fb::cursor`.

- If the I-beam came as **monochrome**, it would be visible: pixels with AND 1 and XOR 1 (the invert idiom) are drawn black.
- If it came as **masked colour**, it would be invisible on white, as seen: pixels whose mask byte selects XOR and whose colour is white are drawn as that colour, white.

XOR with white is the masked-colour form of "invert the screen". Over a white background it looks black on the real screen. So the rule shows the inverting pixels in the one colour that cannot be seen there.

Which type each machine delivers is not logged; it may depend on the driver or the scaling. To confirm, log the shape type at debug level when the shape changes.

The pointer actions of check 3 (click, double-click, right-click, drag, wheel) all worked (Owner).

## Check 3 retest (PR #25)

Same machine and client, 2026-12-21 09:34–09:36 UTC, with the PR #25 build (CI run 50761714939) and `UTSUSHI_LOG=debug`. The new debug line gives the shape type:

    09:35:22.038929 pointer shape shape_type=Color width=57 height=55
    09:35:22.152928 pointer shape shape_type=MaskedColor width=48 height=48

- The arrow is a **colour** cursor (57×55). Its conversion did not change, and it looked as before (Owner photo).
- The I-beam is a **masked-colour** cursor (48×48), as inferred above. Over Notepad's white text area TigerVNC now shows it **black** and clearly visible (Owner photo).

Every shape change was followed by an update to the client (for example `rects=0 bytes=9520` for the I-beam). No errors or warnings apart from the usual non-loopback warning; `move_rects` stayed 0. Check 3 passes on A.

## Check 5

TigerVNC (connection 4) and Guacamole (connection 5) were connected through both changes. Neither got a `closing` line:

- 1920×1080 to 1280×720 at 08:17:50;
- back to 1920×1080 at 08:17:57.

Each change went through `DXGI_ERROR_ACCESS_LOST`, re-creation and `capture recovered` within 0.1 s.

## Findings for stage 7

1. **Inverting masked-colour cursor pixels are drawn in the XOR colour** (above). That makes the Windows I-beam invisible on white in TigerVNC on A.

   A possible answer: draw an XOR pixel as it would look over white, that is, as the complement of its colour. XOR with black stays invisible, as now. XOR with white becomes black, the same as the monochrome invert rule.

   This changes the behaviour checked by the unit test `masked_colour_rule`. The Owner approved it on 2026-12-21. It was implemented in PR #25 and passed the retest on A the same day (above), so this finding is closed.
2. **No move rectangles on A either.** No platform in P0 or P1 has reported a move rectangle. CopyRect output has never reached a real client; only the CI test client has received it. This bears on the CopyRect decision in P5 (design §17 item 7).
