# Check 6 of the P5 tests, on Windows 11

For the Owner, on platform B. The steps are in the [P5 test procedure, section 5](../../docs/p5/performance-test-procedure.md#5-check-6-windows-11-on-platform-b).

Put these into one folder on the machine:

| File | From |
|---|---|
| `utsushi.exe`, `utsushi-helper.exe` | The CI artefact `utsushi-arm64` (or `utsushi-x64`) |
| `rfb-measure.exe` | `scripts/xbuild.sh`: `target/aarch64-pc-windows-msvc/release/` (or `x86_64-pc-windows-msvc`) |
| `install.cmd`, `check.cmd`, `check.ps1`, `remove.cmd` | This folder |

| Script | As | Does |
|---|---|---|
| `install.cmd` | Administrator | utsushi as a service for the console on port 5900, with the log at `debug`; a firewall rule for the private network; the account `utsushitest`, an administrator; the files of the check in `C:\Users\Public\utsushi-check` |
| `check.cmd` | `utsushitest`, not elevated | Runs `check.ps1`, which writes `result.txt` beside itself |
| `remove.cmd` | Administrator | Takes all of that away, and leaves the log and the result in `Downloads` |

- **The client is [rfb-measure](../rfb-measure/README.md) on the same machine.** It connects to `127.0.0.1:5900` and sends keys as a viewer would. So the other machine needs nothing but a viewer for the one step by hand.
- The client sends keysyms. The configuration therefore has the entry for Hankaku/Zenkaku of the [sample for Japanese](../../docs/configuration.md#sample-for-japanese).
- The VNC password is in `C:\Users\Public\utsushi-check\vncpw` until `remove.cmd` runs. Use a test password.
- The password of `utsushitest` is typed by the script into the lock screen: small letters and digits only.
- **Not run on Windows yet** (2027-01-02).
