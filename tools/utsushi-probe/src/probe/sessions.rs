//! `sessions`: WTS sessions and session change notifications.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PWSTR, w};

use super::LOG;
use super::error::{Api, Res, check};
use super::log::Log;

pub struct Session {
    pub id: u32,
    station: String,
    state: WTS_CONNECTSTATE_CLASS,
}

fn list() -> Res<Vec<Session>> {
    let mut first = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: on success the array has `count` elements until it is freed.
    unsafe {
        WTSEnumerateSessionsW(None, 0, 1, &mut first, &mut count).api("WTSEnumerateSessionsW")?;
        let sessions = std::slice::from_raw_parts(first, count as usize)
            .iter()
            .map(|s| Session {
                id: s.SessionId,
                station: s.pWinStationName.to_string().unwrap_or_default(),
                state: s.State,
            })
            .collect();
        WTSFreeMemory(first.cast());
        Ok(sessions)
    }
}

/// Raw bytes of one session property.
fn query(id: u32, class: WTS_INFO_CLASS) -> Res<Vec<u8>> {
    let mut buffer = PWSTR::null();
    let mut bytes = 0;
    // SAFETY: on success the buffer has `bytes` bytes until it is freed.
    unsafe {
        WTSQuerySessionInformationW(None, id, class, &mut buffer, &mut bytes)
            .api("WTSQuerySessionInformationW")?;
        let data = std::slice::from_raw_parts(buffer.0.cast::<u8>(), bytes as usize).to_vec();
        WTSFreeMemory(buffer.0.cast());
        Ok(data)
    }
}

fn query_string(id: u32, class: WTS_INFO_CLASS) -> Value {
    match query(id, class) {
        Ok(bytes) => {
            let wide: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .take_while(|&c| c != 0)
                .collect();
            json!(String::from_utf16_lossy(&wide))
        }
        Err(e) => json!({ "error": e.json() }),
    }
}

/// 0 = console, 2 = RDP.
fn protocol_number(id: u32) -> Res<Option<u16>> {
    let bytes = query(id, WTSClientProtocolType)?;
    Ok(bytes.first_chunk().map(|b| u16::from_le_bytes(*b)))
}

fn protocol(id: u32) -> Value {
    match protocol_number(id) {
        Ok(Some(0)) => json!("console"),
        Ok(Some(2)) => json!("rdp"),
        Ok(other) => json!(other),
        Err(e) => json!({ "error": e.json() }),
    }
}

#[allow(non_upper_case_globals)] // names from the Windows headers
fn state_name(state: WTS_CONNECTSTATE_CLASS) -> Value {
    json!(match state {
        WTSActive => "active",
        WTSConnected => "connected",
        WTSConnectQuery => "connect_query",
        WTSShadow => "shadow",
        WTSDisconnected => "disconnected",
        WTSIdle => "idle",
        WTSListen => "listen",
        WTSReset => "reset",
        WTSDown => "down",
        WTSInit => "init",
        other => return json!(other.0),
    })
}

/// Connection state and protocol of one session, for the one-second summaries.
pub fn brief(id: u32) -> Value {
    let state = match query(id, WTSConnectState) {
        Ok(bytes) => match bytes.first_chunk() {
            Some(b) => state_name(WTS_CONNECTSTATE_CLASS(i32::from_le_bytes(*b))),
            None => Value::Null,
        },
        Err(e) => json!({ "error": e.json() }),
    };
    json!({ "state": state, "protocol": protocol(id) })
}

/// Session id from `console`, `rdp` (the only active RDP session) or a number.
pub fn resolve(selector: &str) -> Result<u32, String> {
    match selector {
        // SAFETY: no preconditions.
        "console" => match unsafe { WTSGetActiveConsoleSessionId() } {
            u32::MAX => Err("no session is attached to the console".into()),
            id => Ok(id),
        },
        "rdp" => {
            let mut found = Vec::new();
            for s in list().map_err(|e| e.json().to_string())? {
                let number = protocol_number(s.id).map_err(|e| e.json().to_string())?;
                if s.state == WTSActive && number == Some(2) {
                    found.push(s.id);
                }
            }
            match found[..] {
                [id] => Ok(id),
                _ => Err(format!(
                    "need exactly one active RDP session, found {found:?}"
                )),
            }
        }
        number => number.parse().map_err(|_| format!("bad session: {number}")),
    }
}

fn snapshot() -> Res<Value> {
    // SAFETY: no preconditions.
    let console = unsafe { WTSGetActiveConsoleSessionId() };
    let sessions: Vec<Value> = list()?
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "state": state_name(s.state),
                "station": s.station,
                "user": query_string(s.id, WTSUserName),
                "domain": query_string(s.id, WTSDomainName),
                "protocol": protocol(s.id),
                "active_console": s.id == console,
            })
        })
        .collect();
    Ok(json!({ "active_console_session": console, "sessions": sessions }))
}

pub fn run(log: &Log, watch: Option<Duration>) -> Res<()> {
    // Register first, so that no change is missed between list and watch.
    let window = watch.map(|_| register()).transpose()?;
    let mut last = snapshot()?;
    log.write("sessions", last.clone());
    let (Some(duration), Some(window)) = (watch, window) else {
        return Ok(());
    };
    let end = Instant::now() + duration;
    while Instant::now() < end {
        // SAFETY: plain message loop of the thread that owns the window.
        unsafe {
            MsgWaitForMultipleObjects(None, false, 250, QS_ALLINPUT);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        // Also compare, in case a notification does not arrive.
        if let Some(now) = log.check(snapshot())
            && now != last
        {
            log.write("sessions", now.clone());
            last = now;
        }
    }
    // SAFETY: the window belongs to this thread.
    unsafe {
        log.check(WTSUnRegisterSessionNotification(window).api("WTSUnRegisterSessionNotification"));
        log.check(DestroyWindow(window).api("DestroyWindow"));
    }
    Ok(())
}

/// Creates a hidden window that receives the changes of all sessions.
fn register() -> Res<HWND> {
    // SAFETY: the class name is static and `window_proc` has the right type.
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None).api("GetModuleHandleW")?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("UtsushiProbeSessions"),
            ..Default::default()
        };
        check(RegisterClassW(&class) != 0, "RegisterClassW")?;
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .api("CreateWindowExW")?;
        WTSRegisterSessionNotification(window, NOTIFY_FOR_ALL_SESSIONS)
            .api("WTSRegisterSessionNotification")?;
        Ok(window)
    }
}

extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_WTSSESSION_CHANGE
        && let Some(log) = LOG.get()
    {
        let change = match w.0 as u32 {
            WTS_CONSOLE_CONNECT => "console_connect",
            WTS_CONSOLE_DISCONNECT => "console_disconnect",
            WTS_REMOTE_CONNECT => "remote_connect",
            WTS_REMOTE_DISCONNECT => "remote_disconnect",
            WTS_SESSION_LOGON => "logon",
            WTS_SESSION_LOGOFF => "logoff",
            WTS_SESSION_LOCK => "lock",
            WTS_SESSION_UNLOCK => "unlock",
            WTS_SESSION_REMOTE_CONTROL => "remote_control",
            WTS_SESSION_CREATE => "create",
            WTS_SESSION_TERMINATE => "terminate",
            _ => "other",
        };
        log.write(
            "session_change",
            json!({ "change": change, "code": w.0, "session": l.0 }),
        );
    }
    // SAFETY: forwards the arguments of the window procedure.
    unsafe { DefWindowProcW(window, message, w, l) }
}
