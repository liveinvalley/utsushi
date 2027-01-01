# P5 stage 4 report: Views

Date: 2027-01-01. Branch: `p5/stage-4-views`. Role: Implementer.

## Status

Exit criterion: `scripts/verify.sh` and the tests pass in the container and in CI, and both Windows jobs are green. All passes in the container ([below](#checks)); CI runs on the pull request.

**Open until stage 7:** the target for the overview (four clients at 1/3, beside one that operates), and how the drawn pointer looks with the shapes of Windows. Nothing of this stage has run on Windows yet.

## Done

- **`scale` and `update`** in the configuration file, described in [configuration.md](../configuration.md#an-overview-scale-and-update). `scale` above 1 without `view_only = true` stops the service at start.
- **Views** (`utsushi/src/net/view.rs`), in the form that the specifications recommend: a hub whose source is the hub of the session. Whoever wants the same monitor, scale, interval and pointer shares one. It ends with its last user.
- **The pointer is drawn into the picture** for clients that only watch, and for those that operate and do not list Cursor. A client that only watches gets no shape, also if it lists Cursor.
- **W-1, W-2 and W-5 proved** (`scale.rs`, `pointer.rs` in `utsushi-fb`). W-3 and W-4, proved in stage 1, are in use; W-3 rested on contracts without bodies until now. Only `tight` is left in `proofs-pending-modules`.

**No approved text changed.** Added: `size`, `part` and `picture` of `view::Shared`, with which the product reads a View.

## To know

- **A client that does not list Cursor now gets its picture from a View**, also at full size. So it gets no CopyRect, which Windows does not use anyway. After a request for the whole picture it can get the one from a few milliseconds before; the change follows with the next update.
- **With GDI capture there is no pointer in the picture**, as there is no shape for Cursor either: the helper learns of the pointer only from desktop duplication.
- **A View takes its place in the session's hub on its own thread**, and not inside the lock of the list, as the specifications §8 had it. That is one wait less.
- A connection that shows a View stays registered in the hub of the session, to hear of another size or arrangement. Frames do not wake it there.
- `clients` in the summary line of a session still counts connections. Views are not among them.
- The log does not give the scale or the interval of a View, since they are values of the configuration file. It gives the session, the size and whether the pointer is drawn.

## Measured in the devcontainer

arm64, 8 cores, release build, `rfb-measure bench`, content `text`, median of 31. The whole picture has changed, and a pointer of 32×32 moves:

| | 1/1 | 1/2 | 1/3 | 1/4 | 1/16 |
|---|---|---|---|---|---|
| 1920×1080 | 0.24 ms | 2.86 ms | **1.73 ms** | 1.30 ms | 0.73 ms |
| 5760×2160 | 1.65 ms | 17.14 ms | 10.27 ms | 8.46 ms | 5.16 ms |

If only the pointer has moved, it takes about 0.01 ms at every scale. These figures are without the copy into the View's hub, and say nothing certain about C, where encoding takes about twice as long.

## Tests

| What the instruction asks for | Where |
|---|---|
| Two listeners share a View; it ends with the last user, and with a move to another session | `view_threads.rs` |
| A scaled and a full client on one session, through 40 changes and another size | `a_scaled_and_a_full_client_on_one_session` (`views.rs`) |
| An interval with many changes; a new size does not wait | `an_interval_gathers_the_changes` |
| Moves between sessions: a session without a picture yet, and the placeholder in the scaled size | `moves_between_sessions` |
| The pointer for each row of the table: inside, across an edge, outside, hidden, and when the client changes its list | `who_gets_the_pointer_in_the_picture` |

Beyond that: one output of two with the pointer across its edge (`a_view_of_one_output`), an output that goes and comes back (`outputs.rs`), the right size in ServerInit, and the shape of the pointer, which does not wait for an interval.

- **A property test** (`w_a_view_follows_its_frame`, `utsushi-fb`) compares a View with a picture made in another way, pixel by pixel: any part of a frame, scales 1 to 16, all three kinds of shapes, up to six pictures in a row. It supports that the formal text says what Windows does, which a proof cannot show.
- **Five tests of stages before this one list Cursor now.** They test CopyRect, the pixel formats and the course of an update. Without Cursor their clients would see a View.
- To see that the proofs are not empty, `assert(false)` was put at the end of 20 functions. Verus refused all of them. The proofs also pass with four other seeds of the solver.

## Checks

In the devcontainer, on the code of this pull request:

| What | Result |
|---|---|
| `scripts/verify.sh` | Passes: 596 items in `utsushi-os`, 359 in `utsushi-rfb`, 256 in `utsushi-ipc`, 394 in `utsushi-fb` (without `tight`), 0 errors. `utsushi-session` has not changed since stage 2 (115). Kani: 5 harnesses, 0 failures |
| `scripts/check-proof-escapes.sh`, `scripts/check-verus-coverage.sh` | Pass |
| `cargo test --workspace` | 374 passed, 0 failed |
| Ten test programs of `utsushi`, three times each, all at once, to see what depends on time | No failure |
| `cargo fmt`, `clippy` for Linux and for Windows, `cargo deny check` | Pass |

The first whole run had one failure, in `changing_the_pixel_format_resends_the_frame`: the client got the picture from before the last change, as said above. It is one of the five tests that list Cursor now.

## Next

Stage 5, Tight.
