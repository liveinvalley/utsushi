# P3 session tests, platform B

Machine: as in [P2](../../../p2/results/B/results.md), confirmed by the Owner: Dell XPS 13, arm64, Qualcomm Adreno X1-85, Windows 11 Pro 26H2, build 26300.1625.1, 125 % at 2880×1800, Japanese keyboard (106/109 keys). 2880×1800 at the start of the service, 1366×768 when the first client signed in. · date: 2026-12-26 · utsushi from CI run 51907983513 (Owner, 2026-12-28)
Client device: 192.168.1.6, as in P2; TigerVNC viewer; Guacamole in check 2. The RDP connections were started on the same PC as the viewers.
Sessions: 3 the Owner; 4 (checks 1 and 7) and 5 (checks 2 and 3) `utsushi2` over RDP; 6 and 7 the console while RDP was connected.

Times are UTC, as in the log ([utsushi.log](utsushi.log)); the Owner's are local (UTC+9). The log was copied while the service ran, and there is no later one (Owner). So the lines of its stop are missing, with the mean and the longest time of the readings of the session list; note 6 has what the log does show.

**All five checks passed.** The log has no `closing` line, no `ERROR`, and no helper ended by the service for a fault.

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time, UTC) | Notes |
|---|---|---|---|---|---|
| 6 | Lock, unlock | yes; no black picture seen | yes: id 1 | 09:03:46.65 and 09:04:00.39 `desktop=Winlogon black=true`; `held back held_ms=142` and `held_ms=32`, both `ended_by=the next picture` | Note 1 |
| 1 | Console and RDP | yes | yes: 5900 id 1, 5901 id 2 | 09:18:09.76 id 1 `moved from=None to=Some(7)`; 09:18:09.89 id 2 `moved from=None to=Some(4)`; no exit of helper 1 (session 3) | First success at 09:11:57, with the same ids. Three connections before and between were not let in at B's screen (note 2) |
| 7 | End one helper | yes; 5901 without a stop | yes: 5900 id 4, 5901 id 6 | 09:32:22.64 `helper exited helper=12 session=6 code=0x1`; 09:32:23.68 `helper started helper=13 session=6`; 09:32:23.92 first picture | Back after 1.3 s. No helper line for session 4 |
| 2 | `follow` | yes, both clients | yes: TigerVNC id 7, Guacamole id 8 | 09:40:17.68 `moved from=Some(3) to=None`, 09:40:17.79 `to=Some(5)`; 09:42:28.34 `moved from=Some(5) to=Some(6)`; 09:43:30.58 `to=Some(3)` | Note 3 |
| 3 | `on_connect` | yes; the last picture stayed, then went on | yes: id 9, no `moved` | 09:42:28.27 `DXGI_ERROR_NOT_FOUND`; 09:43:01.50 `session=5 state=Active`; 09:43:03.76 `capture recovered` | Away for 33 s, picture 2.3 s after the reconnect. Helper 16 lived through it |

The Owner's times for checks 1 and 6 were noted the other way round; the table follows the log.

## Notes

1. **The hold of the black first picture works on B.** Both locks gave a black first picture on `Winlogon`; the viewer showed none. The second hold, 32 ms, is shorter than the 130 to 450 ms expected.
2. **RDP connections that were not let in.** The sessions of 09:07:46, 09:10:14 and 09:23:28 lived 39, 32 and 57 s, listed as `Connected`, `Rdp`, without a user. Each got a helper, which was ended when the session went. No client was moved to them.
   *Added in stage 8:* three reconnects of session 4 also had such a session (5) before them, for 6.6, 4.8 and 6.4 s (09:18:02.79, 09:27:32.42, 09:31:13.74). See the [stage 8 report](../../stage-8-report.md), point 1.
3. **The releases of a move (instruction §3.5).**
   - Windows refused them at the moment of the move: `input was refused` at 09:40:17.17, `refused_inputs=25 retried_releases=8` in the first summary of session 3.
   - It went on refusing them as long as session 3 was disconnected: ten retries in each 10 s, for 3 min 13 s.
   - `input is accepted again` came at 09:43:30.43, 0.15 s before the reading that showed session 3 on the console. The summary after that has `refused_inputs=2 retried_releases=3`, and all later ones 0.
   - `abc`, typed at the machine afterwards, came in lower case.
4. **One helper was not per-monitor aware.** Helper 9 (09:27:32, session 5) logged `dpi awareness per_monitor_v2=false`; the other 16 `true`. It lived 6 s, in an RDP session that was about to be replaced, and no client saw it. The cause is not known. Assumptions A5 and A9 of [os-constraints.md](../../../p2/os-constraints.md) rest on this value.
5. **A sign-out longer than the 3 s window.** `utsushi2` was signed out at the console, after check 7.
   - Helper 4 exited at 09:35:34.93 (`0x40010004`), helper 14 was started into the ending session at 09:35:35.94 and exited at 09:35:43.22; `logoff` came at 09:35:44.29, 9.4 s after the first exit (1.1 to 2.85 s in P2).
   - So only the second exit was undone: `next_delay_s=2`, not 1. This is the remaining risk named in os-constraints §2.4. It did no harm: the new console session got its helper at 09:35:44.71.
6. **Readings of the session list** took up to 176 ms (09:07:46.25); of those logged, four more took 47 to 92 ms. All five were around a change of session.
7. **A size that was wrong for a moment.** At 09:29:41 and 09:35:44 the output was listed as 2880×1800 just after the console changed, and as 1366×768 0.7 to 1.1 s later. The helper made a new arrangement each time; at 09:35:45 it logged `the picture does not fit the output's place` once.

Checks 9 and 10 are done on A, which takes the second monitor.
