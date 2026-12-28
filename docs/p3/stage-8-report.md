# P3 stage 8 report: review

Date: 2026-12-28. Branch: `p3/stage-8-review`. Role: Architect.

Input: stage reports 1 to 6 and 6b, the results of [B](results/B/results.md), [A](results/A/results.md) and [C](results/C/results.md) with their logs, [specifications.md](specifications.md), [os-constraints.md](../p2/os-constraints.md).
Output: [design.md](../design.md) Draft 0.5 (§5, §6.1, §9, §11, §12, §16, §17); [decisions.md](../decisions.md) with ADR-004, ADR-006, ADR-009 and ADR-010 amended and ADR-020 new; [os-constraints.md](../p2/os-constraints.md) (A2, A5, A9, A10, §2.4, §3.6); the [P4 instruction](../instructions/p4.md); additions to the results of A and B.

## Verdict

**Go for P4.** All exit criteria are met. One reservation: most checks ran on a build before the last two fixes (below).

## Exit criteria

| Criterion | Result | Evidence |
|---|---|---|
| All properties of §4 proved, with no proof escapes but the two of P2 §4.3; those of §4.5 count with stage 6 | **Met** | Next section |
| Checks 1 to 8 and 11 to 13 pass on the platforms listed | **Met** | 1, 2, 3, 6, 7 on B; 1, 4, 5, 6, 8 on A; 11, 12, 13 on C. The log lines are in the results. |
| Checks 9 and 10 pass, or the report says where several monitors go | **Met** | Both on A. The first try of check 9 failed; F-9 is the answer, and the second try passed. |

- **Check 14** is missing from the list of criteria in the instruction. It passed on C.
- **Check 4** lasted 23 s, not the 30 s asked for. Check 13, the same situation on C, lasted 38 s.
- **The exit criterion of the phase** (console and RDP at once; `follow` there and back without a lost connection) is shown by checks 1 and 2.

### The state of the proofs

Checked in the code and in CI, not taken from the reports:

| What | Result |
|---|---|
| CI on `main` at `63c8f2f`, run 52260031027 | All five jobs passed |
| Verus, in the log of run 52242716291 (`92b1535`, the same code: only documents differ) | 0 errors. 516 items in `utsushi-os`, 239 in `utsushi-ipc`, 164 in `utsushi-fb`, 145 in `utsushi-rfb`, 115 in `utsushi-session`. The last three were matched to their crates by a run in the devcontainer |
| Kani, same log | 5 harnesses, 0 failures |
| `scripts/verify.sh`, run for this review in the devcontainer | Passes |
| `scripts/check-proof-escapes.sh`, run for this review | Passes |
| `verification-allowlist.txt` | `des.rs` and `raw.rs` only; every `external_body` in `crates/` is in one of them |
| Proofs marked as pending | None |
| Raised resource limits | None |
| Functions that Verus skips (`verus-coverage-allowlist.txt`) | `utsushi-rfb/src/server.rs` (P1; its proof is left for P5), `utsushi-session/src/fold.rs` (specifications §10.5), and a file of the P0 probe |

What the proofs do not reach is unchanged: the crates `utsushi` and `utsushi-helper` (ADR-019, point 3), and real time. Point 4 below is a case of the second.

### The reservation: which code ran on hardware

| Build | Checks |
|---|---|
| `d72085d` (CI run 51907983513) | All of B; 1, 4, 5, 6, 8 on A |
| With F-9 (CI run 51955294597) | 9, 10 on A |
| `92b1535`, the final code (CI run 52242716291) | 11 to 14 on C |

Between the first and the last, the product code differs in two places, both in the service: the strips of large rectangles, and the timer of the summary lines. The helper, the supervisor, the binding and the moves are the same. So nothing is run again. Not seen on hardware: the timer after a sleep (tests only).

## Findings

The Owner decided points 1 to 7 on 2026-12-28, as recommended.

### 1. `rdp:signin`: the 3 s do not always keep out the session of a reconnect

The design says that this session lives for about a second (P0, C, with FreeRDP). Stage 7 shows two other pictures:

| Where | Reconnects | The extra session, listed as `Connected`, `Rdp`, without a user |
|---|---|---|
| C, check 12 | 3, and 2 others | None seen |
| **B** | 3, of `utsushi2` while the Owner was at the console | **6.6 s** (09:18:02.79), **4.8 s** (09:27:32.42), **6.4 s** (09:31:13.74); then session 4 came back |

Windows 11 asks at the machine whether to let the other user in, and goes on by itself after about 30 s. The session most likely waits for that answer; the log does not say so. It fits that the fourth reconnect on B (09:43:01, session 5), when nobody was signed in at the console, had no such session. The three sessions of B's note 2 lived 32 to 57 s in the same state.

No listener of B had `rdp:signin`. By the rule of the selector (not seen), with `["rdp:active", "rdp:signin", "console"]` its clients would have gone to this session after 3 s, and then on. During that time they would not see the console, where the question is asked.

| Way | Result |
|---|---|
| **Chosen: keep 3 s, and say in design §6.1 what happens on client editions** | The default (`["console"]`) and `["rdp:active", "console"]` are not affected. On servers, where the selector is useful, check 14 worked. |
| A longer time, for example 10 s | Changes S-1. Covers the three cases seen, not a question left open for 30 s, and makes the sign-in screen come later everywhere. |

### 2. Sign-outs longer than 3 s

From the first exit of the helper to the logoff notification:

| Platform | Time | Starts into the ending session |
|---|---|---|
| B | 9.4 s | 1 |
| A, check 5 | 5.2 s | 1 |
| A, 2026-12-26 12:59:08 (not in the results before) | 5.3 s | 2 |
| C | 1.1 s, 0.5 s | 1, 0 |

**Chosen: the window and the procedure stay.** The raised delay belongs to the session and ends with it, so it reached nobody. Every helper started into an ending session had exited within 7.3 s, before the session left the list, and the checks saw no harm.

Next to it: a window of 10 s. It changes L-8, and it does not prevent the starts, since a start comes 1 s after the exit in either case. Not to start before the notification would delay the recovery from a real crash (os-constraints §2.4, candidate (d)).

### 3. `per_monitor_v2=false`

One helper of 17 on B (helper 9, 09:27:32), none on A or C. What the log adds to B's note 4:

- It was started in one of the extra sessions of point 1. Two others there, helpers 6 and 11, logged `true`.
- **`DuplicateOutput1` worked in it** (09:27:33.33). A9 takes PerMonitorV2 as needed for that call. Either it is not needed, or the value was wrong or changed afterwards: only the main thread reads it, once, at the start.
- A single output at 1280×720; no line about a frame that is not at its place. So no harm, but also no test of A5 without the awareness.

The page of `DuplicateOutput1` says nothing about DPI awareness either.

**Chosen: P4 logs the value, sets the awareness explicitly, and logs the value again.** It is set for each thread (`SetThreadDpiAwarenessContext`): the call for the whole process fails if the manifest has set it already. That gives a second reading if it recurs, and corrects the threads that need it. Next to it: log only, or leave it.

### 4. The supervisor waits for Windows

- **A, 10:05:56**: 3.5 s between `listening` and `helper created`. The same program started again in 8 ms at 10:36:13. A new build took 0.12 s for its first start.
- **C**: one reading of the session list took 753 ms. Those that found a change took 205 ms at most.

From the code, not the log: in that time the one supervisor thread does nothing else, no reading and no start in another session. The proof of L-8 speaks of the clock at the calls and does not bound how long a call takes (ADR-019, "Real time"). So "never older than 1 s" was not true on the wall clock for these 3.5 s. The watchdog and the connections have their own threads.

The cause of the 3.5 s is not known. The log has no line between the two, so it does not even say which call it was.

**Chosen: P4 logs the time of each step of a start; the structure stays.** Next to it: a thread for each start. It gives up the rule that one thread creates all processes, on which L-3 rests.

### 5. GDI on Server 2025 while the client is minimised (design §17 item 10)

Check 13 answers the half that matters: duplication gives `E_ACCESSDENIED` for as long as the client is minimised, as on Windows 11, and recovers. GDI was not tried on C. **Closed without it**: on `E_ACCESSDENIED` the helper does not change to GDI (§7.1), so no result would change the design.

### 6. Known limits, without another test

| Limit | Why no test |
|---|---|
| An output whose `top` is not 0 (A, note 5) | `top` goes through the same calculation as `left`, seen with `left=-3840`, and H-2 is proved for both |
| The summary timer after a sleep (A, note 7) | Only the log depends on it; the automatic test covers it |
| The output's size is wrong for up to 1.1 s after a change of the console (B, note 7) | Windows lists it so; the helper makes a new arrangement, and refused the picture that did not fit |

### 7. The security review of the Ctrl+Alt+Del process

ADR-016 asks for it before P4 implements the process. **Chosen: it is part of stage 1 of P4**, and nothing of the process is written before the Owner has approved it. Next to it: do it here. Its result is needed only there, and stage 1 fixes the interface that it is about.

## Design §17 after this review

| # | Status | Evidence |
|---|---|---|
| 10 | **Answered** | Point 5 |
| 13 | **Confirmed** | Two helpers at once on A and B, three on C; every assignment to a job worked. Which job a new helper is in before is still not known. |
| 14 | **Confirmed** for 100 % beside 150 % | A, check 9: the second monitor on the right and on the left. Clicks landed where they should, and the helper gave no warning. |
| 9, 15, 16 | Open | P4 |
| 17 | New | Point 3: P4 |
| 18 | New | Point 4: P4 |
| 19 | New | What P5 has to prove and to bound before the other encodings (below) |

Also confirmed: os-constraints A10, for 90°.

## Left for P5

- **The proof** of `Connection::update` and `utsushi-rfb/src/server.rs`: the number of rectangles announced is the number written, each with the length its encoding asks for.
- **Memory**: an update is built as a whole before it is sent, about 50 MB for 5760×2160 for each client.
- **Limits of ZRLE and Tight**: F-9 bounds Raw only. The specification of Tight allows a rectangle to be at most 2048 pixels wide.

## The P4 instruction

[../instructions/p4.md](../instructions/p4.md). It takes up §17 items 9, 15, 16, 17 and 18, and the proof of `PipeSink`.

## Decisions for the Owner

Merging this pull request approves them.

1. P3's exit criteria are met.
2. The other changes of the design, of ADR-004 and ADR-006, and of os-constraints.
3. The P4 instruction. Its question about the keyboard was settled on 2026-12-28 by a review and by tests ([keyboard-tests.md](../p4/keyboard-tests.md)): a table without modifier compensation, split between the service and the helper; ADR-009 is amended.
4. ADR-020: Unicode clipboard text in P4 (decided by the Owner on 2026-12-28), and Guacamole from fixed commits of its branch `patch` (the coming 1.6.2) (decided the same day). Its background section records what the clients support and which fixes guacd has.

## Not reviewed

- The raw logs beyond the searches made for this review: helper starts and exits, sessions, DPI, logoffs, and the times of the readings.
- The proofs themselves; the tools check them. Whether the approved formal text says what the words say was judged in each stage and not again here.
- The Windows code of `utsushi` and `utsushi-helper`.
