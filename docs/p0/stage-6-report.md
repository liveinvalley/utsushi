# P0 stage 6 report: review

Date: 2026-12-10. Branch: `p0/stage-6-review`. Role: Architect.

Input: [tooling.md](tooling.md), [results/](results/) for platforms A, B and C, stage reports 1 to 5.
Output: [design.md](../design.md) §17 with the status of every assumption, and the sections it changed; [decisions.md](../decisions.md) with ADR-001, 003, 006 and 015 amended and ADR-016 and 017 added; the [P1 instruction](../instructions/p1.md).

## Verdict

**Go for P1.** P2 may follow P1 directly. P3 has one entry condition: the RDP part of the procedure on platform A.

## Go/no-go criteria

| Criterion | Result | Evidence |
|---|---|---|
| Kani and Verus run in the devcontainer in acceptable time, or an approved alternative exists | **Met** | Official arm64 releases (Debian 13 base, Owner decision). Clean run: Verus 58 s, Kani 13 s; 67 s and 14 s in CI. Kani works on `verus!` code in the same crate. |
| Desktop duplication as LocalSystem recovers from lock and UAC on A–C in the console session | **Met** | Lock: A 123 ms, B 66 ms, C 58 ms. UAC: A 94 ms, B 39 ms, C 27 ms. Pictures correct as seen by the Owner (A, B) and in snapshots (C). C's console was tested by moving a signed-in session there with `tscon`. |
| For RDP sessions, duplication or GDI yields correct pictures on A and C | **Met on C; open on A** | C: both methods through lock and UAC, FreeRDP client. A: Windows 11 Home cannot host RDP. B (Windows 11 Pro arm64) gives correct RDP pictures with duplication and GDI. |
| Any failure of the above is explained and has a design answer before P1 starts | **Met** | See below. |

### Platform A, RDP

Not a failure but a gap: Windows 11 Home cannot accept RDP connections. The Owner decided on 2026-12-09 to run sections 4 and 5 of the procedure on a Windows 11 Pro x64 machine before P3.

Why that is acceptable for go:

- P1 and P2 serve only the session the server runs in; RDP sessions are served from P3 on.
- On Windows 11 the RDP session is drawn by the physical GPU (B). The same code path works on Adreno (B), and on the AMD GPU of A in the console.
- GDI is the fallback in the design and gave correct RDP pictures on B and C.

Design answer: P3 entry condition, written into design §16. If duplication fails there and GDI works, P3 uses GDI for RDP sessions on that kind of machine; if both fail, the Architect reviews before P3.

### Other differences from the design, and their answers

| Finding (stage 5 report) | Design answer |
|---|---|
| 1. `SendSAS` with an impersonated token does not reach an RDP session | Changed: §12.3 and ADR-016. A short-lived process with the user's token and the UIAccess flag for signed-in sessions; the service's own call for the console with nobody signed in. Affects P4, not P1. A security review of the UIAccess process is due before P4. |
| 2. Minimised Microsoft client: `E_ACCESSDENIED` for the whole time | §7.1 and §7.4: keep the last picture, retry, no helper restart. |
| 3. No RDP client: `NOT_FOUND` | §7.1: keep the last picture, retry every second and on session events, no GDI. Such a session matches no selector anyway (ADR-005). |
| 4. Server console lock screen keeps `Default` as the input desktop | §5: the lock state comes from WTS notifications only. |
| 5. Windows 11 has one active session | §5.1 confirmed. |
| 6. RDP on Windows 11 is drawn by the physical GPU | §5.1; reason for the P3 entry condition. |
| 7. No helper survives sign-out | §5 and ADR-001: expected; no back-off. |
| 8. Fifth duplicating process gets `NOT_CURRENTLY_AVAILABLE` | §7.1: GDI meanwhile, retry every 5 s. utsushi uses one duplicating process per session. |
| 9. Reconnect creates a short-lived session | §5 and ADR-006: failures in ended sessions do not count toward back-off. |
| Stage 4: first frame of a new duplication can be black | §7.1: publish only frames with a present time; keep the last picture meanwhile. Item 8 in §17 checks the effect in P2. |
| Not in any report: move rectangles were 0 in every run | §17 item 7: measured in P1; CopyRect's value decided in P5. CopyRect stays in P1 as planned, because it is cheap and its decision logic is a verification target. |

## Open questions from earlier stages

| Stage, question | Answer |
|---|---|
| 1.5 Branch protection was off | Checked 2026-12-10: `main` is protected now. Closed. |
| 2.3 Parser specifications should state content | Adopted: the P1 parser specification states the bytes, not only the length (P1 instruction, property P-2). |
| 2.4 apt packages and devcontainer features float | Accepted until P6; the release pipeline in P6 pins or records them. |
| 3.2 CRT and SDK packages are not pinned by hash | Accepted for compile checks in the devcontainer; release builds come from CI. Revisit in P6. |
| 3.3 Runner labels change over time | Accepted; the stage reports record the runner image versions. Revisit in P6. |
| 4.3 Unlocked console on C during `tscon` | Done by the Owner with a throw-away stack; no further action. |
| 4.4 Static CRT applies to the whole workspace | Kept on purpose: ADR-017. |
| 5.1 A's RDP part before P3 acceptable? | Yes: design §16. |
| 5.2 Adopt the helper for `SendSAS`? | Yes, with the console path for nobody signed in: ADR-016. |
| 5.3 Unsigned commits on the stage 5 branch | Owner's choice; no design impact. |

## Decisions for the Owner

These are in this pull request; merging it approves them.

1. ADR-016: the Ctrl+Alt+Del design, and that `SoftwareSASGeneration` = 3 is a product requirement.
2. ADR-017: static CRT for product binaries.
3. ADR-015 amendment: P1 starts with a stage that writes the formal specifications for approval.
4. The P1 instruction, in particular its two Owner stages (client tests on A and B with Guacamole, noVNC and TigerVNC; keysym measurement with Guacamole).

## Not reviewed

Raw probe logs. The review used the summaries and matrices as committed, and the Owner's observations recorded in them.
