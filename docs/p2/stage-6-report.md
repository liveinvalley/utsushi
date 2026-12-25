# P2 stage 6 report: review

Date: 2026-12-25. Branch: `p2/stage-6-review`. Role: Architect.

Input: stage reports 1 to 5, [results/A](results/A/results.md), [results/B](results/B/results.md) with their logs, [os-constraints.md](os-constraints.md), [specifications.md](specifications.md), and the P0 RDP part on platform A ([../p0/results/A-pro/matrix.md](../p0/results/A-pro/matrix.md)).
Output: [design.md](../design.md) Draft 0.4 (§2, §4.1, §5, §7.1, §12.2, §14, §16, §17); [decisions.md](../decisions.md) with ADR-003, ADR-006, ADR-007 and ADR-019 amended; the [P3 instruction](../instructions/p3.md).

## Verdict

**Go for P3.** Both exit criteria are met. One reservation: most hardware checks ran before the fixes F1 to F25. P3's hardware stage repeats the two that matter (below).

## Exit criteria

| Criterion | Result | Evidence |
|---|---|---|
| All properties of §4 proved, with no proof escapes but the two of §4.3 | **Met** | CI run 51707033733 on `main` at `f69cb92`: all five jobs passed. Its `verify` job: 303 items in `utsushi-os`, 205 in `utsushi-ipc`, 129 in `utsushi-fb`, 122 in `utsushi-rfb`, 0 errors. Run for this review in the devcontainer: `scripts/check-proof-escapes.sh` and `scripts/check-verus-coverage.sh` pass; `verification-allowlist.txt` lists only `des.rs` and `raw.rs`. `scripts/verify.sh` itself was not run again here. |
| The checks of stage 5 pass on the platforms listed; a failure has an explanation and a design answer | **Met, with the reservation below** | Every check passed ([stage 5 report](stage-5-report.md)). The one failure, check 3 on B, was one job object for all helpers. The answer: a job for each helper (#35), and the decisions about Windows calls as verified code (ADR-019). |

Beyond §4, stage 5 added L-1 to L-10 and H-1 to H-3, approved by the Owner and proved. They are part of the 303 items.

### The reservation: which code ran on hardware

| Check | B | A |
|---|---|---|
| 3, 5 | final code (recheck of 2026-12-25) | — |
| 1, 2, 4, 6, 8 | before F1 to F25 | 1, 2: before F1 to F25 |
| 7 | — | before F1 to F25 |

Since those runs, the decisions of the helper's input, desktop switching and capture were rewritten into `utsushi-os`. What covers the final code:

- CI, on x64 and arm64: a picture, pointer events, a killed and a frozen helper. Not the secure desktop, not an Intel or Adreno GPU, not GDI.
- B's recheck went through the UAC prompt and the logon screen.

Two things have never run with the final code, and for each the Owner decided (2026-12-25) to fold the recheck into P3's hardware stage:

| Recheck | What it adds | In P3 stage 7 |
|---|---|---|
| Lock and unlock on A | The rewritten input and desktop code on the secure desktop of the x64 Intel machine, which has not run the final code at all | Check 6 |
| GDI fallback on A | The fix F14 (back to duplication within 5 s), which was reviewed only and has run nowhere | Check 8 |

Checks 2, 4, 6 and 8 of P2 are not repeated: B's recheck covered the UAC prompt and the logon screen, and P3's checks go through the same code for the rest.

**The risk taken**: a regression in these two paths would be found in P3 stage 7, after P3 has changed the helper. Its cause would then be harder to place.

## Decisions

Each compares the current design with the alternatives. The Owner decided all four on 2026-12-25, as recommended.

### 1. The black picture after a lock (design §17 item 8)

The first picture on `Winlogon` right after a lock is black: B 3 of 3, A 2 of 2. The lock screen follows after 0.13 to 0.17 s on B and 0.41 to 0.45 s on A. The rule "no picture without a present" does not remove it, because Windows presents it. At a UAC prompt the first picture is not black.

| Way | Result |
|---|---|
| Current: publish it | Black for up to half a second; on A the Owner did not notice it. With Raw only, one full update more. An overview that samples once a second (P5) can show it for a whole second. |
| **Chosen: the helper holds back a first picture that is all black, until the next picture or for 1 s at most** | The client keeps the old picture a little longer, then gets the lock screen. A screen that is really black comes 1 s late. 1 s is about twice the longest time measured. |
| The service holds it back | The same effect in a second place. |

- No formal text changes. H-2 is about what `Capture::next` returns; the hold is in the publisher, which keeps the reported changes until it publishes.
- Implemented in P3 stage 5, measured on A and B in P3 check 6.
- Design §2 now says "no lasting black screen".

### 2. A release that Windows refused (the fifth case)

Current: the helper keeps the item as down and tries again only when it ends with the service.

New evidence, from B's log: `input was refused` twice (12:01:48.13, 12:02:22.22), each time just before the console left the session at a switch of users. Whether the refused inputs were presses or releases, the log does not say.

| | P2 | P3 |
|---|---|---|
| The helper of a session the console leaves | terminated about 0.15 s later; the next helper of that session releases what was left | lives on (ADR-006) |
| Releases at that moment | by chance | by design: a `follow` listener moves its clients then, and the move releases what they hold |

So "down until the helper ends" becomes "down for good" in the case P3 creates.

**Chosen: try again.** Before the next input, after a desktop switch, and every second while something is left.

- H-1 holds as worded: a retry releases an item that is down and not released.
- One contract is added to `Injector`, approved with the formal text of P3 stage 1.
- P3 check 2 counts refusals and retries at the move.

### 3. Way F (count the inputs carried out, in shared memory)

**Stays a candidate; P4 compares it.**

- No helper has hung on hardware. In CI one hangs only when the test suspends it.
- Way F changes `create_suspended` (L-3), `Record` and the theorem of H-1. P4's input arbiter rewrites the same record. One approval there, not two.
- To weigh in P4: the worse of the two failures is not the extra release. If a client releases a key while the helper hangs, the service records it as released, the release is never injected, and the next helper does not release it. The key stays down.

Recorded as design §17 item 16.

### 4. The 3 s window of the sign-out procedure

Measured on B, from the helper's death to the logoff notification: 1.1 to 1.5 s (3 times), 1.38 s, 2.85 s.

**Kept at 3 s.** The Implementer's reason holds: beyond it, the next restart after a later crash waits one step longer, and nothing is lost at the sign-out. P3 adds a second reason: the restart state is kept for each session and ends with it, so the raised delay of a session that has signed out reaches nobody. A change of the constant would be a change of L-8's formal text for no effect.

P3 check 5 measures the time on A.

## Other points

### Design §17 items 11 and 12

Both **confirmed**; their status had not been updated.

- **11, handle inheritance into another session by a handle list**: works on both CI runners (stage 4) and on B in sessions 1 to 5, also after sign-outs. The documentation of `CreateProcessAsUserW` says the opposite, so it stays the trusted assumption A1, with every helper start as its test.
- **12, `CancelIoEx` releases blocked synchronous pipe I/O**: two tests in `os/link.rs`, on a pipe whose other end stays open, pass on both runners. The pipe kind stays (ADR-007).

### The job a new helper is already in (A2)

On B the service is in a job that lets children leave it, and each new helper is in some job before the service assigns it to its own. Which job is not known. No harm came of it: every start and assignment worked, but always with one helper at a time.

P3 runs helpers in two sessions at once. If the unknown job were one job for all of them, the rule of the job bug would apply to it. P3 check 1 shows this directly on A and B, and the instruction says to stop and report if an assignment fails. Design §17 item 13.

### `NOT_FOUND` in the product

The task for this stage took it as never tried. It occurred once, on B at a switch of users (12:02:22.26), 22 ms before the helper was terminated. So the code met it, but "keep the last picture for as long as it lasts" is still unshown. P3 check 3.

### What P2 leaves to later phases

| Item | Where |
|---|---|
| Rotated outputs are sent unrotated | P3 stage 6 |
| Several monitors with different scaling (A5) | P3 check 9; design §17 item 14 |
| `SendInput` with swapped mouse buttons | P4; design §17 item 15 |
| Way F; a hung helper and keys | P4; design §17 item 16 |
| Unsigned commits | P6, as before |

## Design §17 after this review

| # | Status | Change |
|---|---|---|
| 8 | **Answered; design changed** | The rule of §7.1 does not remove the black picture. §7.1 holds a black first picture back for at most 1 s (ADR-003). |
| 10 | Unchanged | The Microsoft client against Server 2025: P3 check 13. |
| 11, 12 | **Confirmed** | See above. |
| 13 to 16 | New | The unknown job; several monitors with different scaling; swapped buttons; a hung helper and keys. |

Also corrected in the design: the tools named in §4.1 and §14 for `utsushi-ipc` (Verus, not Kani alone), a row in §14 for ADR-019, and in §5 what P2 established (a job for each helper, the reading every second, one thread that creates processes).

## The P3 instruction

[../instructions/p3.md](../instructions/p3.md). Its main design point is that P2's proofs and code assume one helper.

**Chosen (Owner, 2026-12-25): one `Follower` for each session.** The state machine P2 proved stays as it is; where it was told the console reading, it is told whether its session is in the session list. `Supervisor` and `ServiceOs` change.

| Property | In P3 | Formal text |
|---|---|---|
| L-1, L-2, L-6, L-7, L-9, L-10, H-3 | as they are | unchanged |
| L-3 | as it is, on the rule that one thread creates all processes | unchanged |
| L-4, L-5, L-8 | for each session of the list | restated in P3 stage 1 |
| H-1 | the record is kept for each session; the retry of decision 2 | one contract added |
| H-2 | several outputs in one frame | restated in P3 stage 1 |

Considered next to it: one state machine over the set of all sessions. It would state L-5 and L-8 directly, but gives up the proved `Follower`.

One behaviour changes on purpose: a helper is no longer ended when the console leaves its session. Stage 1 of P3 compares the restated text with P2's and names this difference.

New properties, in `utsushi-session`: S-1 (selection), S-2 (registry), S-3 (binding).

What cannot be tested in CI: anything with a second session. The runners have one. The Linux tests run two fake helpers; two real helpers run only in P3 stage 7. CI does show a listener bound to no session, with the placeholder.

## Decisions for the Owner

They are in this pull request; merging it approves them.

1. P2's exit criteria are met, with the rechecks of A (lock, GDI) folded into P3 stage 7.
2. ADR-003 amendment: a black first picture is held back for at most 1 s.
3. ADR-006 amendment: for several helpers, a `Follower` for each session; a helper stays when its session leaves the console; the 3 s window stays.
4. ADR-019 amendment: which properties P3 restates, and way F left to P4.
5. ADR-007: items 11 and 12 confirmed.
6. Design Draft 0.4.
7. The P3 instruction, in particular:
   - its specification stage, with the restated L-4, L-5, L-8, H-1 and H-2 and the new S-1 to S-3;
   - `--config` in place of P2's command-line options, and the keys of P3;
   - the limit of 16 helpers;
   - `on_connect` keeps a disconnected session and goes to none when it ends;
   - several monitors as a stage that the exit criterion does not wait for;
   - its Owner stage on A, B and C.

## Not reviewed

- The raw logs, beyond the lines quoted in the results and the two searches made for this review (`input was refused`, `NOT_FOUND`).
- The proofs themselves. The review read the contracts of `service/os.rs`, `follower.rs` and `supervisor.rs`, and of `Injector`; the tool checks the rest.
- The Windows side of the traits (`crates/utsushi/src/os/`, the helper's Windows code), which ADR-019 leaves to review and tests.
- `scripts/verify.sh` was not run in the devcontainer for this review; the evidence is the CI run on the same commit.
