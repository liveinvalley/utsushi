# P4 stage 5 report: the procedure for the input tests

Date: 2026-12-31. Branch: `p4/stage-5-procedure` (pull request #83). Role: Implementer.

## Status

Exit criterion: the Owner approves the pull request. **Met** (2026-12-31, pull request #83).

[input-test-procedure.md](input-test-procedure.md) is written, and its commands for the test stack were tried on AWS. Part of stage 6 is done already, in the same pull request: checks 1, 6, 7, 9 and 10. The Owner's checks 2, 3, 4, 5 and 8 came after it: [results](results/C/results.md).

## Done

- **The procedure**: for each check of the Owner the screen, the keys, what to note, and the lines of the log that decide it; a form for the record; what the plan leaves out (section 7).
- **`tools/p4-ec2`**: a listener each for the RDP session, for `exclusive`, and without overrides; an administrator for the UAC prompt; noVNC and the extension of Guacamole; the policy for Ctrl+Alt+Del, set and taken back; an instance with a graphics card, and its driver.
- **`tools/client-test`**: Guacamole from the commits of ADR-020, with libvncclient 0.9.15 and a folder for extensions.

## Changes to the instruction

All agreed with the Owner on 2026-12-31. The [instruction](../instructions/p4.md) is now version 1.5.

| Change | Why |
|---|---|
| Stage 6 runs on C only, not on A or B | C can show nearly everything. For the secure desktops it got a graphics card for a time |
| The Implementer runs checks 1, 6, 7, 9 and 10 with a script | The server sees the same from a script as from a real client; what counts there is Windows or the programs on it |
| Check 10 does not include Edge | Edge sets no mark on a copied password: a known limitation (ADR-021) |

## What the procedure settles

- **TigerVNC gets a listener without `keysym_overrides`.** An entry goes before the scan code, so check 4 would not test the path by scan code otherwise.
- **In check 6 the client that is cut off is a script** on the Linux instance, so that no packet tells the server.
- **Check 5 sends Ctrl+Alt+Del in the unlocked RDP session first.** So its effect is seen even if the locked session does not ask for it, as with FreeRDP.
- **Checks 8 and 10 run at the log level `debug`**: at `info` a copied text leaves no line. The log has lengths only.

## Results so far

| Check | Result | Record |
|---|---|---|
| 1 Lock and unlock, 9 UAC, on an NVIDIA Tesla T4 | Passed | [results-gpu.md](results/C/results-gpu.md) |
| 6 Two clients, 7 swapped buttons, 9 UAC without the card | Passed | [results-scripted.md](results/C/results-scripted.md) |
| 10 Passwords on the clipboard | Passed for KeePass and Chrome. **Failed for Edge**, accepted by the Owner | The same |

**The rights of the helper since ADR-021 hold where they were tried**: at the sign-in screen, the lock screen and the UAC prompt, also on a real graphics card. So nothing calls for the way back that the ADR keeps open. Check 5 still has to show it in an RDP session with the Microsoft client.

[results-x509plain.md](results/C/results-x509plain.md) is in the pull request too. It belongs to ADR-022, not to stage 5.

## Found on the way

- `run.sh windows` could end before Windows restarted, and a second run failed or could have left a mixed program. Both are fixed; the hashes were compared after a run.
- The disk of 30 GB is too small for NVIDIA's driver, and its installer failed without a message that anyone sees. The driver now goes in by `pnputil`; the volume of the present stack was enlarged to 50 GB by hand. A new stack has 30 GB again ([README](../../tools/p4-ec2/README.md#with-a-graphics-card)).

## Limits

- **The checks so far used the build of CI run 52818824037** (`main`, 49c008f). X509Plain was merged after it. That changes the handshake, not the input or the clipboard. Section 4.1 of the procedure tells the Owner to take the newest build of `main`.
- Not tried: the steps with the real clients (TigerVNC, Guacamole and noVNC in Edge, the Microsoft client), check 8, and the change of the keyboard back to `us`.
- Not seen at all in P4: Windows 11 on a real machine with its IME, and graphics cards other than the T4. All gaps are in section 7 of the procedure.

## For the Owner

1. Approve the pull request, or say what to change.
2. Then checks 2, 3 and 4 with `jis`, and 3, 2, 5 and 8 with `us`. The stack exists and is stopped; it is set to `jis`.

## Dependencies

No new crate for this stage. The commits are unsigned, as before.
