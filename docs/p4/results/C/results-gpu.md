# P4 input tests, platform C with a graphics card: checks 1 and 9

Machine: EC2 `g4dn.xlarge`, Windows Server 2025 Datacenter 24H2, build 26100.34034, **NVIDIA Tesla T4**, driver 582.99 (32.0.15.8299), 1280×800, English display, Japanese keyboard (`jis`), input language English (US) · date: 2026-12-31 · utsushi from CI run 52818824037 (`main`, 49c008f)
Client: the VNC client in Python of [results-scripted.md](results-scripted.md), by the Implementer (an AI coding assistant), through the tunnel of AWS; it sends keysyms, no scan codes. Listener `plain`.

The question was whether the rights of the helper since [ADR-021](../../../decisions.md) are enough on a real graphics card. **They are: both checks passed.** Times are UTC, [the log](utsushi-gpu.log) is complete from the start of Windows to the end of the checks.

| # | Check | Time | Seen | Log |
|---|---|---|---|---|
| – | Sign-in of `tester` | 16:28 | The sign-in screen takes the name and the password | `event="logon"` 16:28:27, `desktop=Default` |
| 1 | Lock, unlock by password | 16:29 | Lock from Start; the lock screen, a click, the password, the desktop | [Picture](pictures/gpu-check-1.png). `event="lock"` 16:29:51, `desktop=Winlogon` 16:30:05 (the password), `event="unlock"` 16:30:25, `desktop=Default` |
| 9 | UAC, password | 16:31 | Prompt on a dimmed desktop, `admintester` chosen, password taken, `whoami` in the new window: `admintester` | [Picture](pictures/gpu-check-9.png). `desktop=Winlogon` 16:31:29, `Default` 16:32:43 |

After each change of the desktop the log has `desktop duplication created … adapter=NVIDIA Tesla T4`. No refused input, no `closing` line and no `ERROR`; `whoami` came in lower case, so nothing stayed pressed.

## Notes

1. **Two outputs.** The Microsoft Basic Display Adapter was disabled, so that the screen of the T4 became the first one, where Windows shows the prompts. Windows then gave a second output of 800×600, `Microsoft Basic Render Driver`, to its right. The pictures show the first output only, with the machine's addresses covered.
2. While both adapters were on, the first attempt to capture the basic one failed with `E_ACCESSDENIED`; the next, 0.1 s later, succeeded.
3. **Not seen:** a card that drives a real monitor, graphics of Intel or AMD, Windows 11 with a graphics card, and a real client.
4. How the driver is installed: [README of the test stack](../../../../tools/p4-ec2/README.md#with-a-graphics-card). Afterwards the Basic Display Adapter was enabled again and the machine went back to `t3.medium`.
