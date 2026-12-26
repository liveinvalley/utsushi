# P3 stage 6 report: several monitors and rotation

Date: 2026-12-26. Branch: `p3/stage-6-outputs`, pull request #64. Role: Implementer.

## Status

The exit criterion is met: `scripts/verify.sh` and the tests pass in the container and in CI, and both Windows jobs are green. The service logs of both were read. No proof is pending any more: `proofs-pending-modules` is gone.

**Approved text**: the control message was approved with this pull request, the words of M-1 to M-4 and N-1 to N-3 on 2026-12-25, and their formal text on 2026-12-26. The proofs needed no change of it, nor of the text of stage 1. No proof escape was added.

**The runners have one output.** They show that one output still works. Everything about two is shown on Linux with fake outputs, or is under "Hardware only".

## Done

- **H-2 for several outputs** is proved: the bounding box, the rotations, black where no output is.
- **The control message** `Arranged` in the place of `Resized` (codec version 3), and `Section` names the `Arranged` it was made for ([specifications](specifications.md) §9).
- **The helper** runs one capture thread for each output, draws all of them upright into one frame, and publishes that.
- **The service** cuts out the part that `monitor` names, and moves the pointer by its corner. `config.rs` no longer refuses `primary` and a number.
- **The heartbeat** stops if any one capture thread stops (specifications §6).
- **[Checks 9 and 10](session-test-procedure.md#5-several-monitors)** of the procedure, and the rows of [os-constraints.md](../p2/os-constraints.md) (A5, §2.3, §3.7).

## How the code is built

| Where | What |
|---|---|
| `utsushi-os/src/helper/outputs.rs` | Verified: the box, the rotation, the frame of all outputs (H-2) |
| `helper/pending.rs` | Verified: what may be published, into which section, and when; the hold (M-1, N-1 to N-3). It replaces `Pending` and half of `Publisher` of the helper |
| `service/shown.rs` | Verified: which section is shown, with which places (M-2) |
| `service/monitor.rs` | Verified: the part of a listener, and the pointer in it (M-3) |
| `arranged.rs` | The lemma that joins the two sides (M-4) |
| `utsushi-helper/src/outputs.rs`, `crew.rs` | Which outputs there are, and their numbers; the round of heartbeats, and the pointer over several outputs. No Windows code, tested on Linux |
| `process/manage.rs` | The thread that has the capture threads: commands, reading the outputs, starting and ending the threads, the counter in `Pong` |
| `process/publish.rs` | What the capture threads share under one lock: the frame, the section, what the service was told last |
| `net/seat.rs` (`utsushi`) | The placeholder while the session has no such output |

`scripts/verify.sh` now leaves crates without the Verus mark out of `cargo verus`. Before, it also built them there, although they hold nothing to verify. Since `ArrangedSection` has a `spec fn`, an implementation outside the marked crates no longer builds that way. What is verified is the same; that `source.rs` keeps the contract is trusted, and written down in the specifications (§9.5).

## Tests

| Required | Test |
|---|---|
| Two outputs side by side; one above the other with a gap; one rotated by each of the three angles | `outputs_are_upright_at_their_places`, `the_damage_of_a_rotated_output…` (`helper/pending/tests.rs`), against a second, plain way to compute the picture |
| Cut-out and pointer, for each value of `monitor` | `each_monitor_shows_its_part_and_points_into_it`, `the_other_output_sends_nothing`, `moves_reach_a_part_from_outside` (`utsushi/tests/outputs.rs`) |
| Only the places change | `a_change_of_the_places_alone_is_a_new_section`, `the_old_frame_keeps_the_old_places` (the same file) |
| A number that no output has | `a_number_without_an_output_shows_the_placeholder`, `a_client_can_wait_for_its_output` (the same file) |
| The counter | `a_round_needs_every_thread`, `a_thread_that_was_told_to_end_does_not_stop_the_rounds` (`crew.rs`) |
| The box does not fit | `a_box_that_does_not_fit_leaves_the_primary_output`, `more_outputs_than_the_message_holds_leave_the_primary_output` (`outputs.rs`) |

### Do the tests find mistakes?

38 mistakes were put into a copy of the code, one at a time. The tests find 36.

| Part | Mistakes |
|---|---|
| Rotation | 90° turned as 270°; 180° only mirrored; the damage of 90° not turned |
| Publishing | Numbers repeat; any section will do; published before the arrangement is ready; no time limit; the first publish is not the whole frame; damage dropped when it is given out |
| The hold | None; it never ends by time; it starts again with each arrangement; so does the second in which outputs may be late |
| Refused pictures | A change is taken without the picture it changes; a refusal is forgotten |
| `monitor` | Primary is the last; a missing one shows the primary; the pointer without the corner; its height taken from the width |
| The service | Changed places are no change; a signal left over is taken for a picture; the hub keeps the old places; no release when the output goes; input goes on without the output; moves stay moves in a part; damage is not cut; **the old section stays open**; **no full update when the output returns** |
| Which outputs | Order by top first; primary not first; clones stay; no limit of 16; nobody is told that there are too many |
| Threads | One beat is a round; an ended thread stops the rounds; "hidden" is told at once, or never; an output that has said nothing counts as hidden |

- The two in bold pass the tests. The first is found by Verus (`Sections::arranged`). The second changes nothing that can be seen, because an output comes back only with a new arrangement, and that sends everything anyway.
- Two others passed at first: a signal left over, and moves in a part. One test was extended and one added for them.
- **`manage.rs` and `publish.rs` are Windows code** and were not part of this. They have run in CI with one output.

### What CI showed

Run 51871799617, all five jobs green. The logs of both runners (x64 and Arm64) say the same:

- `output number=0 output=\\.\DISPLAY1 left=0 top=0 width=1024 height=768`, then `screen size … arrangement=1 outputs=1`, `section mapped … arrangement=1`, `capture back end backend=dxgi number=0`. The first picture reaches the hub about 25 ms after the helper's start line.
- Each new helper counts its arrangements from 1 again, and the generation of the section goes on (1, 2, 3).
- **The counter goes through the manager**: a suspended helper was found (`fault=Stalled`) and ended, and no other one was.
- `the frame is not at the place of the virtual screen` did not appear: with one output at one scaling, both agree.
- No black first picture came (`black=false` each time), as in stage 5.

An earlier run (51870873782) was green too, and its log showed two things that were then changed: the manager waited 0.1 s before it read the outputs for the first time, and the line `first picture after creating the duplication` was missing when capture was paused right after that picture.

## Readings

Those about the message and the numbers are in the specifications, §9.2 (36 to 43). About the rest:

1. **The hold is for each output.** A black first picture of one output does not hold back the others. It is drawn into the frame at once, and only its own damage waits. In the first publish of a new arrangement it is therefore black: there is no earlier picture of that output at that place.
2. **A new arrangement is shown** when every output has a picture that is not held, or after 1 s if at least one has. The second counts from the first arrangement that was not shown, so that changes in a row do not add up. Until then the viewer keeps the last picture.
3. **When the outputs are read again**: when capture begins; when a capture thread has an error, at most every 0.5 s; when the list of the monitors is another one (compared every 0.5 s), and once more 1 s later; every second while there is none.
4. **A change of the outputs ends every capture thread** and starts new ones, also for the outputs that stay. The old ones end first; that takes up to 0.2 s, the time of one wait for a picture.
5. **Other names alone** (the same places) start new threads, but are nothing to the service.
6. **`BackendChanged` is `Gdi`** if any output needs GDI. The log has the back end of each.
7. **If DXGI cannot list the outputs** (`UNSUPPORTED`, `NOT_CURRENTLY_AVAILABLE`), GDI captures the primary monitor only, as before.
8. **The pointer is hidden** only if it is hidden on every output. When it goes from one to another, the first says so before the second says "visible"; so with several outputs "hidden" waits up to 0.1 s.
9. **A refused picture** makes the thread read the outputs again and create a new duplication, every 0.25 s until it fits. Logged once for each thread.
10. **The pointer goes by the new places** from the first publish of an arrangement on.

## Differences from before

- The capture threads are named `capture 0`, `capture 1`, …; the thread that carries out the commands is `manager`.
- `capture back end`, `capture error`, `capture recovered`, `capture paused` and `first picture after creating the duplication` have `number=` at the end; `black first picture was held back` too. What the procedure looks for is unchanged.
- New lines: `output number=… output=… left=… top=… width=… height=…` for each output, `screen size` with `arrangement` and `outputs`, `reading the outputs` for a failure, `rotation` in `desktop duplication created`.
- A new exit code of the helper, 7: the numbers of the arrangements are used up.

## Known limits

- **Each capture thread that ends leaves one desktop handle open** until the helper ends (os-constraints F23: a handle stays open because the thread may still use it). With a change of the outputs that is one for each output.
- **A pointer event during a change** can land by the wrong places for a moment (reading 43).
- **More than 16 outputs**, or a box over 16 384 pixels: the primary output only.

## Hardware only

Not covered by the container or CI, for stage 7:

- two real outputs at all: two duplications at a time, the change from one to two, and the time that takes (check 9);
- `GetSystemMetrics` with mixed scaling, A5 (check 9). The helper warns with both values if they differ; then work stops there;
- the direction of `DXGI_MODE_ROTATION_ROTATE90`, and the rectangles of a rotated output, A10 (check 10);
- **the pointer's shape on a rotated output**: Microsoft's pages do not say whether it comes upright. It is passed on as it is (check 10);
- a capture thread that hangs in a driver while the others go on.

The commands of checks 9 and 10 have not been run on Windows.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
scripts/verify.sh
```

All pass in the container.

## Dependencies

None new from outside. `utsushi-os` is a dependency of `utsushi-helper` on every platform now, for the tests on Linux.

## Open questions (Owner)

None.

The commits are unsigned, as before (no GPG key in the container).
