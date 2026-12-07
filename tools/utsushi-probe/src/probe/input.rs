//! `input-test`: types `utsushi` and moves the pointer in a square.

use std::thread::sleep;
use std::time::Duration;

use serde_json::json;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::desktop::Attached;
use super::error::{Api, Res, check};
use super::log::Log;

/// Set 1 scancodes; the same on Japanese and US keyboards.
const KEYS: [(char, u16); 7] = [
    ('u', 0x16),
    ('t', 0x14),
    ('s', 0x1F),
    ('u', 0x16),
    ('s', 0x1F),
    ('h', 0x23),
    ('i', 0x17),
];

pub fn run(log: &Log) -> Res<()> {
    for left in (1..=5).rev() {
        log.write("countdown", json!({ "seconds": left }));
        sleep(Duration::from_secs(1));
    }
    // A new thread, because SetThreadDesktop fails on threads with windows.
    std::thread::scope(|scope| scope.spawn(|| inject(log)).join().expect("input thread"))
}

fn inject(log: &Log) -> Res<()> {
    Attached::default().attach(log, true)?;
    for (key, scancode) in KEYS {
        for up in [false, true] {
            let flags = if up {
                KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP
            } else {
                KEYEVENTF_SCANCODE
            };
            let input = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: scancode,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            };
            let result = send(input);
            log.write(
                "key",
                json!({ "key": key.to_string(), "up": up, "sent": result.is_ok() }),
            );
            log.check(result);
            sleep(Duration::from_millis(30));
        }
    }

    let start = cursor()?;
    // SAFETY: no preconditions.
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    // Around the centre of the primary monitor; its top left corner is (0, 0).
    // SAFETY: no preconditions.
    let (cx, cy) = unsafe {
        (
            GetSystemMetrics(SM_CXSCREEN) / 2,
            GetSystemMetrics(SM_CYSCREEN) / 2,
        )
    };
    log.write("pointer_start", json!({ "x": start.x, "y": start.y }));
    for (dx, dy) in [
        (-100, -100),
        (100, -100),
        (100, 100),
        (-100, 100),
        (-100, -100),
    ] {
        let (x, y) = (cx + dx, cy + dy);
        // Absolute coordinates: 0..=65535 over the virtual screen, rounded up
        // so that Windows maps them back to the same pixel.
        let scale = |v: i32, size: i32| {
            ((i64::from(v) * 65536 + i64::from(size) - 1) / i64::from(size)) as i32
        };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: scale(x - left, width),
                    dy: scale(y - top, height),
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    ..Default::default()
                },
            },
        };
        let result = send(input);
        sleep(Duration::from_millis(300));
        let actual = log.check(cursor());
        log.write(
            "pointer",
            json!({
                "sent": result.is_ok(),
                "expected": [x, y],
                "actual": actual.map(|p| [p.x, p.y]),
            }),
        );
        log.check(result);
    }
    Ok(())
}

fn send(input: INPUT) -> Res<()> {
    // SAFETY: `input` is fully initialised for its type.
    let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    // Windows may block input without setting an error code (UIPI).
    check(sent == 1, "SendInput")
}

fn cursor() -> Res<POINT> {
    let mut point = POINT::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { GetCursorPos(&mut point) }.api("GetCursorPos")?;
    Ok(point)
}

/// Exit codes of `desktop-check`.
pub const ON_DEFAULT: u8 = 10;
pub const ON_WINLOGON: u8 = 11;

/// Reports the input desktop of this session. `escape` then presses Esc on it,
/// which closes the Ctrl+Alt+Del screen.
pub fn desktop_check(log: &Log, escape: bool) -> u8 {
    let mut desktop = Attached::default();
    if log.check(desktop.attach(log, true)).is_none() {
        return 1;
    }
    if escape {
        for flags in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
            log.check(send(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: 0x01,
                        dwFlags: KEYEVENTF_SCANCODE | flags,
                        ..Default::default()
                    },
                },
            }));
        }
    }
    match desktop.name.as_str() {
        "Default" => ON_DEFAULT,
        "Winlogon" => ON_WINLOGON,
        _ => 1,
    }
}
