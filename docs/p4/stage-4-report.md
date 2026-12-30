# P4 stage 4 report: keyboard, Ctrl+Alt+Del and clipboard on Windows

Date: 2026-12-30. Branch: `p4/stage-4-windows`. Role: Implementer.

## Status

Exit criterion: both Windows jobs green. **Met**, with the jobs for Ctrl+Alt+Del, on x64 and arm64.

**One requirement is met only in part, and needs a decision of the Owner**: a text that a program marks as not to be monitored is sent in some cases. See "Open: the mark of password managers".

## Done

- **The first question** (specifications §2.5): the state of the keyboard read right after a `SendInput` shows what it pressed. 1000 changes of Shift and 100 of Caps Lock on each runner, none seen late.
- **T-1 and T-2 proved** (`service/sas.rs`, `service/clips.rs`). No crate has `proofs-pending-modules` any more. No proof escape was added.
- **Ctrl+Alt+Del**: the process in the session with the four protections of ADR-016, and `SendSAS(FALSE)` for the console where nobody is signed in. The policy and User Account Control are read at start, and warned about.
- **Clipboard**: texts both ways, by the extended messages and the plain ones. A thread of its own in the helper.
- **§3.7**: DPI awareness for each thread that captures, reads the outputs or injects; the time of each step of a start.
- [configuration.md](../configuration.md) says what goes over the clipboard, and which policy Ctrl+Alt+Del needs.

## Open: the mark of password managers

The instruction (§3.5) says that a text marked with `ExcludeClipboardContentFromMonitorProcessing` is not sent. The test for it failed at first, and the cause is Windows:

- The helper runs as LocalSystem. Of what a program with fewer rights puts on the clipboard, Windows shows it only the texts. `IsClipboardFormatAvailable` says that the mark is not there.
- The token of the thread makes no difference: its own at a lower integrity level and the user's were tried, also in a new thread.
- `EnumClipboardFormats` still names the first format, and one that directly follows a format that is shown.

So the helper finds the mark if it is first or directly after the text (tested in CI, both). **It does not find a mark that follows another registered format**, for example `HTML Format`. Which password managers do that is not known.

| Way | Effect |
|---|---|
| **A. As it is now** | Finds the mark in the two common places. The gap is in configuration.md |
| B. Also send nothing if a registered format hides what follows | No gap, but most copies from browsers and Office would not be sent either |
| C. A process with the user's token reads the clipboard | Expected to see every mark (another process of the runner's user did). A second long-lived process for each session: a change of the design, with its own proofs and security review |

Proposal: A for this stage, and C as a stage of its own if the Owner wants the requirement kept whole.

## Changes to approved text

No property is weaker. For the Owner:

| Where | Change | Why |
|---|---|---|
| `service/sas.rs`: `Running::request`, `Running::step` | New parameter `now` | The end after 5 s is judged by the clock of the supervisor's step |
| `service/sas.rs` | New: `SasNews`, `SasThread`, `turn`, `sas_started`, `running` | One round of the supervisor thread with both parts, proved as one. Nothing is started once the service stops |
| `service/supervisor.rs` | New: `is_stopping`, `lemma_clock` | `turn` needs them |
| `utsushi-ipc/src/pairs.rs` | New: `lemma_once` | For T-2 |
| `utsushi-rfb/src/clipboard.rs` | New: `Peer::extended` | What a connection offers depends on it |
| specifications §8 | The service, not the helper, knows whose text it is | Each client's text passes the service. No change of the messages |

## How it is built

- **A client's text** goes to the helper and, from the service directly, to the other clients of the session. The helper does not report a text that the service knows already; this also stops texts that a clipboard history puts back.
- **The sequence number of the clipboard does not tell our own changes**: it is raised once more when the clipboard is closed. The text is compared instead.
- **An empty text on the pipe** means that there is no text now: something else was copied, or it was too long.
- **If another program does not hand out its data**, the clipboard thread waits for it. The log says so after 10 s. Nothing else waits.

## Limits

- The input goes before texts. A paste key pressed at once after a copy in the client could overtake the text.
- While another desktop has the input (lock screen, UAC prompt), a client's text is not put on the clipboard. The other clients still get it.
- A dead key with AltGr, such as `~` on a French server, sent as a character while AltGr is held, is dropped (rule of §2.5, seen in the test on the layouts).

## Tests

| What | Test |
|---|---|
| Characters with and without Shift, Caps Lock on and off, a character that the layout lacks | `tests/service.rs` in CI, `characters_and_texts_arrive`: a client types into a window |
| Japanese text both ways, extended; Latin-1, plain; a marked text; no text in the log | The same test |
| Ctrl+Alt+Del by the product | `ctrl_alt_del_opens_its_screen`, in a job of its own. The desktop changed 165 ms (x64) and 205 ms (arm64) after the request. The job sets the policy and puts it back |
| The rules of §2 on the layouts US, German, French and Japanese | `utsushi-helper/src/keyboard.rs` |
| Requests, exits, failures and the time limit in any order | `ctrl_alt_del_never_hangs` (property test) |
| Who gets which text, over TCP | `tests/clipboard.rs` |
| P0's comparison for `SendSAS` | Stays in the probe step |

A start in CI (first helper of the test): `CreateProcessAsUserW` 1.3 ms on x64 and 7.0 ms on arm64; every other step below 0.1 ms. All threads had PerMonitorV2 before the call already.

On the arm64 runner a page of Windows, "Microsoft account", covers the screen. The test ends that process, on a runner only.

## Hardware only

- Remote Desktop sessions, also locked ones: Ctrl+Alt+Del and the clipboard.
- Ctrl+Alt+Del at the sign-in screen of the console (`SendSAS(FALSE)`), and with User Account Control off.
- The IME, a Japanese keyboard, and overrides with real clients.
- TigerVNC, noVNC and Guacamole with the clipboard messages; a text of 2 MB.
- The clipboard of a user without administrator rights. The runner's user has them.
- Real password managers.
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
