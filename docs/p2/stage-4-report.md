# P2 stage 4 report: Windows, the helper process and the service

Date: 2026-12-24. Branch: `p2/stage-4-windows`. Role: Implementer.

## Status

Ready for the Owner's review. Exit criteria: both CI jobs green (pull request #32: `windows-x64`, `windows-arm64`, and `linux`, `verify`, `fuzz`); `docs/p2/service-test-procedure.md` exists; `tools/utsushi-solo` is removed.

Design §17 items 11 and 12, the stop-and-report points of stage 4, both hold on the runners (section "CI").

## Done

### `utsushi-helper`: the helper process

The crate is now a library and the binary `utsushi-helper.exe`.

- **Start** (`src/process/mod.rs`, `handles.rs`). The panic hook that aborts (rule 6) comes first. Then the four handles from the command line (`--mutex --event --input --output`), each checked before any thread starts: `NtQueryObject(ObjectTypeInformation)` must name `Mutant`, `Event` or `File`, and a `File` must be a pipe (`GetFileType`). A bad command line or handle exits with code 2.
- **DPI**: Per-Monitor-V2 by the manifest that `utsushi-solo` had, now embedded into `utsushi-helper.exe` (`build.rs`).
- **Threads** (specifications §5):
  - *main*, the reader of the service's pipe, through stage 3's `run_reader`. `Ping` puts `Pong` into the outbound slot (rule 4); input goes to the injection queue, the rest to the capture thread's command queue; a full queue ends the helper (rule 1). `Shutdown` and a closed pipe end it with code 0.
  - *writer*: stage 3's `run_writer` over the outbound `Outbox`, the slot first.
  - *capture*: P1's capture thread, now handing its pictures to an `Output` instead of a blocking channel. In the helper that output is `Publisher` (`src/process/publish.rs`): it keeps the picture, turns moves into damage (ADR-007, amended 2026-12-21) and counts them in the 10 s `capture summary`, reports a new size with `Resized`, maps the `Section` it is handed, checks the header (magic, version, generation, size), and publishes through `utsushi-ipc`'s `SectionWriter` under the mutex, then sets the event. It advances the heartbeat at every tick (§3.3) and never writes a pipe.
  - *input*: P1's injection thread, now behind a bounded queue (`Injector::queue` never waits) and running the keyboard mapping itself, on the input desktop it attaches to before every input (§3.5).
- **The keyboard mapping** (`src/keyboard.rs`) moved from `utsushi-solo` unchanged (rule 5), still marked as replaced in P4. It is the one platform-independent module of the crate, so its tests now run on Linux too.
- **Logging** (`src/process/log.rs`): a `tracing` layer that sends every line as `Log` at the level of `UTSUSHI_LOG`, which the helper inherits from the service.
- Exit codes: 0 shutdown or pipe closed; 2 command line; 3 a full queue; 4 an invalid message; 5 a pipe failed; 6 a thread could not start.

### `utsushi`: the service

`crates/utsushi/src/os/` is the Windows-only module; it is the only place with `unsafe` (rule 2). `#![forbid(unsafe_code)]` moved from the crate root into `net`, `helper` and `cli`; the crate root has `#![deny(unsafe_code)]`, and `os` allows it.

- **`cli.rs`** (platform-independent): `utsushi service --bind --password-file --log [--name] [--max-clients] [--trusted-source]...`, with P1's password-file rule. `--log-keys` is gone (§3.6).
- **`os/service.rs`**: the service control manager. Started outside it, the binary prints that and exits with code 2. It accepts stop, shutdown and session change. It reads the password, finds `utsushi-helper.exe` next to `utsushi.exe` (never on `PATH`), creates the job object, wires `SectionSource` and `PipeSink` to P1's `FrameHub` and `serve`, and runs the supervisor. The log goes to `--log`, appended.
- **`os/spawn.rs`**: start a helper (§3.2). The service's token is duplicated with `TokenSessionId` set; `CreateProcessAsUserW` on `winsta0\default`, suspended, with exactly the mutex, the event and the helper's two pipe ends in `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` (rule 7); then into the job object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), then resumed. Right after, the service closes its copies of the helper's pipe ends and clears the inherit flag on its own mutex and event.
- **`os/link.rs`**: one helper's threads behind stage 3's traits (§3.4).
  - `WinLink` is `wait` (the `Inbox`) and `send` (the `Sender`); it creates sections (`os/section.rs`: an unnamed mapping read through `RawSection`, the mutex waited for without a time-out, `WAIT_ABANDONED` giving `None`) and duplicates them into the helper, and closes a handle whose `Section` was replaced.
  - The reader feeds the heartbeat and the inbox (`deliver_to`). `Flooded` ends the helper with `QueueFull`, `Invalid` and `Truncated` with `Invalid` (stage 3, "for stage 4"); a closed pipe while the process lives ends it without a fault, so its exit counts.
  - The waiter waits on the process handle and the frame event. After the exit it ends the inbox and the outbox, calls `CancelIoEx` on both of the service's pipe ends, joins the reader and the writer, and logs an error naming the thread if one has not ended after 5 s (§3.6). Then it reports the exit code.
  - `WinTerminate` terminates the process and tells the supervisor the fault, once.
- **`os/supervisor.rs`**:
  - The supervisor feeds stage 3's `Follower` and carries out its actions. It sends `Input::Console` with a fresh `WTSGetActiveConsoleSessionId` before every exit and failed start (stage 3 reading 8). It calls `PipeSink::attach` at each start and `detach` at each exit.
  - The watchdog thread sends `Ping` every second and drives `Watchdog`.
  - On stop: `Shutdown`, up to 2 s for the exit, then the job object is closed.
- **Logging** (§3.6), the lines the procedure names: `client protocol version` per connection; `helper started` and `helper exited` with the exit code, `counts_toward_back_off` and the cause; `ending the helper` and `watchdog: the helper is stuck` with the fault; `a … thread has not ended 5 s after its helper`; `session change` with the event, the session and the console; `new section` with generation and size; and from the helper `first picture after creating the duplication … black=…`.

### Removed, CI, procedure

- `tools/utsushi-solo` is removed. Its command line moved to `utsushi::cli`, its keyboard mapping to the helper, its manifest to the helper.
- CI, both Windows jobs: the step **Service test** runs `crates/utsushi/tests/service.rs` with `--ignored` after the release build, and uploads its log as `utsushi-service-log-<arch>`. The binaries are uploaded as `utsushi-<arch>` (both executables) instead of `utsushi-solo-<arch>`.
- `docs/p2/service-test-procedure.md` for stage 5.
- `tools/client-test`: the Guacamole example connection is named `utsushi`.

## CI

The service test (`tests/service.rs`) does the five steps of the instruction on each runner. Freezing (step 4) is done **from the test program**: it enables `SeDebugPrivilege`, finds the helper's threads with a Toolhelp snapshot and suspends each with `SuspendThread`. There is no hook in the product.

| Step | Checked | x64 | arm64 |
|---|---|---|---|
| 1 | `sc create`, `sc start`; the test client connects over loopback | ✓ | ✓ |
| 2 | A picture that is not all black arrives; three pointer events each move the cursor to the pixel sent | ✓ | ✓ |
| 3 | `TerminateProcess` on the helper: a new helper within 10 s, a picture again on the same connection | ✓ | ✓ |
| 4 | Suspend the helper's threads 3 s after it started: a new helper within 10 s; the watchdog's line shows a counter that had advanced (`fault=Stalled counter=Some(…)`); a picture on the same connection; no `has not ended 5 s after its helper` line 6 s later | ✓ | ✓ |
| 5 | `sc stop`: the service stops; no `utsushi-helper.exe` is left | ✓ | ✓ |

From the logs of run 51516720601, and for the freeze of run 51517981133 (with the 3 s wait):

| | x64 | arm64 |
|---|---|---|
| Console session; the test's session | 2; 2 | 2; 2 |
| Helper start to `Hello` | 18 ms | 26 ms |
| Kill to the next helper | 1.0 s (delay 1 s) | 1.0 s |
| Freeze to the next helper (5 pings without progress, then the delay of 2 s) | 7.5 s | 7.3 s |
| The frozen helper's last counter, after 3 s | 27 | 20 |
| Exit seen to exit reported (reader and writer joined) | under 1 ms | under 1 ms |
| Stop: `Shutdown` to the helper's exit, code 0 | 0.1 s | 0.1 s |

The counter advanced 6 to 8 times a second, so the watchdog's 5 pings leave a wide margin. In run 51516720601 the test froze the helper before its first `Pong`, and the watchdog's line read `counter=None`. That is still a stall by the watchdog's rule, but it is not the case step 4 is about; hence the 3 s wait and the check for `counter=Some(`.

**Design §17 item 11** (handle inheritance into another session through an explicit handle list): holds on both runners. `CreateProcessAsUserW` with `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` from LocalSystem in session 0 started the helper in session 2; it found all four handles of the right kind, mapped the sections the service duplicated into it, and the picture and the pointer went through.

**Design §17 item 12** (cancelling releases another thread's synchronous pipe I/O):

- In the service test the reader and writer ended within a millisecond of each exit, killed and frozen alike, and no leaked-thread line appeared. But there the helper's death also breaks the pipe, which ends the I/O by itself.
- So two unit tests in `os/link.rs` check `CancelIoEx` on its own. A thread blocks in a read, or in a 16 MiB write, on a pipe whose other end stays open; another thread cancels the handle.
- Result: both pass on both runners (run 51517981133): `CancelIoEx` released the blocked read and the blocked write within the test's 5 s. So item 12 holds, and the pipe kind stays (ADR-007).

**Pipe buffer** (§3.1): the default buffer of `std::io::pipe()` is kept. Stage 3's pipe tests (`tests/pipes.rs`: 256 KiB messages both ways across a 64 KiB buffer, and a peer that stops reading) pass on both Windows runners with the Windows pipe of `std::io::pipe()`, and nothing in the service test came near a full queue.

**A finding about the runners**: on the x64 runner the console's input desktop is `Winlogon` after the probe smoke test, whose `sas` subcommand shows the Ctrl+Alt+Del screen. The first run of the service test came after it there. The helper captured that desktop (`first picture after creating the duplication desktop=Winlogon black=false`), but `GetCursorPos` in the test, on the default desktop, was refused. The service test now runs before the probe.

## Readings

Places where the instruction left a choice.

1. **One picture at the helper's start, without `StartCapture`.** *Approved by the Owner.* A helper captures until it has published one picture, then waits for `StartCapture`. Otherwise the first client would always connect to the black 1024×768 frame of stage 3 reading 1 and get a size change right after. A client without DesktopSize is closed on a size change. Continuous capture still runs only while a client is connected (design §5).
2. **Win+L in stage 5 check 1**: *Approved by the Owner.* on a Windows client device Windows does not pass Win+L to any program. It locks the client device. The procedure locks the tested machine from its Start menu instead.
3. **`ReleaseAll`** releases every key and button any connection holds, then every modifier key (left and right Shift, Ctrl, Alt, Win) and the three held mouse buttons. The helper also does it when it ends, as `utsushi-solo` did.
4. **Ticks.** The capture thread calls the output's `tick` before every capture call and in steps of at most 250 ms in every wait. `AcquireNextFrame` waits 200 ms instead of P1's 500 ms. So the counter advances about every 200 ms or faster, in every state (§3.3).
5. **Queue sizes in the helper**: outbound 1024 messages (`OUTBOX_CAPACITY` of stage 3), injection 1024, capture commands 64.
6. **The helper's level** is `UTSUSHI_LOG`, inherited from the service's environment (for a service, the `Environment` value of its registry key). The service writes the helper's lines at their own level under the target `helper`.
7. **The exit code of a helper the service terminates** is `0xC000013A`; one ended by the test or Task Manager has the code they give (1).
8. **A closed pipe while the helper lives** ends the helper without a fault. Its exit then counts toward the back-off, as an unexplained exit does.
9. **The log file is appended to**, so that a restart keeps the earlier part (check 8). Rotation is P6.
10. **`--bind` and `--log` are required**, as §3.7 writes them without brackets. P1's default bind is not kept.
11. **The black-picture line** (§3.6) is logged by the helper for every new duplication, not only the first after a recreation forced by an error; the name of the desktop is in the line.
12. **An unmapped key** is logged without its keysym, since there is no key log (§3.6).
13. **Service API**: the `windows` crate (already a dependency at `=0.101.0`), not `windows-service` (rule 4). It needs about 150 lines for the dispatcher, the handler and the status, and adds no crate.

## Changes outside stage 4's own code

- `utsushi::net::handshake`: the line `client protocol version version=003.008`, once per connection, from the client's 12 bytes (§3.6).
- `utsushi::helper::PipeSink`: `release all on the new helper` is logged at info, not debug, so that stage 5 check 5 sees it at the default level.
- `utsushi::net::ServerConfig::new`: a comment no longer names `utsushi-solo`.
- `utsushi-helper::capture`: `Capture` (P1's `FrameSource` in one process) is gone; the capture thread's interface is `Output` (above). `input::Injector` takes the service's input messages.

No formal text changed; `utsushi-ipc` is unchanged.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo clippy --workspace --all-targets --target aarch64-pc-windows-msvc -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
```

All pass in the devcontainer. The Windows tests, the service test among them, run only in CI.

## Dependencies

| Crate | Where | Version | Reason |
|---|---|---|---|
| `windows` | `utsushi` (Windows only), and as a dev-dependency for the service test | `=0.101.0` | the service, process, job, memory and pipe calls (rule 4; already used by the helper) |
| `windows` features `Wdk_Foundation`, `Win32_Storage_FileSystem`, `Win32_System_Memory`, `Win32_System_RemoteDesktop` | `utsushi-helper` | `=0.101.0` | the handle check, the section, the session id |
| `tracing-subscriber` | `utsushi` and `utsushi-helper` (Windows only) | 0.3 | the service's log file; the helper's log layer (was used by `utsushi-solo`) |
| `tokio` feature `rt-multi-thread` | `utsushi` (Windows only) | 1.54 | the service's runtime (as `utsushi-solo`) |
| `utsushi-ipc` | `utsushi-helper` | path | the writer and `RawSection` |

No new external crate. `cargo deny check` passes.

## For stage 5

- The artefacts to install are `utsushi-x64` and `utsushi-arm64` of the run on `main` after the merge.
- Check 7 also needs `utsushi-probe-x64`, still built by CI.

## Open questions (Owner)

1. ~~Reading 1 (one picture at the helper's start without a client) and reading 2 (locking from the Start menu in check 1) depart from the words of design §5 and of stage 5. Are they acceptable?~~ Both approved by the Owner (2026-12-24).
2. ~~The commits of this branch are unsigned, as before.~~ Accepted by the Owner (2026-12-24).
