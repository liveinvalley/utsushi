//! P3 stage 4: the frame thread of a session ends with it. In a test program of
//! its own, because it counts the threads of the process.

#![cfg(target_os = "linux")]

mod support;

use std::time::{Duration, Instant};

use support::helper::{FakeLink, helper};
use utsushi::sessions::Sessions;
use utsushi_session::reading::{ConnectState, Protocol, Reading, SessionInfo};

/// Waits until this many frame threads run.
fn frame_threads(expected: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let threads = std::fs::read_dir("/proc/self/task")
            .unwrap()
            .filter_map(|t| std::fs::read_to_string(t.unwrap().path().join("comm")).ok())
            .filter(|name| name.trim() == "frame-source")
            .count();
        if threads == expected {
            return;
        }
        assert!(Instant::now() < deadline, "{threads}, not {expected}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_thread_of_a_session_ends_with_it() {
    let mut sessions = Sessions::<FakeLink>::new(&[], std::sync::Arc::new(|_| {}));
    let mut now = 0;
    let mut read = |sessions: &mut Sessions<FakeLink>, ids: &[u32]| {
        let reading = Reading {
            console: Some(1),
            sessions: ids
                .iter()
                .map(|&id| SessionInfo {
                    id,
                    state: ConnectState::Active,
                    protocol: Protocol::Rdp,
                    user: None,
                })
                .collect(),
        };
        now += 1000;
        sessions.publish(&reading, &ids.to_vec(), now).unwrap();
    };
    read(&mut sessions, &[1, 2, 3]);
    frame_threads(3);
    let new = helper(2, 8, 8, 1);
    sessions.started(1, 2, new.sender, new.heartbeat, new.link);

    // One without a helper, at once.
    read(&mut sessions, &[1, 2]);
    frame_threads(2);
    // One with a helper, once that has exited.
    read(&mut sessions, &[1]);
    std::thread::sleep(Duration::from_millis(50));
    frame_threads(2);
    new.helper.exit();
    sessions.exited(1);
    frame_threads(1);
    // At a sign-out, and when the service stops.
    sessions.signed_out(1);
    frame_threads(0);
    read(&mut sessions, &[1, 4]);
    frame_threads(2);
    sessions.stopping();
    frame_threads(0);
}
