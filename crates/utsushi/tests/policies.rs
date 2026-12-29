//! P4 stage 3: `view_only`, `input`, `shared_flag` and `keysym_overrides` of the
//! configuration, through the listeners of the service. The rules themselves are
//! proved in `utsushi-os`; this shows that each value reaches them.

mod support;

use std::time::{Duration, Instant};

use utsushi::config::{Listener, SharedFlag};
use utsushi_ipc::input::{InputMessage, KeyCode};
use utsushi_os::service::desk::Policy;
use utsushi_rfb::keys::Override;
use utsushi_session::binding::Rebind;
use utsushi_session::select::Selector;

use support::PASSWORD;
use support::client::{Client, Refused};
use support::helper::FakeHelper;
use support::rig::*;

const SHIFT: u32 = 0xffe1;

/// Both listeners show the console.
fn two(change: impl Fn(&mut Listener)) -> Vec<Listener> {
    let mut one = listener("one", &[Selector::Console], Rebind::Follow);
    change(&mut one);
    let other = listener("other", &[Selector::Console], Rebind::Follow);
    vec![one, other]
}

/// The console has a helper.
fn rig(listeners: Vec<Listener>) -> (Rig, FakeHelper) {
    let mut rig = Rig::new(listeners);
    rig.read(None);
    let (_, helper) = rig.show(CONSOLE, 64, 48);
    (rig, helper)
}

/// Returns once the service has handled what the client sent.
async fn handled(c: &mut Client) {
    c.request(false).await;
    c.read_update().await.unwrap();
}

/// Presses a key that must not reach the helper.
async fn press_in_vain(c: &mut Client, helper: &mut FakeHelper, keysym: u32) {
    helper.rest();
    c.key(keysym, true).await;
    c.key(keysym, false).await;
    c.pointer(1, 1, 1).await;
    c.pointer(1, 1, 0).await;
    handled(c).await;
    assert_eq!(helper.rest(), []);
}

fn released(connection: u64) -> InputMessage {
    InputMessage::ConnectionClosed { connection }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn view_only_clients_see_and_send_nothing() {
    let (rig, mut helper) = rig(two(|l| l.view_only = true));
    let mut viewer = client(rig.addr[0]).await;
    // Alone, it is what the helper captures for.
    assert_eq!(helper.next(), InputMessage::StartCapture);
    follows(&mut viewer, &mut helper).await;
    press_in_vain(&mut viewer, &mut helper, 0x61).await;
    let mut other = client(rig.addr[1]).await;
    press(&mut other, &mut helper, 0x61).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_shared_all_operate_at_once() {
    let (rig, mut helper) = rig(two(|l| l.input = Policy::Shared));
    let mut a = client(rig.addr[0]).await;
    let mut b = client(rig.addr[0]).await;
    let id_a = press(&mut a, &mut helper, SHIFT).await;
    let id_b = press(&mut b, &mut helper, SHIFT).await;
    assert_ne!(id_a, id_b);
}

/// A client hangs with a key down. The other one gets nowhere for 10 s; then it
/// takes over, and the key is released first. The real clock, so this test takes
/// that long.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_exclusive_a_client_that_hangs_loses_the_right() {
    let (rig, mut helper) = rig(two(|l| l.input = Policy::Exclusive));
    let mut a = client(rig.addr[0]).await;
    let mut b = client(rig.addr[0]).await;
    let mut other = client(rig.addr[1]).await;
    let sent = Instant::now();
    let id_a = press(&mut a, &mut helper, SHIFT).await;
    let pressed = Instant::now();
    // Longer than the 2 s of a client that holds nothing.
    while sent.elapsed() < Duration::from_secs(9) {
        press_in_vain(&mut b, &mut helper, 0x62).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // A listener does not affect another one.
    press(&mut other, &mut helper, 0x63).await;
    tokio::time::sleep(Duration::from_millis(10_050).saturating_sub(pressed.elapsed())).await;
    b.key(0x62, true).await;
    assert_eq!(helper.next(), released(id_a));
    let InputMessage::Key { connection, .. } = helper.next() else {
        panic!("no key");
    };
    assert_ne!(connection, id_a);
    press_in_vain(&mut a, &mut helper, 0x61).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_first_the_oldest_operates_until_it_leaves() {
    let (rig, mut helper) = rig(two(|l| l.input = Policy::First));
    let mut a = client(rig.addr[0]).await;
    let mut b = client(rig.addr[0]).await;
    press_in_vain(&mut b, &mut helper, 0x62).await;
    let id_a = press(&mut a, &mut helper, SHIFT).await;
    drop(a);
    assert_eq!(helper.next(), released(id_a));
    press(&mut b, &mut helper, 0x62).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn always_shared_closes_and_refuses_nobody() {
    let (rig, mut helper) = rig(two(|l| l.shared_flag = SharedFlag::AlwaysShared));
    let mut a = client(rig.addr[0]).await;
    let mut b = Client::connect_exclusive(rig.addr[0], PASSWORD)
        .await
        .unwrap();
    press(&mut a, &mut helper, 0x61).await;
    press(&mut b, &mut helper, 0x62).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn honor_closes_the_other_clients_of_the_listener() {
    let (rig, mut helper) = rig(two(|l| l.shared_flag = SharedFlag::Honor));
    let mut a = client(rig.addr[0]).await;
    let mut other = client(rig.addr[1]).await;
    let id_a = press(&mut a, &mut helper, SHIFT).await;
    // One that shares closes nobody.
    let mut b = client(rig.addr[0]).await;
    press(&mut a, &mut helper, 0x61).await;

    let mut c = Client::connect_exclusive(rig.addr[0], PASSWORD)
        .await
        .unwrap();
    assert!(a.closed().await && b.closed().await);
    assert_eq!(helper.next(), released(id_a));
    press(&mut c, &mut helper, 0x63).await;
    press(&mut other, &mut helper, 0x64).await;
    // Whoever comes later may share again.
    let mut d = client(rig.addr[0]).await;
    press(&mut d, &mut helper, 0x65).await;
    press(&mut c, &mut helper, 0x66).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refuse_exclusive_keeps_those_who_are_there() {
    let (rig, mut helper) = rig(two(|l| l.shared_flag = SharedFlag::RefuseExclusive));
    let _other = client(rig.addr[1]).await;
    // Nobody is on this listener.
    let mut a = client(rig.addr[0]).await;
    let refused = Client::connect_exclusive(rig.addr[0], PASSWORD).await;
    assert!(matches!(refused, Err(Refused::Closed)));
    let mut b = client(rig.addr[0]).await;
    press(&mut a, &mut helper, 0x61).await;
    press(&mut b, &mut helper, 0x62).await;
    drop((a, b));
    // The service sees a moment later that they are gone.
    for _ in 0..200 {
        if Client::connect_exclusive(rig.addr[0], PASSWORD)
            .await
            .is_ok()
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("refused although nobody is connected");
}

/// Guacamole's repeats of a key that switches something, and an entry of the
/// table.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_overrides_and_the_debounce_of_the_listener_count() {
    let key = KeyCode::Virtual(0x19);
    let (rig, mut helper) = rig(two(|l| {
        l.keysym_overrides = vec![Override {
            keysym: 0xff2a,
            key,
            repeat: false,
        }];
        l.debounce = 60_000;
    }));
    let mut a = client(rig.addr[0]).await;
    assert_eq!(helper.next(), InputMessage::StartCapture);
    for down in [true, true, false, true, false] {
        a.key(0xff2a, down).await;
    }
    handled(&mut a).await;
    let got: Vec<_> = helper
        .rest()
        .into_iter()
        .map(|m| match m {
            InputMessage::Key { key, down, .. } => (key, down),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(got, [(key, true), (key, false)]);
    // The other listener has no such entry, and the key has no other meaning.
    let mut other = client(rig.addr[1]).await;
    other.key(0xff2a, true).await;
    handled(&mut other).await;
    assert_eq!(helper.rest(), []);
}
