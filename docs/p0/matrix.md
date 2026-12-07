# P0 behaviour matrix

Template. Copy it to `docs/p0/results/<platform>/matrix.md` and fill it in. `scripts/summarise-probe-logs.py` prints most values; **Picture correct?** and the notes need a person. Write "not tested" where a test was skipped.

Platform: A / B / C / D. Machine: . GPU: . Windows edition and build: . Probe from CI run: .

## Capture

As LocalSystem, launched into the session.

| # | State | Session | Method | Works? | Pictures/s avg / max | Dirty / move rects | Errors | Recovery (max) | Picture correct? | Notes |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Normal desktop, idle and active | console | `dup` | | | | | | | |
| 1 | Normal desktop, idle and active | console | `gdi` | | | | | | | |
| 1 | Normal desktop, idle and active | rdp | `dup` | | | | | | | |
| 1 | Normal desktop, idle and active | rdp | `gdi` | | | | | | | |
| 2 | Lock and unlock | console | `dup` | | | | | | | |
| 2 | Lock and unlock | console | `gdi` | | | | | | | |
| 2 | Lock and unlock | rdp | `dup` | | | | | | | |
| 2 | Lock and unlock | rdp | `gdi` | | | | | | | |
| 3 | UAC prompt | console | `dup` | | | | | | | |
| 3 | UAC prompt | console | `gdi` | | | | | | | |
| 3 | UAC prompt | rdp | `dup` | | | | | | | |
| 3 | UAC prompt | rdp | `gdi` | | | | | | | |
| 4a | Sign out: does the process survive? | console | `dup` | | | | | | | |
| 4a | Sign out: does the process survive? | console | `gdi` | | | | | | | |
| 4a | Sign out: does the process survive? | rdp | `dup` | | | | | | | |
| 4a | Sign out: does the process survive? | rdp | `gdi` | | | | | | | |
| 4b | Logon screen, then sign in | console | `dup` | | | | | | | |
| 4b | Logon screen, then sign in | console | `gdi` | | | | | | | |
| 5 | Resolution change | console | `dup` | | | | | | | |
| 5 | Resolution change | console | `gdi` | | | | | | | |
| 5 | Resolution change | rdp | `dup` | | | | | | | |
| 5 | Resolution change | rdp | `gdi` | | | | | | | |
| 6 | RDP connect, disconnect, reconnect | rdp | `dup` | | | | | | | |
| 6 | RDP connect, disconnect, reconnect | rdp | `gdi` | | | | | | | |
| 7 | RDP client minimised | rdp | `dup` | | | | | | | |
| 7 | RDP client minimised | rdp | `gdi` | | | | | | | |
| 8 | Other duplication users | console | `dup` | | | | | | | |
| 8 | Other duplication users | rdp | `dup` | | | | | | | |

## Sessions (test 6)

| Moment | Session of the user (id, state) | Console session id | Physical screen shows |
|---|---|---|---|
| Before RDP | | | |
| RDP connected | | | |
| RDP disconnected | | | |
| RDP connected again | | | |

## Secure attention sequence (test 9)

| Session | Policy | Token | Ctrl+Alt+Del screen appeared? |
|---|---|---|---|
| console | 0 | none | |
| console | 1 | none | |
| console | 3 | none | |
| console | 3 | system-ui | |
| console | 3 | helper-user | |
| console, locked | 3 | none | |
| rdp | 0 | none | |
| rdp | 1 | none | |
| rdp | 3 | none | |
| rdp | 3 | system-ui | |
| rdp | 3 | helper-user | |

For RDP rows, write which screen changed: the RDP session or the physical one.

## Input (test 10)

| Session | Desktop | Text arrived? | Pointer moved? |
|---|---|---|---|
| console | normal | | |
| console | lock screen | | |
| rdp | normal | | |
| rdp | lock screen | | |

## Platform C only

Adapter and output names: . Console resolution: . Keyboard layout: .

## Reading the logs

Each line of a `.jsonl` file is one record. `event` says what it is, `ms` is the time since the start of the process.

| Event | Meaning |
|---|---|
| `start` | Machine, session, account, desktops, arguments. Always first. |
| `end` | Normal end. If it is missing, the process was killed; the `service` log has its exit code (`child_exited`). |
| `frame` | One `AcquireNextFrame` or `BitBlt`. `image_updated: false` means that only the pointer changed. |
| `summary` | Counts since the last summary, about once a second. `up: false` means that no picture has arrived since the last failure. `frames` and `timeouts` are left out when they are zero. |
| `api_error` | A failed Windows call: function, code, symbolic name. |
| `recovered` | First new picture after a failure. `after_ms` is the gap, `cause` the first error. |
| `desktop_attached` | The thread moved to another desktop (`Default`, `Winlogon`). |
| `dup_created` | A new duplication, with the API that worked. |
| `snapshot` | A saved PNG. `black` means that every pixel is black. |
| `sessions`, `session_change` | Session list, and notifications from Windows. |

Useful filter: `jq -c 'select(.event != "frame")' <file>`.

In the summary, "Works" only means that pictures arrived. It does not mean that they were correct.
