# P2 service tests, platform A

Machine: the Windows 11 Pro x64 PC of P1 stage 6 and P0 (Intel Iris Xe Graphics, 1920×1080). Edition, build, scaling and keyboard layout: to be confirmed for this run. · date: 2026-12-24 · utsushi from CI run 51567213158 (with the job fix of pull request #35)
Client device: Windows; TigerVNC viewer (version to be confirmed)
Connection id(s): 1 (checks 1 and 2), 2 (check 7)

Times are the Owner's, local (UTC+9); the log is in UTC. The log is [utsushi.log](utsushi.log).

| # | Check | Shown and operated | Same id, no `closing` | Log lines (time, UTC) | Notes |
|---|---|---|---|---|---|
| 1 | Lock, unlock | yes (20:09) | yes: 1, ended by `closed` at 11:14:08 when the viewer disconnected for check 7 | **no** `helper desktop switched`; no new duplication between 11:09:18 and 11:16:31 | The lock screen was visible. See note 1. |
| 2 | UAC prompt | yes (20:10) | yes: 1 | **no** `helper desktop switched` | Dimmed: to be confirmed. See note 1. |
| 7 | GDI fallback | yes (20:15) | yes: 2 (connected 11:15:37, `closed` at 11:18:37 by the viewer) | 11:15:41 `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`, `backend=gdi`; 11:16:31 `backend=dxgi`, `capture recovered` | GDI for 50 s; the time from the probes' end to `dxgi` is under the 5 s retry period |

Notes:

1. **The input desktop never switched in checks 1 and 2.**
   - From the start of the log, the only desktop either helper thread attached to is `Default`:
     - the capture thread at 11:08:19;
     - the input thread at 11:09:29, at its first event.
   - In checks 1 and 2 there was no `helper desktop switched`, and no desktop duplication was created again.
   - The password typed at the lock screen also went to `Default`. The input thread attaches to the input desktop before every event, and would have logged `Winlogon`.
   - On this machine in P0, locking switched to `Winlogon` (`ACCESS_LOST` ×2 in results/A-pro, test 2). That was in an RDP session, not at the console.
   - On B, sign-out showed `desktop=Winlogon` (check 3).
   - UAC is set to use the secure desktop: `PromptOnSecureDesktop` is 1 (Owner). The input thread logged no refused input either, so the input desktop it opened before each event was `Default` throughout. Whether the lock and UAC screens were really on `Default` at this console, or the helper missed the switch, is open.
   - Until then, design §17 item 8 (black first pictures on the secure desktop) has no measurement on A.
