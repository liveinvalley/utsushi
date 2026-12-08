
### Machines (`enum`)

| Platform | Label | OS build | Arch | Session | Adapter | Outputs | Keyboard layout |
|---|---|---|---|---|---|---|---|
| C | console | 26100 | x86_64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | \\.\DISPLAY1 [0, 0, 800, 600] | 0x04090409 |
| C | console | 26100 | x86_64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x04090409 |

### Capture (`dup`, `gdi`)

| Platform | Label | Method | Session | Session state | Works | API | Pictures/s avg / max | Dirty / move rects | Time-outs | Errors | Recoveries | Down | Desktops | Black | Process end |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| C | console-1 | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 0.1 / 1 | 1 / 0 | 30 | none | 0 | 0 of 15 s | Default | 0 of 4 snapshots | normal |
| C | console-1 | gdi | 3 | console/active | yes | - | 0.2 / 2 | n/a | 0 | none | 0 | 0 of 15 s | Default | 0 of 150 frames | normal |
| C | console-1-logon | dup output 0 | 1 | console/connected | yes | DuplicateOutput1 | 0.1 / 1 | 3 / 0 | 59 | none | 0 | 0 of 30 s | Winlogon | 0 of 6 snapshots | normal |
| C | console-1-logon | gdi | 1 | console/connected | yes | - | 0.0 / 1 | n/a | 0 | none | 0 | 0 of 30 s | Winlogon | 0 of 296 frames | normal |
| C | console-10-lock-after | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 0.2 / 1 | 1 / 0 | 8 | none | 0 | 0 of 4 s | Default | 0 of 3 snapshots | normal |
| C | console-2 | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 0.8 / 12 | 40 / 0 | 57 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 58 ms | 0 of 30 s | Default, Winlogon | 2 of 8 snapshots | normal |
| C | console-3 | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 0.3 / 4 | 11 / 0 | 67 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 27 ms | 0 of 35 s | Default, Winlogon | 0 of 8 snapshots | normal |
| C | console-6 | dup output 0 | 1 | console/connected | yes | DuplicateOutput1 | 0.0 / 1 | 7 / 0 | 176 | none | 0 | 0 of 90 s | Winlogon | 0 of 9 snapshots | normal |
| C | console-9-locked-after | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 0.9 / 2 | 4 / 0 | 8 | none | 0 | 0 of 4 s | Winlogon | 0 of 3 snapshots | normal |
| C | rdp-10-lock-after | dup output 0 | 2 | rdp/active | yes | DuplicateOutput1 | 0.2 / 1 | 1 / 0 | 8 | none | 0 | 0 of 4 s | Winlogon | 0 of 3 snapshots | normal |
| C | rdp-2 | dup output 0 | 2 | rdp/active | yes | DuplicateOutput1 | 0.4 / 5 | 16 / 0 | 49 | DXGI_ERROR_ACCESS_LOST x1 | 1, max 68 ms | 0 of 30 s | Default, Winlogon | 0 of 7 snapshots | normal |
| C | rdp-2 | gdi | 2 | rdp/active | yes | - | 0.2 / 3 | n/a | 0 | none | 0 | 0 of 30 s | Default, Winlogon | 1 of 298 frames | normal |
| C | rdp-3 | dup output 0 | 2 | rdp/active | yes | DuplicateOutput1 | 0.2 / 4 | 8 / 0 | 66 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 37 ms | 1 of 35 s | Default, Winlogon | 0 of 8 snapshots | normal |
| C | rdp-3 | gdi | 2 | rdp/active | yes | - | 0.1 / 1 | n/a | 0 | E_ACCESSDENIED x1 | 1, max 102 ms | 0 of 35 s | Default, Winlogon | 0 of 348 frames | normal |
| C | rdp-4a | dup output 0 | 2 | rdp/active | yes | DuplicateOutput1 | 0.1 / 1 | 1 / 0 | 21 | none | 0 | 0 of 11 s | Default | 0 of 3 snapshots | **died after 11 s** (exit code 11) |
| C | rdp-5 | dup output 0 | 2 | rdp/active, console/active, console/disconnected | yes | DuplicateOutput1 | 0.1 / 2 | 5 / 0 | 129 | DXGI_ERROR_ACCESS_LOST x1, DXGI_ERROR_NOT_FOUND x4 | 1, max 4110 ms | 4 of 70 s | Default, Winlogon | 0 of 14 snapshots | normal |
| C | rdp-5 | gdi | 2 | rdp/active, console/disconnected | yes | - | 0.1 / 4 | n/a | 0 | E_ACCESSDENIED x24 | 1, max 2674 ms | 2 of 70 s | Default, Winlogon | 5 of 585 frames | normal |
| C | rdp-6 | dup output 0 | 2 | rdp/active, console/disconnected | yes | DuplicateOutput1 | 0.1 / 2 | 7 / 0 | 122 | DXGI_ERROR_ACCESS_LOST x1, DXGI_ERROR_NOT_FOUND x27 | 1, max 27181 ms | 27 of 90 s | Default, Winlogon | 0 of 7 snapshots | normal |
| C | rdp-9-locked-after | dup output 0 | 2 | rdp/active | yes | DuplicateOutput1 | 0.2 / 1 | 1 / 0 | 8 | none | 0 | 0 of 4 s | Winlogon | 0 of 3 snapshots | normal |

### Input (`input-test`)

| Platform | Label | Session | Desktop | Key events sent | Pointer positions reached | Process end |
|---|---|---|---|---|---|---|
| C | console-10-desktop | 3 | Default | 14 of 14 | 5 of 5 | normal |
| C | console-10-lock | 3 | Default | 14 of 14 | 5 of 5 | normal |
| C | rdp-10-lock | 2 | Winlogon | 14 of 14 | 5 of 5 | normal |

### Secure attention sequence (`sas`)

| Platform | Time (UTC) | Session | Token | SoftwareSASGeneration | Called | Input desktop | Errors |
|---|---|---|---|---|---|---|---|
| C | 2026-12-08T01:03:37.206Z | 2 | helper-user | 3 | yes | Winlogon -> Winlogon | none |
| C | 2026-12-08T01:14:56.664Z | 3 | none | 0 | yes | Default -> Default | none |
| C | 2026-12-08T01:15:06.355Z | 3 | none | 1 | yes | Default -> Winlogon | none |
| C | 2026-12-08T01:15:16.010Z | 3 | system-ui | 3 | yes | Default -> Winlogon | none |
| C | 2026-12-08T01:15:25.669Z | 3 | helper-user | 3 | yes | Default -> Winlogon | none |
| C | 2026-12-08T01:15:35.336Z | 3 | system | 1 | yes | Default -> Default | none |
| C | 2026-12-08T01:17:26.945Z | 3 | helper-user | 3 | yes | Default -> Winlogon | none |
