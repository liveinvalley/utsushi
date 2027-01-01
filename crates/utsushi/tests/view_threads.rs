//! P5 stage 4: who wants the same shares one View, and it ends with the last user.
//! In a test program of its own, because it counts the threads of the process.

#![cfg(target_os = "linux")]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use utsushi::net::{ConnectionIds, FrameHub, ServerConfig};
use utsushi_os::service::desk::Member;

use support::rig::{CURSOR, DESKTOP_SIZE, RAW, client_with, until_shows};
use support::source::Controller;
use support::{RecordingSink, Set, config, start_sharing};

/// Waits until so many Views have a thread.
async fn views(expected: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let threads = std::fs::read_dir("/proc/self/task")
            .unwrap()
            .filter_map(|t| std::fs::read_to_string(t.unwrap().path().join("comm")).ok())
            .filter(|name| name.trim() == "view")
            .count();
        if threads == expected {
            return;
        }
        assert!(Instant::now() < deadline, "{threads}, not {expected}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn listeners_share_a_view() {
    let (mut ctl, source) = Controller::new(90, 60, 1);
    let sink = || Arc::new(RecordingSink::default());
    let bound = Set::new(FrameHub::spawn(source).unwrap(), sink());
    let overview = |interval| {
        let defaults = config();
        ServerConfig {
            scale: 3,
            interval,
            member: Member {
                view_only: true,
                ..defaults.member
            },
            ..defaults
        }
    };
    let ids = Arc::new(ConnectionIds::new());
    let list = &[DESKTOP_SIZE, CURSOR, RAW];
    let one = start_sharing(overview(None), bound.clone(), ids.clone()).await;
    let two = start_sharing(overview(None), bound.clone(), ids.clone()).await;
    let slow = start_sharing(overview(Some(100)), bound.clone(), ids.clone()).await;
    let operate = start_sharing(config(), bound.clone(), ids.clone()).await;

    // One that operates and lists Cursor needs none.
    let _operates = client_with(operate, list).await;
    views(0).await;
    let mut a = client_with(one, list).await;
    let mut b = client_with(one, list).await;
    let mut c = client_with(two, list).await;
    views(1).await;
    let mut d = client_with(slow, list).await;
    views(2).await;
    for _ in 0..10 {
        ctl.random_step();
        for c in [&mut a, &mut b, &mut c, &mut d] {
            until_shows(c, &ctl.model.scaled(3)).await;
        }
    }
    drop((a, b, d));
    views(1).await;
    ctl.random_step();
    until_shows(&mut c, &ctl.model.scaled(3)).await;

    // The session goes: its View ends with the move, and the new one has its own.
    let (new, source) = Controller::new(40, 40, 2);
    bound.bind(FrameHub::spawn(source).unwrap(), sink());
    until_shows(&mut c, &new.model.scaled(3)).await;
    views(1).await;
    drop(c);
    views(0).await;
}
