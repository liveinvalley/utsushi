# P3 session tests, platform C

Machine: EC2 `t3.medium`, Windows Server 2025 Datacenter 24H2, build 26100.34034, image `ami-035105f7cb483fa31`, Microsoft Basic Display Adapter, English, US keyboard · date: 2026-12-28 · utsushi from CI run 52242716291 (`main`, 92b1535)
Client device: the Owner's Windows PC over the internet; Microsoft client (`mstsc`) and TigerVNC viewer.
Sessions: 1 the console, where nobody signs in (800×600); 2 `probe` over RDP (1280×720); 3 `probe2` over RDP (1024×768) in check 11; 4 the RDP session of check 14, signed in to as `probe2`.

Times are UTC, as in the log ([utsushi.log](utsushi.log)); the Owner's are local (UTC+9). In the log in this folder the public addresses of the client are replaced by `<client-1>` and `<client-2>`; nothing else is changed.

**All four checks passed.** The log has no `closing` line, no `ERROR`, no `starting the helper failed`, and no helper ended by the service for a fault.

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time, UTC) | Notes |
|---|---|---|---|---|---|
| 11 | Two RDP sessions | yes; `aaa` in window 2, `bbb` in window 1 (17:20 local) | yes: 5901 id 8, 5902 id 9 | id 8 `moved`: 08:22:48.70 from 2 to 3, 08:25:01.98 back, 08:25:31.45 to 3, 08:26:11.29 back; id 9 never | Three helpers at once. The last move is the sign-out, note 1 |
| 12 | Reconnect, three times | yes, all three (17:28 local) | yes: id 10 | To session 1 at 08:28:41.17, 08:29:28.07 and 08:29:44.27; back to session 2 at 08:29:05.25, 08:29:38.79 and 08:29:53.88 | **No short session**, note 2. `capture recovered` 2.4 s after each reconnect. No helper ended |
| 13 | Minimised | stood still while minimised, then went on (17:30 local) | yes: id 10 | 08:30:48.17 `E_ACCESSDENIED`, once; 08:31:26.51 `capture recovered`; 08:31:28.53 `input is accepted again` | Minimised for 38 s; 36 inputs refused. As on A. Note 3 |
| 14 | Sign in through VNC | yes; sign-in screen, desktop, and the console's screen after the sign-out (17:33 local) | yes: id 10 | 08:34:32.42 session 4 appears, `Connected`, `Rdp`; 08:34:35.40 `selector="rdp:signin"`, `moved from=Some(1) to=Some(4)`; 08:35:49.23 `logon`, no `moved`; 08:36:26.99 `logoff`, `moved from=Some(4) to=Some(1)` | On the sign-in screen after 3.0 s. NLA on again and checked, note 4 |

## Notes

1. **From the helper's exit to the logoff**: 1.1 s in check 11 (08:26:10.17 to 08:26:11.29) and 0.5 s in check 14 (08:36:26.46 to 08:36:26.99), the exit first both times. That is within the 3 s window; B and A took longer (9.4 and 5.2 s).
2. **The session that a reconnect creates for about a second (P0, C) was not seen.** The session list was read at every event and stayed at three sessions through all three reconnects of check 12, and no `session change event` names another id. The same holds for the reconnects of 08:17:07 and 08:25:31. P0 saw it with FreeRDP; here the client was `mstsc`. So these tests neither measure its life nor show whether 3 s are enough for `rdp:signin`: that value still rests on P0.
3. **Design §17 item 10**, the Microsoft client against Server 2025: duplication is refused while the client is minimised, as on Windows 11. GDI was not tried here.
4. **NLA** was switched through Systems Manager (as SYSTEM) with `Win32_TSGeneralSetting`, not from window 1. The change held for the next connection at once: before it and after switching back, the server refused a connection without NLA, and in between it accepted one.
5. **Readings of the session list** are slower here than on B and A at a change of session: 5,576 readings, mean 1.2 ms, longest 753 ms. Of the readings that found a change, two took 159 and 205 ms, both in check 11.
6. **The first connection of the Microsoft client failed** with `0x3000008` before it reached the server. The server had no record of it. A connection file that switches the RD Gateway off (`gatewayusagemethod:i:0`) worked at once. Not a matter of utsushi; the procedure has the lines now.
