//! P4 stage 4: the clipboard and Ctrl+Alt+Del, from a client over TCP to a fake
//! helper and back. Who gets a text, and how, is proved in `utsushi-os` and
//! `utsushi-rfb`; this shows that the connections, the queues and the pipe
//! messages keep to it.

mod support;

use std::time::{Duration, Instant};

use utsushi::config::Listener;
use utsushi_os::service::desk::Policy;
use utsushi_rfb::clipboard::{
    ACTION_CAPS, ACTION_NOTIFY, ACTION_PEEK, ACTION_PROVIDE, ACTION_REQUEST,
    ENCODING_EXTENDED_CLIPBOARD, FORMAT_TEXT, MAX_TEXT, unpack_text,
};
use utsushi_rfb::zlib::Zlib;
use utsushi_session::binding::Rebind;
use utsushi_session::reading::ConnectState;
use utsushi_session::select::Selector;

use support::client::{Client, CutText, provided};
use support::helper::FakeHelper;
use support::rig::*;

const JAPANESE: &str = "\u{65e5}\u{672c}\u{8a9e}\n\u{4e8c}\u{884c}\u{76ee}";

fn console(name: &str) -> Listener {
    listener(name, &[Selector::Console], Rebind::Follow)
}

fn rig(listeners: Vec<Listener>) -> (Rig, FakeHelper) {
    let mut rig = Rig::new(listeners);
    rig.read(None);
    let (_, helper) = rig.show(CONSOLE, 64, 48);
    (rig, helper)
}

/// A client with the extension that sends no *caps* of its own, as
/// libvncclient 0.9.15 does. It has the server's.
async fn without_caps(addr: std::net::SocketAddr) -> Client {
    let mut c = client(addr).await;
    let encodings = [DESKTOP_SIZE, RAW, ENCODING_EXTENDED_CLIPBOARD];
    c.set_encodings(&encodings).await;
    let actions = ACTION_CAPS | ACTION_REQUEST | ACTION_PEEK | ACTION_NOTIFY | ACTION_PROVIDE;
    let caps = CutText::Extended(actions | FORMAT_TEXT, vec![0; 4]);
    assert_eq!(c.read_cut_text().await, caps);
    c
}

/// A client with the extension and *caps*, which wants no text unasked, as
/// TigerVNC and noVNC do.
async fn extended(addr: std::net::SocketAddr) -> Client {
    let mut c = without_caps(addr).await;
    c.send_clipboard_caps().await;
    handled(&mut c).await;
    c
}

/// Returns once the service has handled what the client sent. No text may come
/// before the update.
async fn handled(c: &mut Client) {
    c.request(false).await;
    c.read_update().await.expect("an update, and no text");
}

/// Nothing comes to the client.
async fn hears_nothing(c: &mut Client) {
    assert!(c.nothing_within(Duration::from_millis(300)).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unicode_goes_both_ways_with_the_extension() {
    let (rig, mut helper) = rig(vec![console("one")]);
    let mut c = extended(rig.addr[0]).await;
    helper.copy(JAPANESE);
    assert_eq!(c.copied_text().await, JAPANESE);
    c.copy_text(JAPANESE).await;
    assert_eq!(helper.pasted(), JAPANESE);
    // Its own text does not come back, and there is no older one any more.
    c.extended_text(ACTION_PEEK, &[]).await;
    assert_eq!(
        c.read_cut_text().await,
        CutText::Extended(ACTION_NOTIFY, vec![])
    );
    // One in many parts, unasked as some clients send it.
    let long = "\u{3042}".repeat(MAX_TEXT / 3);
    c.extended_text(ACTION_PROVIDE | FORMAT_TEXT, &provided(long.as_bytes()))
        .await;
    assert!(helper.pasted() == long);
    helper.copy(&long);
    assert!(c.copied_text().await == long);
}

/// libvncclient 0.9.15, and so Guacamole, ignores a *notify* and never asks.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_without_caps_gets_the_text_at_once() {
    let (rig, mut helper) = rig(vec![console("one")]);
    let mut c = without_caps(rig.addr[0]).await;
    for text in [JAPANESE.to_owned(), "\u{3042}".repeat(MAX_TEXT / 3)] {
        helper.copy(&text);
        let CutText::Extended(flags, body) = c.read_cut_text().await else {
            panic!("a plain text");
        };
        assert_eq!(flags, ACTION_PROVIDE | FORMAT_TEXT);
        let raw = unpack_text(&mut Zlib::new(&body)).expect("a text");
        assert!(raw == text.as_bytes());
    }
    // Its own text does not come back.
    c.extended_text(ACTION_PROVIDE | FORMAT_TEXT, &provided(JAPANESE.as_bytes()))
        .await;
    assert_eq!(helper.pasted(), JAPANESE);
    hears_nothing(&mut c).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn latin_1_without_the_extension() {
    let (rig, mut helper) = rig(vec![console("one")]);
    let mut c = client(rig.addr[0]).await;
    helper.copy("caf\u{e9}\n\u{65e5}");
    assert_eq!(
        c.read_cut_text().await,
        CutText::Plain(b"caf\xe9\n?".to_vec())
    );
    c.cut_text(b"caf\xe9\r\nau lait\n").await;
    assert_eq!(helper.pasted(), "caf\u{e9}\nau lait\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_those_who_may_send_and_get_texts() {
    let mut watch = console("watch");
    watch.view_only = true;
    let mut first = console("first");
    first.input = Policy::First;
    let (rig, mut helper) = rig(vec![watch, first]);
    let mut viewer = extended(rig.addr[0]).await;
    let mut a = extended(rig.addr[1]).await;
    let mut b = extended(rig.addr[1]).await;

    // Those without the right to operate are not even asked for their text.
    for c in [&mut viewer, &mut b] {
        c.extended_text(ACTION_NOTIFY | FORMAT_TEXT, &[]).await;
        let body = provided(b"no");
        c.extended_text(ACTION_PROVIDE | FORMAT_TEXT, &body).await;
        c.cut_text(b"no").await;
        handled(c).await;
    }
    assert!(!helper.got_a_text());

    // The other clients of the session get what one of them sends.
    a.copy_text("a").await;
    assert_eq!(helper.pasted(), "a");
    assert_eq!(b.copied_text().await, "a");
    hears_nothing(&mut a).await;
    helper.copy("session");
    assert_eq!(a.copied_text().await, "session");
    assert_eq!(b.copied_text().await, "session");
    hears_nothing(&mut viewer).await;

    // Now it is an image, or a text that is not to be monitored.
    helper.copy("");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        a.extended_text(ACTION_REQUEST | FORMAT_TEXT, &[]).await;
        // Until the service has heard of it, the client may still have the text.
        match a.read_cut_text().await {
            CutText::Extended(ACTION_NOTIFY, body) if body.is_empty() => break,
            _ => assert!(Instant::now() < deadline, "the old text is still sent"),
        }
    }
}

/// A client that moves gets nothing that was copied before, from neither
/// session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_move_leaves_the_texts_behind() {
    let mut rig = Rig::new(vec![rdp_or_console("one"), console("console")]);
    rig.read(Some(ConnectState::Active));
    let (_, on_console) = rig.show(CONSOLE, 64, 48);
    let (_, mut on_rdp) = rig.show(RDP, 64, 48);
    // The service has this text before the move: later, it would be a new one.
    let mut earlier = extended(rig.addr[0]).await;
    on_rdp.copy("before");
    assert_eq!(earlier.copied_text().await, "before");
    drop(earlier);
    rig.read(Some(ConnectState::Disconnected));

    let mut c = extended(rig.addr[0]).await;
    let mut stays = extended(rig.addr[1]).await;
    on_console.copy("console");
    assert_eq!(c.copied_text().await, "console");
    assert_eq!(stays.copied_text().await, "console");

    rig.read(Some(ConnectState::Active));
    // A key arrives there: it has moved.
    press(&mut c, &mut on_rdp, 0x61).await;
    c.extended_text(ACTION_REQUEST | FORMAT_TEXT, &[]).await;
    assert_eq!(
        c.read_cut_text().await,
        CutText::Extended(ACTION_NOTIFY, vec![])
    );
    on_console.copy("console again");
    assert_eq!(stays.copied_text().await, "console again");
    hears_nothing(&mut c).await;
    on_rdp.copy("after");
    assert_eq!(c.copied_text().await, "after");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_no_text_is_dropped_and_the_client_stays() {
    let (rig, mut helper) = rig(vec![console("one")]);
    let mut c = extended(rig.addr[0]).await;
    c.cut_text(&vec![b'a'; MAX_TEXT + 1]).await;
    let bomb = provided(&vec![b'a'; 64 * MAX_TEXT]);
    assert!(bomb.len() < MAX_TEXT);
    for body in [&bomb, &provided(&[0xff, 0xfe]), &b"no zlib".to_vec()] {
        c.extended_text(ACTION_PROVIDE | FORMAT_TEXT, body).await;
    }
    handled(&mut c).await;
    assert!(!helper.got_a_text());
    c.copy_text("a").await;
    assert_eq!(helper.pasted(), "a");
}

/// A helper that does not keep to the protocol is ended.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_text_over_the_limit_ends_the_helper() {
    let (_rig, helper) = rig(vec![console("one")]);
    helper.copy(&"a".repeat(MAX_TEXT + 1));
    let deadline = Instant::now() + Duration::from_secs(5);
    while helper.faults().is_empty() {
        assert!(Instant::now() < deadline, "the helper goes on");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ctrl_alt_del_is_asked_for_in_the_session() {
    const KEYS: [u32; 3] = [0xffe3, 0xffe9, 0xffff];
    let mut watch = console("watch");
    watch.view_only = true;
    let (rig, _helper) = rig(vec![watch, console("one")]);
    let mut viewer = client(rig.addr[0]).await;
    let mut c = client(rig.addr[1]).await;
    for key in KEYS {
        viewer.key(key, true).await;
    }
    handled(&mut viewer).await;
    assert!(rig.asked.lock().unwrap().is_empty());
    for key in KEYS {
        c.key(key, true).await;
    }
    handled(&mut c).await;
    assert_eq!(*rig.asked.lock().unwrap(), [CONSOLE]);
}
