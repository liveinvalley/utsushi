# P2 stage 5 report: service tests, and what they led to

Date: 2026-12-25. Role: the Owner ran the tests; the Implementer wrote this report, the fixes and the proofs.

## Status

Ready for stage 6. Every planned check passed on the platforms listed, B and A. The code that decides what the service and the helper do changed after the first run, so checks 3 and 5 were done again on B, twice each, with the final code: both passed.

In short:

- The connection survived lock, UAC, sign-out, user switch, a killed helper, a resolution change and the GDI fallback. Over a restart the client connects anew, by plan.
- The first try of the sign-out check failed. It found a bug that no test had shown: one job object for all helpers.
- The review of the Windows calls that followed, a repeated check and the formal text brought 25 findings (F1 to F25). All are dealt with: 24 fixed, and F10 needed no fix.
- The decisions behind those calls now lie in a new verified crate, `utsushi-os`, which the service and the helper run (ADR-019).

## The checks

Full results: [B](results/B/results.md), [A](results/A/results.md).

| # | Check | B | A | Remark |
|---|---|---|---|---|
| 1 | Lock, unlock | pass | pass | The first picture after a lock is black, see "Design §17 item 8" |
| 2 | UAC prompt | pass | pass | |
| 3 | Sign out, sign in | pass at the second try | — | First try: the job bug. TigerVNC and Guacamole both kept their connections. Passed again with the final code. |
| 4 | Switch user | pass | — | |
| 5 | End the helper | pass | — | Done again with Shift held: Shift was released, but a context menu opened (F16). With the fix: no menu. |
| 6 | Resolution change | pass | (seen) | On A it happened during another check |
| 7 | GDI fallback | — | pass | Back to DXGI within the 5 s retry period |
| 8 | Restart, logon screen | pass | — | Windows had signed the account in and locked it. Sessions with nobody signed in were seen in checks 3 and 4 instead. |

## The recheck on B

2026-12-25, CI run 51702874979, TigerVNC ([results](results/B/results.md#recheck-after-the-fixes-2026-12-25)). One connection was kept through the whole run.

| Check | Question | Result (first · second time) |
|---|---|---|
| 3 | No start into the ending session after its `logoff` | none · none |
| 3 | A helper within 1 s of the console reading that shows the new session | 8 ms · 8 ms |
| 3 | `next_delay_s` as before the sign-out | 1 · 1 |
| 5 | Exactly the held key is released, and no menu opens | one key, no button, no menu · the same |
| Log | Limit flags of the service's job | `0x1800`: children may leave the job, and do so by themselves |
| Log | Whether a new helper is in a job before the assignment | yes, all 7; which job is not known |

One result to weigh: the sign-out procedure forgets the exits of the last 3 s before a logoff. In the second sign-out the helper had been killed 2.85 s before it. If it is ever more than 3 s, one exit stays counted, and the restart delay is 2 s instead of 1 s until a helper has run for 60 s. The start in the new session does not wait for that delay.

## What was found

**The job bug** (pull request #35). All helpers shared one job object. A job takes processes of one session only, so after a sign-out every start in the new session was refused (`os error 5`). Each helper now has a job of its own. The Windows documentation describes the rule. The CI runners never sign out, so no test could show it.

**The review of the constraints** ([os-constraints.md](os-constraints.md)). Because of that bug, every Windows call of the service and the helper was checked against its documentation: first for preconditions and results, then, after F16, for its effects too.

| Findings | From | State |
|---|---|---|
| F1 to F15 | the review; F15 also from the log of B | Fixed (#40, #48). F10: measured, no leak, no fix needed. |
| F16 | check 5 again on B: releasing a button that is not down opens a menu | Fixed (#49, codec version 2) |
| F17 to F25 | writing the formal text | Fixed (#52, #53) |
| "Fourth case": a new helper that dies before it releases what the last one held | the same | Narrowed (#54): what was left down is kept until a helper has said `Hello` |
| "Fifth case": a release that Windows refuses is not tried again while the helper runs | comparing the ways to fix the fourth | **Open** |

**The sign-out procedure** (F3, F15; os-constraints §2.4) was decided by the Owner from what B showed: a helper is killed 1.1 to 1.5 s before the logoff notification (up to 2.85 s in the recheck), and console notifications can come 30 s late. The console is therefore read every second, and exits caused by a sign-out do not raise the restart delay.

## The verified code

ADR-019: the Windows calls whose order or state matters lie behind traits whose preconditions are the rules of the documentation. The code that decides about them is in `crates/utsushi-os`, verified against those traits, and is the code that runs. The Windows side only makes the calls.

- Properties L-1 to L-10 (service) and H-1 to H-3 (helper): [specifications.md](specifications.md) §7. All are proved, 303 items without an error, with no proof escape in the crate. The proofs pass at 40 % of the default resource limit.
- Pull requests: #50 (ADR and formal text), #51 (proofs), #52 (the service runs it), #53 (the helper runs it).
- Two parts of the approved text of H-1 contradicted themselves and were corrected in #51 with the Owner's approval (specifications §7.4).

**What the proofs do not show**: that the documentation is right; real time; the loop that calls the supervisor; the queues between threads; and the decision of #54, which is tested only.

## Design §17 item 8 (black pictures)

For stage 6, which updates the design. The rule "no picture without a present" does not remove them:

| | B | A |
|---|---|---|
| First picture on `Winlogon` right after a lock | black, 3 of 3 | black, 2 of 2 |
| Until the lock screen's desktop followed | 0.13 to 0.17 s | 0.41 to 0.45 s |
| At boot | black, once | not tested |
| Every other first picture | not black | not black |

On A the Owner did not notice the black picture in the viewer.

## Assumptions about Windows

[os-constraints.md](os-constraints.md) §2.2 lists them (A1 to A9).

- **A2 does not hold on B**: the service process is in a job there (in CI it is not). Every helper start worked all the same. The recheck showed that this job lets children leave it, and that a new helper is in some other job before the service assigns it to its own. Which one is not known.
- **A5** (several monitors with different scaling) is not tested; the design assumes one monitor at 100 %.

## Not tested

- On hardware, with the final code: checks 1, 2, 4, 6, 7 and 8, and platform A as a whole. The recheck went through the UAC prompt and the logon screen on B; the GDI fallback (check 7) ran only with the code before the fixes.
- Whether a mouse button was stuck after check 5: not reported; the service had none recorded as held.
- The fourth case (#54) on hardware: no helper died that early.
- By no automated test, because they need Windows to fail: F5, F6, F7, F11, F14, F17, F18, F22 to F25. Reviewed only; the decisions of F17, F18 and F22 to F25 are also covered by the proofs.
- `SendInput` with the mouse buttons swapped in Windows (os-constraints §3.6).

## Exit criteria for P2

| Criterion | State |
|---|---|
| All properties of §4 proved, with no proof escapes but the two of §4.3 | Met; CI checks both on every pull request |
| The checks of stage 5 pass on the platforms listed; a failure has an explanation and a design answer | Met: the first run, and checks 3 and 5 again with the final code |

## For stage 6

1. Design §17 item 8, from the table above.
2. The fifth case: leave it, or try a refused release again.
3. Way F of os-constraints §2.6 (count the inputs carried out in shared memory): a candidate, if a hung helper is seen to leave keys down.
4. The 3 s window of the sign-out procedure: keep it, or make it longer. It is part of the formal text (L-8), so a change needs the Owner's approval. The Implementer would keep it: exceeding it costs one step of delay after a later crash, and nothing at the sign-out.
