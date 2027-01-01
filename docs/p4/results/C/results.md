# P4 input tests, platform C: the checks of the Owner

Machine: EC2 `t3.medium`, Windows Server 2025 Datacenter 24H2, x64, Microsoft Basic Render Driver, 800×600, English display, Microsoft Japanese IME; keyboard first `jis` (type 7, subtype 0, 12 function keys), then `us` (type 4, subtype 0) · date: 2026-12-31 · utsushi from CI run 53037074665 (`main`, edf87fb); the clipboard with Guacamole again with CI run 53049295075 (pull request #86, 22dec59)
Client device: Windows with a Japanese keyboard, Edge; TigerVNC viewer 1.16.2 (as in P2, by the Owner); noVNC 1.7.0; the Microsoft client (`mstsc`)
Guacamole: guacamole-server 8e9609e1dc15ff847f571a159e44398b59306a1f, guacamole-client b07bd5176e48a133335c2950f3a09e1aefe4150f, libvncclient 0.9.15 (GotXCutTextUTF8: yes), guacamole-remote-ime 0.1.0

The Owner ran the checks and said what was on the screen; the Implementer (an AI coding assistant) led through them and read the log. Checks 1, 6, 7, 9 and 10 are in [results-gpu.md](results-gpu.md) and [results-scripted.md](results-scripted.md).

Times are UTC. [The log](utsushi-owner.log) has all lines from 21:10 on but those of the level `DEBUG` that are not about the clipboard. It includes the connections of the Implementer between the checks, and the test of [X509Plain](results-x509plain.md) from 22:59 on.

**All checks passed; check 8 with Guacamole only after a fix** (note 1).

| # | Check | Time | Seen | Notes |
|---|---|---|---|---|
| 2 | Server's IME, Guacamole (`jis`) | from 21:14 | a to i as expected; `か＠き` with a wide `＠`. The IME stays on after 5 s, and both presses of f count | Client's IME reacted: no. [Picture](pictures/owner-checks-2-3-jis.png) |
| 3 | 33 signs, Guacamole (`jis`) | until 21:20 | All 33, in the order of the procedure | The same picture, last line |
| 4 | TigerVNC (`jis`) | from 21:23 | a to i and the 33 signs as expected; `abc` at the end in lower case | Client's IME reacted: no. [Picture](pictures/owner-check-4.png) |
| 3 | 33 signs, Guacamole (`us`) | from 21:30 | All 33 | [Picture](pictures/owner-checks-3-2-us.png), first line |
| 2 | Server's IME, Guacamole (`us`) | until 21:35 | a to i as expected; `か@き` with a narrow `@`, as the procedure allows; `abc` at the end in lower case | Client's IME reacted: no. The same picture |
| 5a | Ctrl+Alt+Del at the sign-in screen | 21:37:09, 21:40:38 | Guacamole and TigerVNC: the fields appear, and the sign-in works | `path=Console` |
| 5b | At the locked console, TigerVNC | 21:46:49 | The field appears, and the password unlocks (21:53:14) | `path=Process`, desktop changed after 257 ms |
| 5c | In an RDP session of `mstsc`, TigerVNC | 22:03:17 | Unlocked: the screen with **Lock** appears. Locked: **the password field at once**, without asking for Ctrl+Alt+Del; the password unlocks (22:07:14) | `path=Process`, 243 ms. So the Microsoft client does as FreeRDP did |
| 5, added 2027-01-01 | At the locked console, **Guacamole**, build fca257c | 04:07:52 | The field appears, and the password unlocks (04:08:07) | Note 4. `path=Process`, desktop changed after 173 ms |
| 8 | Clipboard, TigerVNC and noVNC | TigerVNC 22:10:30, 22:11:35; noVNC 22:14:17, 22:14:54 | Two lines right in both directions, no line end added | `offer=Notify` |
| 8 | Clipboard, Guacamole, build edf87fb | 22:15 to 22:20 | To the server: right. **From the server: nothing came**, in the menu of Guacamole neither | Note 1. [Picture](pictures/owner-check-8-guacamole.png) of the server |
| 8 | Clipboard, Guacamole, build 22dec59 | 22:49:47, 22:50:06 | Right in both directions | `bytes=59`; `bytes=60 offer=Provide` |
| 8 | 2 MB, TigerVNC | 22:52:24, 22:52:49 | The connection stays, and a short text over the same connection arrives | `skipped bytes=1514961`, then `bytes=21` |

The log has no `closing` line, no line of the level `ERROR` and no refused input.

## Notes

1. **A client without *caps*.** utsushi announced a text (*notify*) and waited to be asked. libvncclient 0.9.15, which guacd uses, sends no *caps*, ignores a *notify* and never asks. Fixed by pull request #86: such a client gets the text at once, as the specification of the extension lets the server do ([P4 specifications](../../specifications.md) §6). The Owner approved the changed formal text.

   Why it came so far:
   - ADR-020 took from release notes that Guacamole has the extension. How its library behaves was not looked up.
   - The specification of utsushi chose *notify* for such clients on purpose, against the default of the extension. The proof shows only that the code does what was chosen.
   - The client of the tests sent no *caps* but asked for the text, unlike libvncclient.

   **Proposed for later choices of this kind**: before a reading of a protocol is chosen, look into the source of each client of design §2, and name the place in the specification.
2. **TigerVNC on the sign-in and lock screens**: signs are typed by their position on the English keyboard, as section 4.1 of the procedure says. All eight signs of its table came right.
3. **guacd cuts a text at 262,144 bytes** (by its source; not tried).
4. **Unlocking through Guacamole** was added for the review (stage 7), which found no record of it. The Owner did it with the same Guacamole and the build of `main` at fca257c (CI run 53082643932), so with the code of pull requests #88 to #95. In one connection: Ctrl+Alt+Del and sign-in (04:07:10, 04:07:27), lock (04:07:40), Ctrl+Alt+Del, unlock. [Its log](utsushi-guacamole-unlock.log) is complete but for the level `DEBUG`; no `ERROR` line, no refused input.
