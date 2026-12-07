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
| `sas --user-token` | Second try if the LocalSystem token does not work. |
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
| `sas`, policy not set | call returns; effect not checked | same |

On arm64 the runner showed the same desktop picture before and after the lock, so it apparently did not stay locked. The cause is unknown.

## For the Architect

1. **The first frame of a new duplication can be black.** If `LastPresentTime` is 0, the frame carries only a pointer update and its picture is black. The helper must wait for a frame with a present time before it publishes a picture.
2. The first real picture after a desktop switch can also be black for a moment.
3. `GetThreadDpiAwarenessContext` does not report Per-Monitor-V2 in Session 0, in spite of the manifest. In the interactive session it does.

## Not tested

RDP, UAC, sign-out, resolution changes, several monitors, real GPUs, HDR, whether `SendSAS` has an effect, and whether typed text arrives. The procedure itself has not been tried on a real machine.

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
