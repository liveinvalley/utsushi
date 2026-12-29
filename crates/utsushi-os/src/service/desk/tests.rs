//! Each rule of a desk once, with the messages that its helper gets. That they
//! hold in every order is proved.

use super::*;
use InputMessage::{ConnectionClosed, Pointer, StartCapture, StopCapture};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Default)]
struct Queue {
    sent: Rc<RefCell<Vec<InputMessage>>>,
    /// So many more are taken, then the queue is closed.
    room: Option<usize>,
    closed: bool,
}

impl ToHelper for Queue {
    fn send(&mut self, message: InputMessage) -> bool {
        self.closed |= self.room == Some(0);
        if self.closed {
            return false;
        }
        self.room = self.room.map(|n| n - 1);
        self.sent.borrow_mut().push(message);
        true
    }
}

struct Test {
    desk: Desk<Queue>,
    sent: Rc<RefCell<Vec<InputMessage>>>,
}

impl Test {
    fn new(policy: Policy, members: &[u64]) -> Self {
        let mut t = Self {
            desk: Desk::new(),
            sent: Rc::default(),
        };
        t.attach();
        for c in members {
            t.desk.opened(*c, member(policy));
        }
        assert_eq!(t.sent.take(), [StartCapture]);
        t
    }

    fn attach(&mut self) {
        let queue = Queue::default();
        self.sent = queue.sent.clone();
        self.desk.attach(queue);
    }

    fn key(&mut self, c: u64, key: KeyCode, down: bool, now: Millis) -> Vec<InputMessage> {
        assert_eq!(self.desk.key(c, key, down, now), Asked::Nothing);
        self.sent.take()
    }
}

fn member(policy: Policy) -> Member {
    Member {
        listener: 0,
        policy,
        view_only: false,
    }
}

const A: KeyCode = KeyCode::Virtual(0x41);
const CTRL: KeyCode = KeyCode::Virtual(0xA2);
const ALT: KeyCode = KeyCode::Virtual(0xA4);
const ALT_GR: KeyCode = KeyCode::Virtual(0xA5);
const DELETE: KeyCode = KeyCode::Virtual(0x2E);

fn key(connection: u64, key: KeyCode, down: bool) -> InputMessage {
    InputMessage::Key {
        connection,
        key,
        down,
    }
}

fn closed(connection: u64) -> InputMessage {
    ConnectionClosed { connection }
}

#[test]
fn shared_clients_all_operate_and_a_viewer_does_not() {
    let mut t = Test::new(Policy::Shared, &[1, 2]);
    let viewer = Member {
        view_only: true,
        listener: 1,
        ..member(Policy::Shared)
    };
    t.desk.opened(3, viewer);
    assert_eq!(t.key(1, A, true, 0), [key(1, A, true)]);
    assert_eq!(t.key(2, A, true, 0), [key(2, A, true)]);
    assert_eq!(t.key(3, A, true, 0), []);
    t.desk.pointer(3, 1, 1, 1, 0);
    assert_eq!(t.sent.take(), []);
    // A release without a press is not sent; a repeat is.
    assert_eq!(t.key(1, CTRL, false, 0), []);
    assert_eq!(t.key(1, A, true, 0), [key(1, A, true)]);
    // Nobody who is not bound here operates it.
    assert_eq!(t.key(9, A, true, 0), []);
}

#[test]
fn exclusive_goes_to_the_next_after_a_pause() {
    let mut t = Test::new(Policy::Exclusive, &[1, 2]);
    assert_eq!(t.key(1, A, true, 0), [key(1, A, true)]);
    assert_eq!(t.key(1, A, false, 100), [key(1, A, false)]);
    assert!(t.key(2, A, true, 100 + IDLE - 1).is_empty());
    assert_eq!(t.key(2, A, true, 100 + IDLE), [key(2, A, true)]);
    // It holds a key and hangs: longer, and then the key is released first.
    let from = 100 + IDLE;
    assert!(t.key(1, A, true, from + IDLE_HOLDING - 1).is_empty());
    t.desk.pointer(1, 5, 6, 0, from + IDLE_HOLDING);
    let moved = Pointer {
        connection: 1,
        x: 5,
        y: 6,
        buttons: 0,
    };
    assert_eq!(t.sent.take(), [closed(2), moved]);
    // A client that leaves gives the right up at once.
    t.desk.closed(1);
    assert_eq!(t.key(2, A, true, from + IDLE_HOLDING), [key(2, A, true)]);
}

#[test]
fn first_is_the_oldest_also_when_an_older_one_moves_here() {
    let mut t = Test::new(Policy::First, &[5, 7]);
    assert!(t.key(7, A, true, 0).is_empty());
    t.key(5, A, true, 0);
    t.desk.opened(3, member(Policy::First));
    assert_eq!(t.sent.take(), [closed(5)]);
    assert!(t.key(5, A, true, 0).is_empty());
    t.desk.closed(3);
    assert_eq!(t.key(5, A, true, 0), [key(5, A, true)]);
}

#[test]
fn listeners_do_not_affect_each_other() {
    let mut t = Test::new(Policy::Exclusive, &[1]);
    let other = Member {
        listener: 1,
        ..member(Policy::First)
    };
    t.desk.opened(2, other);
    t.key(1, A, true, 0);
    assert_eq!(t.key(2, A, true, 0), [key(2, A, true)]);
    assert_eq!(t.key(1, A, false, 0), [key(1, A, false)]);
}

#[test]
fn ctrl_alt_del_is_asked_once_and_delete_does_not_reach_the_helper() {
    let mut t = Test::new(Policy::Shared, &[1, 2]);
    // Ctrl and Alt may be held by two clients.
    t.key(1, CTRL, true, 0);
    t.key(2, ALT, true, 0);
    assert_eq!(t.desk.key(1, DELETE, true, 0), Asked::CtrlAltDel);
    assert_eq!(t.key(1, DELETE, true, 0), [], "the repeat");
    assert_eq!(t.key(1, DELETE, false, 0), []);
    assert_eq!(t.desk.key(1, DELETE, true, 0), Asked::CtrlAltDel);
    t.key(1, DELETE, false, 0);
    // With AltGr it is no such thing.
    t.key(2, ALT, false, 0);
    t.key(2, ALT_GR, true, 0);
    assert_eq!(t.key(1, DELETE, true, 0), [key(1, DELETE, true)]);
    // Held before Alt, so it stays an ordinary key.
    t.key(2, ALT, true, 0);
    assert_eq!(t.key(1, DELETE, true, 0), [key(1, DELETE, true)]);
}

#[test]
fn a_new_helper_is_told_to_capture_and_not_of_old_releases() {
    let mut t = Test::new(Policy::Shared, &[1]);
    t.key(1, CTRL, true, 0);
    t.desk.detach();
    assert_eq!(t.key(1, A, true, 0), []);
    t.attach();
    assert_eq!(t.sent.take(), [StartCapture]);
    // The notes of the dead helper have released it.
    assert_eq!(t.key(1, CTRL, false, 0), []);
    t.desk.closed(1);
    assert_eq!(t.sent.take(), [StopCapture]);
}

#[test]
fn nothing_is_held_once_the_queue_is_closed() {
    let mut desk = Desk::new();
    let queue = Queue {
        room: Some(3),
        ..Queue::default()
    };
    let sent = queue.sent.clone();
    desk.attach(queue);
    desk.opened(1, member(Policy::Shared));
    desk.key(1, CTRL, true, 0);
    desk.key(1, ALT, true, 0);
    desk.key(1, A, true, 0);
    assert_eq!(sent.borrow().len(), 3);
    // Ctrl and Alt must not seem held for ever.
    assert_eq!(desk.key(1, DELETE, true, 0), Asked::Nothing);
}

#[test]
fn a_connection_that_no_longer_sees_the_session_lets_go_and_stays() {
    let mut t = Test::new(Policy::Shared, &[1]);
    t.key(1, A, true, 0);
    t.desk.release(1);
    assert_eq!(t.sent.take(), [closed(1)]);
    t.desk.release(1);
    assert_eq!(t.sent.take(), []);
    assert_eq!(t.key(1, A, true, 0), [key(1, A, true)]);
}
