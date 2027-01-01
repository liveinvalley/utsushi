# P4 stage 7 report: review

Date: 2027-01-01. Branch: `p4/stage-7-review`. Role: Architect.

Input: stage reports 1 to 5, the results of [C](results/C/results.md) ([scripted](results/C/results-scripted.md), [graphics card](results/C/results-gpu.md), [X509Plain](results/C/results-x509plain.md)) with their logs, [specifications.md](specifications.md), pull requests #88 to #95, which came after stage 6, and the record of the [security test](security-test.md) (#97).
Output: [design.md](../design.md) Draft 0.6; [decisions.md](../decisions.md) with ADR-008, ADR-016 and ADR-021 amended and ADR-024 new; the [P5 instruction](../instructions/p5.md).

## Verdict

**Go for P5**, with two reservations, both taken into the hardware tests of P5:

1. The code of the security fixes (#88 to #95) ran on Windows Server 2025 in the security test, but the VNC client was a script. TigerVNC, noVNC and Guacamole have not connected to it.
2. No record shows a *locked* session being unlocked through Guacamole itself. Its parts were seen one by one.

## Exit criteria

| Criterion | Result | Evidence |
|---|---|---|
| All properties of §4 proved, no proof escapes but the two of P2 §4.3 | **Met** | Next section |
| The security review is approved, and the code keeps to it | **Met** | [Below](#the-security-review-and-the-code) |
| Every check of stage 6 passes, or has an explanation and a design answer | **Met** | 1 to 9 passed; 8 with Guacamole after a fix (#86). 10 passed for KeePass and Chrome. Edge sets no mark: a known limitation, accepted by the Owner (ADR-021) |

**The exit criterion of the phase** (unlock and Japanese text, with Guacamole and with TigerVNC):

| | TigerVNC | Guacamole |
|---|---|---|
| Japanese text with the server's IME | Check 4 (`jis`) | Check 2 (`jis`, `us`) |
| Ctrl+Alt+Del, then sign in at the console | Check 5a | Check 5a |
| Unlock a locked console that asks for Ctrl+Alt+Del | Check 5b (`unlock` at 21:53:14) | **No record.** In check 5a the screen says "Press Ctrl+Alt+Delete to unlock", but it is the sign-in screen after a sign-out (`logon` at 21:38:13). Guacamole was disconnected at 21:38:41, before the lock at 21:46:31. Check 1 unlocked by a script that sends keysyms, as Guacamole does, but the record names no Ctrl+Alt+Del there |
| Unlock a locked RDP session | Check 5c | No record |

I count the criterion as met: for the server, Guacamole is a client that sends keysyms, and each part of the way (its Ctrl+Alt+Del, its password at the sign-in screen, keysyms at the lock screen, the process for a locked console) was seen. It takes a minute to see it as a whole, so P5 does.

### The state of the proofs

Run for this review in the devcontainer, on `main` at `fca257c`:

| What | Result |
|---|---|
| `scripts/verify.sh` | Passes. 586 items in `utsushi-os` and 295 in `utsushi-rfb`, 0 errors. Kani: 5 harnesses, 0 failures |
| The other crates, in CI run 53080550352 (#95) | 256 in `utsushi-ipc`, 164 in `utsushi-fb`, 115 in `utsushi-session`, 0 errors |
| `scripts/check-proof-escapes.sh`, `scripts/check-verus-coverage.sh` | Pass |
| `cargo test --workspace` | 344 passed, 0 failed |
| `verification-allowlist.txt` | `des.rs` and `raw.rs` only |
| Proofs marked as pending, raised resource limits | None |
| Functions that Verus skips | As after P3, and `utsushi-rfb/src/zlib.rs`: the third-party zlib behind the trait `Unpack` |

### The security review and the code

Compared by reading `os/launch.rs` and `os/sas.rs` with ADR-016:

| ADR-016 | In the code |
|---|---|
| Descriptor for process and thread, at creation | `create`, `ONLY_SYSTEM`; read back in `Created::check` |
| Level of the user plus 16; no extension points | `UserToken::of_session`, `sas`; read back |
| Default access list of the token | `OWNER_READS`; read back |
| Only DLLs signed by Microsoft | `sas`; read back, and the process asks again before `SendSAS` |
| No console; no error reporting | `DETACHED_PROCESS`; `no_error_reporting` at the start of the service. Not read back, as the ADR says |
| Nothing runs unchecked | Only `Checked` has `resume`; T-3; `clippy.toml` refuses the calls elsewhere |

No difference found.

### Which code ran on hardware

| Build | Checks |
|---|---|
| `49c008f` | 1, 6, 7, 9, 10 |
| `edf87fb` | 2, 3, 4, 5, and 8 with TigerVNC and noVNC |
| `22dec59` | 8 with Guacamole, 2 MB with TigerVNC, X509Plain on Windows |
| **`fca257c`, the final code** | None of stage 6. The repeat of the [security test](security-test.md), on Windows Server 2025 with a VNC client by script from a second machine: limits, delays, rights of the files, log, and a listener that follows a named user |

- From `49c008f` to `22dec59`, input, capture, Ctrl+Alt+Del and the helper are the same. What changed is the handshake (X509Plain) and the clipboard for clients without *caps*. So nothing of stage 6 is run again.
- After `22dec59` come about 2,900 new lines, tests included: who gets a place, the time limits, the delays, the rights of the files, the log. **These decide whether a client gets in at all.** The places and the joint delay are proved, and the security test showed the server acting on them: 17 of 17 logins from another machine succeeded during the attacks. Left are the real clients, and above all a gateway: guacd opens all its connections from one address.

## What the logs of stage 6 add

Read for this review: 3 logs, 23 starts of a helper.

| Design §17 | Answer |
|---|---|
| 17, DPI awareness | **Closed without the cause.** 23 of 23 helpers logged `true`, and all 72 threads had PerMonitorV2 before the call. The fault of B did not come back. The call stays: it corrects such a thread and shows it |
| 18, slow calls | **The long step is `CreateProcessAsUserW`.** Median 9 ms; 4 starts took 142 to 410 ms, each the first helper after a start of the service. Every other step stayed below 0.15 ms. The session list: 262 ms at most, mean below 1 ms. The 3.5 s of A did not come back. The structure stays |
| 20, the helper's new rights | **Confirmed on C**: the sign-in, lock and UAC screens, also with a graphics card, and an RDP session of the Microsoft client, unlocked and locked. Open: User Account Control off, and Windows 11 on a real machine |
| 9, a locked RDP session | **Closed.** With the Microsoft client too, Server 2025 shows the password field at once. So Ctrl+Alt+Del is not needed there. Whether it would arrive cannot be seen |

Refused inputs: 0, in all logs.

## Findings

### 1. The log says "no change of the desktop" although Ctrl+Alt+Del worked

At the sign-in screen of the console (21:37:12, 21:40:40, 22:46:50) the log has `no change of the desktop within 2 s after Ctrl+Alt+Del`, while the Owner saw the fields appear. The desktop was `Winlogon` before and after, so there was nothing to change. Design §12.3 takes the change as the sign of success.

**Recommended:** if the desktop was `Winlogon` already, the log says that the effect cannot be seen from there. P5, stage 2.

### 2. Which source code may be read: two rules contradict each other

- P1 instruction §2 rule 8, still in force: the source of no VNC implementation is read, GPL or not. ADR-013 says the same to implementers about GPL source.
- [results.md](results/C/results.md) note 1 proposes to look into the source of each client before a reading of a protocol is chosen. ADR-022, the specifications and the results already state facts "by their source"; the specifications name a function of libvncclient, which is under the GPL.

Facts about behaviour are not code, and nothing suggests that code was taken. But the record should not leave that question open in a project that is MIT OR Apache-2.0.

**Recommended:** what a client does is found out by **recording what it sends and how it reacts**, before the formal text is written. That would have found the clipboard fault too. Source is read only under a licence that is not GPL, LGPL or AGPL (guacd, noVNC), only to learn a behaviour, and the record names the place. ADR-024 says so, and P5 stage 1 begins with such a recording.

### 3. Guacamole does not ask for Tight

From the log of P1 ([negotiate.log](../p1/results/B/negotiate.log)), in the order that the clients list them:

| Client | Order |
|---|---|
| TigerVNC | **Tight**, CopyRect, …, **ZRLE**, …, Raw; JPEG quality given |
| noVNC | CopyRect, …, **Tight**, …, **ZRLE**, …, Raw; JPEG quality given |
| Guacamole | **ZRLE**, …, CopyRect, …, Raw. **No Tight, no JPEG quality** |

That was Guacamole before the commits of ADR-020. If it still holds, the main gateway gets its whole gain from ZRLE. **Recommended:** ZRLE first and complete, Tight after it.

### 4. "1080p at about 30 fps" depends on the content

Measured for this review with a throw-away program, in the devcontainer (arm64, one thread), a whole frame of 1920×1080. The first two rows are pictures of stage 6, repeated to fill the frame. Capture, conversion and the network are not in it.

| Content | ZRLE tiles | zlib level 1 | zlib level 6 | JPEG, quality 80 |
|---|---|---|---|---|
| Desktop with windows (check 7) | 1.5 ms | 3.6 ms, 385 KB | 23 ms, 314 KB | 12 ms, 163 KB |
| The fullest picture (graphics card, check 1) | 1.1 ms | 17 ms, 1.7 MB | 99 ms, 1.4 MB | 13 ms, 169 KB |
| Like a photo, made up | 0.5 ms | 27 ms, **5.2 MB** | 114 ms, 5.1 MB | 13 ms, 198 KB |

Raw is 8.3 MB. Of a frame, 33 ms are left at 30 fps. So:

- **Screen content is within reach of ZRLE**, at a low level of zlib. Level 6 is not.
- **Video is not**: 5 MB for each frame is more than 1 Gbit/s. Only JPEG makes it possible, and so not for Guacamole (finding 3).
- `miniz_oxide`, which is in the product, was as fast at level 1 as `zlib-rs` or close to it. No second zlib is needed.

**Recommended:** the target is for screen content; for video the rate is measured and reported.

### 5. Smaller points

| Point | Answer |
|---|---|
| The properties of the places are called P-1 to P-4, like those of the parser in the same crate | P5 stage 1 renames them to Q-1 to Q-4; words and text stay |
| Design §15 still said "No C library dependencies" and "daily-rotated" logs | Corrected: AWS-LC (ADR-022) is C and assembler, and the log is bounded by size |
| Design §14 named Kani for the arbiter and did not have the clipboard, the places or Ctrl+Alt+Del | Corrected |
| TLS has 30 s, and TigerVNC shows its certificate warning in that time | Stays (Owner, 2026-12-31) |
| While many addresses fail to log in, a new address waits, perhaps too long to get in | Accepted with D-5; it is in [configuration.md](../configuration.md#connections-that-have-not-logged-in) |
| guacd cuts a text at 262,144 bytes | Not ours; not tried |
| In the security test, `Set-Clipboard` of PowerShell reported an error in both RDP sessions, although the text was set | Not explained. P5, stage 2, looks whether utsushi has a part in it |

## Design §17 after this review

| # | Status |
|---|---|
| 9, 17, 18 | **Closed** |
| 15, 16 | **Confirmed.** 15: check 7. 16: proved, and a killed helper in CI; no helper has hung on hardware |
| 20 | **Confirmed in part** |
| 19 | Open: P5 |
| 21 to 23 | New: the two reservations above, and the findings 3 and 4 |

## The P5 instruction

[../instructions/p5.md](../instructions/p5.md). It takes up §17 items 19 to 23.

## Decisions for the Owner

Merging this pull request approves the recommended way of each.

| # | Decision | Recommended | Next to it |
|---|---|---|---|
| 1 | P4's exit criteria | Met, with the two reservations | Run the two checks now; it needs the stack on EC2 for about an hour |
| 2 | Source code of clients (finding 2) | Recordings first; source only if it is not under a GPL licence | Keep the rule of P1: none at all |
| 3 | Encodings (ADR-024) | ZRLE, then Tight; the first of the two in the client's own list is used | ZRLE only: TigerVNC and noVNC get no JPEG |
| 4 | JPEG | `jpeg-encoder`, in pure Rust. **Its licence includes IJG**, which `deny.toml` does not allow yet; stage 5 adds it with the reason | Tight without JPEG: no new dependency, and no video |
| 5 | The pointer for clients that only watch | Drawn into the picture for `view_only`, so that they see where it is | As now: the client gets the shape and not the place |
| 6 | The target (finding 4) | 30 fps for screen content | For video too: not with Guacamole |
| 7 | A Windows 11 machine in P5's tests | One short run on A or B: the helper's new rights, the speed at a high resolution and the local IME, none of which C can show | C only, and the gap stays |

## Not reviewed

- The programs and steps of the security test, which are not in the repository; only its [record](security-test.md).
- Whether the approved formal text says what the words say: judged in each stage, and not again here.
- The Windows code beyond `os/launch.rs`, `os/sas.rs` and the sink; the configuration and the rights of the files.
- The raw logs beyond the searches named above.
