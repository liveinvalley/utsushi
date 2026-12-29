//! The desks of the service and the helpers of their sessions together, over
//! a Windows that keeps what is down: several connections and listeners that
//! press, move between sessions and leave, helpers that die at any call, and
//! inputs that Windows refuses.
//!
//! Each half is proved. This is about what lies between them: the queue, a
//! helper that dies with messages in it, and the notes that outlive it.

use proptest::prelude::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use utsushi_ipc::input::InputMessage;
use utsushi_ipc::input::KeyCode;
use utsushi_os::helper::input::{Input, Place};
use utsushi_os::helper::keymap::Item;
use utsushi_os::helper::noted::{Noted, NotedOs};
use utsushi_os::service::desk::{Asked, Desk, Member, Policy, ToHelper};

const CONNECTIONS: u64 = 5;
const DESKS: usize = 2;
/// The listener of a connection is its number modulo this.
const POLICIES: [Policy; 3] = [Policy::Shared, Policy::Exclusive, Policy::First];

/// Two of them share an item, and one is several items in one layout.
const KEYS: [KeyCode; 6] = [
    KeyCode::Virtual(0xA2),
    KeyCode::Virtual(0xA4),
    KeyCode::Virtual(0x2E),
    KeyCode::Virtual(0x41),
    KeyCode::Character(0x61),
    KeyCode::Character(0x1_F600),
];

#[derive(Clone, Debug)]
enum Step {
    /// Opens it, or moves it from another session.
    Bind(u64, usize),
    Close(u64),
    Key(u64, usize, bool),
    Pointer(u64, u8),
    Wait(u64),
    /// The helper takes so many messages.
    Deliver(usize, usize),
    /// The helper dies at this call to Windows, or after its queue.
    Die(usize, usize),
    Retry(usize),
    /// Windows refuses the next inputs.
    Refuse(usize, usize),
    Layout(usize),
}

fn step() -> impl Strategy<Value = Step> {
    let c = 0..CONNECTIONS;
    let d = 0..DESKS;
    prop_oneof![
        3 => (c.clone(), d.clone()).prop_map(|(c, d)| Step::Bind(c, d)),
        1 => c.clone().prop_map(Step::Close),
        12 => (c.clone(), 0..KEYS.len(), any::<bool>()).prop_map(|(c, k, down)| Step::Key(c, k, down)),
        4 => (c, any::<u8>()).prop_map(|(c, b)| Step::Pointer(c, b)),
        2 => (0u64..12_000).prop_map(Step::Wait),
        6 => (d.clone(), 0usize..8).prop_map(|(d, n)| Step::Deliver(d, n)),
        1 => (d.clone(), 0usize..12).prop_map(|(d, n)| Step::Die(d, n)),
        1 => d.clone().prop_map(Step::Retry),
        1 => (d.clone(), 1usize..4).prop_map(|(d, n)| Step::Refuse(d, n)),
        1 => d.prop_map(Step::Layout),
    ]
}

/// A session of Windows with its section of notes; both outlive the helper.
#[derive(Default)]
struct Windows {
    down: Vec<Item>,
    /// Noted by a helper that died before it could press them.
    excused: Vec<Item>,
    notes: Vec<Item>,
    refuse: usize,
    other_layout: bool,
    /// The helper makes so many more calls that change something.
    dies_after: Option<usize>,
}

impl Windows {
    /// Whether the helper is still alive for this call.
    fn alive(&mut self) -> bool {
        match &mut self.dies_after {
            Some(0) => false,
            Some(n) => {
                *n -= 1;
                true
            }
            None => true,
        }
    }
}

/// Whether it was there.
fn take(items: &mut Vec<Item>, item: Item) -> bool {
    let before = items.len();
    items.retain(|i| *i != item);
    items.len() < before
}

impl NotedOs for Windows {
    fn send(&mut self, inputs: &[Input]) -> usize {
        if !self.alive() {
            return inputs.len();
        }
        if self.refuse > 0 {
            self.refuse -= 1;
            return 0;
        }
        for (item, down) in inputs.iter().filter_map(changed) {
            if down {
                assert!(self.notes.contains(&item), "{item:?} pressed, not noted");
                if !self.down.contains(&item) {
                    self.down.push(item);
                }
            } else {
                assert!(
                    take(&mut self.down, item) || take(&mut self.excused, item),
                    "{item:?} released, not pressed"
                );
            }
        }
        inputs.len()
    }

    fn note(&mut self, item: Item) -> bool {
        if self.alive() && !self.notes.contains(&item) {
            self.notes.push(item);
        }
        true
    }

    fn unnote(&mut self, item: Item) {
        if self.alive() {
            assert!(!self.down.contains(&item), "{item:?} down, not noted");
            self.notes.retain(|i| *i != item);
        }
    }

    fn notes(&self) -> Vec<Item> {
        self.notes.clone()
    }

    fn read(&mut self) {}

    fn items(&self, key: KeyCode) -> Vec<Item> {
        items(key, self.other_layout)
    }

    fn swapped(&self) -> bool {
        self.other_layout
    }

    fn scan_code(&self, _: u16) -> u16 {
        0
    }

    fn output(&self) -> Option<Place> {
        None
    }

    fn virtual_desktop(&self) -> Place {
        Place {
            left: 0,
            top: 0,
            width: 1,
            height: 1,
        }
    }
}

fn items(key: KeyCode, other_layout: bool) -> Vec<Item> {
    match key {
        KeyCode::Virtual(vk) => vec![Item::Virtual(vk.into())],
        KeyCode::Character(0x61) if other_layout => vec![Item::Virtual(0x41)],
        KeyCode::Character(c) => char::from_u32(c)
            .unwrap()
            .encode_utf16(&mut [0; 2])
            .iter()
            .map(|u| Item::Unicode(*u))
            .collect(),
        KeyCode::Scan { .. } => unreachable!("no such key here"),
    }
}

/// What an input changes, by the documented flags.
fn changed(input: &Input) -> Option<(Item, bool)> {
    match input {
        Input::Key(k) if k.flags & 4 != 0 => Some((Item::Unicode(k.scan), k.flags & 2 == 0)),
        Input::Key(k) => Some((Item::Virtual(k.vk), k.flags & 2 == 0)),
        Input::Mouse(m) => match m.flags {
            0x02 => Some((Item::Button(1), true)),
            0x04 => Some((Item::Button(1), false)),
            0x08 => Some((Item::Button(4), true)),
            0x10 => Some((Item::Button(4), false)),
            0x20 => Some((Item::Button(2), true)),
            0x40 => Some((Item::Button(2), false)),
            _ => None,
        },
    }
}

#[derive(Clone, Default)]
struct Queue(Rc<RefCell<VecDeque<InputMessage>>>);

impl ToHelper for Queue {
    fn send(&mut self, message: InputMessage) -> bool {
        self.0.borrow_mut().push_back(message);
        true
    }
}

struct Session {
    desk: Desk<Queue>,
    queue: Queue,
    noted: Noted,
    windows: Windows,
}

impl Session {
    fn new() -> Self {
        let windows = Windows::default();
        let queue = Queue::default();
        let mut desk = Desk::new();
        desk.attach(queue.clone());
        Self {
            noted: Noted::new(&windows),
            desk,
            queue,
            windows,
        }
    }

    fn deliver(&mut self, n: usize) {
        for _ in 0..n {
            let Some(m) = self.queue.0.borrow_mut().pop_front() else {
                break;
            };
            self.noted.message(&mut self.windows, &m);
        }
    }

    /// The helper dies while it works on its queue, and a new one starts.
    fn die(&mut self, calls: usize) {
        self.windows.dies_after = Some(calls);
        self.deliver(usize::MAX);
        self.windows.dies_after = None;
        let w = &mut self.windows;
        w.excused
            .extend(w.notes.iter().filter(|i| !w.down.contains(i)));
        self.desk.detach();
        self.noted = Noted::new(&self.windows);
        self.noted.retry(&mut self.windows);
        self.queue = Queue::default();
        self.desk.attach(self.queue.clone());
    }
}

/// What the clients did, without any rule of the desks.
#[derive(Default)]
struct Clients {
    at: BTreeMap<u64, usize>,
    keys: BTreeSet<(u64, usize)>,
    buttons: BTreeMap<u64, u8>,
}

impl Clients {
    fn forget(&mut self, c: u64) {
        self.at.remove(&c);
        self.keys.retain(|k| k.0 != c);
        self.buttons.remove(&c);
    }

    /// All that may be down there because somebody holds it.
    fn may_be_down(&self, d: usize) -> Vec<Item> {
        let here = |c: &u64| self.at.get(c) == Some(&d);
        let keys = self.keys.iter().filter(|k| here(&k.0));
        let mut all: Vec<Item> = keys
            .flat_map(|k| [items(KEYS[k.1], false), items(KEYS[k.1], true)].concat())
            .collect();
        for b in self.buttons.iter().filter(|b| here(b.0)).map(|b| b.1) {
            if b & 0b101 != 0 {
                all.extend([Item::Button(1), Item::Button(4)]);
            }
            if b & 0b10 != 0 {
                all.push(Item::Button(2));
            }
        }
        all
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn only_what_a_client_holds_is_down(steps in prop::collection::vec(step(), 0..120)) {
        let mut sessions: Vec<Session> = (0..DESKS).map(|_| Session::new()).collect();
        let mut clients = Clients::default();
        let mut now = 0;
        for step in steps {
            match step {
                Step::Bind(c, d) => {
                    if clients.at.get(&c) == Some(&d) {
                        continue;
                    }
                    if let Some(old) = clients.at.get(&c) {
                        sessions[*old].desk.closed(c);
                    }
                    clients.forget(c);
                    clients.at.insert(c, d);
                    let listener = c as usize % POLICIES.len();
                    let policy = POLICIES[listener];
                    sessions[d].desk.opened(c, Member { listener, policy, view_only: false });
                }
                Step::Close(c) => {
                    if let Some(d) = clients.at.get(&c) {
                        sessions[*d].desk.closed(c);
                    }
                    clients.forget(c);
                }
                Step::Key(c, k, down) => {
                    let Some(d) = clients.at.get(&c) else { continue };
                    if down {
                        clients.keys.insert((c, k));
                    } else {
                        clients.keys.remove(&(c, k));
                    }
                    let asked = sessions[*d].desk.key(c, KEYS[k], down, now);
                    prop_assert!(asked == Asked::Nothing || down && KEYS[k] == KEYS[2]);
                }
                Step::Pointer(c, buttons) => {
                    let Some(d) = clients.at.get(&c) else { continue };
                    clients.buttons.insert(c, buttons);
                    sessions[*d].desk.pointer(c, 0, 0, buttons, now);
                }
                Step::Wait(ms) => now += ms,
                Step::Deliver(d, n) => sessions[d].deliver(n),
                Step::Die(d, calls) => sessions[d].die(calls),
                Step::Retry(d) => {
                    let s = &mut sessions[d];
                    s.noted.retry(&mut s.windows);
                }
                Step::Refuse(d, n) => sessions[d].windows.refuse = n,
                Step::Layout(d) => sessions[d].windows.other_layout ^= true,
            }
            for (d, s) in sessions.iter().enumerate() {
                if s.queue.0.borrow().is_empty() && !s.noted.retry_pending() {
                    let may = clients.may_be_down(d);
                    prop_assert!(s.windows.down.iter().all(|i| may.contains(i)));
                }
            }
        }
        // Everybody leaves, and Windows takes inputs again.
        for (c, d) in &clients.at {
            sessions[*d].desk.closed(*c);
        }
        for s in &mut sessions {
            s.windows.refuse = 0;
            s.deliver(usize::MAX);
            s.noted.retry(&mut s.windows);
            prop_assert!(s.windows.down.is_empty(), "{:?}", s.windows.down);
            prop_assert!(s.windows.notes.is_empty(), "{:?}", s.windows.notes);
        }
    }
}
