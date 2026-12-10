# P0 stage 5 report: hardware tests

Date: 2026-12-10. Branch: `p0/stage-5-ec2`. Pull request: <https://github.com/liveinvalley/utsushi/pull/6>.

## Status

Complete except for the RDP part of platform A. The Owner ran the procedure on A and B; platform C ran unattended on EC2 with a new test stack. The results are in [results/](results/).

| Platform | Machine | Console | RDP |
|---|---|---|---|
| A | Lenovo IdeaPad 1 14AMN7, AMD Radeon 610M, Windows 11 Home x64, build 26200 | done | **not possible on Home**; waits for a Windows 11 Pro x64 machine |
| B | Dell XPS 13, Qualcomm Adreno X1-85, Windows 11 Pro arm64, build 26300 | done | done with the Microsoft client |
| C | EC2 `t3.medium`, no GPU, Windows Server 2025 Datacenter, build 26100 | done | done with FreeRDP, not the Microsoft client |
| D | Windows 11 26H1 arm64 | on hold: no machine | |

Each `matrix.md` lists what was not tested.

## Done

- `tools/p0-ec2`: a CDK app (Windows Server 2025 and a Linux instance that opens an RDP session with FreeRDP, reached through Systems Manager only, nothing open to the internet) and `run.sh`, which installs the probe, runs the tests and fetches the logs. Deployed in ap-northeast-1 twice and deleted after each use.
- Probe additions for the unattended runs: `lock`, `uac-prompt`, `launch --as-user` and `launch --detach`.
- `Cargo.toml` excludes `tools/p0-ec2`; without that, every `cargo` command failed on this branch for a while.
- `serde`, `serde_core` and `serde_derive` 1.0.229 were yanked on crates.io, which made `cargo deny` fail; updated to 1.0.230 in `Cargo.lock`. `serde_json` stays at 1.0.157.
- Procedure, test 9: wait 5 s before closing the Ctrl+Alt+Del screen, and use `helper-user` on the locked screen.

## Go/no-go criteria (stage 6)

| Criterion | Evidence |
|---|---|
| Desktop duplication recovers from lock and UAC on A–C in the console session | Met. Longest recovery: A 123 ms, B 66 ms, C 58 ms. |
| For RDP sessions, duplication or GDI yields correct pictures on A and C | C met (both methods). B met as well. **A open**: Home cannot host RDP. |

## For the Architect

1. **`SendSAS` as design section 12.3 describes it does not work** (stage 4 report, item 4). Results on all platforms:

   | Way | Console (CI, A, B, C) | RDP session (B, C) |
   |---|---|---|
   | Service, `SendSAS(FALSE)`, no impersonation (policy 1 or 3) | works | **no**: the console reacts instead, whatever session was meant |
   | Service impersonates a LocalSystem token of the session with the UIAccess flag (policy 2 or 3) | works | no |
   | Process in the session with the user's token and the UIAccess flag, `SendSAS(TRUE)` (policy 2 or 3) | works, also on a locked console (C) | **works** |
   | Impersonation without the UIAccess flag, any token | no | no |

   Only the third way reaches both, and it needs a signed-in user. The service set the UIAccess flag itself; the unsigned probe needed no manifest, signature or protected folder. `SoftwareSASGeneration` set in the registry works on Home too (A). Assumption 5 is therefore "changed".
2. **A minimised Microsoft RDP client stops capture** of that session: `E_ACCESSDENIED` for as long as the window stays minimised (B, about 28 s). Viewers of that session see a frozen picture meanwhile.
3. **While no RDP client is connected, duplication of that session fails** with `NOT_FOUND` (B and C, about 27 s). The process survives and recovers after the reconnect.
4. **The console lock screen of Windows Server 2025 keeps `Default` as the input desktop** (C). The desktop name does not tell whether a session is locked.
5. **Windows 11 has one active session** (B, design section 5.1 confirmed): an RDP logon of another user disconnects the console user's session, and the console shows a new empty session meanwhile. A probe in the disconnected session kept running.
6. **On Windows 11 an RDP session is drawn by the physical GPU** (B: the RDP session's output belongs to the Adreno adapter). So the RDP results of B and C do not cover an x64 GPU on Windows 11; that is why the RDP part of A matters before P3.
7. **No helper survives sign-out** (A, B, C; exit code 0x40010004), as the design expects.
8. **A fifth duplication process in a session gets `NOT_CURRENTLY_AVAILABLE`** while four others run (A, B, console). One screen-sharing app is fine.
9. **A reconnect makes Windows create a short-lived second session** that is then joined to the existing one (C); the session id stays the same.

## Not tested

The RDP part of A (procedure sections 4 and 5). On B: RDP sign-out (4a), RDP resolution change (5), RDP with a second duplication user (8), several `gdi` rows. On C: the Microsoft client (7), a second duplication user (8), unlock and sign-in during a capture. On A: `gdi` in test 4b. `SendSAS` to a console with nobody signed in was only tried without impersonation (C). Details in each `matrix.md`.

## Notes on the procedure

- PIN-only machines (A, B) cannot show whether text arrives on the lock screen.
- Touching the pointer during `input-test` spoils the pointer check (B, first run).
- Closing the Ctrl+Alt+Del screen within 3 s hides the result from the log (B); now in the procedure.
- `sas --delay 20` with the lock done by hand missed the lock once (B).

## Versions

CDK app: `aws-cdk-lib` 2.278.0, `aws-cdk` 2.1149.0, `constructs` 10.8.1, `typescript` 7.0.2, `tsx` 4.23.15, `@types/node` 26.6.11. Images at deploy time: Windows `ami-0c7966508457460f7`, Ubuntu 24.04 from the Canonical SSM parameter. Other tools as in stage 4.

## Reproduce

```
cd tools/p0-ec2 && npm ci
./run.sh deploy
./run.sh install <utsushi-probe.exe for x64>
./run.sh console && ./run.sh console-sas
./run.sh connect && ./run.sh rdp && ./run.sh states
./run.sh logs && ./run.sh destroy
scripts/summarise-probe-logs.py <folder named after the platform>
```

## Open questions (Owner, Architect)

1. Is the RDP part of A, on a Windows 11 Pro x64 machine before P3, an acceptable condition for go?
2. Design section 12.3: adopt the helper (`SendSAS(TRUE)` from a process in the session with the user's token and the UIAccess flag)? It cannot reach a session with nobody signed in; the call without impersonation can, but only for the console.
3. The commits of this branch are unsigned, with the Owner's consent, because the container's GPG keyring was empty.
