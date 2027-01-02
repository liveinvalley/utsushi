//! Stage 4 tests (P1 instruction): a synthetic frame source and a test client
//! over loopback TCP.

mod support;

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use utsushi::net::{ConnectionId, FrameHub, SourceEvent};
use utsushi_fb::rect::Rect;
use utsushi_ipc::input::KeyCode;
use utsushi_os::service::desk::Member;

use support::client::{Client, FORMATS, Refused, TIMEOUT, Version};
use support::source::{Controller, color_cursor};
use support::{Input, PASSWORD, RecordingSink, Set, config, start, start_bound, start_with};

const RAW: i32 = 0;
const COPY_RECT: i32 = 1;
const TIGHT: i32 = 7;
const ZRLE: i32 = 16;
const DESKTOP_SIZE: i32 = -223;
const CURSOR: i32 = -239;
const EXT_KEY: i32 = -258;

/// Connects, sets the format and encodings, and receives the first full frame.
async fn ready_client(
    addr: std::net::SocketAddr,
    ctl: &Controller,
    format: support::client::Format,
    encodings: &[i32],
) -> Client {
    let mut c = Client::connect(addr, PASSWORD)
        .await
        .expect("authenticated");
    c.set_pixel_format(format).await;
    c.set_encodings(encodings).await;
    c.request(false).await;
    c.read_update().await.expect("first update");
    c.check(&ctl.model);
    c
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_pixel_format_reconstructs_the_frame() {
    let (mut ctl, source) = Controller::new(64, 48, 0x5eed);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;

    // Several connections share the source, each with its own format. They list
    // Cursor, so they use the session's hub and no View: only that one has moves.
    let mut clients = Vec::new();
    for format in FORMATS {
        clients.push(ready_client(addr, &ctl, format, &[COPY_RECT, CURSOR, RAW]).await);
    }
    // One that did not list CopyRect gets moves as pixels.
    let mut raw_only = ready_client(addr, &ctl, FORMATS[0], &[RAW]).await;

    for _ in 0..60 {
        ctl.random_step();
        for c in &mut clients {
            c.update_and_check(&ctl.model).await;
        }
        raw_only.update_and_check(&ctl.model).await;
    }
    for c in &clients {
        assert!(c.copy_rects > 0, "CopyRect used in {:?}", c.format);
    }
    assert_eq!(raw_only.copy_rects, 0);

    // A non-incremental request resends the whole frame.
    let c = &mut clients[2];
    c.request(false).await;
    let info = c.read_update().await.unwrap();
    assert!(info.raw > 0);
    c.check(&ctl.model);
}

/// Scrolls the rows 20 to 180 up by `k` rows and says of it what Desktop
/// Duplication says: the rows are dirty, and nothing has moved.
fn scroll_unreported(ctl: &mut Controller, k: u32, t: u32) {
    let region = Rect::new(0, 20, ctl.model.width, 160);
    let src = Rect::new(region.x, region.y + k, region.w, region.h - k);
    ctl.model.copy(src, region.x, region.y);
    ctl.model
        .paint(Rect::new(region.x, region.y + region.h - k, region.w, k), t);
    ctl.send(SourceEvent::Frame {
        moves: Vec::new(),
        dirty: vec![region],
    });
}

/// ADR-030: the hub finds the move that the source does not report, and a
/// connection that listed CopyRect gets it as a copy, also one that takes several
/// frames at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scroll_that_the_source_does_not_report_is_a_copy() {
    let (mut ctl, source) = Controller::new(320, 200, 0xc0);
    let hub = FrameHub::spawn(source).unwrap();
    let (addr, _) = start(config(), hub).await;
    let mut c = ready_client(addr, &ctl, FORMATS[0], &[COPY_RECT, CURSOR, RAW]).await;
    let mut late = ready_client(addr, &ctl, FORMATS[0], &[COPY_RECT, CURSOR, RAW]).await;
    let mut raw_only = ready_client(addr, &ctl, FORMATS[0], &[CURSOR, RAW]).await;
    for step in 0..12 {
        scroll_unreported(&mut ctl, 8 + 4 * (step % 5), 1 + step);
        c.update_and_check(&ctl.model).await;
        raw_only.update_and_check(&ctl.model).await;
        if step % 3 == 2 {
            late.update_and_check(&ctl.model).await;
        }
    }
    // Every frame had a move, and the one that is late got three in an update.
    assert_eq!(c.copy_rects, 12);
    assert_eq!(late.copy_rects, 12);
    assert_eq!(raw_only.copy_rects, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn changing_the_pixel_format_resends_the_frame() {
    let (mut ctl, source) = Controller::new(40, 30, 7);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    // With Cursor: from a View, the whole frame could be the one before the last change.
    let mut c = ready_client(addr, &ctl, FORMATS[0], &[COPY_RECT, CURSOR, RAW]).await;
    for format in FORMATS.iter().rev() {
        ctl.random_step();
        c.set_pixel_format(*format).await;
        c.update_and_check(&ctl.model).await;
        ctl.random_step();
        c.update_and_check(&ctl.model).await;
    }
}

/// The zlib streams of a connection for its whole life: over many updates, and over
/// changes of the pixel format, with Raw between them, and with the other encoding.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn zrle_and_tight_reconstruct_the_frame_in_every_pixel_format() {
    // Cells of 64×64 with parts of cells at the right and the lower edge.
    let (mut ctl, source) = Controller::new(200, 150, 0x21e);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let mut list = [COPY_RECT, CURSOR, ZRLE, TIGHT, RAW];
    let mut c = ready_client(addr, &ctl, FORMATS[0], &list).await;
    for format in FORMATS.into_iter().chain(FORMATS) {
        c.set_pixel_format(format).await;
        for _ in 0..10 {
            ctl.random_step();
            c.update_and_check(&ctl.model).await;
        }
        assert_eq!(c.raw_rects, 0);
        c.set_encodings(&[RAW]).await;
        ctl.random_step();
        c.update_and_check(&ctl.model).await;
        c.raw_rects = 0;
        list.swap(2, 3);
        c.set_encodings(&list).await;
    }
    assert!(c.copy_rects > 0 && c.zrle_rects > 50 && c.tight_rects > 50);
}

/// A frame of many pieces, several of them in work at once: they arrive in the order of
/// their headers, with the data of each where it belongs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_pieces_at_once_stay_in_order() {
    let (mut ctl, source) = Controller::new(2100, 200, 0xbad);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let mut clients = Vec::new();
    for list in [
        &[ZRLE, CURSOR][..],
        &[TIGHT, CURSOR],
        &[TIGHT, -24, CURSOR],
        &[CURSOR],
        // LastRect: the pieces are sent while the rest is still looked at.
        &[TIGHT, -24, -224, CURSOR],
    ] {
        // The first frame is compared as it is, so JPEG comes after it.
        let mut c = ready_client(addr, &ctl, FORMATS[0], &[CURSOR]).await;
        c.set_encodings(list).await;
        clients.push(c);
    }
    for t in 1..8 {
        let full = Rect::new(0, 0, 2100, 200);
        ctl.model.paint(full, t);
        ctl.send(SourceEvent::Frame {
            moves: Vec::new(),
            dirty: vec![full],
        });
        // At the same time, so that they compete for the processors.
        for c in &mut clients {
            c.request(true).await;
        }
        for (i, c) in clients.iter_mut().enumerate() {
            let info = c.read_update().await.expect("update");
            // Only who asked for it gets an update without a number.
            assert_eq!(info.last_rect, i == 4, "client {i}");
            // JPEG has a loss, so there what it has drawn is compared elsewhere.
            assert_eq!(c.jpegs.is_empty(), i != 2 && i != 4, "client {i}");
            let mut expected = ctl.model.clone();
            for &[x, y, w, h] in &c.jpegs {
                let mut sum = 0;
                for row in y..y + h {
                    let at = (row * 2100 + x) * 4..(row * 2100 + x + w) * 4;
                    let (got, real) = (&c.frame[at.clone()], &mut expected.pixels[at]);
                    // The fourth byte has no meaning.
                    for (i, (a, b)) in got.iter().zip(&*real).enumerate() {
                        sum += usize::from(a.abs_diff(*b)) * usize::from(i % 4 != 3);
                    }
                    real.copy_from_slice(got);
                }
                // A piece at a wrong place would be far off.
                let mean = sum / (w * h * 3);
                assert!(mean < 10, "{x} {y}: {mean}");
            }
            c.check(&expected);
        }
    }
}

/// Only what looks like a photo goes as JPEG, and only if the client takes it. The rest
/// of the frame has no loss.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_photo_goes_as_jpeg() {
    let (mut ctl, source) = Controller::new(300, 200, 9);
    let photo = Rect::new(64, 64, 128, 64);
    let paint = |model: &mut support::source::Model| {
        for (i, p) in model.pixels.chunks_mut(4).enumerate() {
            let (x, y) = (i as u32 % 300, i as u32 / 300);
            let inside = (64..192).contains(&x) && (64..128).contains(&y);
            // Soft, with a little noise; the rest is a few flat fields.
            let noise = (x * 7919 + y * 104_729) % 5;
            let colour = if inside {
                [x + noise, 2 * (y - 50) + noise, (x + y) / 2 + noise]
            } else {
                [x / 40 * 30, y / 40 * 50, 200]
            };
            p[..3].copy_from_slice(&colour.map(|v| v as u8));
        }
    };
    paint(&mut ctl.model);
    let start_model = ctl.model.clone();
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    ctl.send(SourceEvent::Frame {
        moves: Vec::new(),
        dirty: vec![Rect::new(0, 0, 300, 200)],
    });
    for (quality, format, most) in [
        (Some(0), FORMATS[0], Some(40)),
        (Some(6), FORMATS[0], Some(12)),
        (Some(9), FORMATS[0], Some(5)),
        (None, FORMATS[0], None),
    ] {
        let mut c = Client::connect(addr, PASSWORD).await.unwrap();
        c.set_pixel_format(format).await;
        // LastRect too: a frame this small is announced with its number all the same.
        let mut list = vec![TIGHT, CURSOR, RAW, -224];
        list.extend(quality.map(|q| -32 + q));
        c.set_encodings(&list).await;
        c.request(false).await;
        assert!(!c.read_update().await.unwrap().last_rect);
        let Some(most) = most else {
            assert!(c.jpegs.is_empty());
            c.check(&start_model);
            continue;
        };
        assert_eq!(c.jpegs, [[64, 64, 128, 64]], "quality {quality:?}");
        let (mut sum, mut lossless) = (0, start_model.clone());
        for y in photo.y..photo.y + photo.h {
            for x in photo.x..photo.x + photo.w {
                let at = ((y * 300 + x) * 4) as usize;
                for i in at..at + 3 {
                    sum += u32::from(c.frame[i].abs_diff(start_model.pixels[i]));
                }
                lossless.pixels[at..at + 4].copy_from_slice(&c.frame[at..at + 4]);
            }
        }
        let mean = sum / (photo.w * photo.h * 3);
        assert!(mean <= most, "quality {quality:?}: mean difference {mean}");
        c.check(&lossless);
    }
}

/// E-3: the client's list decides.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_list_decides_on_the_encoding() {
    let (ctl, source) = Controller::new(300, 100, 4);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    for (list, tight, zrle, raw) in [
        (&[TIGHT, ZRLE, RAW][..], 2, 0, 0),
        (&[RAW, ZRLE, TIGHT], 0, 2, 0),
        (&[], 0, 0, 1),
    ] {
        let c = ready_client(addr, &ctl, FORMATS[0], list).await;
        assert_eq!(
            (c.tight_rects, c.zrle_rects, c.raw_rects),
            (tight, zrle, raw)
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_frame_comes_in_strips() {
    // Two monitors side by side, 1920 and 3840 wide: 47 MiB at 32 bits. The
    // TigerVNC viewer refuses a rectangle of more than 32 MiB.
    let (mut ctl, source) = Controller::new(5760, 2160, 3);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    // Pixels of 1 byte: the strips are higher.
    let c = ready_client(addr, &ctl, FORMATS[4], &[RAW]).await;
    assert_eq!(c.raw_rects, 6);
    let mut c = ready_client(addr, &ctl, FORMATS[0], &[RAW]).await;
    assert_eq!(c.raw_rects, 24);
    // A small change is still one rectangle.
    let small = Rect::new(100, 100, 50, 50);
    ctl.model.paint(small, 1);
    ctl.send(SourceEvent::Frame {
        moves: Vec::new(),
        dirty: vec![small],
    });
    c.update_and_check(&ctl.model).await;
    assert_eq!(c.raw_rects, 25);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn size_change_sends_desktop_size_or_closes() {
    let (mut ctl, source) = Controller::new(32, 24, 3);
    let (addr, sink) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let mut follows = ready_client(addr, &ctl, FORMATS[2], &[COPY_RECT, DESKTOP_SIZE, RAW]).await;
    let mut cannot = ready_client(addr, &ctl, FORMATS[0], &[COPY_RECT, RAW]).await;

    ctl.resize(50, 20);
    let info = follows.update_and_check(&ctl.model).await;
    assert_eq!(info.desktop_size, Some((50, 20)));
    for _ in 0..10 {
        ctl.random_step();
        follows.update_and_check(&ctl.model).await;
    }

    cannot.request(true).await;
    assert!(cannot.closed().await, "closed without DesktopSize");
    let events = sink.wait_for(1).await;
    assert!(matches!(events.as_slice(), [Input::Closed(_)]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cursor_is_sent_only_to_clients_that_listed_it() {
    let (mut ctl, source) = Controller::new(32, 24, 4);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let mut with = ready_client(addr, &ctl, FORMATS[3], &[CURSOR, RAW]).await;
    let mut without = ready_client(addr, &ctl, FORMATS[0], &[RAW]).await;
    assert!(with.cursor.is_none(), "no shape known yet");

    ctl.cursor(color_cursor(5, 3));
    let info = with.update_and_check(&ctl.model).await;
    assert!(info.cursor);
    let cursor = with.cursor.clone().unwrap();
    assert_eq!(
        (cursor.hot_x, cursor.hot_y, cursor.width, cursor.height),
        (1, 2, 5, 3)
    );
    assert_eq!(cursor.pixels.len(), 5 * 3 * 2);
    assert_eq!(cursor.mask.len(), 3);

    // A cursor change alone is no update for a client without Cursor.
    without.request(true).await;
    assert!(without.nothing_within(Duration::from_millis(300)).await);
    ctl.paint();
    let info = without.read_update().await.unwrap();
    assert!(!info.cursor);
    without.check(&ctl.model);

    // Hidden: an empty cursor.
    ctl.cursor_visible(false);
    let info = with.update_and_check(&ctl.model).await;
    assert!(info.cursor);
    assert_eq!(with.cursor.as_ref().unwrap().width, 0);
    ctl.cursor_visible(true);
    with.update_and_check(&ctl.model).await;
    assert_eq!(with.cursor.as_ref().unwrap().width, 5);

    // A new pixel format resends the cursor in that format.
    with.set_pixel_format(FORMATS[0]).await;
    let info = with.update_and_check(&ctl.model).await;
    assert!(info.cursor);
    assert_eq!(with.cursor.as_ref().unwrap().pixels.len(), 5 * 3 * 4);
}

fn scan(code: u8) -> KeyCode {
    KeyCode::Scan {
        code,
        extended: false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn input_reaches_the_sink_and_is_released_on_close() {
    let (ctl, source) = Controller::new(16, 16, 5);
    let (addr, sink) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let mut c = ready_client(addr, &ctl, FORMATS[0], &[RAW, EXT_KEY]).await;
    c.key(0x61, true).await;
    c.pointer(3, 4, 0b101).await;
    c.cut_text(b"dropped").await;
    // Longer than any message, and no reason to close the connection.
    c.cut_text(&vec![b'x'; 3 << 20]).await;
    c.key(0x61, false).await;
    // Acknowledged in the first update, so type 255 is accepted now.
    c.extended_key(0xff0d, 0x1c, true).await;
    let events = sink.wait_for(4).await;
    let Input::Key(id, ..) = events[0] else {
        panic!("{events:?}")
    };
    assert_eq!(
        events,
        [
            Input::Key(id, KeyCode::Character(0x61), true),
            Input::Pointer(id, 3, 4, 0b101),
            Input::Key(id, KeyCode::Character(0x61), false),
            Input::Key(id, scan(0x1c), true),
        ]
    );
    drop(c);
    let events = sink.wait_for(5).await;
    assert_eq!(events[4], Input::Closed(id));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn extended_key_event_needs_the_acknowledgement() {
    let (ctl, source) = Controller::new(16, 16, 6);
    let (addr, sink) = start(config(), FrameHub::spawn(source).unwrap()).await;

    let mut acked = Client::connect(addr, PASSWORD).await.unwrap();
    acked.set_encodings(&[RAW, EXT_KEY]).await;
    acked.request(false).await;
    let info = acked.read_update().await.unwrap();
    assert!(info.ext_key_ack);
    acked.check(&ctl.model);
    acked.extended_key(0x41, 0x1e, true).await;
    assert!(matches!(
        sink.wait_for(1).await.as_slice(),
        [Input::Key(_, KeyCode::Scan { code: 0x1e, .. }, true)]
    ));

    // Listed, but not acknowledged yet: no update was requested.
    let mut early = Client::connect(addr, PASSWORD).await.unwrap();
    early.set_encodings(&[RAW, EXT_KEY]).await;
    early.extended_key(0x41, 0x1e, true).await;
    assert!(early.closed().await);

    // Not listed at all.
    let mut never = ready_client(addr, &ctl, FORMATS[0], &[RAW]).await;
    never.extended_key(0x41, 0x1e, true).await;
    assert!(never.closed().await);
    assert_eq!(sink.wait_for(3).await.len(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_version_authenticates_and_gets_server_init() {
    let (_ctl, source) = Controller::new(21, 13, 8);
    let mut cfg = config();
    cfg.name = "test desktop".into();
    let (addr, _) = start(cfg, FrameHub::spawn(source).unwrap()).await;
    for version in [Version::V3_3, Version::V3_7, Version::V3_8] {
        let (c, _) = Client::connect_with(addr, PASSWORD, version)
            .await
            .expect("authenticated");
        assert_eq!((c.width, c.height), (21, 13));
        assert_eq!(c.name, b"test desktop");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wrong_password_is_refused_and_delays_the_next_challenge() {
    let (_ctl, source) = Controller::new(8, 8, 9);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;

    // The server counts a delay from the failure, which is before the client
    // connects again. So the least delays are measured from before the first
    // failure: 1 s and 2 s.
    let before = Instant::now();
    // 3.8 gives the reason.
    match Client::connect_with(addr, b"wrong", Version::V3_8).await {
        Err(Refused::Failed(reason)) => assert_eq!(reason, b"authentication failed"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    // 3.3 has no reason.
    match Client::connect_with(addr, b"wrong", Version::V3_3).await {
        Err(Refused::Failed(reason)) => assert!(reason.is_empty()),
        other => panic!("{:?}", other.map(|_| ())),
    }

    // Two failures: about 2 s, even with the right password.
    let (_, timing) = Client::connect_with(addr, PASSWORD, Version::V3_7)
        .await
        .expect("authenticated");
    assert!(
        before.elapsed() >= Duration::from_millis(2900),
        "{timing:?}"
    );
    assert!(
        timing.challenge_wait < Duration::from_millis(4000),
        "{timing:?}"
    );

    // Success forgets the source.
    let (_, timing) = Client::connect_with(addr, PASSWORD, Version::V3_8)
        .await
        .expect("authenticated");
    assert!(
        timing.challenge_wait < Duration::from_millis(500),
        "{timing:?}"
    );

    // The delay was over anyway; the count shows it. The next failure is the
    // first again: 1 s, not the 4 s of a third one.
    assert!(matches!(
        Client::connect_with(addr, b"wrong", Version::V3_8).await,
        Err(Refused::Failed(_))
    ));
    let (_, timing) = Client::connect_with(addr, PASSWORD, Version::V3_8)
        .await
        .expect("authenticated");
    assert!(
        timing.challenge_wait < Duration::from_millis(2500),
        "{timing:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_failure_delays_about_one_second() {
    let (_ctl, source) = Controller::new(8, 8, 10);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let before = Instant::now();
    assert!(matches!(
        Client::connect_with(addr, b"wrong", Version::V3_8).await,
        Err(Refused::Failed(_))
    ));
    let (_, timing) = Client::connect_with(addr, PASSWORD, Version::V3_8)
        .await
        .expect("authenticated");
    assert!(before.elapsed() >= Duration::from_millis(900), "{timing:?}");
    assert!(
        timing.challenge_wait < Duration::from_millis(1900),
        "{timing:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trusted_source_is_not_delayed() {
    let (_ctl, source) = Controller::new(8, 8, 11);
    let mut cfg = config();
    cfg.trusted_sources = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
    let (addr, _) = start(cfg, FrameHub::spawn(source).unwrap()).await;
    for _ in 0..3 {
        assert!(matches!(
            Client::connect_with(addr, b"wrong", Version::V3_8).await,
            Err(Refused::Failed(_))
        ));
    }
    let (_, timing) = Client::connect_with(addr, PASSWORD, Version::V3_8)
        .await
        .expect("authenticated");
    assert!(
        timing.challenge_wait < Duration::from_millis(500),
        "{timing:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn protocol_errors_in_the_handshake_are_not_failures() {
    let (_ctl, source) = Controller::new(8, 8, 12);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    for bad in [&b"RFB 004.000\n"[..], b"RFB 003.008\n\x01"] {
        let mut s = TcpStream::connect(addr).await.unwrap();
        let mut version = [0u8; 12];
        s.read_exact(&mut version).await.unwrap();
        s.write_all(bad).await.unwrap();
        let mut rest = Vec::new();
        tokio::time::timeout(TIMEOUT, s.read_to_end(&mut rest))
            .await
            .unwrap()
            .unwrap();
        assert!(rest.len() <= 2, "{rest:?}");
    }
    let (_, timing) = Client::connect_with(addr, PASSWORD, Version::V3_8)
        .await
        .expect("authenticated");
    assert!(
        timing.challenge_wait < Duration::from_millis(500),
        "{timing:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn early_disconnects_free_their_places() {
    let (mut ctl, source) = Controller::new(24, 16, 13);
    let mut cfg = config();
    cfg.max_clients = 2;
    let (addr, sink) = start(cfg, FrameHub::spawn(source).unwrap()).await;

    // Before reading anything.
    drop(TcpStream::connect(addr).await.unwrap());
    // In the middle of ProtocolVersion.
    let mut s = TcpStream::connect(addr).await.unwrap();
    let mut version = [0u8; 12];
    s.read_exact(&mut version).await.unwrap();
    s.write_all(b"RFB 003").await.unwrap();
    drop(s);
    // In the middle of a message after the handshake.
    let mut c = ready_client(addr, &ctl, FORMATS[0], &[RAW]).await;
    c.send(&[0, 0, 0, 0, 32]).await;
    drop(c);
    let events = sink.wait_for(1).await;
    assert!(matches!(
        events.as_slice(),
        [Input::Closed(ConnectionId(_))]
    ));

    // Both places are free again.
    let mut a = None;
    for _ in 0..50 {
        match Client::connect(addr, PASSWORD).await {
            Ok(c) => {
                a = Some(c);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    let mut a = a.expect("a place is free");
    let mut b = ready_client(addr, &ctl, FORMATS[1], &[COPY_RECT, RAW]).await;
    a.request(false).await;
    a.read_update().await.unwrap();
    ctl.random_step();
    a.update_and_check(&ctl.model).await;
    b.update_and_check(&ctl.model).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clients_beyond_the_limit_are_refused() {
    let (_ctl, source) = Controller::new(8, 8, 14);
    let mut cfg = config();
    cfg.max_clients = 2;
    let (addr, _) = start(cfg, FrameHub::spawn(source).unwrap()).await;
    let a = Client::connect(addr, PASSWORD).await.unwrap();
    let _b = Client::connect(addr, PASSWORD).await.unwrap();

    let mut third = TcpStream::connect(addr).await.unwrap();
    let mut rest = Vec::new();
    tokio::time::timeout(TIMEOUT, third.read_to_end(&mut rest))
        .await
        .unwrap()
        .unwrap();
    assert!(rest.is_empty(), "refused before ProtocolVersion");

    drop(a);
    let mut ok = false;
    for _ in 0..50 {
        if Client::connect(addr, PASSWORD).await.is_ok() {
            ok = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(ok, "the freed place is usable");
}

/// A connection that has read the server's version and sends nothing.
async fn idle(addr: std::net::SocketAddr) -> TcpStream {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let mut version = [0u8; 12];
    s.read_exact(&mut version).await.unwrap();
    s
}

/// True if the server has closed the connection.
async fn is_closed(s: &mut TcpStream) -> bool {
    let mut b = [0u8; 1];
    matches!(
        tokio::time::timeout(Duration::from_millis(300), s.read(&mut b)).await,
        Ok(Ok(0)) | Ok(Err(_))
    )
}

/// The security test A3: connections that never authenticate held every place.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn connections_that_do_not_authenticate_take_no_place_of_a_client() {
    let (ctl, source) = Controller::new(8, 8, 31);
    let mut cfg = config();
    cfg.max_clients = 2;
    let (addr, _) = start(cfg, FrameHub::spawn(source).unwrap()).await;
    let per_source = utsushi::net::PENDING_PER_SOURCE;
    let mut idle_ones = Vec::new();
    for _ in 0..per_source {
        idle_ones.push(idle(addr).await);
    }
    // Both places for clients are free all the same.
    let _a = ready_client(addr, &ctl, FORMATS[0], &[RAW]).await;
    let _b = ready_client(addr, &ctl, FORMATS[1], &[RAW]).await;

    // The source was at its limit, so the first handshake above closed its
    // oldest, and only that one: the client then left the ones that wait.
    assert!(
        is_closed(&mut idle_ones[0]).await,
        "the oldest of the source"
    );
    for open in idle_ones.iter_mut().skip(1) {
        assert!(!is_closed(open).await, "still in its handshake");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_trusted_source_keeps_its_unauthenticated_connections() {
    let (_ctl, source) = Controller::new(8, 8, 32);
    let mut cfg = config();
    cfg.trusted_sources = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
    let (addr, _) = start(cfg, FrameHub::spawn(source).unwrap()).await;
    let mut idle_ones = Vec::new();
    for _ in 0..utsushi::net::PENDING_PER_SOURCE + 4 {
        idle_ones.push(idle(addr).await);
    }
    assert!(!is_closed(&mut idle_ones[0]).await);
    // Beyond the places of the listener, the oldest goes.
    for _ in idle_ones.len()..utsushi::net::PENDING + 1 {
        idle_ones.push(idle(addr).await);
    }
    assert!(is_closed(&mut idle_ones[0]).await);
    assert!(!is_closed(&mut idle_ones[1]).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_messages_close_the_connection() {
    let (ctl, source) = Controller::new(8, 8, 15);
    let (addr, sink) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let cases: [&[u8]; 4] = [
        // SetPixelFormat with a colour map.
        &[0, 0, 0, 0, 8, 8, 0, 0, 0, 7, 0, 7, 0, 3, 0, 3, 6, 0, 0, 0],
        // EnableContinuousUpdates, never advertised.
        &[150, 1, 0, 0, 0, 0, 0, 8, 0, 8],
        // SetEncodings over the limit.
        &[2, 0, 0x04, 0x01],
        // ClientCutText in the extended form.
        &[6, 0, 0, 0, 0x80, 0, 0, 4],
    ];
    for case in cases {
        let mut c = ready_client(addr, &ctl, FORMATS[0], &[RAW]).await;
        c.send(case).await;
        assert!(c.closed().await, "{case:?}");
    }
    assert_eq!(sink.wait_for(4).await.len(), 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_that_never_reads_does_not_hold_up_the_others() {
    let (mut ctl, source) = Controller::new(1280, 720, 16);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;

    // Asks for the whole frame (3.5 MiB) again and again and reads nothing,
    // until the socket buffers on both sides are full.
    let mut stuck = Client::connect(addr, PASSWORD).await.unwrap();
    stuck.set_encodings(&[RAW]).await;
    for _ in 0..50 {
        stuck.request(false).await;
    }

    let mut good = ready_client(addr, &ctl, FORMATS[2], &[COPY_RECT, RAW]).await;
    for _ in 0..5 {
        // `send` waits until the hub has applied the frame: the stuck
        // connection does not block the source either.
        ctl.random_step();
        good.update_and_check(&ctl.model).await;
    }
    drop(stuck);
    ctl.random_step();
    good.update_and_check(&ctl.model).await;
}

/// 47 MiB: more than the buffers of the system take while the client reads
/// nothing.
const LARGE: (u32, u32) = (5760, 2160);

/// Until the client has sent this key, it has not read anything.
async fn arrives(c: &mut Client, sink: &RecordingSink, code: u8, seen: usize) {
    c.key(u32::from(code), true).await;
    let events = sink.wait_for(seen + 1).await;
    assert!(
        matches!(events[seen], Input::Key(_, _, true)),
        "{:?}",
        events[seen]
    );
}

/// P5 instruction §3.4: between two pieces the client's messages are read. The new
/// pixel format and the new list count from the next update on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_that_reads_slowly_is_heard_while_its_update_runs() {
    let (mut ctl, source) = Controller::new(LARGE.0, LARGE.1, 3);
    let (addr, sink) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let mut c = Client::connect(addr, PASSWORD).await.unwrap();
    c.set_pixel_format(FORMATS[0]).await;
    // With Cursor: the update begins at once, and not when a View has drawn.
    c.set_encodings(&[CURSOR, RAW]).await;
    c.request(false).await;
    let first = ctl.model.clone();
    arrives(&mut c, &sink, b'a', 0).await;

    // The frame changes, and the client asks for another format: what is on its
    // way stays as it began.
    c.ask_for_format(FORMATS[4]).await;
    c.set_encodings(&[COPY_RECT, CURSOR, RAW]).await;
    c.request(true).await;
    ctl.random_step();
    arrives(&mut c, &sink, b'b', 1).await;
    c.read_update().await.unwrap();
    c.check(&first);

    // The request that came meanwhile is answered without another one.
    c.format = FORMATS[4];
    c.frame = vec![0; (LARGE.0 * LARGE.1) as usize * FORMATS[4].bytes()];
    c.read_update().await.unwrap();
    c.check(&ctl.model);
}

/// The order of a move stays (P3 instruction §3.3): what the client holds is
/// released at once, also while an update is sent that the client does not read.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_move_does_not_wait_for_the_update_that_is_sent() {
    let (old_ctl, source) = Controller::new(LARGE.0, LARGE.1, 3);
    let old = std::sync::Arc::new(RecordingSink::default());
    let bound = Set::new(FrameHub::spawn(source).unwrap(), old.clone());
    let addr = start_bound(config(), bound.clone()).await;
    let mut c = Client::connect(addr, PASSWORD).await.unwrap();
    c.set_pixel_format(FORMATS[0]).await;
    c.set_encodings(&[DESKTOP_SIZE, CURSOR, RAW]).await;
    c.request(false).await;
    arrives(&mut c, &old, b'a', 0).await;

    let (new_ctl, source) = Controller::new(64, 48, 21);
    let new = std::sync::Arc::new(RecordingSink::default());
    bound.bind(FrameHub::spawn(source).unwrap(), new.clone());
    let events = old.wait_for(2).await;
    assert!(matches!(events[1], Input::Closed(_)), "{events:?}");
    // What it does from now on goes to the new session.
    arrives(&mut c, &new, b'b', 0).await;

    c.read_update().await.unwrap();
    c.check(&old_ctl.model);
    c.update_and_check(&new_ctl.model).await;
}

/// Connects and sends a 3.3 ProtocolVersion; the server's next bytes are the
/// security type and the challenge.
async fn start_3_3(addr: std::net::SocketAddr) -> TcpStream {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let mut version = [0u8; 12];
    s.read_exact(&mut version).await.unwrap();
    s.write_all(b"RFB 003.003\n").await.unwrap();
    s
}

/// True if the server has sent something that is not read yet.
async fn has_data(s: &TcpStream) -> bool {
    let mut b = [0u8; 1];
    tokio::time::timeout(Duration::from_millis(20), s.peek(&mut b))
        .await
        .is_ok()
}

/// Reads the security type and the challenge.
async fn read_challenge(s: &mut TcpStream) -> Vec<u8> {
    let mut b = [0u8; 20];
    tokio::time::timeout(TIMEOUT, s.read_exact(&mut b))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(b[..4], [0, 0, 0, 2]);
    b[4..].to_vec()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_connections_of_one_source_get_one_guess_per_delay() {
    let (_ctl, source) = Controller::new(8, 8, 17);
    let (addr, _) = start(config(), FrameHub::spawn(source).unwrap()).await;
    let mut a = start_3_3(addr).await;
    let mut b = start_3_3(addr).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (a_ready, b_ready) = (has_data(&a).await, has_data(&b).await);
    assert!(
        a_ready != b_ready,
        "exactly one challenge: {a_ready} {b_ready}"
    );
    let (first, second) = if a_ready {
        (&mut a, &mut b)
    } else {
        (&mut b, &mut a)
    };

    let challenge = read_challenge(first).await;
    first
        .write_all(&support::client::response(b"wrong", &challenge))
        .await
        .unwrap();
    let mut result = [0u8; 4];
    first.read_exact(&mut result).await.unwrap();
    assert_eq!(result, [0, 0, 0, 1]);
    let failed = Instant::now();

    // The second challenge comes only after the first result and its delay.
    read_challenge(second).await;
    let waited = failed.elapsed();
    assert!(waited >= Duration::from_millis(900), "{waited:?}");
    assert!(waited < Duration::from_millis(1900), "{waited:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_connections_of_a_trusted_source_are_not_serialised() {
    let (_ctl, source) = Controller::new(8, 8, 18);
    let mut cfg = config();
    cfg.trusted_sources = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
    let (addr, _) = start(cfg, FrameHub::spawn(source).unwrap()).await;
    let a = start_3_3(addr).await;
    let b = start_3_3(addr).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(has_data(&a).await && has_data(&b).await);
}

/// Panics on every key, as a stand-in for any panic in a connection task.
#[derive(Default)]
struct PanickingSink(std::sync::Mutex<Vec<ConnectionId>>);

impl utsushi::net::InputSink for PanickingSink {
    fn connection_opened(&self, _: ConnectionId, _: Member) {}
    fn key(&self, _: ConnectionId, _: KeyCode, _: bool) {
        panic!("deliberate panic in a connection task");
    }
    fn pointer(&self, _: ConnectionId, _: u16, _: u16, _: u8) {}
    fn release(&self, _: ConnectionId) {}
    fn connection_closed(&self, conn: ConnectionId) {
        self.0.lock().unwrap().push(conn);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_panicking_connection_still_releases_its_input_and_place() {
    let (ctl, source) = Controller::new(8, 8, 19);
    let mut cfg = config();
    cfg.max_clients = 1;
    let sink = std::sync::Arc::new(PanickingSink::default());
    let addr = start_with(cfg, FrameHub::spawn(source).unwrap(), sink.clone()).await;

    let mut c = ready_client(addr, &ctl, FORMATS[0], &[RAW]).await;
    c.key(0x61, true).await;
    assert!(c.closed().await, "the panicking task closed the socket");
    let deadline = Instant::now() + TIMEOUT;
    while sink.0.lock().unwrap().is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        sink.0.lock().unwrap().len(),
        1,
        "connection_closed called once"
    );

    // The only place is free again, and the server still serves.
    let mut again = None;
    for _ in 0..50 {
        if let Ok(c) = Client::connect(addr, PASSWORD).await {
            again = Some(c);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut again = again.expect("place freed");
    again.request(false).await;
    again.read_update().await.unwrap();
    again.check(&ctl.model);
}

/// One of two sessions that write into the same list, and panic on a key.
struct Logged(
    &'static str,
    std::sync::Arc<std::sync::Mutex<Vec<(&'static str, &'static str)>>>,
);

impl Logged {
    fn log(&self, what: &'static str) {
        self.1.lock().unwrap().push((self.0, what));
    }
}

impl utsushi::net::InputSink for Logged {
    fn connection_opened(&self, _: ConnectionId, _: Member) {
        self.log("opened");
    }
    fn key(&self, _: ConnectionId, _: KeyCode, _: bool) {
        panic!("deliberate panic in a connection task");
    }
    fn pointer(&self, _: ConnectionId, _: u16, _: u16, _: u8) {}
    fn release(&self, _: ConnectionId) {}
    fn connection_closed(&self, _: ConnectionId) {
        self.log("closed");
    }
}

/// A move lets go of the old session before it takes a place in the new one (P3
/// instruction §3.3). A panic after it releases in the new one only.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_move_leaves_before_it_arrives() {
    let log = std::sync::Arc::default();
    let logged = |name| std::sync::Arc::new(Logged(name, std::sync::Arc::clone(&log)));
    let (old_ctl, source) = Controller::new(8, 8, 20);
    let bound = Set::new(FrameHub::spawn(source).unwrap(), logged("old"));
    let addr = start_bound(config(), bound.clone()).await;
    let mut c = ready_client(addr, &old_ctl, FORMATS[0], &[RAW]).await;

    let (new_ctl, source) = Controller::new(8, 8, 21);
    bound.bind(FrameHub::spawn(source).unwrap(), logged("new"));
    c.update_and_check(&new_ctl.model).await;
    c.key(0x61, true).await;
    assert!(c.closed().await);
    let deadline = Instant::now() + TIMEOUT;
    while bound.clients.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        assert!(Instant::now() < deadline, "still counted");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        *log.lock().unwrap(),
        [
            ("old", "opened"),
            ("old", "closed"),
            ("new", "opened"),
            ("new", "closed"),
        ]
    );
}
