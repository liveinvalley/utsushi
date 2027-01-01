# P5 stage 6 report: test procedure

Date: 2027-01-01. Implementer: AI coding assistant.

## Status

**For the Owner's approval**, which is the exit criterion of this stage: [performance-test-procedure.md](performance-test-procedure.md).

**The new commands have not run on Windows yet.** That needs the stack, and so the Owner's permission. What could run here did, [see below](#checks).

## Done

- **The procedure** for the six checks of stage 7: 1, 3, 4 and 6 for the Owner, 2, 5 and the numbers of 4 by script.
- **[rfb-measure](../../tools/rfb-measure/README.md)**: a client that draws nothing, the time between two updates, and the time a key takes from the client to a window.
- **The stack**: `./run.sh performance` prepares the machine, shows the content, runs the three checks by script, and puts everything back. Port 5904 is open to the Linux instance, for the listener `overview`. Guacamole has the connections `utsushi, wrong password` and `utsushi overview`, and lists Tight first.
- **The measurement of stage 5 after its last changes**, on platform C: [results](results/C/way-e.md).

## To decide with the approval

The instruction leaves these open. The procedure sets them:

| What | Set to | Why |
|---|---|---|
| What counts as the rate of check 2 | The client that draws and compares every pixel | A client has to draw. The rate without drawing is noted beside it |
| Content for the target | `text`, `desktop` and `full` | Screen content that changes all the time. `full` is the hardest: a wallpaper that scrolls |
| Overview, "every second" | Median 1.0 s, most 1.5 s | One picture may be late once |
| Input on the slow line | 95% at most 100 ms later than without a limit, none as late as 1 s | One update takes about 7 s there, so waiting behind it would show at once |
| Windows 11 | Platform B, A as the second choice | P1 saw the slow picture on B, at 2880×1800 |

**A miss is expected in check 2**: ZRLE with `full`, 20.5 updates a second where 25 are asked for. Tight has 25.7 there, just above. Without drawing they have 28.5 and 30.7. So part of it is the client, which draws one rectangle after the other.

## Checks

| What | Result |
|---|---|
| The Linux part of `performance`, against `rfb-measure serve` on this machine | All four modes run and print what the procedure names |
| A line of 2 Mbit/s, on this machine | One update of `full` takes 6.7 s, and keys are sent all the while |
| `npx tsc --noEmit`, `npx cdk diff` | No error; only the range of ports changes, 5900–5903 to 5900–5904 |
| `bash -n` for both scripts | Pass |
| `cargo test --workspace`, `cargo fmt`, `clippy` for Linux and Windows x64 | Pass |
| `performance.ps1`, the report of `show` about the keys, the new connections of Guacamole | **Not run** |

No code of utsushi has changed, so the proofs are those of stage 5.

## Next

1. A run of the script checks on C, which also tries the new commands.
2. Stage 7.
