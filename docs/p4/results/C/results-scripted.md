# P4 input tests, platform C: the checks that a script ran

Machine: EC2 `t3.medium`, Windows Server 2025 Datacenter 24H2, build 26100.34034, Microsoft Basic Render Driver, 800×600, English display, Japanese keyboard (`jis`, type 7), input language English (US) · date: 2026-12-31 · utsushi from CI run 52818824037 (`main`, 49c008f)
Client: a VNC client in Python, by the Implementer (an AI coding assistant), through the tunnel of AWS; it sends keysyms, no scan codes. Second client of check 6: [second-client.py](../../../../tools/p4-ec2/remote/second-client.py). The first script is not in the repository.

The Owner agreed on 2026-12-31 that these checks run by script ([P4 instruction](../../../instructions/p4.md), version 1.4). Checks 2, 3, 4, 5 and 8 are the Owner's and are not here.

Times are UTC. [The log](utsushi-scripted.log) has all lines but those of the level `debug` that are not about the clipboard.

**Checks 6, 7 and 9 passed. Check 10 passed for KeePass and Chrome and failed for Edge**, which does not mark a password (note 1).

| # | Check | Time | Seen | Notes |
|---|---|---|---|---|
| 6 | Two clients | 07:25 | The selection followed the pointer while only the other client held the button, went on after a click, and ended with the release of the other | [Picture](pictures/check-6.png), 1 to 3. Note 2 |
| 6 | `exclusive` | 07:26 | `Xklmnopqrst`: `a` to `j` did not arrive, the rest in lower case | [Picture](pictures/check-6.png), 4. Last input of the first client 07:26:33.6, cut off 07:26:35.7, first letter taken 07:26:44: 10 s, as `IDLE_HOLDING` says |
| 7 | Swapped buttons | 07:27 | Left opens and closes Start and selects by dragging; right opens the menu of the desktop. Set back by left clicks | [Picture](pictures/check-7.png) |
| 9 | UAC, password | 07:29 | Prompt on a dimmed desktop, password taken, `whoami` in the new window: `admintester` | [Picture](pictures/check-9.png). `desktop=Winlogon` 07:29:10, `Default` 07:29:29 |
| 10 | KeePass 2.62 | 07:38 | Pasted on the server; the clients got `before-keepass` and `after-keepass`, not the password | `the clipboard is not to be monitored`, `bytes=0` |
| 10 | Chrome 159.0.8154.113 | 07:41 | The same, with `before-chrome` and `after-chrome` | The same lines |
| 10 | **Edge 158.0.4370.61** | 07:34 | **Both clients got the password** | `clipboard changed bytes=18`. Note 1 |

At the end `abc` came in lower case (07:42, [picture](pictures/check-10.png)); after checks 7 and 9 this was not seen separately, since another window was in front. The log has no `closing` line, no line of the level `ERROR` and no refused input.

Two clients watched the clipboard in check 10, one with the extended messages and one with the plain ones. All passwords were invented.

## Notes

1. **Edge sets no mark.** What was on the clipboard, read by a program of the signed-in user:

   | Copied with | Formats besides the text |
   |---|---|
   | KeePass | `Clipboard Viewer Ignore`, `ExcludeClipboardContentFromMonitorProcessing`, `CanUploadToCloudClipboard` = 0, `CanIncludeInClipboardHistory` = 0 |
   | Chrome, password page | `CanIncludeInClipboardHistory` = 0, `CanUploadToCloudClipboard` = 0 |
   | Edge, password page | `Chromium internal source RFH token`, `Chromium internal source URL`: none of the marks |

   So utsushi does what ADR-021 says, and the check expected too much of Edge. Only `view_only` keeps such a password from the clients. **The design answer: a known limitation** (Owner, 2026-12-31; ADR-021, consequences), named in [configuration.md](../../../configuration.md#clipboard).
2. A click while the other client holds the button starts a new selection where it was made: Windows is given the second press too. The button stays down until the last client lets go, as R-1 says.
