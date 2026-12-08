
### Machines (`enum`)

| Platform | Label | OS build | Arch | Session | Adapter | Outputs | Keyboard layout |
|---|---|---|---|---|---|---|---|
| C | console | 26100 | x86_64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | \\.\DISPLAY1 [0, 0, 800, 600] | 0x04090409 |
| C | console | 26100 | x86_64 | 1 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x04090409 |
| C | rdp | 26100 | x86_64 | 2 | Microsoft Basic Render Driver (0x1414:0x008C) | \\.\DISPLAY1 [0, 0, 1280, 800] | 0x04090409 |
| C | rdp | 26100 | x86_64 | 2 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x04090409 |
| C | rdp | 26100 | x86_64 | 2 | Microsoft Basic Render Driver (0x1414:0x008C) | none | 0x04090409 |

### Capture (`dup`, `gdi`)

| Platform | Label | Method | Session | Session state | Works | API | Pictures/s avg / max | Dirty / move rects | Time-outs | Errors | Recoveries | Down | Desktops | Black | Process end |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| C | console-1-logon | dup output 0 | 1 | console/connected | yes | DuplicateOutput1 | 0.1 / 1 | 3 / 0 | 59 | none | 0 | 0 of 30 s | Winlogon | 0 of 6 snapshots | normal |
| C | console-1-logon | gdi | 1 | console/connected | yes | - | 0.1 / 1 | n/a | 0 | none | 0 | 0 of 30 s | Winlogon | 0 of 299 frames | normal |
| C | console-9-after | dup output 0 | 1 | console/connected | yes | DuplicateOutput1 | 0.2 / 1 | 1 / 0 | 8 | none | 0 | 0 of 4 s | Winlogon | 0 of 3 snapshots | normal |
| C | console-9-after | dup output 0 | 1 | console/connected | yes | DuplicateOutput1 | 1.5 / 4 | 6 / 0 | 4 | none | 0 | 0 of 4 s | Winlogon | 0 of 2 snapshots | normal |
| C | console-9-before | dup output 0 | 1 | console/connected | yes | DuplicateOutput1 | 0.2 / 1 | 1 / 0 | 8 | none | 0 | 0 of 4 s | Winlogon | 0 of 3 snapshots | normal |
| C | console-9-before | dup output 0 | 1 | console/connected | yes | DuplicateOutput1 | 0.2 / 1 | 1 / 0 | 8 | none | 0 | 0 of 4 s | Winlogon | 0 of 3 snapshots | normal |
| C | rdp-1 | dup output 0 | 2 | rdp/active | yes | DuplicateOutput1 | 0.1 / 2 | 5 / 0 | 55 | none | 0 | 0 of 30 s | Default | 0 of 6 snapshots | normal |
| C | rdp-1 | gdi | 2 | rdp/active | yes | - | 0.2 / 3 | n/a | 0 | none | 0 | 0 of 30 s | Default | 0 of 299 frames | normal |

### Input (`input-test`)

| Platform | Label | Session | Desktop | Key events sent | Pointer positions reached | Process end |
|---|---|---|---|---|---|---|
| C | rdp-10-desktop | 2 | Default | 14 of 14 | 5 of 5 | normal |

### Secure attention sequence (`sas`)

| Platform | Time (UTC) | Session | Token | SoftwareSASGeneration | Called | Input desktop | Errors |
|---|---|---|---|---|---|---|---|
| C | 2026-12-08T00:12:52.288Z | 2 | none | 0 | yes | Default -> Default | none |
| C | 2026-12-08T00:13:03.326Z | 2 | none | 1 | yes | Default -> Default | none |
| C | 2026-12-08T00:13:14.088Z | 2 | none | 3 | yes | Default -> Default | none |
| C | 2026-12-08T00:13:24.841Z | 2 | system-ui | 3 | yes | Default -> Default | none |
| C | 2026-12-08T00:13:35.618Z | 2 | helper-user | 3 | yes | Default -> Winlogon | none |
| C | 2026-12-08T00:13:46.647Z | 2 | system | 3 | yes | Default -> Default | none |
| C | 2026-12-08T00:15:55.232Z | 1 | none | 1 | yes | Winlogon -> Winlogon | none |
| C | 2026-12-08T00:17:43.245Z | 1 | none | 1 | yes | Winlogon -> Winlogon | none |
