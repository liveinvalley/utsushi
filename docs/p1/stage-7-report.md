# P1 stage 7 report: review

Date: 2026-12-21. Branch: `p1/stage-7-review`. Role: Architect.

Input: stage reports 1 to 5, [results/A](results/A/results.md), [results/B](results/B/results.md), [keysyms.md](keysyms.md), the [client test procedure](client-test-procedure.md) with the Owner's test plan of 2026-12-14, and the P0 RDP part on platform A ([../p0/results/A-pro/matrix.md](../p0/results/A-pro/matrix.md)).
Output: [design.md](../design.md) Draft 0.3 (§7.1, §7.4, §8, §9, §16, §17); [decisions.md](../decisions.md) with ADR-007 and ADR-009 amended; the [P2 instruction](../instructions/p2.md).

## Verdict

**Go for P2.** The P3 entry condition of design §16 is met too: the RDP part of P0 ran on platform A on 2026-12-21, and both duplication and GDI gave correct pictures there.

## Exit criteria

| Criterion | Result | Evidence |
|---|---|---|
| All properties of §4 proved, with no proof escapes but the one in §4.3 | **Met** | F-1 to F-8, P-1 to P-6, H-1 to H-4 and D-1 to D-3 proved with Verus (stage reports 2, 3, 4). F-1 keeps its Kani cross-check. `verification-allowlist.txt` lists only `crates/utsushi-rfb/src/des.rs`. Rerun for this review on `main` at `462cfc9`, in the arm64 devcontainer, on 2026-12-21. `scripts/verify.sh` passes: Verus verifies 129 items in `utsushi-fb` and 122 in `utsushi-rfb`, with 0 errors, and the three Kani harnesses pass. `scripts/check-proof-escapes.sh` and `scripts/check-verus-coverage.sh` pass too. |
| Checks 1–4 and 6 of stage 6 pass for all three clients on A and B; check 5 for every client that supports DesktopSize. A failure has an explanation and a design answer before P2 starts | **Met, under the Owner's test plan** | Every check in the plan passed on the platforms where it ran. The one failure, the invisible I-beam on A, was fixed in PR #25 and passed its retest. The plan is reviewed below. |
| `docs/p1/keysyms.md` filled for both client keyboards | **Met, with one substitution** | JIS keyboard: all three clients. US keyboard: the JIS keyboard with the client's input switched to English (US). Reviewed below. |

### The test plan of 2026-12-14

The plan replaced "for each client" and "on A and B" with this rule: a check runs again with another client only where the server takes another path or a second reader adds something, and on both platforms only where the result depends on the machine. Stage 6 asked the Architect to review that.

**Accepted.** It tests what the exit criterion is about, the server. Each thing it leaves out is covered elsewhere:

| Left out | Why nothing is lost |
|---|---|
| noVNC in checks 2, 3, 5 | noVNC still drew the picture in check 7, in a format no other client asked for (red and blue swapped). For the picture, TigerVNC and Guacamole are the two independent readers. noVNC's keys took the same server path as TigerVNC's, with the same (keysym, scancode) pairs. |
| Checks 1 and 6 on A | The delay and releasing input on close are the same code on both architectures. CI runs them on x64 and arm64. |
| Check 6 with three different clients | What is released on close is decided by the server per connection, not by the client. Both ways a connection can end, a normal close and a reset, occurred. |
| Check 4 on A | A has the same server keyboard layout as B. The keyboard path does not depend on the GPU. |
| Clients without DesktopSize, Cursor or CopyRect; protocol 3.3 and 3.7; 16-bit and big-endian formats | No real client offers them (check 7 records what each client negotiated). They rest on the CI test client and the proofs. |

One thing the plan could not test: CopyRect. No platform reported a move rectangle, so no real client received one. That is a fact about Windows, not a gap in the plan (§17 item 7, below).

### The US keyboard

No US keyboard was available. The Owner used the JIS keyboard with the client's input switched to English (US).

**Accepted.** On the keysym path, the browser reports the character that the client's layout gives. Guacamole turns that into the keysym. So the layout, not the physical keyboard, decides what arrives. 28 of the 32 characters arrived as the right keysym. One (`"`) has no event in the log. The other three are not counted as results: Win+Space, which switches the input, and one Shift pressed by mistake.

A real US keyboard has no Yen, Ro or Japanese function keys, so nothing about those is missing. The case this cannot show is a physical US keyboard on a client whose OS layout is also US. That differs from this run only in key positions, which Guacamole does not send.

### Events missing from the log

`}` (Shift+`]`, JIS) and `"` (Shift+`:`, US) are each missing once from the measurement log, although `}` arrived in check 4. Those events never reached the server, so the server log cannot say why: the browser or guacd dropped them. P4's keyboard test types every symbol again through the real layout table; if one is still missing, it is a client limit to document, not a server defect.

## Findings and design answers

| Finding (stage 6) | Design answer |
|---|---|
| A-1. A masked-colour XOR cursor pixel was drawn in its own colour, so the I-beam was invisible on white | Fixed in PR #25 (draw it as it looks over white) and retested on A. The shape type is now logged at debug level. Closed. |
| A-2, B-6. No move rectangles on any platform | §17 item 7 is answered. ADR-007 is amended: the helper turns moves into damage, and the control pipe does not carry them (see below). |
| B-1. Guacamole's Japanese function keys are dropped | ADR-009 amended. P4 maps the keysyms 0xff21 to 0xff30 explicitly. Guacamole sends `Hiragana` 0xff25 for all five keys; it maps to the Katakana/Hiragana key, so Guacamole can switch the IME on but not off. A listener can map it to another key with `keysym_overrides`. |
| B-2. Guacamole repeats a key whose key-up never came: 927 down/up pairs, 50 ms apart | ADR-009 amended. A repeated Japanese function key is harmless only if the key it maps to sets a state rather than toggling one. Katakana/Hiragana sets the IME to on, in hiragana. Keys that toggle a state are debounced on the keysym path (`keysym_toggle_debounce_ms`, default 200). No rule names a client: each follows what arrives. |
| B-3. The Windows key from Guacamole is `Meta_L` 0xffe7 | ADR-009 amended: `Meta_L`/`Meta_R` map like `Super_L`/`Super_R`. |
| B-4. Yen and Ro are both 0x5c from Guacamole | Accepted as a client limit. Both keys type U+005C on a JIS layout, so the text is the same. Shift+Yen and Shift+Ro arrive as different keysyms (0x7c, 0x5f). Only programs that read the physical key can tell the difference. |
| B-5. Raw only is slow at 2880×1800 | Expected: P5 brings ZRLE and Tight. Until then, P2's hardware tests run at 1920×1080 or less (P2 instruction). |
| Check 7. Each client's protocol version is not logged | The P2 instruction asks the service to log it. |
| Stage 5. The GDI fallback was never run on real hardware | P2 hardware test, using P0's way of making a fifth duplicating process fail. |

### Moves across the process boundary (ADR-007)

The design sends moves over the control pipe with a frame sequence number. The pixels and dirty rectangles go through the shared section, so the service has to bring the two streams back into one order.

Measured so far, in P0 and P1:

| Platforms | GPUs | Move rectangles |
|---|---|---|
| A (two machines), B, C | AMD Radeon 610M, Intel Iris Xe, Qualcomm Adreno X1-85, Basic Display Adapter | 0 in every run |
| P1 | — | 0 while windows were dragged and long pages scrolled |

Decision:

- The helper reports each move's destination as a dirty rectangle, with its pixels in the section, and counts the moves in its 10 s summary line.
- The pipe carries no moves.
- `utsushi-fb`'s CopyRect logic stays proved and in place, but in P2 it is fed no moves.
- If a platform ever reports moves, the count shows it, and P5 decides on that data whether to carry them.

That removes the only reason for the two streams to be ordered against each other. Nothing visible is lost: CopyRect has not reached a real client yet.

### Anonymous pipes (§9)

The design names "an anonymous duplex pipe". Windows anonymous pipes carry data in one direction only, and they do not support overlapped I/O. §9 now names two anonymous pipes, one each way, each served by a blocking thread. They are still inherited, not named, so ADR-007's reason for them holds.

## Design §17 after this review

| # | Status | Change |
|---|---|---|
| 3 | Confirmed in part; less open | RDP on Windows 11 x64 (A, Intel Iris Xe) works with duplication and GDI. Intel joins the confirmed GPUs (A's console, in P1). Still open: NVIDIA; Windows 11 26H1. |
| 6 | **Answered** | See keysyms.md. Guacamole sends keysyms only. Printable characters arrive as the keysym of the character, with Shift around them as the client pressed it. The Japanese function keys collapse to 0xff25. TigerVNC and noVNC send Extended Key Events. |
| 7 | **Answered** | No GPU tested reports moves. ADR-007 is amended as above. |
| 10 | Half answered | GDI freezes too while the Microsoft client is minimised (`E_ACCESSDENIED`, A, 34 s). Still open: the Microsoft client against Server 2025. |

Item 8 (a black picture for a moment on secure-desktop transitions) moves to P2, as planned; the P2 instruction says how it is measured.

## Open questions from earlier stages

| Stage, question | Answer |
|---|---|
| 1.1, 1.2 Readings and added assertions | Approved with pull request #8. Closed. |
| 1–5 Unsigned commits | The Owner's choice; no design impact. Still to settle in P6 for the release pipeline. |
| 5 Not tested: GDI fallback, `E_ACCESSDENIED`, `NOT_FOUND` | GDI: P2 hardware test. `E_ACCESSDENIED`: P2, on the secure desktop. `NOT_FOUND`: needs RDP, so P3. |

## Decisions for the Owner

They are in this pull request; merging it approves them.

1. The stage 6 test plan of 2026-12-14 meets P1's exit criterion. The JIS keyboard with a US layout stands for the US keyboard.
2. ADR-007 amendment: the helper turns moves into damage; the control pipe carries no moves; two anonymous pipes instead of one duplex pipe.
3. ADR-009 amendment: the Japanese function keysyms, `Meta_L`/`Meta_R`, Yen/Ro accepted as a client limit, the debounce of toggling keys, the two listener settings `keysym_toggle_debounce_ms` and `keysym_overrides`, and no client profiles.
4. The P2 instruction, in particular:
   - its specification stage;
   - the reader properties I-1 to I-4 and the codec properties C-1 to C-3;
   - the second trusted module (the volatile section access);
   - its Owner stage on A and B only.

## Not reviewed

- The raw server logs, beyond the lines quoted in the results.
- The Owner's photos, which are not committed. The review used the Owner's notes on them.
