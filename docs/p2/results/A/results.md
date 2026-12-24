# P2 service tests, platform A

Machine: the Windows 11 Pro x64 PC of P1 stage 6 and P0 (Intel Iris Xe Graphics). The resolution was 1920×1080, then 1600×900 from 11:35:47. Windows 11 Pro 26H2, build 26300.10251, x64; scaling 100 %; keyboard layout Japanese (106/109 keys) (as in P1 stage 6, confirmed by the Owner). · date: 2026-12-24 · utsushi from CI run 51567213158 (with the job fix of pull request #35)
Client device: Windows 11 Pro 26H2, JIS keyboard; TigerVNC viewer 1.16.2 (as in P1 stage 6, confirmed by the Owner)
Connection id(s): 1 (first try of checks 1 and 2), 2 (check 7), 3 (checks 1 and 2 again)

Times in the table are UTC, as in the log ([utsushi.log](utsushi.log)). The Owner's times are local (UTC+9).

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time, UTC) | Notes |
|---|---|---|---|---|---|
| 1 | Lock, unlock | yes | yes: 3, from 11:33:08 to the end of the log | Two lock and unlock cycles, at 11:33:27 and 11:36:02. Each cycle: `lock`; `desktop=Winlogon` **`black=true`**; about 0.4 s later `desktop=Default` (lock screen) `black=false`; `desktop=Winlogon` (password) `black=false`; `unlock`; `desktop=Default` `black=false` | The viewer showed the lock screen. Each switch was followed by a new duplication within 0.02 to 0.15 s. See notes 1 and 2. |
| 2 | UAC prompt | yes | yes: 3 | 11:36:26 `desktop=Winlogon` `black=false`; 11:36:27 the input thread on `Winlogon` (the click on Yes); 11:36:28 `desktop=Default` `black=false` | Dimmed: yes. `PromptOnSecureDesktop` is 1. |
| 7 | GDI fallback | yes (20:15 local) | yes: 2 (connected 11:15:37; `closed` at 11:18:37 when the viewer disconnected) | 11:15:41 `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`, `backend=gdi`; 11:16:31 `backend=dxgi`, `capture recovered` | GDI for 50 s. The time from the probes' end to `dxgi` was under the 5 s retry period. |
| (6) | Resolution change | yes | yes: 3 | 11:35:47 `ACCESS_LOST`, `screen size width=1600 height=900`, `new section generation=2`, `frame size changed` | Not in A's plan; it happened during the second try. |

Notes:

1. **Design §17 item 8 (black first pictures).**
   - Right after each lock, the first picture on `Winlogon` was black: 2 times out of 2, at 11:33:27 and 11:36:02.
   - Within 0.41 to 0.45 s, the desktop switched to `Default`, and the lock screen came.
   - Every other first picture was not black: 7 after a switch, plus those at start, at connect and after GDI.
   - The Owner saw the lock screen in the viewer. The black picture was too short to notice.
2. **The first try of checks 1 and 2 (20:09 and 20:10 local, connection 1) does not count.**
   - There was no `session change event="lock"` in that time, so the session was not locked.
   - The input desktop stayed `Default` throughout.
   - Checks 1 and 2 were done again with connection 3.
