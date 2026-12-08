
### Machines (`enum`)

| Platform | Label | OS build | Arch | Session | Adapter | Outputs | Keyboard layout |
|---|---|---|---|---|---|---|---|
| B | console | 26300 | aarch64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x00000000 |
| B | console | 26300 | aarch64 | 1 | Qualcomm(R) Adreno(TM) X1-85 GPU (0x4D4F4351:0x36334330) | \\.\DISPLAY1 [0, 0, 2880, 1800] | 0x00000000 |

### Capture (`dup`, `gdi`)

| Platform | Label | Method | Session | Session state | Works | API | Pictures/s avg / max | Dirty / move rects | Time-outs | Errors | Recoveries | Down | Desktops | Black | Process end |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| B | console-1 | dup output 0 | 1 | console/active | yes | DuplicateOutput1 | 18.2 / 61 | 1854 / 0 | 31 | none | 0 | 0 of 60 s | Default | 0 of 6 snapshots | normal |
| B | console-2 | dup output 0 | 1 | console/active | yes | DuplicateOutput1 | 9.5 / 61 | 907 / 0 | 53 | DXGI_ERROR_ACCESS_LOST x4 | 4, max 66 ms | 0 of 60 s | Default, Winlogon | 2 of 15 snapshots | normal |
| B | console-3 | dup output 0 | 1 | console/active | yes | DuplicateOutput1 | 10.2 / 58 | 965 / 0 | 52 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 39 ms | 0 of 45 s | Default, Winlogon | 0 of 10 snapshots | normal |
| B | console-4a | dup output 0 | 1 | console/active | yes | DuplicateOutput1 | 8.4 / 36 | 281 / 0 | 14 | DXGI_ERROR_ACCESS_LOST x1 | 1, max 40 ms | 0 of 19 s | Default, Winlogon | 0 of 5 snapshots | **died after 20 s** (exit code 1073807364) |
| B | console-4b | dup output 0 | 3 | console/connected, console/active | yes | DuplicateOutput1 | 17.8 / 59 | 3114 / 0 | 79 | DXGI_ERROR_ACCESS_LOST x4 | 4, max 46 ms | 0 of 90 s | Winlogon, Default | 0 of 21 snapshots | normal |
| B | console-5 | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 17.2 / 54 | 2289 / 0 | 33 | DXGI_ERROR_ACCESS_LOST x2 | 2, max 80 ms | 0 of 60 s | Default | 0 of 14 snapshots | normal |
| B | console-8 | dup output 0 | 3 | console/active | **no** | - | 0.0 / 0 | 0 / 0 | 0 | DXGI_ERROR_NOT_CURRENTLY_AVAILABLE x58 | 0 | 30 of 30 s | Default | 0 of 0 snapshots | normal |
| B | console-8-app | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 33.3 / 59 | 1885 / 0 | 1 | none | 0 | 0 of 30 s | Default | 0 of 0 snapshots | normal |
| B | console-8-other | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 6.3 / 57 | 575 / 0 | 74 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| B | console-8-other | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 6.3 / 57 | 576 / 0 | 74 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| B | console-8-other | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 6.3 / 58 | 575 / 0 | 74 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |
| B | console-8-other | dup output 0 | 3 | console/active | yes | DuplicateOutput1 | 6.3 / 58 | 577 / 0 | 74 | none | 0 | 0 of 60 s | Default | 0 of 0 snapshots | normal |

### Input (`input-test`)

| Platform | Label | Session | Desktop | Key events sent | Pointer positions reached | Process end |
|---|---|---|---|---|---|---|
| B | console-10-desktop | 3 | Default | 14 of 14 | 5 of 5 | normal |
| B | console-10-lock | 3 | Default | 14 of 14 | 5 of 5 | normal |
| B | console-10-lock | 3 | Winlogon | 14 of 14 | 3 of 5 | normal |
| B | console-10-lock | 3 | Winlogon | 14 of 14 | 5 of 5 | normal |
| B | console-10-lock | 3 | Winlogon | 14 of 14 | 5 of 5 | normal |
| B | console-10-lock | 4 | - | 0 of 0 | 0 of 0 | **died after 4 s** (exit code 1073807364) |

### Secure attention sequence (`sas`)

| Platform | Time (UTC) | Session | Token | SoftwareSASGeneration | Called | Input desktop | Errors |
|---|---|---|---|---|---|---|---|
| B | 2026-12-07T11:21:22.385Z | 3 | system | 0 | yes | - | none |
| B | 2026-12-07T11:21:54.823Z | 3 | system | 1 | yes | - | none |
| B | 2026-12-07T11:22:37.390Z | 3 | user | 1 | yes | - | none |
| B | 2026-12-07T11:23:28.620Z | 3 | user | 1 | yes | - | none |
| B | 2026-12-08T00:05:21.164Z | 3 | none | 1 | yes | Default -> Winlogon | none |
| B | 2026-12-08T00:06:16.994Z | 3 | none | 3 | yes | Default -> Default | none |
| B | 2026-12-08T00:06:36.283Z | 3 | system-ui | 3 | yes | Default -> Default | none |
| B | 2026-12-08T00:06:57.102Z | 3 | helper-user | 3 | yes | Default -> Default | none |
| B | 2026-12-08T00:07:43.778Z | 3 | none | 3 | yes | Default -> Default | none |
