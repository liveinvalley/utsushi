//! P3 stage 6: several outputs in one frame, cut for each value of `monitor`,
//! against a fake helper with fake outputs.

mod support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use utsushi::config::Monitor;
use utsushi::net::{ConnectionIds, FrameHub, SourceEvent};
use utsushi_fb::damage::Move;
use utsushi_fb::placeholder::placeholder;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_ipc::input::InputMessage;

use support::client::{Client, FORMATS};
use support::helper::{FakeHelper, Harness};
use support::rig::{client_with, until_shows};
use support::source::{Controller, Model};
use support::{PASSWORD, Set, config, start, start_sharing};

const RAW: i32 = 0;
const COPY_RECT: i32 = 1;
const CURSOR: i32 = -239;
const DESKTOP_SIZE: i32 = -223;

/// The primary output is on the right; the other one is smaller.
const SIDE_BY_SIDE: [Rect; 2] = [Rect::new(40, 0, 60, 50), Rect::new(0, 10, 40, 30)];
/// One above the other, with a gap of ten rows.
const WITH_A_GAP: [Rect; 2] = [Rect::new(0, 0, 60, 30), Rect::new(10, 40, 50, 20)];

/// One session with a fake helper, and a listener for each `monitor`.
struct Rig {
    harness: Harness,
    helper: FakeHelper,
    bound: Arc<Set>,
    ids: Arc<ConnectionIds>,
}

impl Rig {
    fn new(outputs: &[Rect]) -> Self {
        let harness = Harness::new(FrameSize::new(32, 24));
        let helper = harness.start(8, 8, 1);
        let bound = Set::new(harness.hub.clone(), harness.sink.clone());
        let mut rig = Self {
            harness,
            helper,
            bound,
            ids: Arc::new(ConnectionIds::new()),
        };
        rig.helper.arrange(2, outputs);
        rig.first_publish(2);
        rig
    }

    /// Publishes into the section for arrangement `arrangement`.
    fn first_publish(&mut self, arrangement: u32) -> SourceEvent {
        self.helper.wait_for_section(arrangement);
        self.helper.publish(&[]);
        self.harness.applied()
    }

    fn change(&mut self, arrangement: u32, outputs: &[Rect]) -> SourceEvent {
        self.helper.arrange(arrangement, outputs);
        self.first_publish(arrangement)
    }

    async fn listener(&self, monitor: Monitor) -> SocketAddr {
        let mut config = config();
        config.monitor = monitor;
        start_sharing(config, self.bound.clone(), self.ids.clone()).await
    }

    async fn client(&self, monitor: Monitor) -> Client {
        let addr = self.listener(monitor).await;
        let mut c = Client::connect(addr, PASSWORD).await.expect("connected");
        c.set_pixel_format(FORMATS[0]).await;
        c.set_encodings(&[COPY_RECT, DESKTOP_SIZE, RAW]).await;
        c.request(false).await;
        c.read_update().await.expect("first update");
        c
    }

    fn paint(&mut self, r: Rect) {
        self.helper.paint(r);
        self.harness.applied();
    }

    /// The next key, pointer or closing message that the helper gets.
    fn input(&mut self) -> InputMessage {
        loop {
            let m = self.helper.next();
            if !matches!(m, InputMessage::StartCapture) {
                return m;
            }
        }
    }

    fn pointer(&mut self) -> (u16, u16) {
        match self.input() {
            InputMessage::Pointer { x, y, .. } => (x, y),
            other => panic!("{other:?}"),
        }
    }
}

/// The placeholder in the size `size`, as a client sees it.
fn still(size: FrameSize) -> Model {
    let frame = placeholder(size).unwrap();
    Model {
        width: size.width,
        height: size.height,
        pixels: frame.as_frame_ref().pixels().to_vec(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_monitor_shows_its_part_and_points_into_it() {
    for outputs in [SIDE_BY_SIDE, WITH_A_GAP] {
        let mut rig = Rig::new(&outputs);
        let whole = Rect::new(0, 0, rig.helper.model.width, rig.helper.model.height);
        for (monitor, part) in [
            (Monitor::All, whole),
            (Monitor::Primary, outputs[0]),
            (Monitor::Index(0), outputs[0]),
            (Monitor::Index(1), outputs[1]),
        ] {
            let mut c = rig.client(monitor).await;
            c.check(&rig.helper.model.part(part));
            // Damage over the edge between the outputs, and over everything.
            let (w, h) = (whole.w, whole.h);
            for r in [Rect::new(20, 5, 35, h - 5), Rect::new(0, 0, w, h)] {
                rig.paint(r);
                c.update_and_check(&rig.helper.model.part(part)).await;
            }

            c.pointer(0, 0, 0).await;
            assert_eq!(rig.pointer(), (part.x as u16, part.y as u16));
            c.pointer(7, 9, 0).await;
            assert_eq!(rig.pointer(), (part.x as u16 + 7, part.y as u16 + 9));
            // Not on the neighbour, which this listener does not show.
            c.pointer(part.w as u16, u16::MAX, 0).await;
            let last = (part.x + part.w - 1, part.y + part.h - 1);
            assert_eq!(rig.pointer(), (last.0 as u16, last.1 as u16));
            drop(c);
            assert_eq!(rig.input(), InputMessage::StopCapture);
        }
    }
}

/// A change on an output that a listener does not show is nothing to it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_other_output_sends_nothing() {
    let mut rig = Rig::new(&SIDE_BY_SIDE);
    let mut c = rig.client(Monitor::Primary).await;
    c.request(true).await;
    rig.paint(SIDE_BY_SIDE[1]);
    assert!(c.nothing_within(Duration::from_millis(300)).await);
    rig.paint(SIDE_BY_SIDE[0]);
    c.read_update().await.unwrap();
    c.check(&rig.helper.model.part(SIDE_BY_SIDE[0]));
}

/// A move can come from outside the part, so there it is sent as pixels.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn moves_reach_a_part_from_outside() {
    let part = SIDE_BY_SIDE[0];
    let (mut ctl, mut source) = Controller::new(100, 50, 5);
    source.places = SIDE_BY_SIDE.to_vec();
    let mut config = config();
    config.monitor = Monitor::Primary;
    let (addr, _) = start(config, FrameHub::spawn(source).unwrap()).await;
    let mut c = Client::connect(addr, PASSWORD).await.expect("connected");
    c.set_pixel_format(FORMATS[0]).await;
    c.set_encodings(&[COPY_RECT, RAW]).await;
    c.request(false).await;
    c.read_update().await.unwrap();
    for step in 0..10 {
        // From the other output, and over the edge between the two.
        for (src, dst_x) in [(SIDE_BY_SIDE[1], 50), (Rect::new(45, 10, 40, 30), 20)] {
            let dst_y = 5 + step;
            ctl.model.copy(src, dst_x, dst_y);
            ctl.send(SourceEvent::Frame {
                moves: vec![Move { src, dst_x, dst_y }],
                dirty: Vec::new(),
            });
            c.update_and_check(&ctl.model.part(part)).await;
        }
    }
    assert_eq!(c.copy_rects, 0);
}

/// ADR-030: a move that lies in the part stays a copy, with its places counted
/// from the part. After a move that does not lie in it, the moves of the same
/// update are pixels: the second copy here takes what the move from outside
/// has brought.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_move_inside_a_part_stays_a_copy() {
    let part = SIDE_BY_SIDE[0];
    let (mut ctl, mut source) = Controller::new(100, 50, 6);
    source.places = SIDE_BY_SIDE.to_vec();
    let mut config = config();
    config.monitor = Monitor::Primary;
    let (addr, _) = start(config, FrameHub::spawn(source).unwrap()).await;
    let mut c = Client::connect(addr, PASSWORD).await.expect("connected");
    c.set_pixel_format(FORMATS[0]).await;
    // With Cursor: the session's hub and no View, which has no moves.
    c.set_encodings(&[COPY_RECT, CURSOR, RAW]).await;
    c.request(false).await;
    c.read_update().await.unwrap();
    let step = |ctl: &mut Controller, src: Rect, dst_x: u32, dst_y: u32| {
        ctl.model.copy(src, dst_x, dst_y);
        ctl.send(SourceEvent::Frame {
            moves: vec![Move { src, dst_x, dst_y }],
            dirty: Vec::new(),
        });
    };
    // One move in the part.
    step(&mut ctl, Rect::new(45, 5, 30, 20), 60, 25);
    c.update_and_check(&ctl.model.part(part)).await;
    assert_eq!(c.copy_rects, 1);
    // Three moves in one update: in the part, from the other output into the
    // part, and in the part again from where the second has put its pixels.
    step(&mut ctl, Rect::new(50, 0, 20, 20), 75, 28);
    step(&mut ctl, Rect::new(0, 10, 40, 30), 50, 5);
    step(&mut ctl, Rect::new(55, 10, 30, 20), 42, 28);
    c.update_and_check(&ctl.model.part(part)).await;
    assert_eq!(c.copy_rects, 2);
}

/// The outputs change places, and the frame keeps its size: a section of its own
/// all the same, and every listener follows.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_of_the_places_alone_is_a_new_section() {
    let old = [Rect::new(0, 0, 40, 30), Rect::new(40, 0, 40, 30)];
    let new = [old[1], old[0]];
    let mut rig = Rig::new(&old);
    let mut all = rig.client(Monitor::All).await;
    let mut primary = rig.client(Monitor::Primary).await;
    let mut second = rig.client(Monitor::Index(1)).await;

    assert_eq!(rig.change(3, &new), SourceEvent::SizeChanged);
    let model = rig.helper.model.clone();
    all.update_and_check(&model).await;
    primary.update_and_check(&model.part(new[0])).await;
    second.update_and_check(&model.part(new[1])).await;
    primary.pointer(1, 2, 0).await;
    assert_eq!(rig.pointer(), (41, 2));

    // The same places again: only new pixels.
    assert!(matches!(rig.change(4, &new), SourceEvent::Frame { .. }));
    let model = rig.helper.model.clone();
    second.update_and_check(&model.part(new[1])).await;
}

/// Until the first publish into the new section, the old frame is cut by the old
/// places, however many changes come together (M-2).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_old_frame_keeps_the_old_places() {
    let old = [Rect::new(0, 0, 40, 30), Rect::new(40, 0, 40, 30)];
    let new = [old[1], old[0]];
    let mut rig = Rig::new(&old);
    let before = rig.helper.model.clone();
    let mut c = rig.client(Monitor::Primary).await;
    rig.helper.arrange(3, &new);
    rig.helper.arrange(4, &old);
    rig.helper.arrange(5, &new);
    rig.helper.wait_for_section(5);
    // Left over from the section before: the new one has no picture yet.
    rig.helper.signal();
    assert!(rig.harness.nothing_applied(Duration::from_millis(200)));
    c.request(false).await;
    c.read_update().await.unwrap();
    c.check(&before.part(old[0]));
    c.pointer(1, 2, 0).await;
    assert_eq!(rig.pointer(), (1, 2));

    rig.helper.publish(&[]);
    assert_eq!(rig.harness.applied(), SourceEvent::SizeChanged);
    c.update_and_check(&rig.helper.model.part(new[0])).await;
}

/// `monitor` names an output that goes away and comes back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_number_without_an_output_shows_the_placeholder() {
    let mut rig = Rig::new(&SIDE_BY_SIDE);
    let mut c = rig.client(Monitor::Index(1)).await;
    c.key(0x61, true).await;
    let InputMessage::Key { connection, .. } = rig.input() else {
        panic!("no key");
    };

    // The client asks for nothing, and what it holds is released all the same.
    let one = [Rect::new(0, 0, 60, 50)];
    rig.change(3, &one);
    let released = InputMessage::ConnectionClosed { connection };
    assert_eq!(rig.input(), released);
    let size = FrameSize::new(SIDE_BY_SIDE[1].w, SIDE_BY_SIDE[1].h);
    c.update_and_check(&still(size)).await;

    // What it sends now goes nowhere; and capture goes on, or nobody would see
    // that the output is there again.
    c.key(0x62, true).await;
    c.pointer(3, 4, 1).await;
    rig.paint(one[0]);
    c.request(true).await;
    assert!(c.nothing_within(Duration::from_millis(300)).await);
    assert_eq!(rig.helper.rest(), []);

    rig.change(4, &WITH_A_GAP);
    c.read_update().await.unwrap();
    c.check(&rig.helper.model.part(WITH_A_GAP[1]));
    c.pointer(3, 4, 1).await;
    assert_eq!(rig.pointer(), (13, 44));

    // The connection was counted all the time: it closes once.
    drop(c);
    assert_eq!(rig.input(), released);
    assert_eq!(rig.input(), InputMessage::StopCapture);
}

/// A client that connects while there is no such output.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_can_wait_for_its_output() {
    let mut rig = Rig::new(&SIDE_BY_SIDE[..1]);
    let mut c = rig.client(Monitor::Index(1)).await;
    let size = FrameSize::new(c.width, c.height);
    c.check(&still(size));
    rig.change(3, &SIDE_BY_SIDE);
    c.update_and_check(&rig.helper.model.part(SIDE_BY_SIDE[1]))
        .await;
}

/// The same for one that sees a View: it goes to the placeholder, in the scaled size,
/// and comes back to a picture that is up to date.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scaled_output_goes_and_comes_back() {
    let mut rig = Rig::new(&SIDE_BY_SIDE);
    let mut config = config();
    (config.monitor, config.scale) = (Monitor::Index(1), 3);
    config.member.view_only = true;
    let addr = start_sharing(config, rig.bound.clone(), rig.ids.clone()).await;
    let mut c = client_with(addr, &[DESKTOP_SIZE, RAW]).await;
    let part = |rig: &Rig, r| rig.helper.model.part(r).scaled(3);
    c.check(&part(&rig, SIDE_BY_SIDE[1]));

    rig.change(3, &SIDE_BY_SIDE[..1]);
    until_shows(&mut c, &still(FrameSize::new(14, 10))).await;
    rig.paint(Rect::new(0, 0, 20, 20));

    rig.change(4, &WITH_A_GAP);
    until_shows(&mut c, &part(&rig, WITH_A_GAP[1])).await;
    rig.paint(WITH_A_GAP[1]);
    until_shows(&mut c, &part(&rig, WITH_A_GAP[1])).await;
}
