# P5 stage 2 report: updates piece by piece

Date: 2027-01-01. Branch: `p5/stage-2-updates`. Role: Implementer.

## Status

Exit criterion: `scripts/verify.sh` and the tests pass in the container and in CI, and both Windows jobs are green. All passes in the container ([below](#checks)); CI runs on the pull request.

**Not measured on platform C.** The figures below are from the devcontainer. What the changes in the helper save on Windows is not known yet; stage 3 measures the whole way.

## Done

- **An update goes out rectangle by rectangle** (instruction §3.4), with Raw and CopyRect. The list is fixed first. One thread encodes the next rectangle while the last one is written, and at most two are held.
- **The client is heard meanwhile.** Keys, the pointer and texts count at once; a new pixel format, a new list and a new request count from the next update on. A move releases what the client holds at once.
- **At most one encoding for each connection, and in all one less than there are processors**, in the order in which they asked.
- **U-1 to U-3 proved and in use.** `utsushi-rfb/src/server.rs` is inside `verus!` and no longer in `verus-coverage-allowlist.txt`.
- **Pixels that have the client's format already are copied by rows.**
- **The helper keeps the memory of its last picture** (specifications §7).
- **The four small items of §3.6:** [below](#the-small-items).

## Measured

`rfb-measure serve` and `client` in the devcontainer (arm64, 8 cores), release build, one client, Raw, content `text`, every pixel changes 60 times a second, 6 s, one run each. "Before" is `main` at 306329b.

| | 1920×1080, before | After | 5760×2160, before | After |
|---|---|---|---|---|
| Updates a second | 60.0 | 60.1 | 9.6 | **35.3** |
| From the request to the first byte, median | 13.8 ms | 9.6 ms | 82 ms | 1.5 ms |
| From the first byte to the last, median | 1.5 ms | 4.4 ms | 9.9 ms | 16.7 ms |
| Age of the picture when it is complete, median | 10 ms | 6 ms | 103 ms | 44 ms |
| Most memory of the server | 76 MiB | 53 MiB | 261 MiB | 212 MiB |

- No picture differed from its reference.
- **The arrival takes longer, because it begins before all is encoded.** The age of the picture is what counts.
- At 1920×1080 the source sets the rate, so the rate shows no gain. In the "before" figures of 5760×2160, the source made 59 pictures a second, and "after" 39.5: all run on the same machine.
- Converting a frame of 1920×1080 to the server's own format takes 0.78 ms instead of 6.6 (`rfb-measure bench`). To 16 bits it stays at 5.5 ms.

```
rfb-measure serve --listen 127.0.0.1:5990 --password-file pw --content text --size 1920x1080
rfb-measure client --address 127.0.0.1:5990 --password-file pw --encoding raw --content text --seconds 6
```

## How it is built

- **`net/sending.rs`** is new: what a connection writes, in one place. Its `progress` can be dropped at any time and goes on from there, so the loop of the connection waits for the client, the binding, the hub and the writing at once.
- That loop picks among what is ready in no fixed order. Neither a client that always sends nor one that always reads keeps the other side waiting. A move is looked for before each message of the client is handled, so what it does counts for the session it is bound to.
- **The encoding has its own threads** (`spawn_blocking`). If a connection ends, its last encoding runs to the end, keeps its turn until then, and the result is thrown away.
- **The frame is let go with the last rectangle that is encoded**, not with the last one that is sent.

## Formal text

Nothing that was approved became weaker. **New or changed, for the Owner to see:**

| Where | Text | Why |
|---|---|---|
| `server.rs`, rectangles | `rectangle_ok`: a header and a body for which `body_ok` holds. `bare_rectangle`, `copy_rectangle`, `cursor_rectangle` and `raw_rectangle` ensure it, and give `None` if header and body do not fit. `raw_rectangle` also ensures at most `MAX_RECTANGLE` bytes | U-2 for what is not compressed, as specifications §4.2 announced |
| `server.rs`, other messages | `pixel_format_wire`, `server_init_wire`, `cut_text_wire`: the bytes of these messages | The file leaves the allowlist |
| `server.rs`, signatures | `write_cut_text` takes the text in Latin-1, `write_clipboard_provide` takes it packed. `write_framebuffer_update`, `write_rectangle_header` and `write_copy_rect` are gone | Verus knows neither `char` conversion nor zlib; `Running` writes the number |
| `pixel.rs` | `append_pixels`: as `convert`, and what was in the buffer stays. `encode_pixel` says so too | `convert` does not say it, and U-2 needs it. `convert` keeps its text and calls it |
| `helper/capture.rs` | `Capture::next` takes `&mut Spare` | As specifications §7 says |

To see that the proofs are not empty, `assert(false)` was put at the end of the four functions for rectangles and of `read_all`. Verus refused all five.

Which body is given to which header is still decided in `utsushi`, which Verus does not see. If they do not fit, the connection ends.

## Tests

| Asked for | Test |
|---|---|
| A client that reads slowly sends keys, and they arrive while its update is running; a new pixel format during an update | `a_client_that_reads_slowly_is_heard_while_its_update_runs` (`net.rs`): 47 MiB on the way, nothing read. Keys arrive, the running update ends in the old format, and the next one comes in the new format without another request |
| A move while an update is sent | `a_move_does_not_wait_for_the_update_that_is_sent` (`net.rs`) |
| Rows that are copied | `f5_rows_that_are_copied_match_reference` (`utsushi-fb`) |

**One test was changed:** `a_client_that_does_not_read_is_moved_too` (`sessions.rs`) assumed that a connection hears nothing while it writes. It now asks for the opposite.

## The small items

| Item | Result |
|---|---|
| Ctrl+Alt+Del that starts on `Winlogon` | The log says `Ctrl+Alt+Del was sent on the desktop Winlogon: the desktop does not tell whether it had an effect` |
| `Set-Clipboard` | **Not reproduced in a console session, not settled for RDP.** No part of utsushi was found. [Below](#set-clipboard) |
| P-1 to P-4 of `places.rs` | Q-1 to Q-4, in code and documents. No text changed |
| The line of each listener every 10 s | `updates sent`, with `updates`, `bytes` and `longest_encoding_us` ([configuration](../configuration.md)). It is a line of its own beside the one on connections without a login, and is left out if nothing was sent |

### `Set-Clipboard`

**What is known:** in the security test, `Set-Clipboard` and the `Get-Clipboard` after it failed once in each of the two RDP sessions, with "Requested Clipboard operation did not succeed". The text was set.

**How utsushi could have a part in it:** the helper opens the clipboard when it changes and reads the text. If PowerShell wants it at that moment, it has to try again.

**Tried** in the console session of a Windows runner of GitHub, with the service and its helper running, and again after the service was stopped (CI runs 53102035566 and 53102567043, on a temporary branch):

| | With utsushi | Without |
|---|---|---|
| `Set-Clipboard`, 15 times | 0 failed | 0 failed |
| `Set-Clipboard`, then `Get-Clipboard`, a new PowerShell each time, 30 times | 0 and 0 failed | 0 and 0 failed |

In the second run the helper logged 36 texts that it had read, so it did open the clipboard during these calls.

**What this does not show:** an RDP session was not tried. There, `rdpclip.exe` of Windows reads each change too, so it is another possible cause.

**Nothing was changed.** A delay of 200 ms before the helper reads was tried as well. Without a failure to compare with, it showed no use, and was left out.

**Proposed for stage 7:** the second row in an RDP session on C, with the service and without it. That tells whether utsushi has a part in it.


**In the debug log, `us=` of an update now is the time of encoding alone**, without waiting for its turn. `sent_us=` is the time until all was written. `tools/p4-ec2/remote/measure.ps1` reads `us=`, so its figures before and after this stage compare the same work.

## Checks

In the devcontainer, on the code of this pull request:

| What | Result |
|---|---|
| `scripts/verify.sh` | Passes: 596 items in `utsushi-os`, 359 in `utsushi-rfb`, 256 in `utsushi-ipc`, 208 in `utsushi-fb` (without the modules whose proofs are pending), 115 in `utsushi-session`, 0 errors. Kani: 5 harnesses, 0 failures |
| `scripts/check-proof-escapes.sh`, `scripts/check-verus-coverage.sh` | Pass |
| `cargo test --workspace` | 358 passed, 0 failed |
| `cargo fmt`, `clippy` for Linux and for Windows, `cargo deny check` | Pass |
