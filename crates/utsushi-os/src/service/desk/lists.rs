//! The lists of a [`Desk`], and sending one message.

#[cfg(verus_only)]
use super::promises::*;
use super::*;

verus! {

/// The list says who holds what.
pub(super) open spec fn lists_held(list: Pairs<(u64, Source), ()>, v: DeskView) -> bool {
    forall|c: u64, s: Source| #[trigger]
        list.map().dom().contains((c, s)) <==> held(v, c).contains(s)
}

pub(super) fn same_source(a: Source, b: Source) -> (r: bool)
    ensures
        r <==> a == b,
{
    match (a, b) {
        (Source::Button(a), Source::Button(b)) => a == b,
        (Source::Key(a), Source::Key(b)) => same_code(a, b),
        _ => false,
    }
}

pub(super) fn same_code(a: KeyCode, b: KeyCode) -> (r: bool)
    ensures
        r <==> a == b,
{
    match (a, b) {
        (KeyCode::Scan { code: a, extended: e }, KeyCode::Scan { code: b, extended: f }) => a == b
            && e == f,
        (KeyCode::Virtual(a), KeyCode::Virtual(b)) => a == b,
        (KeyCode::Character(a), KeyCode::Character(b)) => a == b,
        _ => false,
    }
}

/// [`is_delete`].
pub(super) fn delete(key: KeyCode) -> (r: bool)
    ensures
        r == is_delete(key),
{
    match key {
        KeyCode::Virtual(vk) => vk == 0x2E,
        KeyCode::Scan { code, .. } => code == 0x53,
        _ => false,
    }
}

/// Takes away every pair of connection `c`.
pub(super) fn forget_all<T: Copy>(list: &mut Pairs<(u64, T), ()>, c: u64)
    ensures
        forall|k: (u64, T)| #[trigger]
            final(list).map().dom().contains(k) <==> old(list).map().dom().contains(k) && k.0 != c,
{
    loop
        invariant
            forall|k: (u64, T)|
                k.0 != c ==> (#[trigger] list.map().dom().contains(k) <==> old(
                    list,
                ).map().dom().contains(k)),
            forall|k: (u64, T)| #[trigger]
                list.map().dom().contains(k) ==> old(list).map().dom().contains(k),
        ensures
            forall|k: (u64, T)| #[trigger] list.map().dom().contains(k) ==> k.0 != c,
        decreases list.map().dom().len(),
    {
        let l = list.as_list();
        proof {
            lemma_map_of(l@);
        }
        let mut i: usize = 0;
        while i < l.len()
            invariant_except_break
                i <= l.len(),
                forall|j: int| 0 <= j < i ==> (#[trigger] l@[j]).0.0 != c,
            ensures
                i < l.len() ==> l@[i as int].0.0 == c,
                i >= l.len() ==> forall|j: int| 0 <= j < l.len() ==> (#[trigger] l@[j]).0.0 != c,
            decreases l.len() - i,
        {
            if l[i].0.0 == c {
                break;
            }
            i += 1;
        }
        if i >= l.len() {
            break;
        }
        proof {
            assert(keyed(l@, l@[i as int].0));
        }
        list.remove(i);
    }
}

impl<Q: ToHelper> Desk<Q> {
    /// Queues a message, and notes what is held by it.
    pub(super) fn tell(&mut self, m: InputMessage)
        requires
            old(self).lists_ok(),
        ensures
            final(self).lists_ok(),
            queued(old(self)@, seq![m], final(self)@),
            final(self)@.members == old(self)@.members,
            final(self)@.operator == old(self)@.operator,
            final(self)@.used == old(self)@.used,
            final(self).members == old(self).members,
    {
        let ghost a = self@;
        let Some(mut q) = self.helper.take() else {
            proof {
                assert(a.sent =~= Seq::empty());
            }
            return;
        };
        let r = q.send(m);
        self.helper = Some(q);
        let ghost b = self@;
        proof {
            assert(a.sent + seq![m] =~= a.sent.push(m));
            assert(seq![m].take(0) =~= Seq::empty());
            assert(a.sent + seq![m].take(0) =~= a.sent);
            assert(a.sent.push(m).drop_last() =~= a.sent);
        }
        if !r {
            self.held = Pairs::new();
            return;
        }
        proof {
            assert forall|c: u64| #[trigger]
                held(b, c) == if of(m, c) {
                    holds_next(held(a, c), m)
                } else {
                    held(a, c)
                } by {}
        }
        match m {
            InputMessage::Key { connection, key, down } => {
                self.set(connection, Source::Key(key), down);
            },
            InputMessage::Pointer { connection, buttons, .. } => {
                proof {
                    lemma_buttons(a.sent, connection);
                    lemma_mask(buttons);
                }
                self.set(connection, Source::Button(1), buttons & 1 != 0);
                self.set(connection, Source::Button(2), buttons & 2 != 0);
                self.set(connection, Source::Button(4), buttons & 4 != 0);
                proof {
                    assert forall|c: u64, s: Source| #[trigger]
                        self.held.map().dom().contains((c, s)) <==> held(b, c).contains(s) by {
                        assert(held(b, c) == if c == connection {
                            holds_next(held(a, c), m)
                        } else {
                            held(a, c)
                        });
                        assert(buttons_of(buttons).contains(s) <==> (s matches Source::Button(x)
                            && (x == 1 || x == 2 || x == 4) && buttons & x != 0));
                        if let Source::Button(x) = s {
                            if c == connection && held(a, c).contains(s) {
                                assert(held_after(a.sent, c).contains(Source::Button(x)));
                            }
                        }
                    }
                }
            },
            InputMessage::ConnectionClosed { connection } => {
                forget_all(&mut self.held, connection);
            },
            _ => {},
        }
    }

    /// `c` holds `s` from now on, or no longer.
    fn set(&mut self, c: u64, s: Source, on: bool)
        ensures
            final(self).held.map().dom() == if on {
                old(self).held.map().dom().insert((c, s))
            } else {
                old(self).held.map().dom().remove((c, s))
            },
            final(self).helper == old(self).helper,
            final(self).members == old(self).members,
            final(self).operator == old(self).operator,
            final(self).used == old(self).used,
    {
        let at = self.held_at(c, s);
        // For its being there once.
        let _ = self.held.as_list();
        proof {
            lemma_map_of(self.held.list());
        }
        if on {
            self.held.insert(at, (c, s), ());
        } else if let Some(i) = at {
            self.held.remove(i);
        }
        proof {
            assert(self.held.map().dom() =~= if on {
                old(self).held.map().dom().insert((c, s))
            } else {
                old(self).held.map().dom().remove((c, s))
            });
        }
    }

    fn held_at(&self, c: u64, s: Source) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self.held.list().len() && self.held.list()[i as int].0 == (c, s),
                None => !keyed(self.held.list(), (c, s)),
            },
    {
        let l = self.held.as_list();
        let mut i: usize = 0;
        while i < l.len()
            invariant
                i <= l.len(),
                l@ == self.held.list(),
                forall|j: int| 0 <= j < i ==> (#[trigger] l@[j]).0 != (c, s),
            decreases l.len() - i,
        {
            if l[i].0.0 == c && same_source(l[i].0.1, s) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn holds(&self, c: u64, s: Source) -> (r: bool)
        requires
            self.lists_ok(),
        ensures
            r == held(self@, c).contains(s),
    {
        let at = self.held_at(c, s);
        // For its being there once.
        let _ = self.held.as_list();
        proof {
            self.lemma_held();
        }
        at.is_some()
    }

    proof fn lemma_held(&self)
        requires
            self.lists_ok(),
            once(self.held.list()),
        ensures
            forall|c: u64, s: Source| #[trigger]
                held(self@, c).contains(s) <==> keyed(self.held.list(), (c, s)),
    {
        lemma_map_of(self.held.list());
        assert forall|c: u64, s: Source| #[trigger]
            held(self@, c).contains(s) <==> keyed(self.held.list(), (c, s)) by {
            assert(self.held.map().dom().contains((c, s)) <==> held(self@, c).contains(s));
        }
    }

    pub(super) fn holds_any(&self, c: u64) -> (r: bool)
        requires
            self.lists_ok(),
        ensures
            r == (held(self@, c) != Set::<Source>::empty()),
    {
        let l = self.held.as_list();
        proof {
            self.lemma_held();
        }
        let mut i: usize = 0;
        while i < l.len()
            invariant
                i <= l.len(),
                l@ == self.held.list(),
                forall|j: int| 0 <= j < i ==> (#[trigger] l@[j]).0.0 != c,
                forall|c: u64, s: Source| #[trigger]
                    held(self@, c).contains(s) <==> keyed(l@, (c, s)),
            decreases l.len() - i,
        {
            if l[i].0.0 == c {
                proof {
                    assert(l@[i as int].0 == (c, l@[i as int].0.1));
                    assert(keyed(l@, (c, l@[i as int].0.1)));
                    assert(held(self@, c).contains(l@[i as int].0.1));
                }
                return true;
            }
            i += 1;
        }
        proof {
            assert forall|s: Source| !#[trigger] held(self@, c).contains(s) by {
                if keyed(l@, (c, s)) {
                    let j = choose|j: int| 0 <= j < l@.len() && (#[trigger] l@[j]).0 == (c, s);
                    assert(l@[j].0.0 == c);
                }
            }
            assert(held(self@, c) =~= Set::empty());
        }
        false
    }

    /// Ctrl and Alt are held in the session, not counting what `but` holds.
    pub(super) fn ctrl_alt_without(&self, but: Option<u64>) -> (r: bool)
        requires
            self.lists_ok(),
        ensures
            r <==> ctrl_alt_without(self@, but),
    {
        let l = self.held.as_list();
        proof {
            self.lemma_held();
        }
        let (mut ctrl, mut alt) = (false, false);
        let mut i: usize = 0;
        while i < l.len()
            invariant
                i <= l.len(),
                l@ == self.held.list(),
                forall|c: u64, s: Source| #[trigger]
                    held(self@, c).contains(s) <==> keyed(l@, (c, s)),
                ctrl <==> exists|j: int| 0 <= j < i && holds_ctrl((#[trigger] l@[j]).0, but),
                alt <==> exists|j: int| 0 <= j < i && holds_alt((#[trigger] l@[j]).0, but),
            decreases l.len() - i,
        {
            let (c, s) = l[i].0;
            let counts = match but {
                Some(d) => c != d,
                None => true,
            };
            if let Source::Key(key) = s {
                if counts {
                    if let KeyCode::Virtual(vk) = key {
                        if vk == 0x11 || vk == 0xA2 || vk == 0xA3 {
                            ctrl = true;
                            proof {
                                assert(holds_ctrl(l@[i as int].0, but));
                            }
                        }
                        if vk == 0x12 || vk == 0xA4 {
                            alt = true;
                            proof {
                                assert(holds_alt(l@[i as int].0, but));
                            }
                        }
                    }
                }
            }
            i += 1;
        }
        proof {
            assert forall|c: u64, k: KeyCode|
                but != Some(c) && #[trigger] held(self@, c).contains(Source::Key(k)) implies (
            is_ctrl(k) ==> ctrl) && (is_alt(k) ==> alt) by {
                let j = choose|j: int|
                    0 <= j < l@.len() && (#[trigger] l@[j]).0 == (c, Source::Key(k));
                assert(is_ctrl(k) ==> holds_ctrl(l@[j].0, but));
                assert(is_alt(k) ==> holds_alt(l@[j].0, but));
            }
            if ctrl {
                let j = choose|j: int| 0 <= j < l@.len() && holds_ctrl((#[trigger] l@[j]).0, but);
                let (c, s) = l@[j].0;
                assert(keyed(l@, (c, s)));
                if let Source::Key(k) = s {
                    assert(held(self@, c).contains(Source::Key(k)));
                }
            }
            if alt {
                let j = choose|j: int| 0 <= j < l@.len() && holds_alt((#[trigger] l@[j]).0, but);
                let (c, s) = l@[j].0;
                assert(keyed(l@, (c, s)));
                if let Source::Key(k) = s {
                    assert(held(self@, c).contains(Source::Key(k)));
                }
            }
        }
        ctrl && alt
    }

    /// R-3: what `d` holds is released.
    pub(super) fn let_go(&mut self, d: Option<u64>)
        requires
            old(self).lists_ok(),
        ensures
            final(self).lists_ok(),
            queued(old(self)@, take_away(old(self)@, d), final(self)@),
            final(self)@.members == old(self)@.members,
            final(self)@.operator == old(self)@.operator,
            final(self)@.used == old(self)@.used,
    {
        if let Some(d) = d {
            if self.holds_any(d) {
                self.tell(InputMessage::ConnectionClosed { connection: d });
                return;
            }
        }
        proof {
            assert(self@.sent + Seq::<InputMessage>::empty() =~= self@.sent);
        }
    }

    pub(super) fn nobody(&self) -> (r: bool)
        ensures
            r <==> self@.members.dom() == Set::<u64>::empty(),
    {
        let l = self.members.as_list();
        proof {
            lemma_map_of(l@);
            if l.len() > 0 {
                assert(keyed(l@, l@[0].0));
                assert(self@.members.dom().contains(l@[0].0));
            } else {
                assert(self@.members.dom() =~= Set::empty());
            }
        }
        l.len() == 0
    }

    fn member_at(&self, c: u64) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self.members.list().len() && self.members.list()[i as int].0 == c,
                None => !keyed(self.members.list(), c),
            },
    {
        let l = self.members.as_list();
        let mut i: usize = 0;
        while i < l.len()
            invariant
                i <= l.len(),
                l@ == self.members.list(),
                forall|j: int| 0 <= j < i ==> (#[trigger] l@[j]).0 != c,
            decreases l.len() - i,
        {
            if l[i].0 == c {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn member(&self, c: u64) -> (r: Option<Member>)
        ensures
            r == if self@.members.dom().contains(c) {
                Some(self@.members[c])
            } else {
                None
            },
    {
        let at = self.member_at(c);
        let l = self.members.as_list();
        proof {
            lemma_map_of(l@);
        }
        match at {
            Some(i) => {
                proof {
                    assert(keyed(l@, l@[i as int].0));
                }
                Some(l[i].1)
            },
            None => None,
        }
    }

    /// The connection of this listener that has been connected longest.
    pub(super) fn first_of(&self, listener: usize) -> (r: Option<u64>)
        ensures
            match r {
                Some(d) => is_first(self@, d) && self@.members[d].listener == listener,
                None => forall|d: u64| #[trigger]
                    self@.members.dom().contains(d) ==> self@.members[d].listener != listener,
            },
    {
        let l = self.members.as_list();
        proof {
            lemma_map_of(l@);
        }
        let mut first: Option<u64> = None;
        let mut i: usize = 0;
        while i < l.len()
            invariant
                i <= l.len(),
                l@ == self.members.list(),
                once(l@),
                match first {
                    Some(d) => (exists|j: int|
                        0 <= j < i && (#[trigger] l@[j]).0 == d && l@[j].1.listener == listener)
                        && forall|j: int|
                        0 <= j < i && (#[trigger] l@[j]).1.listener == listener ==> d <= l@[j].0,
                    None => forall|j: int| 0 <= j < i ==> (#[trigger] l@[j]).1.listener != listener,
                },
            decreases l.len() - i,
        {
            let (c, m) = l[i];
            if m.listener == listener {
                proof {
                    assert(l@[i as int].0 == c && l@[i as int].1.listener == listener);
                }
                first =
                match first {
                    Some(d) if d <= c => Some(d),
                    _ => Some(c),
                };
            }
            i += 1;
        }
        proof {
            let v = self@;
            assert forall|d: u64| #[trigger] v.members.dom().contains(d) implies exists|j: int|
                0 <= j < l@.len() && (#[trigger] l@[j]).0 == d && l@[j].1 == v.members[d] by {
                let j = choose|j: int| 0 <= j < l@.len() && (#[trigger] l@[j]).0 == d;
                assert(l@[j].1 == v.members[d]);
            }
            if let Some(d) = first {
                let j = choose|j: int|
                    0 <= j < l@.len() && (#[trigger] l@[j]).0 == d && l@[j].1.listener == listener;
                assert(keyed(l@, d));
                assert(v.members.dom().contains(d) && v.members[d] == l@[j].1);
                assert forall|e: u64| #[trigger] same_listener(v, d, e) implies d <= e by {}
            }
        }
        first
    }

    fn operator_at(&self, listener: usize) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self.operator.list().len() && self.operator.list()[i as int].0
                    == listener,
                None => !keyed(self.operator.list(), listener),
            },
    {
        let l = self.operator.as_list();
        let mut i: usize = 0;
        while i < l.len()
            invariant
                i <= l.len(),
                l@ == self.operator.list(),
                forall|j: int| 0 <= j < i ==> (#[trigger] l@[j]).0 != listener,
            decreases l.len() - i,
        {
            if l[i].0 == listener {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn operator_of(&self, listener: usize) -> (r: Option<(u64, Millis)>)
        ensures
            r == if self@.operator.dom().contains(listener) {
                Some(self@.operator[listener])
            } else {
                None
            },
    {
        let at = self.operator_at(listener);
        let l = self.operator.as_list();
        proof {
            lemma_map_of(l@);
        }
        match at {
            Some(i) => {
                proof {
                    assert(keyed(l@, l@[i as int].0));
                }
                Some(l[i].1)
            },
            None => None,
        }
    }

    /// [`loser`].
    pub(super) fn loser_of(&self, c: u64) -> (r: Option<u64>)
        requires
            self@.members.dom().contains(c),
        ensures
            r == loser(self@, c),
    {
        let m = self.member(c)?;
        match m.policy {
            Policy::Exclusive => match self.operator_of(m.listener) {
                Some((d, _)) if d != c => Some(d),
                _ => None,
            },
            _ => None,
        }
    }

    /// [`operated`].
    pub(super) fn claim(&mut self, c: u64, now: Millis)
        requires
            old(self).lists_ok(),
            old(self)@.members.dom().contains(c),
        ensures
            final(self).lists_ok(),
            final(self)@ == (DeskView { operator: operated(old(self)@, c, now), ..old(self)@ }),
    {
        if let Some(m) = self.member(c) {
            if let Policy::Exclusive = m.policy {
                let at = self.operator_at(m.listener);
                self.operator.insert(at, m.listener, (c, now));
                proof {
                    assert forall|d: u64| #[trigger] held(self@, d) == held(old(self)@, d) by {}
                }
            }
        }
    }

    pub(super) fn used_at(&self, c: u64, key: KeyCode) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self.used.list().len() && self.used.list()[i as int].0 == (c, key),
                None => !keyed(self.used.list(), (c, key)),
            },
            r is Some <==> self@.used.contains((c, key)),
    {
        let l = self.used.as_list();
        proof {
            lemma_map_of(l@);
        }
        let mut i: usize = 0;
        while i < l.len()
            invariant
                i <= l.len(),
                l@ == self.used.list(),
                forall|j: int| 0 <= j < i ==> (#[trigger] l@[j]).0 != (c, key),
                forall|k: (u64, KeyCode)| #[trigger]
                    self.used.map().dom().contains(k) <==> keyed(l@, k),
            decreases l.len() - i,
        {
            if l[i].0.0 == c && same_code(l[i].0.1, key) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn unuse(&mut self, c: u64, key: KeyCode)
        requires
            old(self).lists_ok(),
        ensures
            final(self).lists_ok(),
            final(self)@ == (DeskView { used: old(self)@.used.remove((c, key)), ..old(self)@ }),
    {
        if let Some(i) = self.used_at(c, key) {
            self.used.remove(i);
        }
        proof {
            assert(self@.used =~= old(self)@.used.remove((c, key)));
            assert forall|d: u64| #[trigger] held(self@, d) == held(old(self)@, d) by {}
        }
    }

    /// `c` is bound here from now on.
    pub(super) fn bind(&mut self, c: u64, m: Member)
        requires
            old(self).lists_ok(),
        ensures
            final(self).lists_ok(),
            final(self)@ == (DeskView { members: old(self)@.members.insert(c, m), ..old(self)@ }),
    {
        let at = self.member_at(c);
        self.members.insert(at, c, m);
        proof {
            assert forall|d: u64| #[trigger] held(self@, d) == held(old(self)@, d) by {}
        }
    }

    pub(super) fn mark_used(&mut self, c: u64, key: KeyCode)
        requires
            old(self).lists_ok(),
        ensures
            final(self).lists_ok(),
            final(self)@ == (DeskView { used: old(self)@.used.insert((c, key)), ..old(self)@ }),
    {
        let at = self.used_at(c, key);
        self.used.insert(at, (c, key), ());
        proof {
            assert(self@.used =~= old(self)@.used.insert((c, key)));
            assert forall|d: u64| #[trigger] held(self@, d) == held(old(self)@, d) by {}
        }
    }

    /// `c` is no longer bound here. The last one stops the capture.
    pub(super) fn unbind(&mut self, c: u64)
        requires
            old(self).lists_ok(),
            forall|l: usize| #[trigger]
                old(self)@.operator.dom().contains(l) ==> old(self)@.members.dom().contains(
                    old(self)@.operator[l].0,
                ) && old(self)@.members[old(self)@.operator[l].0].listener == l,
        ensures
            final(self).lists_ok(),
            final(self)@.members == old(self)@.members.remove(c),
            final(self)@.operator == old(self)@.operator.restrict(
                old(self)@.operator.dom().filter(|l: usize| old(self)@.operator[l].0 != c),
            ),
            final(self)@.used == old(self)@.used,
            queued(
                old(self)@,
                if old(self)@.members.dom().contains(c) && old(self)@.members.remove(c).dom()
                    == Set::<u64>::empty() {
                    seq![InputMessage::StopCapture]
                } else {
                    seq![]
                },
                final(self)@,
            ),
    {
        let ghost a = self@;
        proof {
            assert(a.sent + Seq::<InputMessage>::empty() =~= a.sent);
        }
        let place = self.member_at(c);
        let members = self.members.as_list();
        proof {
            lemma_map_of(members@);
        }
        if let Some(i) = place {
            let listener = members[i].1.listener;
            proof {
                assert(keyed(members@, c));
                assert(a.members[c].listener == listener);
            }
            let at = self.operator_at(listener);
            let operators = self.operator.as_list();
            proof {
                lemma_map_of(operators@);
            }
            if let Some(k) = at {
                proof {
                    assert(keyed(operators@, listener));
                    assert(a.operator[listener] == operators@[k as int].1);
                }
                if operators[k].1.0 == c {
                    self.operator.remove(k);
                }
            }
            let ghost kept = a.operator.restrict(
                a.operator.dom().filter(|l: usize| a.operator[l].0 != c),
            );
            proof {
                assert forall|l: usize| #[trigger]
                    a.operator.dom().contains(l) && a.operator[l].0 == c implies l == listener by {}
                assert(self@.operator =~= kept);
            }
            self.members.remove(i);
            proof {
                assert forall|d: u64| #[trigger] held(self@, d) == held(a, d) by {}
            }
            if self.nobody() {
                self.tell(InputMessage::StopCapture);
            }
        }
        proof {
            let kept = a.operator.restrict(
                a.operator.dom().filter(|l: usize| a.operator[l].0 != c),
            );
            assert(self@.members =~= a.members.remove(c));
            assert(self@.operator =~= kept);
        }
    }
}

pub(super) open spec fn holds_ctrl(k: (u64, Source), but: Option<u64>) -> bool {
    but != Some(k.0) && (k.1 matches Source::Key(key) && is_ctrl(key))
}

pub(super) open spec fn holds_alt(k: (u64, Source), but: Option<u64>) -> bool {
    but != Some(k.0) && (k.1 matches Source::Key(key) && is_alt(key))
}

} // verus!
