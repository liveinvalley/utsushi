#![cfg(windows)]

mod access;
mod desktop;
mod dup;
mod dxgi;
mod error;
mod gdi;
mod image;
mod input;
mod launch;
mod log;
mod service;
mod sessions;
mod stats;

use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::*;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::HiDpi::*;
use windows::core::{BOOL, PWSTR};

use error::{Api, Res, check};
use log::Log;

const USAGE: &str = "\
usage: utsushi-probe <subcommand> [options]

  info
  sessions [--watch] [--duration <s>]
  enum
  dup [--output <n>] [--duration <s>] [--snap <s>]
  gdi [--duration <s>] [--snap <s>]
  input-test
  desktop-check [--escape] [--delay <s>]   exit code 10: input desktop Default, 11: Winlogon
  lock [--delay <s>]         locks the session
  uac-prompt [--delay <s>]   asks for elevation and waits for the answer; writes no log
  launch --session <id|console|rdp> [--delay <s>] [--as-user] [--detach] -- <subcommand...>
                             (LocalSystem only; --as-user: as the signed-in user;
                             --detach: do not wait for the end)
  access-check --pid <pid>   P4 review: whether the process can be opened, and
                             its token reached, with each dangerous right
  handle-sweep --pid <pid>   P4 review: who other than SYSTEM holds a handle to
                             the process (LocalSystem; start through the service)
  hold [--sas] [--duration <s>]      the target of protect-target; waits (internal)
  service-install | service-uninstall                                  (administrator)

Start arguments of the service UtsushiProbe:
  launch ...   as above
  sas --session <id|console|rdp> [--delay <s>] [--exit-now]
      [--token <none|system|user|caller|caller-user|winlogon|explorer|
               system-ui|user-ui|helper|helper-user>]
  protect-target --session <id|console|rdp> [--duration <s>] [--sas] [--suspended]
      [--protect <none|all|descriptor,integrity,policy,error-mode>]
      P4 review: starts the target, by default with all protections (none: way A;
      --sas: it calls SendSAS(TRUE); --suspended: to check the creation window)

Every subcommand also takes --label <text>, which is written to the log.
Logs: %ProgramData%\\utsushi-probe";

/// For callbacks that get no context pointer.
static LOG: OnceLock<Arc<Log>> = OnceLock::new();

#[derive(Debug, PartialEq)]
struct Options {
    command: String,
    label: Option<String>,
    duration: Duration,
    delay: Duration,
    snap: Option<Duration>,
    output: Option<u32>,
    session: Option<String>,
    watch: bool,
    token: String,
    exit_now: bool,
    escape: bool,
    pipe: Option<String>,
    as_user: bool,
    detach: bool,
    protections: access::Protections,
    sas: bool,
    suspended: bool,
    pid: Option<u32>,
    /// Everything after `--`.
    child: Vec<String>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut args = args.iter().cloned();
    let command = args.next().ok_or("missing subcommand")?;
    let allowed: &[&str] = match command.as_str() {
        "info" | "enum" | "input-test" | "service-install" | "service-uninstall" | "service" => &[],
        "sessions" => &["--watch", "--duration"],
        "dup" => &["--output", "--duration", "--snap"],
        "gdi" => &["--duration", "--snap"],
        "launch" => &["--session", "--delay", "--as-user", "--detach", "--"],
        "sas" => &["--session", "--delay", "--token", "--exit-now"],
        "protect-target" => &[
            "--session",
            "--duration",
            "--protect",
            "--sas",
            "--suspended",
        ],
        "access-check" | "handle-sweep" => &["--pid"],
        "hold" => &["--duration", "--sas"],
        "desktop-check" => &["--escape", "--delay"],
        "lock" | "uac-prompt" => &["--delay"],
        "pipe-client" => &["--pipe"],
        "send-sas" => &[],
        _ => return Err(format!("unknown subcommand: {command}")),
    };
    let mut options = Options {
        command,
        label: None,
        duration: Duration::from_secs(60),
        delay: Duration::ZERO,
        snap: None,
        output: None,
        session: None,
        watch: false,
        token: "none".into(),
        exit_now: false,
        escape: false,
        pipe: None,
        as_user: false,
        detach: false,
        protections: access::Protections::ALL,
        sas: false,
        suspended: false,
        pid: None,
        child: Vec::new(),
    };
    while let Some(option) = args.next() {
        if option != "--label" && !allowed.contains(&option.as_str()) {
            return Err(format!(
                "{}: unexpected argument: {option}",
                options.command
            ));
        }
        let mut value = || args.next().ok_or(format!("{option} needs a value"));
        let number = |text: String| {
            text.parse::<u32>()
                .map_err(|_| format!("bad number: {text}"))
        };
        match option.as_str() {
            "--label" => options.label = Some(value()?),
            "--duration" => options.duration = Duration::from_secs(number(value()?)?.into()),
            "--delay" => options.delay = Duration::from_secs(number(value()?)?.into()),
            "--snap" => options.snap = Some(Duration::from_secs(number(value()?)?.max(1).into())),
            "--output" => options.output = Some(number(value()?)?),
            "--session" => options.session = Some(value()?),
            "--watch" => options.watch = true,
            "--token" => options.token = value()?,
            "--exit-now" => options.exit_now = true,
            "--escape" => options.escape = true,
            "--pipe" => options.pipe = Some(value()?),
            "--as-user" => options.as_user = true,
            "--detach" => options.detach = true,
            "--protect" => options.protections = access::Protections::parse(&value()?)?,
            "--sas" => options.sas = true,
            "--suspended" => options.suspended = true,
            "--pid" => options.pid = Some(number(value()?)?),
            _ => options.child = args.by_ref().collect(),
        }
    }
    if matches!(
        options.command.as_str(),
        "launch" | "sas" | "protect-target"
    ) && options.session.is_none()
    {
        return Err(format!("{} needs --session", options.command));
    }
    if matches!(options.command.as_str(), "access-check" | "handle-sweep") && options.pid.is_none()
    {
        return Err(format!("{} needs --pid", options.command));
    }
    if !matches!(
        options.token.as_str(),
        "none"
            | "system"
            | "user"
            | "caller"
            | "caller-user"
            | "winlogon"
            | "explorer"
            | "system-ui"
            | "user-ui"
            | "helper"
            | "helper-user"
    ) {
        return Err(format!("bad token: {}", options.token));
    }
    if options.command == "launch" {
        // Report mistakes here: the child has no console.
        let child = parse(&options.child)?;
        if matches!(child.command.as_str(), "launch" | "sas" | "protect-target")
            || child.command.starts_with("service")
        {
            return Err(format!("cannot launch {}", child.command));
        }
    }
    Ok(options)
}

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse(&args) {
        Ok(options) if options.command == "sas" => {
            eprintln!("sas runs only inside the service\n\n{USAGE}");
            return ExitCode::from(2);
        }
        // Before the log: a user without rights may not be able to create one.
        Ok(options) if options.command == "uac-prompt" => {
            std::thread::sleep(options.delay);
            return ExitCode::from(launch::uac_prompt());
        }
        Ok(options) if options.command == "send-sas" => {
            return ExitCode::from(launch::send_sas_as_user());
        }
        Ok(options) if options.command == "pipe-client" => {
            return ExitCode::from(launch::pipe_client(options.pipe.as_deref()));
        }
        Ok(options) => options,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let log = match Log::create(&options.command) {
        Ok(log) => Arc::new(log),
        Err(e) => {
            eprintln!("cannot create the log: {e}");
            return ExitCode::from(3);
        }
    };
    assert!(LOG.set(log.clone()).is_ok());
    install_hooks(&log);
    log.write("start", first_record(&log, &options, &args));

    let result = match options.command.as_str() {
        "info" => Ok(()),
        "sessions" => sessions::run(&log, options.watch.then_some(options.duration)),
        "enum" => dxgi::run(&log),
        "dup" => {
            dup::run(&log, options.output, options.duration, options.snap);
            Ok(())
        }
        "gdi" => {
            gdi::run(&log, options.duration, options.snap);
            Ok(())
        }
        "input-test" => input::run(&log),
        "access-check" => access::access_check(&log, options.pid.expect("checked by parse")),
        "handle-sweep" => access::handle_sweep(&log, options.pid.expect("checked by parse")),
        "hold" => access::hold(&log, options.sas, options.duration),
        "lock" => {
            std::thread::sleep(options.delay);
            launch::lock()
        }
        "desktop-check" => {
            std::thread::sleep(options.delay);
            let code = input::desktop_check(&log, options.escape);
            log.write("end", json!({ "ok": true }));
            return ExitCode::from(code);
        }
        "service-install" => service::install(&log),
        "service-uninstall" => service::uninstall(&log),
        "service" => service::run(),
        "launch" | "protect-target" => {
            let ok = in_session(&log, &options, None);
            return finish(&log, ok);
        }
        other => unreachable!("{other}"),
    };
    let ok = log.check(result).is_some();
    finish(&log, ok)
}

/// Writes the last record. A log without it belongs to a process that died.
fn finish(log: &Log, ok: bool) -> ExitCode {
    log.write("end", json!({ "ok": ok }));
    eprintln!("log: {}", log.path().display());
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The action of one service run.
fn service_action(log: &Log, args: &[String], stop: HANDLE) -> bool {
    match parse(args) {
        Ok(options)
            if matches!(
                options.command.as_str(),
                "launch" | "sas" | "protect-target"
            ) =>
        {
            in_session(log, &options, Some(stop))
        }
        // No session to resolve; it needs only LocalSystem, which the service is.
        Ok(options) if options.command == "handle-sweep" => log
            .check(access::handle_sweep(
                log,
                options.pid.expect("checked by parse"),
            ))
            .is_some(),
        Ok(options) => {
            log.write(
                "bad_arguments",
                json!({ "error": format!("not a service action: {}", options.command) }),
            );
            false
        }
        Err(e) => {
            log.write("bad_arguments", json!({ "error": e }));
            false
        }
    }
}

/// `launch` or `sas`.
fn in_session(log: &Log, options: &Options, stop: Option<HANDLE>) -> bool {
    const LOCAL_SYSTEM: &str = "S-1-5-18";
    match account() {
        Ok((sid, _)) if sid == LOCAL_SYSTEM => {}
        Ok((sid, _)) => {
            log.write("not_local_system", json!({ "sid": sid }));
            return false;
        }
        Err(e) => {
            log.error(&e);
            return false;
        }
    }
    if !launch::delay(log, options.delay, stop) {
        return false;
    }
    let selector = options.session.as_deref().expect("checked by parse");
    let session = match sessions::resolve(selector) {
        Ok(session) => session,
        Err(e) => {
            log.write("bad_session", json!({ "selector": selector, "error": e }));
            return false;
        }
    };
    log.write(
        "session_selected",
        json!({ "selector": selector, "session": session }),
    );
    let result = if options.command == "sas" {
        launch::sas(log, session, &options.token, options.exit_now)
    } else if options.command == "protect-target" {
        access::protect_target(
            log,
            session,
            options.protections,
            options.sas,
            options.suspended,
            options.duration,
        )
    } else {
        let user = options.as_user;
        launch::launch(
            log,
            session,
            &options.child,
            stop,
            user,
            false,
            options.detach,
        )
        .map(|_| ())
    };
    log.check(result).is_some()
}

/// Panics and console events go to the log: a launched probe has no console.
fn install_hooks(log: &Arc<Log>) {
    let for_panics = log.clone();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        for_panics.write("panic", json!({ "message": info.to_string() }));
    }));
    unsafe extern "system" fn on_event(event: u32) -> BOOL {
        if let Some(log) = LOG.get() {
            let name = match event {
                0 => "ctrl_c",
                1 => "ctrl_break",
                2 => "close",
                5 => "logoff",
                6 => "shutdown",
                _ => "other",
            };
            log.write("console_event", json!({ "name": name, "code": event }));
        }
        false.into() // keep the default behaviour
    }
    // SAFETY: the handler has the right type and is never removed.
    log.check(unsafe { SetConsoleCtrlHandler(Some(on_event), true) }.api("SetConsoleCtrlHandler"));
}

fn first_record(log: &Log, options: &Options, args: &[String]) -> Value {
    let or_error = |result: Res<Value>| result.unwrap_or_else(|e| json!({ "error": e.json() }));
    let (sid, integrity) = match account() {
        Ok((sid, integrity)) => (json!(sid), json!(integrity)),
        Err(e) => (json!({ "error": e.json() }), Value::Null),
    };
    json!({
        "probe_version": 1,
        "subcommand": options.command,
        "label": options.label,
        "args": args,
        "pid": std::process::id(),
        "os_build": or_error(os_build().map(|b| json!(b))),
        // The target this executable was built for, which is also the
        // architecture the process runs as.
        "architecture": std::env::consts::ARCH,
        "session_id": or_error(own_session().map(|s| json!(s))),
        "account_sid": sid,
        "integrity": integrity,
        "window_station": desktop::window_station(),
        "current_desktop": desktop::thread_desktop(),
        "input_desktop": desktop::input_desktop(log),
        "per_monitor_v2": per_monitor_v2(),
    })
}

/// `GetVersionExW` depends on the application manifest; `RtlGetVersion` does not.
fn os_build() -> Res<u32> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a valid, writable structure and its size field is set.
    unsafe { RtlGetVersion(&mut info) }
        .ok()
        .api("RtlGetVersion")?;
    Ok(info.dwBuildNumber)
}

fn own_session() -> Res<u32> {
    let mut session = 0;
    // SAFETY: the out pointer is valid for the call.
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session) }
        .api("ProcessIdToSessionId")?;
    Ok(session)
}

fn per_monitor_v2() -> bool {
    // SAFETY: no preconditions.
    unsafe {
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
        .as_bool()
    }
}

/// SID and integrity level of this process.
fn account() -> Res<(String, String)> {
    let mut token = HANDLE::default();
    // SAFETY: the buffers outlive the SIDs that point into them; the out
    // pointers are valid for each call.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).api("OpenProcessToken")?;
        let user = token_information(token, TokenUser);
        let label = token_information(token, TokenIntegrityLevel);
        CloseHandle(token).api("CloseHandle")?;
        let (user, label) = (user?, label?);

        let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).api("ConvertSidToStringSidW")?;
        let sid = String::from_utf16_lossy(text.as_wide());
        let left = LocalFree(Some(HLOCAL(text.0.cast())));
        check(left.is_invalid() || left.0.is_null(), "LocalFree")?;

        let label = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = u32::from(*GetSidSubAuthorityCount(label)) - 1;
        let integrity = match *GetSidSubAuthority(label, last) {
            0x1000 => "low".into(),
            0x2000 => "medium".into(),
            0x3000 => "high".into(),
            0x4000 => "system".into(),
            other => format!("{other:#X}"),
        };
        Ok((sid, integrity))
    }
}

/// Returns `u64`s, so that the data is aligned for the structure inside.
pub(super) fn token_information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Res<Vec<u64>> {
    let mut buffer = vec![0u64; 64];
    let mut used = 0;
    let size = size_of_val(&buffer[..]) as u32;
    // SAFETY: the pointer and the size describe `buffer`.
    unsafe {
        GetTokenInformation(
            token,
            class,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut used,
        )
    }
    .api("GetTokenInformation")?;
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_line(line: &str) -> Result<Options, String> {
        parse(
            &line
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn os_build_is_reported() {
        assert!(os_build().unwrap() > 0);
    }

    #[test]
    fn launch_keeps_the_child_arguments() {
        let options =
            parse_line("launch --session rdp --delay 5 -- dup --snap 2 --label x").unwrap();
        assert_eq!(options.session.as_deref(), Some("rdp"));
        assert_eq!(options.delay, Duration::from_secs(5));
        assert_eq!(options.label, None);
        assert_eq!(options.child, ["dup", "--snap", "2", "--label", "x"]);
    }

    #[test]
    fn bad_arguments_are_rejected() {
        for line in [
            "",
            "nonsense",
            "dup --watch",
            "dup --duration",
            "dup --duration x",
            "launch -- info",
            "launch --session 1",
            "launch --session 1 -- sas --session 1",
            "launch --session 1 -- dup --typo",
            "protect-target --session 1 --protect descriptor,typo",
        ] {
            assert!(parse_line(line).is_err(), "{line}");
        }
    }
}
