# P1 stage 5 report: Windows capture and input, `utsushi-solo`

Date: 2026-12-10. Branch: `p1/stage-5-solo`. Pull request: #20. Role: Implementer.

## Status

Exit criterion met: the CI jobs `windows-x64` and `windows-arm64` are green on pull request #20, with the loopback test (`a_frame_arrives_and_the_pointer_moves`) passing on both, and `docs/p1/client-test-procedure.md` exists. The jobs `linux`, `verify` and `fuzz` are green too. Stage 6 (Owner) can start once this is merged.

## Done

| Where | Content |
|---|---|
| `crates/utsushi-helper` (new) | Module `capture` (DXGI, GDI, implements `FrameSource`) and module `input` (`SendInput`). Windows only: on Linux the crate is empty, so the workspace still builds and tests there |
| `tools/utsushi-solo` (new, throw-away) | The binary of 5.4, and the temporary keyboard mapping of 5.3 |
| `tools/utsushi-solo/tests/loopback.rs` | The CI check of 5.5 |
| `.github/workflows/ci.yml` | Both Windows jobs keep the `utsushi-solo` log and the release binary as artefacts |
| `docs/p1/client-test-procedure.md` | Steps and result table for stage 6 |
| `tools/client-test/` | VNC clients in Docker for the stage 6 client device (Owner's requests, 2026-12-10 and 2026-12-14): Guacamole 1.6.0 (guacd and the web application, pinned by tag and digest, no database, one user and one VNC connection from `user-mapping.xml`) and noVNC 1.7.0 served by websockify 0.13.0 (built from `novnc/Dockerfile`; the noVNC archive is checked by SHA-256). Files with passwords or addresses (`.env`, `user-mapping.xml`) are ignored by git, and both pages listen on loopback only. websockify is under LGPLv3 and noVNC under MPL-2.0; neither is part of the repository or of anything shipped, they are only run as test clients (rule 8 allows clients as binaries). Not run yet: the container has no Docker. The Guacamole manual says that the image needs an authentication mechanism and names only databases and LDAP, while file authentication is always on, so the procedure says what to do if it refuses to start |

### Capture (5.1)

A thread of its own (`capture`) owns everything Windows: it attaches to the input desktop before every attempt to create a duplication, runs desktop duplication or GDI, and sends what changed over a bounded channel (8 messages, so a slow consumer holds it up instead of using memory). `Capture`, the `FrameSource`, keeps the current picture; the frame hub's thread drives it. Each message is either a whole picture or the moves and dirty rectangles of one frame with the new pixels of every move destination and dirty rectangle. Applying them makes the copy equal to the captured frame, which is what `FrameSource::frame` promises after each event.

- **Duplication**: device on the adapter that owns the output; `DuplicateOutput1` with BGRA8, `DuplicateOutput` if that is not available. A desktop texture that is not BGRA8 counts as `DXGI_ERROR_UNSUPPORTED`. Dirty and move rectangles from the frame metadata (moves first, as the Microsoft documentation and `SourceEvent::Frame` say); pointer position and shape from the pointer metadata.
- **No picture without a present**: a frame with `LastPresentTime` 0 brings only pointer data. After every (re)creation the first frame with a present is sent whole; until then the last picture stays. A new picture of the same size is sent as one dirty rectangle over the whole frame, of another size as a size change.
- **Error table** of design §7.1, as written:

  | Result | Action |
  |---|---|
  | `DXGI_ERROR_WAIT_TIMEOUT` | Wait again (500 ms per wait) |
  | `DXGI_ERROR_ACCESS_LOST` | Attach, enumerate, recreate at once; 100 ms first if no picture came since the last creation |
  | `DXGI_ERROR_NOT_FOUND` | Keep the picture; enumerate again every second; no GDI |
  | `E_ACCESSDENIED` | Keep the picture; attach and retry 100 ms apart for the first second, then every second |
  | `DXGI_ERROR_UNSUPPORTED` | GDI until the input desktop or the output's place changes (checked every second), then duplication again |
  | `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE` | GDI for 5 s, then duplication again |
  | Anything else | Retry every second (not in the table; logged) |

- **GDI**: 10 frames per second, `BitBlt` with `CAPTUREBLT` of the output's place from the screen, damage from `utsushi_fb::tile::changed_tiles` (F-6) against the previous picture. The first picture is sent whole.
- **Logging**: the back end in use and every switch (`capture back end backend=… previous=…`), each duplication created (method, adapter, output, place, size), each attachment to another desktop, each new error once (repeats are not logged again until capture recovers), and `capture recovered`.
- **One output**: `--output <n>` counts outputs in DXGI order (adapters, then their outputs). Without it: the output whose top left corner is the origin of the virtual desktop (the primary), else the first.

### Pointer (5.2)

`Injector` in `utsushi-helper::input`: a thread of its own (`input`), attached to the input desktop (again whenever its name changes), sends every input with `SendInput`. Moves are absolute on the virtual desktop (`MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK`), from frame coordinates through the output's place, which capture keeps up to date. The scaling rounds up, as the P0 probe did, which on the CI runners gave exact positions. Buttons 1–3 are left, middle, right; 4/5 one wheel step up/down per press, 6/7 one horizontal step left/right. Each connection's last button mask is kept, so a press or release is sent only for what changed in that connection; on close its held buttons are released. A refused `SendInput` (UIPI: a window of an administrator in front) is logged once until input works again.

### Keyboard (5.3)

In `tools/utsushi-solo/src/keyboard.rs`, platform-free and unit-tested on Linux; the helper only injects.

1. **Extended Key Event**: the keycode, not the keysym. What I read: the community RFB specification, `rfbproto.rst` in <https://github.com/rfbproto/rfbproto> (master, read 2026-12-10), section *QEMU Extended Key Event Message* (under *Client to Server Messages* → *QEMU Client Message*). It says that the keycode is "the XT keycode that produced the keysym", an XT make-code sequence fitted into a `U32`: a one-byte scancode below 0x7F as it is; a two-byte scancode `0xE0 xx` with `xx` below 0x7F "with the high bit of the first byte set"; Print/SysRq should be sent as 0x54 (servers should also accept 0xB7); Pause/Break must be sent as 0xC6; release is `down-flag` 0 with the same keycode. Its example table has Right (XT `E0 4D`) as keycode `0xCD`, so the encoded value is the second byte with the high bit set (the prose's "first byte" reads as the first byte of the `U32` value, its low byte; the example decides). Implemented: 0x01–0x7F → that scancode; 0x81–0xFF → scancode `keycode & 0x7F` with `KEYEVENTF_EXTENDEDKEY`; 0x54 and 0xB7 → `VK_SNAPSHOT`, 0xC6 → `VK_PAUSE` (their scancode sequences are not one 0xE0-prefixed byte); anything else is logged and dropped. The keysym of an Extended Key Event is not used.
2. **Non-printing keys**: the fixed table of the instruction (Return, BackSpace, Tab, Escape, Delete, Insert, Home, End, Page Up/Down, arrows, F1–F12, Shift, Control, Alt and Super left and right, Caps Lock) to virtual keys. The helper adds the extended flag for the keys that need it (arrows, Insert, Delete, Home, End, Page Up/Down, right Control and Alt, Win) and the scancode from `MapVirtualKeyW`.
3. **Printable keysym while Control, Alt or Super is held** by that connection: `VkKeyScanExW` on the layout of the foreground window, then that virtual key without its shift state (the client already sent Shift if it was pressed). If the layout has no key for it: as 4.
4. **Other printable keysyms** (Latin-1 `0x20–0x7E`, `0xA0–0xFF`, and `0x01000000` + code point): `KEYEVENTF_UNICODE`, two code units outside the BMP.
5. **Anything else**: dropped, and logged; the keysym value only with `--log-keys`, because it could be typed text.

Each connection remembers what it pressed for each keysym or keycode, so a release injects exactly what the press did (a Ctrl+A released after Ctrl is still released as the virtual key). A press of a key already held repeats it (auto-repeat). A closing connection releases everything it holds (called from the stage 4 guard, so also after a panic).

### `utsushi-solo` (5.4)

As specified: `--bind` (default `127.0.0.1:5900`; any other address logs a warning that VNC traffic, including keystrokes, is not encrypted), `--password-file` (required), `--output`, `--name`, `--max-clients`, `--trusted-source` (repeatable), `--log-keys`, `--log`. The password is the first line of the file without the line end (and without a UTF-8 byte-order mark); it is never logged; an empty or missing file stops the program. A password longer than 8 bytes gives a warning. The log goes to standard error and, with `--log`, to the file too; the level comes from `UTSUSHI_LOG` (default `info`). On Ctrl+C every key and button that a client still holds is released before the process ends. The executable embeds the P0 manifest (Per-Monitor-V2 DPI awareness), so all coordinates are physical pixels.

### CI (5.5)

`tools/utsushi-solo/tests/loopback.rs` runs inside `cargo test --workspace` of both Windows jobs. It starts the built `utsushi-solo.exe` on a free loopback port with a password file and `--log`, connects with the stage 4 test client (included from `crates/utsushi/tests/support`, unchanged), checks ServerInit, asks for a full update and checks that Raw rectangles arrive and the picture is not all black, then sends three pointer events and checks with `GetCursorPos` that the cursor reaches each position. It assumes that the primary output's top left corner is the origin of the virtual desktop, which holds for the single-monitor runners. The log is uploaded as `utsushi-solo-log-x64` / `-arm64` (also on failure), the release binary as `utsushi-solo-x64` / `-arm64` for stage 6.

Result on the first run (commit `f14f8b7`): the test passed on `windows-2025-vs2026` (x64, image 20261129.326.1) and `windows-11-vs2026-arm64` (image 20261127.230.1). The log was not uploaded: the upload looked in `target/tmp/`, but with `--target` the test's temporary directory lies elsewhere. The upload now searches `target/**/utsushi-solo-ci/` and fails if it finds no log, so a missing log can no longer pass unnoticed. The second run uploaded both logs: duplication with `DuplicateOutput1` on the Microsoft Basic Render Driver, 1024×768, back end `dxgi` from the start, on x64 and arm64. They showed colour codes in the connection fields of the file, because tracing-subscriber formats span fields once for all layers; with `--log`, standard error is now written without colours too.

## Choices the instruction left open

1. **One staging texture instead of a ring.** Design §7.1 says "a small ring of staging textures". P1 copies only the move destinations and dirty rectangles into one staging texture (`CopySubresourceRegion`) and maps it at once, so each frame waits for its own copy. That is simpler and costs one GPU round trip per frame; whether it keeps up is visible in stage 6 check 2 (frames per 10 s in the summary line). A ring is a change inside the module if it does not.
2. **Rotated outputs** are sent unrotated, with a warning in the log (design §7.3 un-rotates in the helper; multi-monitor and rotation belong to P3 with the shared frame).
3. **GDI has no pointer shape.** `CAPTUREBLT` does not draw the cursor and GDI has no pointer metadata, so clients see the last shape from duplication, if any. GDI is only the fallback for two rare errors.
4. **`DXGI_ERROR_UNSUPPORTED`**: "wait for a desktop-switch or mode-change event" is done by checking every second whether the input desktop's name or the output's place changed; P1 has no window to receive such events.
5. **Errors not in the table** (for example `DXGI_ERROR_DEVICE_REMOVED`) are retried every second, like `NOT_FOUND`.
6. **Button masks of several connections** are kept apart, so one connection's mask never releases another's button. Two connections pressing the same button send it twice; counting holders is the input arbiter of P4.
7. **Modifiers for item 3** are those held by the same connection, as sent by the client, not the session's key state.
8. **The output's place is read from the duplication's output**, so the pointer mapping follows a mode change as soon as duplication is recreated.

## Verification

`utsushi-helper` is verified by integration and hardware tests (design §4.1): the CI loopback test, and stage 6. It is not marked for Verus, and has no proof escapes. `unsafe` appears only there (rule 3), each block with a `// SAFETY:` comment; `utsushi-solo` has `#![forbid(unsafe_code)]` and calls the helper's safe functions (`virtual_key_for`, `cursor_position`) instead of Windows directly. Rule 4 holds: the core crates are unchanged. What the new code relies on from the proved crates: the frame copy and damage of stage 4 (F-3, F-4, F-8) for what each event changes, and F-6 for the GDI damage.

Unit tests on Linux (`cargo test -p utsushi-solo`, 10 tests): the command line and the password file, every rule of the keyboard mapping including the examples of the community specification, release as pressed, auto-repeat and releasing everything.

Not tested yet: everything with real clients (stage 6), the GDI fallback (no CI runner returns the two errors that select it), `E_ACCESSDENIED` and `NOT_FOUND` (need RDP, out of P1), and a mode change during capture.

## Dependencies

| Crate | Version | Reason |
|---|---|---|
| `tracing-subscriber` | 0.3.23 | Expected by rule 7. Features `fmt`, `ansi`, `registry`, `std` only. Brings `sharded-slab`, `thread_local`, `lazy_static`, `nu-ansi-term` |
| `tokio` feature `signal` | 1.54.1 | Ctrl+C in `utsushi-solo`. Brings `signal-hook-registry` and `errno`, used only on Unix targets |
| `windows` | 0.101.0 | Expected by rule 7; the version the P0 probe pins |

`cargo deny check` passes.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
cargo xwin clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo xwin clippy --workspace --all-targets --target aarch64-pc-windows-msvc -- -D warnings
```

The loopback test needs Windows with an interactive desktop: `cargo test -p utsushi-solo` there.

## Open questions (Owner)

1. The commits of this branch are unsigned, because the container has no GPG secret key.
