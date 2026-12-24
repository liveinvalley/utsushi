//! The CI check of P2 instruction stage 4, on the Windows runners: the
//! service as installed with `sc.exe`, its helper in the console session.
//!
//! 1. Create the service, start it, connect over loopback.
//! 2. A frame arrives; pointer events move the cursor.
//!    10 000 of them leak no handle in the helper (P2 stage 5, finding F10).
//! 3. Kill the helper while the client holds Shift: the connection stays, a
//!    frame arrives again, and the next helper releases Shift and nothing else
//!    (finding F16).
//! 4. Suspend the helper's threads (from this test, not a hook in the
//!    product): the watchdog replaces it within 10 s, the connection stays,
//!    and the log has no line about a thread that did not end.
//! 5. Stop the service: no helper is left.
//!
//! Needs administrator rights and a signed-in console session, so it is
//! ignored unless asked for: CI runs it with `--ignored`. The log is written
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

fn free_port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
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

/// The one helper, waiting for it to appear (and for `not` to be gone).
fn helper(not: Option<u32>, limit: Duration) -> u32 {
    let deadline = Instant::now() + limit;
    loop {
        let found: Vec<u32> = helpers().into_iter().filter(|&p| Some(p) != not).collect();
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

#[tokio::test(flavor = "multi_thread")]
#[ignore = "installs a Windows service: needs administrator rights and a console session (CI)"]
async fn the_service_survives_its_helper() {
    let dir = dir();
    let log_path = dir.join("utsushi.log");
    let _ = std::fs::remove_file(&log_path);
    let password_file = dir.join("password.txt");
    std::fs::write(&password_file, [PASSWORD, b"\r\n"].concat()).unwrap();
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_utsushi"));
    assert!(
        exe.with_file_name(HELPER).is_file(),
        "{HELPER} next to utsushi.exe: build the workspace first"
    );
    // SAFETY: no preconditions; out pointer valid.
    let (console, own) = unsafe {
        let mut own = 0;
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut own);
        (WTSGetActiveConsoleSessionId(), own)
    };
    eprintln!("console session {console}, this test in session {own}");
    enable_debug_privilege();
    assert!(helpers().is_empty(), "a helper is running before the test");

    // 1. Create and start the service.
    let addr = free_port();
    let bin_path = format!(
        "\"{}\" service --bind {addr} --password-file \"{}\" --log \"{}\"",
        exe.display(),
        password_file.display(),
        log_path.display()
    );
    sc(&["delete", SERVICE]);
    let created = sc(&["create", SERVICE, "binPath=", &bin_path, "start=", "demand"]);
    assert!(created.contains("SUCCESS"), "sc create: {created}");
    let _installed = Installed;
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
    let first = helper(None, Duration::from_secs(15));
    eprintln!("helper {first}");

    // 2. A frame, and the pointer.
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut client = loop {
        match Client::connect(addr, PASSWORD).await {
            Ok(c) => break c,
            Err(_) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(200)).await
            }
            Err(e) => panic!("handshake: {e:?}\n{}", log(&log_path)),
        }
    };
    // DesktopSize: the first helper's screen may arrive after the handshake.
    client.set_encodings(&[1, 0, -223]).await;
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

    // 3. Kill the helper.
    client.key(0xffe1, true).await;
    shift_is(true).await;
    kill(first);
    let second = helper(Some(first), Duration::from_secs(10));
    eprintln!("helper {second} after the kill");
    shift_is(false).await;
    assert!(
        log(&log_path).contains("what the last one held keys=1 buttons=0"),
        "one key and no button in ReleaseAll"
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

    // 5. Stop the service.
    drop(client);
    sc(&["stop", SERVICE]);
    assert!(wait_stopped(Duration::from_secs(15)), "the service stopped");
    let left = helpers();
    assert!(left.is_empty(), "helpers left after the stop: {left:?}");
    let text = log(&log_path);
    assert!(text.contains("stopped"));
    eprintln!("log: {} lines", text.lines().count());
}
