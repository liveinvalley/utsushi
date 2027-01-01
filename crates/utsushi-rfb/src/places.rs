//! P-1 to P-4: who gets a place on a listener.
//!
//! A listener has `max_clients` places for clients that have authenticated, and
//! next to them [`PENDING`] places for connections that have not yet. Nothing
//! here waits, reads a clock or touches a socket: the server tells what
//! happened, and is told whom to let in and whom to close.
//!
//! - P-1: a connection that has not authenticated never takes or frees a place
//!   of a client.
//! - P-2: while a place for a client is free, a new connection is let in.
//! - P-3: at most [`PENDING`] connections are pending, and at most
//!   [`PENDING_PER_SOURCE`] of one source that is not trusted.
//! - P-4: a pending connection is closed for a new one only if it is the oldest
//!   of the new one's source, which has [`PENDING_PER_SOURCE`] pending, or the
//!   oldest of all, which are [`PENDING`].
//!
//! The callers are not checked by Verus. No method asks anything of them but
//! `wf`, which every value has.

use vstd::prelude::*;

/// Connections of one listener that have not authenticated.
#[verus_verify]
pub const PENDING: usize = 64;

/// Of these, the connections of one source that is not trusted.
#[verus_verify]
pub const PENDING_PER_SOURCE: usize = 8;

/// What [`Places::arrive`] decides for a new connection.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// Every place for a client is taken: it is closed at once.
    Refused,
    /// It may start its handshake, once `evicted` is told to close.
    Admitted { evicted: Option<u64> },
}

/// A connection that has not authenticated.
#[verus_verify]
#[derive(Clone, Copy, Debug)]
pub struct Pending {
    pub id: u64,
    /// Its source. `None`: a trusted one, which has no limit of its own.
    pub group: Option<u128>,
}

/// The places of one listener.
#[verus_verify]
#[derive(Debug)]
pub struct Places {
    max_clients: usize,
    clients: usize,
    /// In the order they came, the oldest first.
    pending: Vec<Pending>,
}

verus! {

pub struct PlacesView {
    pub max_clients: nat,
    /// The connections that have authenticated.
    pub clients: nat,
    /// Those that have not, the oldest first.
    pub pending: Seq<Pending>,
}

/// One call.
pub enum PlacesCall {
    Arrive { id: u64, group: Option<u128>, answer: Arrival },
    /// `admitted`: the answer was `true`.
    Authenticated { id: u64, admitted: bool },
    PendingLeft { id: u64 },
    ClientLeft,
}

pub open spec fn of_group(p: Pending, g: u128) -> bool {
    p.group == Some(g)
}

/// How many of `s` are of the source `g`.
pub open spec fn count(s: Seq<Pending>, g: u128) -> nat
    decreases s.len(),
{
    if s.len() == 0 {
        0
    } else {
        count(s.drop_last(), g) + if of_group(s.last(), g) {
            1nat
        } else {
            0nat
        }
    }
}

/// `s[at]` is the oldest of the source `g`.
pub open spec fn oldest_of(s: Seq<Pending>, g: u128, at: int) -> bool {
    &&& 0 <= at < s.len()
    &&& of_group(s[at], g)
    &&& forall|j: int| 0 <= j < at ==> !of_group(#[trigger] s[j], g)
}

/// `s[at]` is the oldest with the id.
pub open spec fn oldest_with(s: Seq<Pending>, id: u64, at: int) -> bool {
    &&& 0 <= at < s.len()
    &&& s[at].id == id
    &&& forall|j: int| 0 <= j < at ==> (#[trigger] s[j]).id != id
}

pub open spec fn is_pending(s: Seq<Pending>, id: u64) -> bool {
    exists|at: int| 0 <= at < s.len() && (#[trigger] s[at]).id == id
}

/// P-4: the only reasons to close `s[at]` for a new connection of `group`.
pub open spec fn makes_room(s: Seq<Pending>, group: Option<u128>, at: int) -> bool {
    ||| group is Some && count(s, group->0) >= PENDING_PER_SOURCE && oldest_of(s, group->0, at)
    ||| {
        &&& s.len() >= PENDING && at == 0
        &&& group is Some ==> count(s, group->0) < PENDING_PER_SOURCE
    }
}

/// `s` without the oldest entry with the id, if there is one.
pub open spec fn without(s: Seq<Pending>, id: u64, r: Seq<Pending>) -> bool {
    &&& !is_pending(s, id) ==> r == s
    &&& forall|at: int| oldest_with(s, id, at) ==> r == #[trigger] s.remove(at)
}

/// What each call does.
pub open spec fn places_step(a: PlacesView, call: PlacesCall, b: PlacesView) -> bool {
    &&& b.max_clients == a.max_clients
    &&& match call {
        PlacesCall::Arrive { id, group, answer } => {
            let new = Pending { id, group };
            // P-1
            &&& b.clients == a.clients
            // P-2
            &&& answer is Refused <==> a.clients >= a.max_clients
            &&& match answer {
                Arrival::Refused => b.pending == a.pending,
                Arrival::Admitted { evicted: None } => {
                    &&& b.pending == a.pending.push(new)
                    &&& a.pending.len() < PENDING
                    &&& group is Some ==> count(a.pending, group->0) < PENDING_PER_SOURCE
                },
                // P-4
                Arrival::Admitted { evicted: Some(e) } => exists|at: int|
                    {
                        &&& 0 <= at < a.pending.len()
                        &&& makes_room(a.pending, group, at)
                        &&& a.pending[at].id == e
                        &&& b.pending == #[trigger] a.pending.remove(at).push(new)
                    },
            }
        },
        PlacesCall::Authenticated { id, admitted } => {
            &&& without(a.pending, id, b.pending)
            &&& admitted <==> is_pending(a.pending, id) && a.clients < a.max_clients
            &&& b.clients == a.clients + if admitted {
                1nat
            } else {
                0nat
            }
        },
        PlacesCall::PendingLeft { id } => {
            // P-1
            &&& b.clients == a.clients
            &&& without(a.pending, id, b.pending)
        },
        PlacesCall::ClientLeft => {
            &&& b.pending == a.pending
            &&& b.clients == if a.clients > 0 {
                (a.clients - 1) as nat
            } else {
                0nat
            }
        },
    }
}

/// P-3, and that the clients have places.
pub open spec fn within_limits(v: PlacesView) -> bool {
    &&& v.clients <= v.max_clients
    &&& v.pending.len() <= PENDING
    &&& forall|g: u128| #[trigger] count(v.pending, g) <= PENDING_PER_SOURCE
}

/// `states[i]` is the state before `calls[i]`.
pub open spec fn places_run(states: Seq<PlacesView>, calls: Seq<PlacesCall>) -> bool {
    &&& states.len() == calls.len() + 1
    &&& forall|i: int| 0 <= i < calls.len() ==> #[trigger] places_step(states[i], calls[i], states[i + 1])
}

/// What a call is about: a connection that has not authenticated, and stays so.
pub open spec fn of_pending(call: PlacesCall) -> bool {
    call is Arrive || call is PendingLeft
}

/// P-1: whatever connections that have not authenticated do, the clients are the
/// same ones.
pub proof fn p1_clients_keep_their_places(states: Seq<PlacesView>, calls: Seq<PlacesCall>, k: int)
    requires
        places_run(states, calls),
        0 <= k <= calls.len(),
        forall|i: int| 0 <= i < k ==> of_pending(#[trigger] calls[i]),
    ensures
        states[k].clients == states[0].clients,
        states[k].max_clients == states[0].max_clients,
    decreases k,
{
    if k > 0 {
        p1_clients_keep_their_places(states, calls, k - 1);
        assert(places_step(states[k - 1], calls[k - 1], states[k - 1 + 1]));
        assert(of_pending(calls[k - 1]));
    }
}

/// P-2: while a place for a client is free, a new connection is let in.
pub proof fn p2_a_new_connection_is_let_in(a: PlacesView, call: PlacesCall, b: PlacesView)
    requires
        places_step(a, call, b),
        call is Arrive,
        a.clients < a.max_clients,
    ensures
        call->Arrive_answer is Admitted,
{
}

/// P-3: the limits hold after every call.
pub proof fn p3_limits(states: Seq<PlacesView>, calls: Seq<PlacesCall>, k: int)
    requires
        places_run(states, calls),
        within_limits(states[0]),
        0 <= k <= calls.len(),
    ensures
        within_limits(states[k]),
    decreases k,
{
    if k > 0 {
        p3_limits(states, calls, k - 1);
        assert(places_step(states[k - 1], calls[k - 1], states[k - 1 + 1]));
        lemma_step_keeps_limits(states[k - 1], calls[k - 1], states[k]);
    }
}

/// P-4: a pending connection is closed for a new one only if it is the oldest of
/// the new one's source, of which as many as may be are pending, or the oldest of
/// all, with every place taken. With P-3: the newer ones of its source are
/// `PENDING_PER_SOURCE - 1`, or the newer ones of all are `PENDING - 1`, of which
/// no source that is not trusted has more than `PENDING_PER_SOURCE`.
pub proof fn p4_closed_only_to_make_room(a: PlacesView, call: PlacesCall, b: PlacesView, e: u64)
    requires
        places_step(a, call, b),
        within_limits(a),
        call matches PlacesCall::Arrive { answer: Arrival::Admitted { evicted: Some(x) }, .. } && x == e,
    ensures
        exists|at: int|
            {
                &&& 0 <= at < a.pending.len()
                &&& (#[trigger] a.pending[at]).id == e
                &&& {
                    ||| {
                        &&& call->Arrive_group is Some
                        &&& oldest_of(a.pending, call->Arrive_group->0, at)
                        &&& count(a.pending, call->Arrive_group->0) == PENDING_PER_SOURCE
                    }
                    ||| at == 0 && a.pending.len() == PENDING
                }
            },
{
    let group = call->Arrive_group;
    let new = Pending { id: call->Arrive_id, group };
    let at = choose|at: int|
        {
            &&& 0 <= at < a.pending.len()
            &&& makes_room(a.pending, group, at)
            &&& a.pending[at].id == e
            &&& b.pending == #[trigger] a.pending.remove(at).push(new)
        };
    assert(a.pending[at].id == e);
}

proof fn lemma_count_push(s: Seq<Pending>, p: Pending, g: u128)
    ensures
        count(s.push(p), g) == count(s, g) + if of_group(p, g) {
            1nat
        } else {
            0nat
        },
{
    assert(s.push(p).drop_last() =~= s);
}

proof fn lemma_count_remove(s: Seq<Pending>, at: int, g: u128)
    requires
        0 <= at < s.len(),
    ensures
        count(s, g) == count(s.remove(at), g) + if of_group(s[at], g) {
            1nat
        } else {
            0nat
        },
    decreases s.len(),
{
    if at == s.len() - 1 {
        assert(s.remove(at) =~= s.drop_last());
    } else {
        lemma_count_remove(s.drop_last(), at, g);
        assert(s.remove(at).drop_last() =~= s.drop_last().remove(at));
        assert(s.remove(at).last() == s.last());
    }
}

proof fn lemma_without_keeps_limits(a: Seq<Pending>, id: u64, b: Seq<Pending>)
    requires
        without(a, id, b),
        a.len() <= PENDING,
        forall|g: u128| #[trigger] count(a, g) <= PENDING_PER_SOURCE,
    ensures
        b.len() <= PENDING,
        forall|g: u128| #[trigger] count(b, g) <= PENDING_PER_SOURCE,
{
    if is_pending(a, id) {
        let at = lemma_oldest_with(a, id);
        assert(b == a.remove(at));
        assert forall|g: u128| #[trigger] count(b, g) <= PENDING_PER_SOURCE by {
            lemma_count_remove(a, at, g);
            assert(count(a, g) <= PENDING_PER_SOURCE);
        }
    }
}

/// If an entry has the id, one of them is the oldest.
proof fn lemma_oldest_with(s: Seq<Pending>, id: u64) -> (at: int)
    requires
        is_pending(s, id),
    ensures
        oldest_with(s, id, at),
    decreases s.len(),
{
    let some = choose|at: int| 0 <= at < s.len() && (#[trigger] s[at]).id == id;
    if is_pending(s.drop_last(), id) {
        let at = lemma_oldest_with(s.drop_last(), id);
        assert(s.drop_last()[at] == s[at]);
        assert forall|j: int| 0 <= j < at implies (#[trigger] s[j]).id != id by {
            assert(s.drop_last()[j] == s[j]);
        }
        at
    } else {
        assert forall|j: int| 0 <= j < s.len() - 1 implies (#[trigger] s[j]).id != id by {
            if s[j].id == id {
                assert(s.drop_last()[j].id == id);
            }
        }
        s.len() - 1
    }
}

proof fn lemma_step_keeps_limits(a: PlacesView, call: PlacesCall, b: PlacesView)
    requires
        places_step(a, call, b),
        within_limits(a),
    ensures
        within_limits(b),
{
    match call {
        PlacesCall::Arrive { id, group, answer } => {
            let new = Pending { id, group };
            match answer {
                Arrival::Refused => {},
                Arrival::Admitted { evicted: None } => {
                    assert forall|g: u128| #[trigger] count(b.pending, g) <= PENDING_PER_SOURCE by {
                        lemma_count_push(a.pending, new, g);
                        assert(count(a.pending, g) <= PENDING_PER_SOURCE);
                    }
                },
                Arrival::Admitted { evicted: Some(e) } => {
                    let at = choose|at: int|
                        {
                            &&& 0 <= at < a.pending.len()
                            &&& makes_room(a.pending, group, at)
                            &&& a.pending[at].id == e
                            &&& b.pending == #[trigger] a.pending.remove(at).push(new)
                        };
                    let less = a.pending.remove(at);
                    assert forall|g: u128| #[trigger] count(b.pending, g) <= PENDING_PER_SOURCE by {
                        lemma_count_remove(a.pending, at, g);
                        lemma_count_push(less, new, g);
                        assert(count(a.pending, g) <= PENDING_PER_SOURCE);
                        if of_group(new, g) && !of_group(a.pending[at], g) {
                            // Not the oldest of the new one's source, so the oldest of
                            // all: the source had room.
                            assert(group == Some(g));
                            assert(!oldest_of(a.pending, g, at));
                        }
                    }
                },
            }
        },
        PlacesCall::Authenticated { id, admitted } => {
            lemma_without_keeps_limits(a.pending, id, b.pending);
        },
        PlacesCall::PendingLeft { id } => {
            lemma_without_keeps_limits(a.pending, id, b.pending);
        },
        PlacesCall::ClientLeft => {},
    }
}

impl View for Places {
    type V = PlacesView;

    closed spec fn view(&self) -> PlacesView {
        PlacesView {
            max_clients: self.max_clients as nat,
            clients: self.clients as nat,
            pending: self.pending@,
        }
    }
}

impl Places {
    /// Every value has it: the fields are private, [`Self::new`] establishes it,
    /// and every method keeps it.
    pub closed spec fn wf(&self) -> bool {
        within_limits(self@)
    }

    pub fn new(max_clients: usize) -> (r: Self)
        ensures
            r.wf(),
            r@.max_clients == max_clients,
            r@.clients == 0,
            r@.pending.len() == 0,
    {
        let r = Places { max_clients, clients: 0, pending: Vec::new() };
        proof {
            assert forall|g: u128| #[trigger] count(r@.pending, g) <= PENDING_PER_SOURCE by {
                assert(count(r@.pending, g) == 0);
            }
        }
        r
    }

    /// How many are pending of the source `g`, and where its oldest is.
    fn of_source(&self, g: u128) -> (r: (usize, usize))
        ensures
            r.0 == count(self.pending@, g),
            r.0 > 0 ==> oldest_of(self.pending@, g, r.1 as int),
    {
        let mut n: usize = 0;
        let mut first: usize = 0;
        let mut i: usize = 0;
        proof { assert(self.pending@.take(0) =~= Seq::<Pending>::empty()); }
        while i < self.pending.len()
            invariant
                i <= self.pending@.len(),
                n <= i,
                n == count(self.pending@.take(i as int), g),
                n > 0 ==> oldest_of(self.pending@, g, first as int) && first < i,
                n == 0 ==> forall|j: int| 0 <= j < i ==> !of_group(#[trigger] self.pending@[j], g),
            decreases self.pending@.len() - i,
        {
            let p = self.pending[i];
            proof {
                assert(self.pending@.take(i + 1) =~= self.pending@.take(i as int).push(p));
                lemma_count_push(self.pending@.take(i as int), p, g);
            }
            let same = match p.group {
                Some(x) => x == g,
                None => false,
            };
            if same {
                if n == 0 {
                    first = i;
                }
                n += 1;
            }
            i += 1;
        }
        proof { assert(self.pending@.take(i as int) =~= self.pending@); }
        (n, first)
    }

    /// Where the oldest entry with the id is.
    fn find(&self, id: u64) -> (r: Option<usize>)
        ensures
            r is None ==> !is_pending(self.pending@, id),
            r is Some ==> oldest_with(self.pending@, id, r->0 as int),
    {
        let mut i: usize = 0;
        while i < self.pending.len()
            invariant
                i <= self.pending@.len(),
                forall|j: int| 0 <= j < i ==> (#[trigger] self.pending@[j]).id != id,
            decreases self.pending@.len() - i,
        {
            if self.pending[i].id == id {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Takes out the oldest entry with the id. `true`: there was one.
    fn take_out(&mut self, id: u64) -> (r: bool)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).max_clients == old(self).max_clients,
            final(self).clients == old(self).clients,
            r == is_pending(old(self).pending@, id),
            without(old(self).pending@, id, final(self).pending@),
    {
        let ghost before = self.pending@;
        let r = match self.find(id) {
            Some(at) => {
                self.pending.remove(at);
                proof {
                    assert(before[at as int].id == id);
                    assert forall|other: int| oldest_with(before, id, other) implies self.pending@
                        == #[trigger] before.remove(other) by {
                        if other < at {
                            assert(before[other].id == id);
                        }
                        if at < other {
                            assert(before[at as int].id == id);
                        }
                    }
                }
                true
            },
            None => false,
        };
        proof { lemma_without_keeps_limits(before, id, self.pending@); }
        r
    }

    /// A connection was accepted. `group`: its source, or `None` for a trusted
    /// one.
    pub fn arrive(&mut self, id: u64, group: Option<u128>) -> (r: Arrival)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            places_step(old(self)@, PlacesCall::Arrive { id, group, answer: r }, final(self)@),
    {
        if self.clients >= self.max_clients {
            return Arrival::Refused;
        }
        let ghost before = self@;
        let mut evict: Option<usize> = None;
        if let Some(g) = group {
            let (n, first) = self.of_source(g);
            if n >= PENDING_PER_SOURCE {
                evict = Some(first);
            }
        }
        if evict.is_none() && self.pending.len() >= PENDING {
            evict = Some(0);
        }
        let new = Pending { id, group };
        let r = match evict {
            Some(at) => {
                let closed = self.pending.remove(at);
                self.pending.push(new);
                proof {
                    assert(makes_room(before.pending, group, at as int));
                    assert(self@.pending == before.pending.remove(at as int).push(new));
                }
                Arrival::Admitted { evicted: Some(closed.id) }
            },
            None => {
                self.pending.push(new);
                Arrival::Admitted { evicted: None }
            },
        };
        proof {
            assert(places_step(before, PlacesCall::Arrive { id, group, answer: r }, self@));
            lemma_step_keeps_limits(before, PlacesCall::Arrive { id, group, answer: r }, self@);
        }
        r
    }

    /// The connection has passed its handshake. `true`: it is a client now, until
    /// [`Self::client_left`]. `false`: it is to be closed, since it was closed for
    /// a new one meanwhile, or the places for clients have been taken.
    pub fn authenticated(&mut self, id: u64) -> (r: bool)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            places_step(old(self)@, PlacesCall::Authenticated { id, admitted: r }, final(self)@),
    {
        if !self.take_out(id) || self.clients >= self.max_clients {
            return false;
        }
        self.clients += 1;
        true
    }

    /// A connection ended before it had authenticated. Nothing happens if it was
    /// closed for a new one before.
    pub fn pending_left(&mut self, id: u64)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            places_step(old(self)@, PlacesCall::PendingLeft { id }, final(self)@),
    {
        self.take_out(id);
    }

    /// A connection for which [`Self::authenticated`] gave `true` ended.
    pub fn client_left(&mut self)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            places_step(old(self)@, PlacesCall::ClientLeft, final(self)@),
    {
        if self.clients > 0 {
            self.clients -= 1;
        }
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    fn admitted(places: &mut Places, id: u64, group: Option<u128>) -> Option<u64> {
        match places.arrive(id, group) {
            Arrival::Admitted { evicted } => evicted,
            Arrival::Refused => panic!("refused: {id}"),
        }
    }

    #[test]
    fn one_source_closes_only_its_own() {
        let mut places = Places::new(2);
        assert_eq!(admitted(&mut places, 0, Some(7)), None);
        for id in 1..=PENDING_PER_SOURCE as u64 {
            assert_eq!(admitted(&mut places, id, Some(1)), None);
        }
        // However many more it opens, the other source keeps its place: each
        // closes the oldest of its own, in the order they came.
        for id in 100..300 {
            let oldest = if id < 100 + PENDING_PER_SOURCE as u64 {
                id - 99
            } else {
                id - 8
            };
            assert_eq!(admitted(&mut places, id, Some(1)), Some(oldest));
        }
        assert!(places.authenticated(0));
    }

    #[test]
    fn many_sources_close_the_oldest() {
        let mut places = Places::new(2);
        for id in 0..PENDING as u64 {
            assert_eq!(admitted(&mut places, id, Some(u128::from(id))), None);
        }
        assert_eq!(admitted(&mut places, 1000, Some(1000)), Some(0));
        assert_eq!(admitted(&mut places, 1001, None), Some(1));
    }

    #[test]
    fn a_trusted_source_has_no_limit_of_its_own() {
        let mut places = Places::new(2);
        for id in 0..PENDING as u64 {
            assert_eq!(admitted(&mut places, id, None), None);
        }
        assert_eq!(admitted(&mut places, 1000, None), Some(0));
    }

    #[test]
    fn pending_connections_take_no_place_of_a_client() {
        let mut places = Places::new(2);
        for id in 0..500 {
            admitted(&mut places, id, Some(u128::from(id % 50)));
        }
        assert!(places.authenticated(499));
        assert!(places.authenticated(498));
        // Full: the next one is refused before its handshake, and one that was
        // in its handshake after it.
        assert!(!places.authenticated(497));
        assert_eq!(places.arrive(1000, None), Arrival::Refused);
        places.client_left();
        admitted(&mut places, 1001, None);
        assert!(places.authenticated(1001));
    }

    #[test]
    fn a_closed_connection_does_not_become_a_client() {
        let mut places = Places::new(2);
        for id in 0..=PENDING_PER_SOURCE as u64 {
            admitted(&mut places, id, Some(1));
        }
        assert!(!places.authenticated(0));
        places.pending_left(0);
        assert!(places.authenticated(1));
    }
}
