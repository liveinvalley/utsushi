# P0 stage 4 report: capture probe

Date: 2026-12-07. Branch: `p0/stage-4-capture-probe`. Pull request: <https://github.com/liveinvalley/utsushi/pull/4>.

## Status

Complete. Both Windows CI jobs build the probe, the procedure and the matrix template exist, and the summariser runs on the hand-made sample log and on real logs from CI.

## Done

- `tools/utsushi-probe`: all subcommands of the instruction.
- [hardware-test-procedure.md](hardware-test-procedure.md), [matrix.md](matrix.md), `scripts/summarise-probe-logs.py` with a sample log in `scripts/testdata/probe-logs/sample`.
- Owner decisions from stage 3: the CRT is linked statically (`.cargo/config.toml`), and CI runs `clippy` for both Windows targets. `VCRUNTIME140.dll` is no longer needed.
- `scripts/probe-smoke-test.ps1`: CI runs the probe on both Windows runners, also as LocalSystem through the service, and locks the screen during a capture. Logs and pictures are kept as artefacts `probe-logs-x64` and `probe-logs-arm64`.
- Fixed: `scripts/xbuild.sh` was not executable in the repository.

## Added to the instruction

| Addition | Reason |
|---|---|
| `--label` | Ties a log to a row of the matrix. |
| `--session console` and `--session rdp` | Session ids change; the procedure can be pasted as it is. |
| `--delay` for `launch` and `sas` | Tests on the lock and logon screens. |
| `sas --token` | Compares calls with and without impersonation. |
| `desktop-check` | Shows whether `SendSAS` had an effect. |
| `dup` attaches to the input desktop before every attempt, not only after `ACCESS_LOST` | Otherwise a start on the lock screen could never succeed. |
| 100 ms pause if access is lost again before the first frame | Prevents a busy loop. |
| Launched probes have no console | Closer to the future helper; a console adds its own reasons to end at sign-out. |

## Observed in CI

GitHub runners: virtual machines, Microsoft Basic Render Driver, 1024x768, console session. These are **not** results for platforms A to D.

| | x64 (build 26100) | arm64 (build 26200) |
|---|---|---|
| `dup` and `gdi` as LocalSystem launched into the session | work | work |
| API | `DuplicateOutput1` | `DuplicateOutput1` |
| Lock during `dup` | `ACCESS_LOST`, new picture after 31 ms | `ACCESS_LOST` twice, new picture after 8 ms and 39 ms |
| Desktop after locking | `Winlogon`; lock screen captured correctly by `dup` | `Winlogon` for about 0.5 s, then `Default` again |
| `input-test`, normal desktop | all events accepted, pointer positions exact | same |
| `sas` | see below | see below |

On arm64 the runner showed the same desktop picture before and after the lock, so it apparently did not stay locked. The cause is unknown.

## For the Architect

1. **The first frame of a new duplication can be black.** If `LastPresentTime` is 0, the frame carries only a pointer update and its picture is black. The helper must wait for a frame with a present time before it publishes a picture.
2. The first real picture after a desktop switch can also be black for a moment.
3. `GetThreadDpiAwarenessContext` does not report Per-Monitor-V2 in Session 0, in spite of the manifest. In the interactive session it does.

4. **`SendSAS` does not work as design section 12.3 describes.** On platform B the screen never appeared, so CI compared ways to call it. The result is the input desktop after the call; it is the same on x64 and arm64.

   | `--token` | Who calls, and how | Policy 0 | 1 (services) | 2 (applications) | 3 (both) |
   |---|---|---|---|---|---|
   | `none` | Service, `SendSAS(FALSE)`, no impersonation | - | **yes** | - | **yes** |
   | `system` | Service impersonates a copy of its own token with the session id changed | - | - | - | - |
   | `user` | Service impersonates the token from `WTSQueryUserToken` | - | - | - | - |
   | `caller` | Service impersonates a LocalSystem process in the session that connected to its named pipe | - | - | - | - |
   | `caller-user` | The same; the process runs as the signed-in user | - | - | - | - |
   | `winlogon` | Service impersonates a copy of the token of `winlogon.exe` in the session | - | - | - | - |
   | `explorer` | The same with `explorer.exe` | - | - | - | - |
   | `system-ui` | Like `system`, with the UIAccess flag set in the token | - | - | **yes** | **yes** |
   | `user-ui` | Like `user`, with the UIAccess flag set | - | - | - | - |
   | `helper` | A LocalSystem process in the session, UIAccess flag set, calls `SendSAS(TRUE)` | - | - | - | - |
   | `helper-user` | The same; the process runs as the signed-in user | - | - | **yes** | **yes** |

   "yes": the Ctrl+Alt+Del screen appeared. "-": no effect. `SendSAS` reports no error in any case. A changed policy works at once, without a restart.

   What this shows:

   - An impersonated call counts as an application, not as a service: it needs the UIAccess flag in the token and policy 2 or 3. Microsoft's documentation ("the token of another process that calls that service") does not mention this; without the flag no impersonated token worked.
   - `SendSAS(FALSE)` needs a LocalSystem token, `SendSAS(TRUE)` the user's token.
   - The service can set the UIAccess flag itself (`SetTokenInformation(TokenUIAccess)`). The unsigned probe then works as a helper; no manifest, signature or protected folder was needed.

   Limits of this result:

   - CI has only a console session. Which of the three working ways reaches an RDP session is not tested; `system-ui` and `helper-user` name the session, `none` does not. Assumption 5 is open.
   - Not yet confirmed on real hardware.

## Not tested

RDP, UAC, sign-out, resolution changes, several monitors, real GPUs, HDR, `SendSAS` to an RDP session, and whether typed text arrives. The procedure itself has not been tried on a real machine.

## Versions

`windows` 0.101.0, `serde_json` 1.0.157, `png` 0.18.1. Other tools as in stage 3.

## Reproduce

```
scripts/xbuild.sh
scripts/summarise-probe-logs.py scripts/testdata/probe-logs/sample
gh run download <run id> --name probe-logs-x64 --dir probe-logs-x64
scripts/summarise-probe-logs.py probe-logs-x64
```

## Open questions (Owner, Architect)

1. Static CRT makes `lld-link` print a warning about missing debug information (`LNK4099`) in cross builds. It is harmless.
2. `cargo deny` warns about two versions of `miniz_oxide`, both pulled in by `png`. The check passes.
3. Platform C has no physical screen. The procedure moves an RDP session to the console with `tscon` to test UAC and lock there. Is that acceptable on the instance you plan to use? The console is unlocked for about two minutes.
4. `.cargo/config.toml` applies to the whole workspace, so future product binaries also get a static CRT unless this is changed.
