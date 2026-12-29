//! The CI check of P2 instruction stage 4 and P3 instruction stage 5, on the
//! Windows runners: the service as installed with `sc.exe`, its helper in the
//! console session.
//!
//! `the_service_survives_its_helper`, with a configuration file of two
//! listeners, `console` and `rdp:active`:
//!
//! 1. Create the service, start it, connect to `console` over loopback.
//! 2. A frame arrives; pointer events move the cursor.
//!    10 000 of them leak no handle in the helper (P2 stage 5, finding F10).
//!    The client of `rdp:active` gets the placeholder: a runner has no RDP
//!    session.
//! 3. Kill the helper while the client holds Shift: the connection stays, a
//!    frame arrives again, and the next helper releases Shift and nothing else
//!    (finding F16).
//! 4. Suspend the helper's threads (from this test, not a hook in the
//!    product): the watchdog replaces it within 10 s, the connection stays,
//!    and the log has no line about a thread that did not end.
//! 5. The client of `rdp:active` is still connected. Stop the service while a
//!    client holds Shift: Shift is released, and no helper is left in any
//!    session. The log says how long a reading of the
//!    session list took.
//!
//! `the_console_is_shown_without_remote_desktop_services`: `TermService` is
//! stopped, then the service started. `console` gives a frame. `TermService`
//! and what depends on it are started again however the test ends.
//!
//! The list may have other sessions than the console's, and then each has a
//! helper. So the tests look at the helper of the console's session, and at all
//! of them only when none may be left.
//!
//! Needs administrator rights and a signed-in console session, so it is
//! ignored unless asked for: CI runs it with `--ignored`. The logs are written
//! to `utsushi-service-ci/` in Cargo's temporary directory for tests, which
//! CI uploads.

#![cfg(windows)]

#[allow(unused_imports)]
mod support;

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use support::PASSWORD;
use support::client::Client;
use tokio::sync::Mutex;
use utsushi::os::sessions;
use utsushi_fb::placeholder::placeholder;
use utsushi_fb::rect::FrameSize;
use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID, POINT};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessHandleCount, OpenProcess, OpenProcessToken,
    OpenThread, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, SuspendThread,
    THREAD_SUSPEND_RESUME, TerminateProcess,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LSHIFT};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows::core::w;

const SERVICE: &str = "utsushi-ci";
const HELPER: &str = "utsushi-helper.exe";

fn sc(args: &[&str]) -> String {
    let out = Command::new("sc.exe").args(args).output().expect("sc.exe");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    eprintln!("sc {}: {}", args.join(" "), text.trim());
    text
}

/// Held by each test: they install the same service, so one waits for the
/// other.
static ALONE: Mutex<()> = Mutex::const_new(());

/// Stops and deletes the service when the test ends, whatever the outcome.
struct Installed;

impl Drop for Installed {
    fn drop(&mut self) {
        sc(&["stop", SERVICE]);
        wait_stopped(Duration::from_secs(15));
        sc(&["delete", SERVICE]);
    }
}

fn wait_stopped(limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if sc(&["query", SERVICE]).contains("STOPPED") {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

/// Holds a free port until it is dropped.
fn free_port() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").unwrap()
}

fn dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("utsushi-service-ci");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn log(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Every process of the helper's name.
fn helpers() -> Vec<u32> {
    // SAFETY: a snapshot of the processes; the entry is an out parameter
    // with its size set.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Vec::new();
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(HELPER) {
                found.push(entry.th32ProcessID);
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

fn session_of(pid: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: the out pointer is valid for the call.
    unsafe { ProcessIdToSessionId(pid, &mut session) }.ok()?;
    Some(session)
}

fn console() -> u32 {
    // SAFETY: no preconditions.
    unsafe { WTSGetActiveConsoleSessionId() }
}

/// The one helper of the console's session, waiting for it to appear (and for
/// `not` to be gone).
fn helper(not: Option<u32>, limit: Duration) -> u32 {
    let deadline = Instant::now() + limit;
    loop {
        let console = Some(console());
        let found: Vec<u32> = helpers()
            .into_iter()
            .filter(|&p| Some(p) != not && session_of(p) == console)
            .collect();
        if let [pid] = found[..] {
            return pid;
        }
        assert!(
            Instant::now() < deadline,
            "no single new helper within {limit:?}: {found:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The helper runs as LocalSystem: opening it needs SeDebugPrivilege.
fn enable_debug_privilege() {
    // SAFETY: out parameters valid for each call; the token is closed.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .unwrap();
        let mut luid = LUID::default();
        LookupPrivilegeValueW(None, w!("SeDebugPrivilege"), &mut luid).unwrap();
        let privileges = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None).unwrap();
        let _ = CloseHandle(token);
    }
}

fn kill(pid: u32) {
    // SAFETY: the handle is closed after use.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, false, pid).expect("open the helper");
        TerminateProcess(process, 1).expect("terminate the helper");
        let _ = CloseHandle(process);
    }
}

/// The number of handles `pid` has open.
fn handle_count(pid: u32) -> u32 {
    let mut count = 0;
    // SAFETY: the out pointer is valid for the call; the handle is closed
    // after use.
    unsafe {
        let process =
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).expect("open the helper");
        GetProcessHandleCount(process, &mut count).expect("count the helper's handles");
        let _ = CloseHandle(process);
    }
    count
}

/// Waits until the pointer is at `(x, y)`.
async fn pointer_at(x: u16, y: u16) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let at = cursor();
        if at == Some((i32::from(x), i32::from(y))) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "pointer at {at:?}, expected ({x}, {y})"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Waits until Windows has the left Shift key down, or up.
async fn shift_is(down: bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    // SAFETY: no preconditions. The sign bit is set while the key is down.
    while (unsafe { GetAsyncKeyState(i32::from(VK_LSHIFT.0)) } < 0) != down {
        assert!(Instant::now() < deadline, "Shift is not down={down}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// `n` pointer events, in runs that the queues on the way hold; returns once
/// the helper has injected them all.
async fn move_pointer(client: &mut Client, n: u16) {
    const RUN: u16 = 250;
    for run in 0..n / RUN {
        for i in 0..RUN {
            client.pointer(10 + i, 10 + run % 2, 0).await;
        }
        pointer_at(10 + RUN - 1, 10 + run % 2).await;
    }
}

/// Suspends every thread of `pid`: the process lives but does nothing.
fn freeze(pid: u32) -> usize {
    let mut suspended = 0;
    // SAFETY: a snapshot of the threads; the entry is an out parameter with
    // its size set; every handle is closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).unwrap();
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = Thread32First(snapshot, &mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == pid {
                let thread = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
                    .expect("open a helper thread");
                if SuspendThread(thread) != u32::MAX {
                    suspended += 1;
                }
                let _ = CloseHandle(thread);
            }
            more = Thread32Next(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    suspended
}

/// Where the pointer is. `None` while the call fails, as it does now and
/// then with "access denied" (also in P1's loopback test, which retried).
fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// Reads updates, asking for each, until one has pixels that are not all
/// black.
async fn picture(client: &mut Client, limit: Duration, what: &str) {
    let deadline = Instant::now() + limit;
    loop {
        client.request(true).await;
        match tokio::time::timeout(Duration::from_secs(12), client.read_update()).await {
            Ok(Ok(info)) => {
                if info.raw > 0 && client.frame.iter().any(|&b| b != 0) {
                    eprintln!(
                        "{what}: {}x{}, {} raw rectangles",
                        client.width, client.height, info.raw
                    );
                    return;
                }
            }
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Ok(Err(e)) => panic!("{what}: the connection failed: {e}"),
            Err(_) => {}
        }
        assert!(
            Instant::now() < deadline,
            "{what}: no picture within {limit:?}"
        );
    }
}

/// Writes a configuration file with the listeners `console` and `rdp`, and
/// creates and starts the service with it. Returns their addresses.
fn install(dir: &Path, log_path: &Path) -> (Installed, SocketAddr, SocketAddr) {
    let _ = std::fs::remove_file(log_path);
    let password_file = dir.join("password.txt");
    std::fs::write(&password_file, [PASSWORD, b"\r\n"].concat()).unwrap();
    // Both ports are taken before either is free again, so they differ.
    let (first, second) = (free_port(), free_port());
    let addresses = (first.local_addr().unwrap(), second.local_addr().unwrap());
    drop((first, second));
    let listener = |name: &str, bind: SocketAddr, select: &str| {
        format!(
            "[[listener]]\nname = '{name}'\nbind = '{bind}'\npassword_file = '{}'\nselect = ['{select}']\n",
            password_file.display()
        )
    };
    let config = dir.join("utsushi.toml");
    let text = [
        listener("console", addresses.0, "console"),
        listener("rdp", addresses.1, "rdp:active"),
    ];
    std::fs::write(&config, text.concat()).unwrap();
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_utsushi"));
    assert!(
        exe.with_file_name(HELPER).is_file(),
        "{HELPER} next to utsushi.exe: build the workspace first"
    );
    // SAFETY: no preconditions.
    let own = session_of(unsafe { GetCurrentProcessId() });
    eprintln!("console session {}, this test in {own:?}", console());
    enable_debug_privilege();
    assert!(helpers().is_empty(), "a helper is running before the test");

    let bin_path = format!(
        "\"{}\" service --config \"{}\" --log \"{}\"",
        exe.display(),
        config.display(),
        log_path.display()
    );
    sc(&["delete", SERVICE]);
    let created = sc(&["create", SERVICE, "binPath=", &bin_path, "start=", "demand"]);
    assert!(created.contains("SUCCESS"), "sc create: {created}");
    let installed = Installed;
    let key = format!("HKLM\\SYSTEM\\CurrentControlSet\\Services\\{SERVICE}");
    let reg = Command::new("reg.exe")
        .args(["add", &key, "/v", "Environment", "/t", "REG_MULTI_SZ"])
        .args(["/d", "UTSUSHI_LOG=debug", "/f"])
        .status()
        .unwrap();
    assert!(reg.success(), "reg add Environment");
    let started = sc(&["start", SERVICE]);
    assert!(
        started.contains("START_PENDING") || started.contains("RUNNING"),
        "sc start: {started}"
    );
    (installed, addresses.0, addresses.1)
}

/// Connects once the service listens. The client knows DesktopSize: the first
/// helper's screen may arrive after the handshake.
async fn connect(addr: SocketAddr, log_path: &Path) -> Client {
    let deadline = Instant::now() + Duration::from_secs(15);
    // `Client::connect` panics while nobody listens.
    while tokio::net::TcpStream::connect(addr).await.is_err() {
        assert!(
            Instant::now() < deadline,
            "nobody listens\n{}",
            log(log_path)
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let mut client = match Client::connect(addr, PASSWORD).await {
        Ok(c) => c,
        Err(e) => panic!("handshake: {e:?}\n{}", log(log_path)),
    };
    client.set_encodings(&[1, 0, -223]).await;
    client
}

/// Asks for everything, and expects the placeholder in the size it has before
/// any session was shown.
async fn shows_the_placeholder(client: &mut Client) {
    client.request(false).await;
    client.read_update().await.expect("the placeholder");
    let still = placeholder(FrameSize::new(1024, 768)).unwrap();
    assert_eq!((client.width, client.height), (1024, 768));
    // The fourth byte of a pixel is nothing that a client shows.
    let colours = |pixels: &[u8]| -> Vec<[u8; 3]> {
        let pixels = pixels.as_chunks::<4>().0;
        pixels.iter().map(|p| [p[0], p[1], p[2]]).collect()
    };
    assert!(
        colours(&client.frame) == colours(still.as_frame_ref().pixels()),
        "not the placeholder"
    );
}

/// Stops the service, and checks that no helper is left in any session. Returns
/// the log.
fn stop(log_path: &Path) -> String {
    sc(&["stop", SERVICE]);
    assert!(wait_stopped(Duration::from_secs(15)), "the service stopped");
    let left = helpers();
    assert!(left.is_empty(), "helpers left after the stop: {left:?}");
    let text = log(log_path);
    assert!(text.contains("stopped"));
    eprintln!("log: {} lines", text.lines().count());
    // How long the readings took (P3 instruction, stage 5).
    let mut measured = false;
    for line in text.lines() {
        if line.contains("session list") {
            eprintln!("{line}");
            measured |= line.contains("longest_us=");
        }
    }
    assert!(measured, "the time of the readings is in the log");
    text
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "installs a Windows service: needs administrator rights and a console session (CI)"]
async fn the_service_survives_its_helper() {
    let _alone = ALONE.lock().await;
    let dir = dir();
    let log_path = dir.join("utsushi.log");

    // 1. Create and start the service.
    let (_installed, addr, rdp_addr) = install(&dir, &log_path);
    let first = helper(None, Duration::from_secs(15));
    // The service asks for the protocol of a connected session other than the
    // console's, and a runner has none. So the call is made here.
    assert_eq!(sessions::protocol(console()).unwrap(), 0, "the console");
    eprintln!("helper {first}");

    // 2. A frame, and the pointer.
    let mut client = connect(addr, &log_path).await;
    client.request(false).await;
    let _ = tokio::time::timeout(Duration::from_secs(12), client.read_update()).await;
    picture(&mut client, Duration::from_secs(30), "first picture").await;
    let (w, h) = (client.width as u16, client.height as u16);
    for (x, y) in [(w / 4, h / 4), (w / 2, h / 3), (w / 3, h / 2)] {
        client.pointer(x, y, 0).await;
        pointer_at(x, y).await;
    }
    // The input thread opens and closes the input desktop for each event. A
    // first run, so that what it opens once is open.
    move_pointer(&mut client, 250).await;
    let before = handle_count(first);
    move_pointer(&mut client, 10_000).await;
    let after = handle_count(first);
    eprintln!("helper handles: {before} before 10 000 pointer events, {after} after");
    // A leak would be one for each event; the other threads open a few.
    assert!(after < before + 100, "handles: {before}, then {after}");

    // No RDP session: the binding to none.
    let mut waiting = connect(rdp_addr, &log_path).await;
    shows_the_placeholder(&mut waiting).await;

    // 3. Kill the helper.
    client.key(0xffe1, true).await;
    shift_is(true).await;
    kill(first);
    let second = helper(Some(first), Duration::from_secs(10));
    eprintln!("helper {second} after the kill");
    shift_is(false).await;
    assert!(
        log(&log_path).contains("releasing what the last helper left down keys=1 buttons=0"),
        "one key and no button in the notes"
    );
    picture(&mut client, Duration::from_secs(30), "after the kill").await;

    // 4. Freeze the helper, once it has answered pings for a while: the
    // watchdog is to find a counter that stops, not one that never came.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let threads = freeze(second);
    assert!(threads > 0, "no thread of the helper suspended");
    let frozen = Instant::now();
    let third = helper(Some(second), Duration::from_secs(10));
    eprintln!(
        "helper {third} {:?} after freezing {threads} threads",
        frozen.elapsed()
    );
    assert!(!helpers().contains(&second), "the frozen helper is gone");
    picture(&mut client, Duration::from_secs(30), "after the freeze").await;
    // The waiter reports a leaked handle 5 s after the exit.
    tokio::time::sleep(Duration::from_secs(6)).await;
    let text = log(&log_path);
    assert!(
        text.contains("fault=Stalled counter=Some("),
        "the watchdog found the frozen helper's counter stopped"
    );
    assert!(
        !text.contains("has not ended 5 s after its helper"),
        "a thread did not end"
    );

    // 5. The other client is still there. Stop the service.
    shows_the_placeholder(&mut waiting).await;
    assert!(!text.contains("closing"), "a connection was closed");
    client.key(0xffe1, true).await;
    shift_is(true).await;
    let text = stop(&log_path);
    shift_is(false).await;
    drop((client, waiting));
    assert!(!text.contains("ending without the releases"));
    assert!(text.contains("session appeared"));
}

/// Runs a PowerShell script; its output, or `Err` with what it printed.
fn powershell(script: &str) -> Result<String, String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("$ErrorActionPreference = 'Stop'; {script}"))
        .output()
        .expect("powershell.exe");
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if out.status.success() {
        Ok(text)
    } else {
        let error = String::from_utf8_lossy(&out.stderr);
        Err(format!("{script}: {text} {}", error.trim()))
    }
}

/// `Running`, `Stopped` and so on.
fn status(service: &str) -> String {
    powershell(&format!("(Get-Service {service}).Status")).unwrap()
}

/// `TermService`, stopped. Dropping it starts again what ran before, whatever
/// the outcome of the test, also if only a part could be stopped.
struct WithoutTermService {
    /// `TermService` first, then what depends on it.
    ran: Vec<String>,
}

impl WithoutTermService {
    fn stop() -> Self {
        let ran = powershell(
            "$s = Get-Service TermService; \
             @($s) + @($s.DependentServices) | Where-Object Status -eq Running | ForEach-Object Name",
        )
        .unwrap();
        let ran: Vec<String> = ran.lines().map(|l| l.trim().to_owned()).collect();
        eprintln!("running before: {ran:?}");
        let this = Self { ran };
        let stopped = powershell(
            "Stop-Service TermService -Force; \
             (Get-Service TermService).WaitForStatus('Stopped', '00:00:30')",
        );
        if let Err(e) = stopped {
            panic!("the runner does not let TermService be stopped: {e}");
        }
        assert_eq!(status("TermService"), "Stopped");
        this
    }
}

impl Drop for WithoutTermService {
    fn drop(&mut self) {
        for service in &self.ran {
            let started = powershell(&format!(
                "Start-Service {service}; \
                 (Get-Service {service}).WaitForStatus('Running', '00:00:30')"
            ));
            match started {
                Ok(_) => eprintln!("{service} runs again"),
                Err(e) => eprintln!("{service} was not started again: {e}"),
            }
        }
    }
}

/// "If Remote Desktop Services is not running, calls to
/// WTSQuerySessionInformation fail"; what the enumeration does then is on no
/// page.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "stops TermService and installs a Windows service (CI)"]
async fn the_console_is_shown_without_remote_desktop_services() {
    let _alone = ALONE.lock().await;
    let dir = dir();
    let log_path = dir.join("utsushi-without-termservice.log");

    let without = WithoutTermService::stop();
    let ran = without.ran.clone();
    // Shown, not checked: the page says that it fails.
    let protocol = sessions::protocol(console());
    eprintln!("the protocol of the console's session without TermService: {protocol:?}");
    let (installed, addr, _) = install(&dir, &log_path);
    let mut client = connect(addr, &log_path).await;
    client.request(false).await;
    let _ = tokio::time::timeout(Duration::from_secs(12), client.read_update()).await;
    picture(&mut client, Duration::from_secs(30), "without TermService").await;
    // Nothing started it meanwhile, or this would show nothing.
    assert_eq!(status("TermService"), "Stopped");
    drop(client);
    let text = stop(&log_path);
    assert!(
        !text.contains("reading the session list failed"),
        "the enumeration needs TermService"
    );
    drop(installed);
    drop(without);
    for service in ran {
        assert_eq!(status(&service), "Running", "{service} runs again");
    }
}
