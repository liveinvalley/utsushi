# P4 stage 4 report: keyboard, Ctrl+Alt+Del and clipboard on Windows

Date: 2026-12-30. Branch: `p4/stage-4-windows`. Role: Implementer.

## Status

Exit criterion: both Windows jobs green. **Met**, with the jobs for Ctrl+Alt+Del, on x64 and arm64.

**The helper runs with other rights than before** (ADR-021, decided by the Owner on 2026-12-30): still LocalSystem, but at the High integrity level with the UIAccess flag. The hardware tests of P1 to P3 were made with the old rights, so stage 6 has to confirm the lock screen, the UAC prompt and RDP sessions again.

## Done

- **The first question** (specifications §2.5): the state of the keyboard read right after a `SendInput` shows what it pressed. 1000 changes of Shift and 100 of Caps Lock on each runner, none seen late.
- **T-1 and T-2 proved** (`service/sas.rs`, `service/clips.rs`). No crate has `proofs-pending-modules` any more. No proof escape was added.
- **Ctrl+Alt+Del**: the process in the session with the four protections of ADR-016, and `SendSAS(FALSE)` for the console where nobody is signed in. The policy and User Account Control are read at start, and warned about.
- **Clipboard**: texts both ways, by the extended messages and the plain ones. A thread of its own in the helper.
- **§3.7**: DPI awareness for each thread that captures, reads the outputs or injects; the time of each step of a start.
- **Texts that a program marks are not sent**, by either of two marks (next section).
- [configuration.md](../configuration.md) says what goes over the clipboard, and which policy Ctrl+Alt+Del needs.

## The marks of password managers

The instruction (§3.5) says that a text marked with `ExcludeClipboardContentFromMonitorProcessing` is not sent. The test for it failed at first, and the cause is Windows: **a process of the System integrity level is not shown the registered formats of programs below it.** Measured with two test programs on Server 2022, Server 2025 and Windows 11 arm64:

| Reader | Sees the marks |
|---|---|
| LocalSystem at the System level (0x4000), also with UIAccess, and at 0x3FFF | No |
| LocalSystem at the High level (0x3000) or below | Yes |
| The user at the High or Medium level | Yes |
| The System level, with another token on the thread | No |

What was tried with the whole helper at the High level, by the product:

| | System (before) | High | High with UIAccess (now) |
|---|---|---|---|
| Sees a mark behind another format | No | Yes | Yes |
| Shows the Ctrl+Alt+Del screen | Yes | Yes | Yes |
| Input reaches that screen | Yes | **No, and no call says so** | Yes |
| Unlocks by password (Server 2025, Windows 11 arm64) | Yes (Server 2025) | Not tried | Yes |

The decision, all other ways and why they were not taken are in [ADR-021](../decisions.md). The way back, if stage 6 finds a fault, is a process of its own for the clipboard.

**A second mark**: some programs set only `CanIncludeInClipboardHistory` = 0 (by their sources: Bitwarden, Proton Pass, the password pages of Chromium). Such a text is not sent either.

**The token of the last writer**: Windows gives it to any program that asks. That was the token of LocalSystem. A test program at the Medium level could copy it, but could use it for identification only; it did not open a folder that only SYSTEM may open. Now the clipboard is closed under the anonymous token, and that is what a program gets.

## Changes to approved text

No property is weaker. For the Owner:

| Where | Change | Why |
|---|---|---|
| `service/sas.rs`: `Running::request`, `Running::step` | New parameter `now` | The end after 5 s is judged by the clock of the supervisor's step |
| `service/sas.rs` | New: `SasNews`, `SasThread`, `turn`, `sas_started`, `running` | One round of the supervisor thread with both parts, proved as one. Nothing is started once the service stops |
| `service/supervisor.rs` | New: `is_stopping`, `lemma_clock` | `turn` needs them |
| `utsushi-ipc/src/pairs.rs` | New: `lemma_once` | For T-2 |
| `utsushi-rfb/src/clipboard.rs` | New: `Peer::extended` | What a connection offers depends on it |
| specifications §8, instruction §3.5 | A second mark; the level of the helper | ADR-021. The formal text does not speak of either |
| instruction, stage 6 | Checks 9 and 10: a UAC prompt; real password managers | What CI cannot show of ADR-021 |
| specifications §8 | The service, not the helper, knows whose text it is | Each client's text passes the service. No change of the messages |

## How it is built

- **A client's text** goes to the helper and, from the service directly, to the other clients of the session. The helper does not report a text that the service knows already; this also stops texts that a clipboard history puts back.
- **The sequence number of the clipboard does not tell our own changes**: it is raised once more when the clipboard is closed. The text is compared instead.
- **An empty text on the pipe** means that there is no text now: something else was copied, or it was too long.
- **If another program does not hand out its data**, the clipboard thread waits for it. The log says so after 10 s. Nothing else waits.

## Limits

- The input goes before texts. A paste key pressed at once after a copy in the client could overtake the text.
- While another desktop has the input (lock screen, UAC prompt), a client's text is not put on the clipboard. The other clients still get it.
- A program that sets no mark on a password cannot be recognised.
- A dead key with AltGr, such as `~` on a French server, sent as a character while AltGr is held, is dropped (rule of §2.5, seen in the test on the layouts).

## Tests

| What | Test |
|---|---|
| Characters with and without Shift, Caps Lock on and off, a character that the layout lacks | `tests/service.rs` in CI, `characters_and_texts_arrive`: a client types into a window |
| Japanese text both ways, extended; Latin-1, plain; no text in the log | The same test |
| A mark that is first, one behind another format, one for the history only; a text that the history may have is sent | The same test |
| The token of the clipboard is anonymous | The same test |
| Ctrl+Alt+Del by the product | `ctrl_alt_del_opens_its_screen`, in a job of its own. The job sets the policy and puts it back |
| Input on the secure desktop: Escape closes that screen; the console is locked and unlocked by a password with capitals and signs | The same test. It sets the password of the runner's user, so it does this on a runner only |
| The rules of §2 on the layouts US, German, French and Japanese | `utsushi-helper/src/keyboard.rs` |
| Requests, exits, failures and the time limit in any order | `ctrl_alt_del_never_hangs` (property test) |
| Who gets which text, over TCP | `tests/clipboard.rs` |
| P0's comparison for `SendSAS` | Stays in the probe step |

A start in CI (first helper of the test): `CreateProcessAsUserW` 1.3 ms on x64 and 7.0 ms on arm64; every other step below 0.1 ms. All threads had PerMonitorV2 before the call already.

On the arm64 runner a page of Windows, "Microsoft account", covers the screen. The test ends that process, on a runner only.

**Not explained**: on Server 2022 the unlock by password did not work in a trial, neither with the old rights nor with the new ones (two runs each). The cause may be the test: on the arm64 runner a message about a wrong password had to be closed first. The screen of Server 2022 was not looked at. CI and the platforms of stage 6 do not have this version. The Ctrl+Alt+Del screen and Escape worked there.

## Hardware only

- Remote Desktop sessions, also locked ones: Ctrl+Alt+Del and the clipboard.
- Ctrl+Alt+Del at the sign-in screen of the console (`SendSAS(FALSE)`).
- User Account Control turned off: Ctrl+Alt+Del, and input at the new level. No check is planned for it.
- The IME, a Japanese keyboard, and overrides with real clients.
- TigerVNC, noVNC and Guacamole with the clipboard messages; a text of 2 MB.
- The clipboard of a user without administrator rights. The runner's user has them.
- Real password managers (check 10).
- **The helper at its new level**: the UAC prompt (check 9), the sign-in screen and a locked RDP session (check 5), real graphics cards.
- Monitors with different DPI.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo deny --manifest-path fuzz/Cargo.toml --config deny.toml check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
scripts/verify.sh
scripts/fuzz.sh
scripts/xbuild.sh
```

## Dependencies

No new crate. More features of `windows` in `utsushi` and `utsushi-helper`.

The commits are unsigned, as before (no GPG key in the container).
