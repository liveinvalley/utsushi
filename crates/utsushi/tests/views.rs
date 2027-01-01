//! P5 stage 4: Views over TCP (P5 instruction §3.5). The references are made by
//! `Model::scaled` and `Model::with_pointer`, which are written for the tests.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use utsushi::config::{Listener, Monitor};
use utsushi::net::{ConnectionIds, FrameHub, ServerConfig, SourceEvent};
use utsushi_fb::rect::Rect;
use utsushi_os::service::desk::{Member, Policy};
use utsushi_session::reading::ConnectState;

use support::rig::{
    CONSOLE, COPY_RECT, CURSOR, DESKTOP_SIZE, RAW, RDP, Rig, black, client_with, rdp_or_console,
    still, until_shows,
};
use support::source::{Controller, color_cursor};
use support::{RecordingSink, Set, config, start_bound, start_sharing};

/// What one that only watches lists. Its Cursor does not count.
const ALL: &[i32] = &[COPY_RECT, DESKTOP_SIZE, CURSOR, RAW];

fn watching(scale: u32, interval: Option<u32>) -> ServerConfig {
    ServerConfig {
        scale,
        interval,
        member: Member {
            listener: 1,
            policy: Policy::Shared,
            view_only: true,
        },
        ..config()
    }
}

/// A session with no input to look at.
fn session(source: support::source::SyntheticSource) -> Arc<Set> {
    let sink = Arc::new(RecordingSink::default());
    Set::new(FrameHub::spawn(source).unwrap(), sink)
}

/// A scaled client and one that operates, at the same time on one session, through
/// changes of every kind and of the size. The size is no multiple of the scale.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scaled_and_a_full_client_on_one_session() {
    let (mut ctl, source) = Controller::new(100, 71, 0x71e5);
    let bound = session(source);
    let ids = Arc::new(ConnectionIds::new());
    let full = start_sharing(config(), bound.clone(), ids.clone()).await;
    let overview = start_sharing(watching(3, None), bound, ids).await;
    let mut operates = client_with(full, ALL).await;
    let mut watches = client_with(overview, ALL).await;
    assert_eq!((watches.width, watches.height), (34, 24));
    watches.check(&ctl.model.scaled(3));

    for step in 0..40 {
        if step == 20 {
            ctl.resize(64, 130);
        } else {
            ctl.random_step();
        }
        until_shows(&mut operates, &ctl.model).await;
        until_shows(&mut watches, &ctl.model.scaled(3)).await;
    }
    assert!(operates.copy_rects > 0);
    // A View has damage only.
    assert_eq!(watches.copy_rects, 0);

    // A change of one corner is not the whole picture again.
    let corner = Rect::new(0, 0, 4, 2);
    ctl.model.paint(corner, 99);
    ctl.send(SourceEvent::Frame {
        moves: Vec::new(),
        dirty: vec![corner],
    });
    let before = watches.frame.clone();
    until_shows(&mut watches, &ctl.model.scaled(3)).await;
    let row = 22 * 4;
    assert_eq!(watches.frame[row..], before[row..]);
}

/// A client that did not list DesktopSize stays: the size is the scaled one from the
/// beginning.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_size_is_right_from_the_beginning() {
    let (ctl, source) = Controller::new(97, 33, 5);
    let addr = start_bound(watching(16, None), session(source)).await;
    let c = client_with(addr, &[RAW]).await;
    c.check(&ctl.model.scaled(16));
}

/// Many changes in one interval come as one, and never two within it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_interval_gathers_the_changes() {
    const MS: u32 = 400;
    let (mut ctl, source) = Controller::new(60, 40, 9);
    let addr = start_bound(watching(2, Some(MS)), session(source)).await;
    let mut c = client_with(addr, ALL).await;
    c.check(&ctl.model.scaled(2));

    let mut came = Vec::new();
    for _ in 0..4 {
        c.request(true).await;
        for _ in 0..20 {
            ctl.random_step();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        c.read_update().await.unwrap();
        came.push(Instant::now());
    }
    // An update can come late, and the one after it then seems early: so the sum.
    let all = came[3] - came[0];
    assert!(
        all >= Duration::from_millis(u64::from(MS) * 3 - 100),
        "{all:?}"
    );
    // The last change is not lost.
    until_shows(&mut c, &ctl.model.scaled(2)).await;

    // A change of the size does not wait.
    ctl.random_step();
    until_shows(&mut c, &ctl.model.scaled(2)).await;
    ctl.resize(50, 50);
    let start = Instant::now();
    until_shows(&mut c, &ctl.model.scaled(2)).await;
    assert!(start.elapsed() < Duration::from_millis(u64::from(MS) / 2));
}

/// With an interval, a client that operates still gets the shape of the pointer, and
/// at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_shape_does_not_wait_for_the_interval() {
    let (mut ctl, source) = Controller::new(30, 30, 9);
    let slow = ServerConfig {
        interval: Some(60_000),
        ..config()
    };
    let addr = start_bound(slow, session(source)).await;
    let mut c = client_with(addr, ALL).await;
    let first = ctl.model.clone();
    ctl.paint();
    ctl.cursor(color_cursor(5, 3));
    c.request(true).await;
    assert!(c.read_update().await.unwrap().cursor);
    c.check(&first);
    ctl.cursor_visible(false);
    c.request(true).await;
    c.read_update().await.unwrap();
    assert_eq!(c.cursor.as_ref().unwrap().width, 0);
}

/// Each row of the table of the instruction, §3.5.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_gets_the_pointer_in_the_picture() {
    let (mut ctl, source) = Controller::new(80, 60, 11);
    let shape = color_cursor(9, 7);
    let bound = session(source);
    let ids = Arc::new(ConnectionIds::new());
    let operate = start_sharing(config(), bound.clone(), ids.clone()).await;
    let watch = start_sharing(watching(1, None), bound.clone(), ids.clone()).await;
    let overview = start_sharing(watching(3, None), bound, ids).await;

    let mut lists = client_with(operate, ALL).await;
    let mut lacks = client_with(operate, &[RAW]).await;
    let mut watches = client_with(watch, ALL).await;
    let mut small = client_with(overview, ALL).await;
    ctl.cursor(shape.clone());

    // Inside, across an edge, moved with the picture, and outside.
    for (x, y) in [(20, 10), (-4, 55), (76, -3), (300, 300), (21, 11)] {
        ctl.pointer_at(x, y, true);
        ctl.random_step();
        let drawn = ctl.model.with_pointer(&shape, x, y);
        until_shows(&mut lists, &ctl.model).await;
        until_shows(&mut lacks, &drawn).await;
        until_shows(&mut watches, &drawn).await;
        until_shows(&mut small, &drawn.scaled(3)).await;
    }
    assert_eq!(lists.cursor.as_ref().unwrap().width, 9);
    for c in [&lacks, &watches, &small] {
        assert!(c.cursor.is_none(), "no shape is sent");
    }

    // Hidden: what was under it comes back.
    ctl.pointer_at(21, 11, false);
    until_shows(&mut lacks, &ctl.model).await;
    until_shows(&mut watches, &ctl.model).await;
    until_shows(&mut small, &ctl.model.scaled(3)).await;

    // The list changes the answer, in both directions.
    ctl.pointer_at(30, 30, true);
    let drawn = ctl.model.with_pointer(&shape, 30, 30);
    until_shows(&mut lacks, &drawn).await;
    lacks.set_encodings(&[CURSOR, RAW]).await;
    until_shows(&mut lacks, &ctl.model).await;
    assert_eq!(lacks.cursor.as_ref().unwrap().width, 9);
    lacks.set_encodings(&[RAW]).await;
    until_shows(&mut lacks, &drawn).await;
}

/// One output of two, with the pointer across its edge.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_view_of_one_output() {
    let (mut ctl, mut source) = Controller::new(100, 50, 12);
    let second = Rect::new(41, 5, 59, 31);
    source.places = vec![Rect::new(0, 0, 41, 50), second];
    let of = ServerConfig {
        monitor: Monitor::Index(1),
        ..watching(4, None)
    };
    let addr = start_bound(of, session(source)).await;
    let mut c = client_with(addr, ALL).await;
    let shape = color_cursor(8, 8);
    ctl.cursor(shape.clone());
    for (x, y) in [(38, 2), (95, 30), (0, 0), (60, 20)] {
        ctl.pointer_at(x, y, true);
        ctl.random_step();
        let shown = ctl.model.with_pointer(&shape, x, y).part(second).scaled(4);
        until_shows(&mut c, &shown).await;
    }
}

fn overview(name: &str) -> Listener {
    Listener {
        scale: 3,
        view_only: true,
        ..rdp_or_console(name)
    }
}

/// From the placeholder to a session, to another one and back; the placeholder has
/// the scaled size then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn moves_between_sessions() {
    let mut rig = Rig::new(vec![overview("overview"), rdp_or_console("operate")]);
    rig.read(None);
    let (_, mut console) = rig.show(CONSOLE, 200, 110);
    let mut small = client_with(rig.addr[0], ALL).await;
    let mut full = client_with(rig.addr[1], ALL).await;
    until_shows(&mut small, &console.model.scaled(3)).await;

    // A session that has no picture yet, and then has one.
    rig.read(Some(ConnectState::Active));
    let (_, mut rdp) = rig.start(RDP, 130, 90);
    until_shows(&mut small, &black(67, 37)).await;
    rdp.take_section();
    rdp.publish(&[]);
    for _ in 0..5 {
        rdp.step();
        until_shows(&mut small, &rdp.model.scaled(3)).await;
        until_shows(&mut full, &rdp.model).await;
    }

    // Back, and what the console did meanwhile is there.
    console.step();
    rig.read(None);
    until_shows(&mut small, &console.model.scaled(3)).await;
    until_shows(&mut full, &console.model).await;

    rig.sessions.signed_out(CONSOLE);
    until_shows(&mut small, &still(67, 37)).await;
}
