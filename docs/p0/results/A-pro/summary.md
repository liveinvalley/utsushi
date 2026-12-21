
### Machines (`enum`)

| Platform | Label | OS build | Arch | Session | Adapter | Outputs | Keyboard layout |
|---|---|---|---|---|---|---|---|
| A | console | 26300 | x86_64 | 1 | Intel(R) Iris(R) Xe Graphics (0x8086:0x9A49) | \\.\DISPLAY1 [0, 0, 1920, 1080] | 0x00000000 |
| A | console | 26300 | x86_64 | 1 | Intel(R) Iris(R) Xe Graphics (0x8086:0x9A49) | \\.\DISPLAY1 [0, 0, 1920, 1080] | 0x00000000 |
| A | console | 26300 | x86_64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x00000000 |
| A | console | 26300 | x86_64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x00000000 |
| A | rdp | 26300 | x86_64 | 1 | Intel(R) Iris(R) Xe Graphics (0x8086:0x9A49) | \\.\DISPLAY33 [0, 0, 1920, 1080] | 0x00000000 |
| A | rdp | 26300 | x86_64 | 1 | Intel(R) Iris(R) Xe Graphics (0x8086:0x9A49) | none | 0x00000000 |
| A | rdp | 26300 | x86_64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x00000000 |

### Capture (`dup`, `gdi`)

| Platform | Label | Method | Session | Session state | Works | API | Pictures/s avg / max | Dirty / move rects | Time-outs | Errors | Recoveries | Down | Desktops | Black | Process end |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| A | rdp-1 | dup output 0 | 1 | rdp/active | yes | DuplicateOutput1 | 18.4 / 33 | 1278 / 0 | 8 | none | 0 | 0 of 60 s | Default | 0 of 7 snapshots | normal |
| A | rdp-1 | gdi | 1 | rdp/active | yes | - | 4.4 / 10 | n/a | 0 | none | 0 | 0 of 60 s | Default | 0 of 597 frames | normal |
| A | rdp-2 | dup output 0 | 1 | rdp/active | yes | DuplicateOutput1 | 0.8 / 6 | 100 / 0 | 80 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 77 ms | 0 of 60 s | Default, Winlogon | 1 of 13 snapshots | normal |
| A | rdp-2 | gdi | 1 | rdp/active | yes | - | 0.8 / 4 | n/a | 0 | none | 0 | 0 of 60 s | Default, Winlogon | 0 of 597 frames | normal |
| A | rdp-3 | dup output 0 | 1 | rdp/active | yes | DuplicateOutput1 | 1.6 / 14 | 118 / 0 | 57 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 76 ms | 0 of 45 s | Default, Winlogon | 0 of 10 snapshots | normal |
| A | rdp-3 | gdi | 1 | rdp/active | yes | - | 1.5 / 7 | n/a | 0 | E_ACCESSDENIED x1 | 1, max 110 ms | 0 of 45 s | Default, Winlogon | 0 of 447 frames | normal |
| A | rdp-4a | dup output 0 | 1 | rdp/active | yes | DuplicateOutput1 | 2.1 / 12 | 57 / 0 | 23 | none | 0 | 0 of 18 s | Default | 0 of 4 snapshots | **died after 18 s** (exit code 1073807364) |
| A | rdp-4a | gdi | 4 | rdp/active | yes | - | 1.2 / 7 | n/a | 0 | none | 0 | 0 of 17 s | Default | 0 of 170 frames | **died after 18 s** (exit code 1073807364) |
| A | rdp-5 | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 0.2 / 3 | 14 / 0 | 105 | none | 0 | 0 of 60 s | Default | 0 of 12 snapshots | normal |
| A | rdp-5 | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 0.4 / 6 | 25 / 0 | 100 | none | 0 | 0 of 60 s | Default | 0 of 12 snapshots | normal |
| A | rdp-5 | gdi | 5 | rdp/active | yes | - | 0.1 / 1 | n/a | 0 | none | 0 | 0 of 60 s | Default | 0 of 598 frames | normal |
| A | rdp-5 | gdi | 5 | rdp/active | yes | - | 0.6 / 7 | n/a | 0 | none | 0 | 0 of 60 s | Default | 0 of 596 frames | normal |
| A | rdp-6 | dup output 0 | 5 | rdp/active, console/disconnected | yes | DuplicateOutput1 | 0.3 / 4 | 75 / 0 | 141 | DXGI_ERROR_ACCESS_LOST x1, DXGI_ERROR_NOT_FOUND x13 | 1, max 13193 ms | 13 of 90 s | Default, Winlogon | 0 of 16 snapshots | normal |
| A | rdp-6 | dup output 0 | 5 | rdp/active, console/disconnected | yes | DuplicateOutput1 | 1.0 / 8 | 167 / 0 | 85 | DXGI_ERROR_ACCESS_LOST x1, DXGI_ERROR_NOT_FOUND x27, E_ACCESSDENIED x2 | 1, max 28288 ms | 28 of 90 s | Default, Winlogon | 0 of 13 snapshots | normal |
| A | rdp-6 | gdi | 5 | rdp/active, console/active, console/disconnected | yes | - | 1.0 / 10 | n/a | 0 | E_ACCESSDENIED x193 | 2, max 19292 ms | 20 of 90 s | Default, Winlogon | 4 of 701 frames | normal |
| A | rdp-7 | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 19.0 / 33 | 1882 / 0 | 0 | DXGI_ERROR_ACCESS_LOST x2, E_ACCESSDENIED x22 | 1, max 11590 ms | 12 of 60 s | Default | 0 of 11 snapshots | normal |
| A | rdp-7 | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 6.6 / 20 | 775 / 0 | 0 | DXGI_ERROR_ACCESS_LOST x1, E_ACCESSDENIED x60 | 1, max 30860 ms | 31 of 60 s | Default | 0 of 7 snapshots | normal |
| A | rdp-7 | gdi | 5 | rdp/active | yes | - | 4.2 / 10 | n/a | 0 | E_ACCESSDENIED x347 | 1, max 34886 ms | 35 of 60 s | Default | 0 of 251 frames | normal |
| A | rdp-7 | gdi | 5 | rdp/active | yes | - | 4.5 / 10 | n/a | 0 | E_ACCESSDENIED x328 | 0 | 34 of 60 s | Default | 1 of 269 frames | normal |
| A | rdp-7 | gdi | 5 | rdp/active, console/active, console/disconnected | yes | - | 0.3 / 4 | n/a | 0 | E_ACCESSDENIED x250 | 2, max 25390 ms | 25 of 60 s | Default, Winlogon | 5 of 342 frames | normal |
| A | rdp-8 | dup output 0 | 5 | rdp/active | **no** | - | 0.0 / 0 | 0 / 0 | 0 | DXGI_ERROR_NOT_CURRENTLY_AVAILABLE x58 | 0 | 30 of 30 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8 | dup output 0 | 5 | rdp/active | **no** | - | 0.0 / 0 | 0 / 0 | 0 | DXGI_ERROR_NOT_CURRENTLY_AVAILABLE x58 | 0 | 30 of 30 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-app | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 0.1 / 1 | 5 / 0 | 57 | none | 0 | 0 of 30 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-app | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 0.2 / 3 | 8 / 0 | 57 | none | 0 | 0 of 30 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-other | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 0.1 / 5 | 14 / 0 | 110 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-other | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 0.1 / 5 | 14 / 0 | 110 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-other | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 0.1 / 5 | 14 / 0 | 110 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-other | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 0.1 / 5 | 14 / 0 | 110 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-other | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 2.0 / 11 | 218 / 0 | 73 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-other | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 2.0 / 11 | 218 / 0 | 73 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-other | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 2.0 / 11 | 218 / 0 | 73 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | rdp-8-other | dup output 0 | 5 | rdp/active | yes | DuplicateOutput1 | 2.0 / 11 | 218 / 0 | 73 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |

### Input (`input-test`)

| Platform | Label | Session | Desktop | Key events sent | Pointer positions reached | Process end |
|---|---|---|---|---|---|---|
| A | rdp-10-desktop | 5 | Default | 14 of 14 | 5 of 5 | normal |
| A | rdp-10-desktop | 5 | Default | 14 of 14 | 5 of 5 | normal |
| A | rdp-10-lock | 5 | Winlogon | 14 of 14 | 5 of 5 | normal |
| A | rdp-10-lock | 5 | Winlogon | 14 of 14 | 5 of 5 | normal |

### Secure attention sequence (`sas`)

| Platform | Time (UTC) | Session | Token | SoftwareSASGeneration | Called | Input desktop | Errors |
|---|---|---|---|---|---|---|---|
| A | 2026-12-21T10:20:41.415Z | 5 | none | 1 | yes | Default -> Default | none |
| A | 2026-12-21T10:21:09.686Z | 5 | none | 3 | yes | Default -> Default | none |
| A | 2026-12-21T10:21:45.434Z | 5 | none | 3 | yes | Default -> Default | none |
| A | 2026-12-21T10:22:43.180Z | 5 | system-ui | 3 | yes | Default -> Default | none |
| A | 2026-12-21T10:23:54.783Z | 5 | system-ui | 3 | yes | Default -> Default | none |
| A | 2026-12-21T10:24:25.545Z | 5 | helper-user | 3 | yes | Default -> Winlogon | none |
| A | 2026-12-21T10:25:38.617Z | 5 | helper-user | 3 | yes | Winlogon -> Winlogon | none |
| A | 2026-12-21T10:26:34.541Z | 5 | helper-user | 3 | yes | Winlogon -> Winlogon | none |
| A | 2026-12-21T10:57:25.082Z | 5 | none | 1 | yes | Default -> Default | none |
| A | 2026-12-21T11:01:17.866Z | 5 | none | 3 | yes | Default -> Default | none |
| A | 2026-12-21T11:04:05.043Z | 5 | system-ui | 3 | yes | Default -> Default | none |
| A | 2026-12-21T11:04:29.880Z | 5 | helper-user | 3 | yes | Default -> Default | none |
| A | 2026-12-21T11:05:10.963Z | 5 | helper-user | 3 | yes | Winlogon -> Winlogon | none |
