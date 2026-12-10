
### Machines (`enum`)

| Platform | Label | OS build | Arch | Session | Adapter | Outputs | Keyboard layout |
|---|---|---|---|---|---|---|---|
| A | console | 26200 | x86_64 | 1 | AMD RadeonT 610M (0x1002:0x1506) | \\.\DISPLAY1 [0, 0, 1920, 1080] | 0x00000000 |
| A | console | 26200 | x86_64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x00000000 |

### Capture (`dup`, `gdi`)

| Platform | Label | Method | Session | Session state | Works | API | Pictures/s avg / max | Dirty / move rects | Time-outs | Errors | Recoveries | Down | Desktops | Black | Process end |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| A | console-1 | dup output 0 | 1 | console/active | yes | DuplicateOutput1 | 34.7 / 60 | 2400 / 0 | 12 | none | 0 | 0 of 60 s | Default | 0 of 6 snapshots | normal |
| A | console-1 | gdi | 1 | console/active | yes | - | 8.4 / 10 | n/a | 0 | none | 0 | 0 of 60 s | Default | 0 of 598 frames | normal |
| A | console-2 | dup output 0 | 1 | console/active | yes | DuplicateOutput1 | 11.8 / 60 | 1302 / 0 | 47 | DXGI_ERROR_ACCESS_LOST x4 | 4, max 123 ms | 0 of 60 s | Default, Winlogon | 2 of 14 snapshots | normal |
| A | console-2 | gdi | 4 | console/active | yes | - | 4.0 / 10 | n/a | 0 | E_ACCESSDENIED x1 | 1, max 116 ms | 0 of 60 s | Default, Winlogon | 5 of 596 frames | normal |
| A | console-3 | dup output 0 | 1 | console/active | yes | DuplicateOutput1 | 4.1 / 28 | 321 / 0 | 55 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 94 ms | 0 of 45 s | Default, Winlogon | 0 of 10 snapshots | normal |
| A | console-3 | gdi | 4 | console/active | yes | - | 3.1 / 9 | n/a | 0 | E_ACCESSDENIED x1 | 1, max 94 ms | 0 of 45 s | Default, Winlogon | 0 of 447 frames | normal |
| A | console-4a | dup output 0 | 1 | console/active | yes | DuplicateOutput1 | 14.5 / 39 | 659 / 0 | 6 | DXGI_ERROR_ACCESS_LOST x1 | 0 | 0 of 20 s | Default | 0 of 5 snapshots | **died after 21 s** (exit code 1073807364) |
| A | console-4a | gdi | 4 | console/active | yes | - | 5.4 / 8 | n/a | 0 | none | 0 | 0 of 9 s | Default | 0 of 90 frames | **died after 9 s** (exit code 1073807364) |
| A | console-4b | dup output 0 | 3 | console/connected, console/active | yes | DuplicateOutput1 | 12.6 / 54 | 3356 / 0 | 29 | DXGI_ERROR_ACCESS_LOST x4 | 4, max 315 ms | 0 of 90 s | Winlogon, Default | 0 of 20 snapshots | normal |
| A | console-4b | dup output 0 | 6 | console/connected, console/active | yes | DuplicateOutput1 | 20.0 / 60 | 3884 / 0 | 26 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 360 ms | 0 of 90 s | Winlogon, Default | 0 of 18 snapshots | normal |
| A | console-5 | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 12.3 / 59 | 1912 / 0 | 31 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 190 ms | 0 of 60 s | Default | 0 of 14 snapshots | normal |
| A | console-5 | gdi | 3 | console/active | yes | - | 3.8 / 10 | n/a | 0 | none | 0 | 0 of 60 s | Default | 1 of 598 frames | normal |
| A | console-8 | dup output 0 | 3 | console/active | **no** | - | 0.0 / 0 | 0 / 0 | 0 | DXGI_ERROR_NOT_CURRENTLY_AVAILABLE x58 | 0 | 30 of 30 s | Default | 0 of 0 snapshots | normal |
| A | console-8-app | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 8.7 / 37 | 680 / 0 | 17 | none | 0 | 0 of 30 s | Default | 0 of 0 snapshots | normal |
| A | console-8-other | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 9.5 / 47 | 1321 / 0 | 36 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | console-8-other | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 9.5 / 48 | 1321 / 0 | 36 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | console-8-other | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 9.5 / 48 | 1321 / 0 | 36 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| A | console-8-other | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 9.6 / 48 | 1322 / 0 | 36 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |

### Input (`input-test`)

| Platform | Label | Session | Desktop | Key events sent | Pointer positions reached | Process end |
|---|---|---|---|---|---|---|
| A | console-10-desktop | 4 | Default | 14 of 14 | 5 of 5 | normal |
| A | console-10-desktop | 4 | Winlogon | 14 of 14 | 5 of 5 | normal |
| A | console-10-lock | 4 | Winlogon | 14 of 14 | 5 of 5 | normal |

### Secure attention sequence (`sas`)

| Platform | Time (UTC) | Session | Token | SoftwareSASGeneration | Called | Input desktop | Errors |
|---|---|---|---|---|---|---|---|
| A | 2026-12-09T23:21:21.771Z | 3 | none | 0 | yes | Default -> Default | none |
| A | 2026-12-09T23:21:46.512Z | 3 | none | 1 | yes | Default -> Winlogon | none |
| A | 2026-12-09T23:22:40.049Z | 3 | system-ui | 3 | yes | Default -> Winlogon | none |
| A | 2026-12-09T23:23:06.427Z | 3 | helper-user | 3 | yes | Default -> Winlogon | none |
| A | 2026-12-09T23:23:49.206Z | 4 | helper-user | 3 | yes | Winlogon -> Winlogon | none |
| A | 2026-12-09T23:25:29.616Z | 4 | helper-user | 3 | yes | Default -> Winlogon | none |
