# P3 session tests, platform A

Machine: the Windows 11 Pro x64 PC of [P2](../../../p2/results/A/results.md) (Intel Iris Xe Graphics), 1920×1080; the rest as there unless the Owner says otherwise. · date: 2026-12-26 and 2026-12-28 · utsushi from CI run 51907983513; for checks 9 and 10 on 2026-12-28 from CI run 51955294597
Client device: 192.168.1.6, as in P2; TigerVNC viewer.
Second monitor for checks 9 and 10: 3840×2160 at 150 %, to the right of the main one (1920×1080 at 100 %), top edges level; for the supplement to check 9 to the left of it, top edges level again.
Sessions: 8 the Owner, on the console and then over RDP; 9 the console from 10:21:41; 10 the console on 2026-12-28.

Times are UTC, as in the log ([utsushi.log](utsushi.log)); the Owner's are local (UTC+9). The log in this folder leaves out 14,745 equal lines of 2026-12-28T05:57:46 (note 7).

The log has no `closing` line, no `ERROR`, and no helper ended by the service for a fault.

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time, UTC) | Notes |
|---|---|---|---|---|---|
| 6 | Lock, unlock | yes (19:32 local), the second try | yes: id 5 | 10:32:14.74 `lock`, 10:32:26.37 `unlock`; again 10:32:35.66 and 10:32:45.91. Each time `helper desktop switched desktop=Winlogon`, later `desktop=Default` | Three black first pictures held back, for 30, 25 and 57 ms. Note 1 |
| 8 | GDI fallback | yes (19:18 local) | yes: id 5 | 10:19:02.99 `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`; 10:19:03.03 `backend=gdi`; 10:19:53.76 `backend=dxgi previous=gdi`, `capture recovered` | Two tries before it (ids 3 and 4) went the same way. Each time GDI for 51 s |
| 1 | Console and RDP | yes, both (19:20 local) | yes: 5900 id 5, 5901 id 6 | 10:21:41.76 id 6 `moved from=None to=Some(8)`; 10:21:41.85 id 5 `moved from=None to=Some(9)`; no exit of helper 1 (session 8) | First picture of both sessions 2 s after the move |
| 4 | Minimised | yes; stood still, then went on (19:23 local) | yes: id 6 | 10:23:21.77 `E_ACCESSDENIED`, once; 10:23:44.69 `capture recovered` | Minimised for 23 s, not 30. No watchdog line, same helper. Note 2 |
| 5 | Sign out | yes; the RDP window closed, placeholder (19:24 local) | yes: id 6 | 10:25:05.20 helper 1 exits (`0x40010004`); 10:25:10.40 `logoff`, `the session has signed out`; 10:25:10.41 id 6 `moved from=Some(8) to=None` | Note 3 |
| 9 | Two monitors, 100 % and 150 % | yes, all three listeners (15:10 local); on the left too, listeners `all` and `second` (15:30 local) | yes: ids 1, 2 and 3; on the left ids 1 and 2 of a new start | 06:07:17.36 `screen size width=5760 height=2160 … outputs=2`; 06:16:33.62 `outputs=1`, 06:16:33.99 id 3 `showing the placeholder`; 06:17:43.91 `outputs=2`, 06:17:44.60 id 3 `is there again`. On the left: 06:31:19.77 `output number=1 … left=-3840 top=0`, 06:31:19.78 `screen size width=5760 height=2160 … outputs=2` | Notes 5 and 8. First try failed, note 6 |
| 10 | Second monitor in portrait | yes, upright; clicks, drag and scroll right (15:18 local) | yes: ids 1, 2 and 3 | 06:18:31.58 `output number=1 … width=2160 height=3840`; 06:18:31.69 `rotation=2`; 06:23:38.66 back to `width=5760 height=2160` | The I-beam is upright, like the text |

## Notes

1. **The first try of check 6** (19:08 local) is not in the log: the session was not locked while the viewer was connected (id 2, 10:07:43 to 10:11:10). The table has the second try.
2. **Input during the minimised time** was refused too: 48 inputs, none of them a release that was still due. `input is accepted again` came 0.3 s after the picture.
3. **From the helper's exit to the logoff: 5.2 s**, the exit first. In between helper 3 was started into the ending session (10:25:06.21) and exited at 10:25:09.45. After the `logoff` no helper was started there. The first exit was more than 3 s before the logoff and stays counted (`next_delay_s=2`), as on B; see os-constraints §2.4.
   *Added in stage 8:* a second sign-out, outside the checks (2026-12-26T12:59, session 9), took 5.3 s from the first exit (12:59:08.03) to the logoff (12:59:13.29). Two helpers were started into the ending session.
4. **The first helper started 3.5 s after the service.** Later starts took 0.1 s or less. The cause is not known.
5. **os-constraints A5 and A10.** No line `the frame is not at the place of the virtual screen`, and the clicks landed where they should: A5 holds for 100 % and 150 % side by side, with the second monitor on the right and on the left (`left=-3840`). Rotation turns the picture the right way: A10 holds for 90°. Not seen: an output with a `top` other than 0. The procedure (§5.1) asks for top edges that are not level; the log shows `top=0` in both layouts. Not repeated: `top` goes through the same calculation as `left`, and the places in the frame are proved for both (`utsushi-os`, `helper/outputs.rs`).
6. **The first try of check 9** (2026-12-26, 19:38 local) ended at once: TigerVNC refused the full picture, one Raw rectangle of 49,766,400 bytes ("exceeds maximum of 33554432 bytes"). Corrected by F-9 (rectangles of at most 2 MiB); the second try, with the same 5760×2160, shows the picture.
7. **14,751 summary lines within 0.4 s** (2026-12-28T05:57:46). The log has nothing between 2026-12-26T12:59:16 and 2026-12-28T05:57:41; the PC slept or hibernated then. The 10 s timer of the summary (`sessions/listeners.rs`) made up all the ticks that it had missed: 147,510 s are 14,751 ticks. Only the log suffers. For stage 8. The service itself went on after the pause, and served the session again.
8. **The supplement to check 9** (06:30:11 to 06:34:39). The service started with the monitor still on the right. It was moved to the left while no viewer was connected and the capture was paused. The first viewer's connection (id 1) resumed the capture, which found the old place gone (06:31:19.72 `output not at its place`), and the new layout was sent at 06:31:20.12, 0.4 s later. No refused input, and the service stopped cleanly.
