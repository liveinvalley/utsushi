# P3 session tests, platform A

Machine: the Windows 11 Pro x64 PC of [P2](../../../p2/results/A/results.md) (Intel Iris Xe Graphics), 1920×1080; the rest as there unless the Owner says otherwise. · date: 2026-12-26 · utsushi from CI run 51907983513
Client device: 192.168.1.6, as in P2; TigerVNC viewer.
Sessions: 8 the Owner, on the console and then over RDP; 9 the console from 10:21:41.

Times are UTC, as in the log ([utsushi.log](utsushi.log)); the Owner's are local (UTC+9). The log was copied while the service ran.

The log has no `closing` line, no `ERROR`, and no helper ended by the service for a fault.

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time, UTC) | Notes |
|---|---|---|---|---|---|
| 6 | Lock, unlock | reported yes (19:08 local) | — | **None.** Id 2 was connected from 10:07:43 to 10:11:10; in that time there is no `lock` and no change of desktop | **To be done again**, note 1 |
| 8 | GDI fallback | yes (19:18 local) | yes: id 5 | 10:19:02.99 `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`; 10:19:03.03 `backend=gdi`; 10:19:53.76 `backend=dxgi previous=gdi`, `capture recovered` | Two tries before it (ids 3 and 4) went the same way. Each time GDI for 51 s |
| 1 | Console and RDP | yes, both (19:20 local) | yes: 5900 id 5, 5901 id 6 | 10:21:41.76 id 6 `moved from=None to=Some(8)`; 10:21:41.85 id 5 `moved from=None to=Some(9)`; no exit of helper 1 (session 8) | First picture of both sessions 2 s after the move |
| 4 | Minimised | yes; stood still, then went on (19:23 local) | yes: id 6 | 10:23:21.77 `E_ACCESSDENIED`, once; 10:23:44.69 `capture recovered` | Minimised for 23 s, not 30. No watchdog line, same helper. Note 2 |
| 5 | Sign out | yes; the RDP window closed, placeholder (19:24 local) | yes: id 6 | 10:25:05.20 helper 1 exits (`0x40010004`); 10:25:10.40 `logoff`, `the session has signed out`; 10:25:10.41 id 6 `moved from=Some(8) to=None` | Note 3 |

Checks 9 and 10: not done yet.

## Notes

1. **Check 6 is not in the log.** The session of the console was not locked while the viewer was connected, as in the first try of P2's check 1 on this machine.
2. **Input during the minimised time** was refused too: 48 inputs, none of them a release that was still due. `input is accepted again` came 0.3 s after the picture.
3. **From the helper's exit to the logoff: 5.2 s**, the exit first. In between helper 3 was started into the ending session (10:25:06.21) and exited at 10:25:09.45. After the `logoff` no helper was started there. The first exit was more than 3 s before the logoff and stays counted (`next_delay_s=2`), as on B; see os-constraints §2.4.
4. **The first helper started 3.5 s after the service.** Later starts took 0.1 s or less. The cause is not known.
