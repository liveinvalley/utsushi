//! What each call of [`Desk`] promises keeps [`desk_ok`].

use super::*;

verus! {

pub(super) open spec fn held_from(s: Set<Source>, ms: Seq<InputMessage>, c: u64) -> Set<Source>
    decreases ms.len(),
{
    if ms.len() == 0 {
        s
    } else {
        let b = held_from(s, ms.drop_last(), c);
        if of(ms.last(), c) {
            holds_next(b, ms.last())
        } else {
            b
        }
    }
}

pub(super) open spec fn cap_from(s: bool, ms: Seq<InputMessage>) -> bool
    decreases ms.len(),
{
    if ms.len() == 0 {
        s
    } else {
        match ms.last() {
            InputMessage::StartCapture => true,
            InputMessage::StopCapture => false,
            _ => cap_from(s, ms.drop_last()),
        }
    }
}

pub(super) proof fn lemma_from(sent: Seq<InputMessage>, ms: Seq<InputMessage>, c: u64)
    ensures
        held_after(sent + ms, c) == held_from(held_after(sent, c), ms, c),
        capturing(sent + ms) == cap_from(capturing(sent), ms),
    decreases ms.len(),
{
    if ms.len() == 0 {
        assert(sent + ms =~= sent);
    } else {
        assert((sent + ms).drop_last() =~= sent + ms.drop_last());
        lemma_from(sent, ms.drop_last(), c);
    }
}

pub(super) proof fn lemma_queued(a: DeskView, ms: Seq<InputMessage>, b: DeskView)
    requires
        queued(a, ms, b),
    ensures
        forall|c: u64| #[trigger]
            held(b, c) == if b.open {
                held_from(held(a, c), ms, c)
            } else {
                Set::empty()
            },
        b.open ==> a.open && capturing(b.sent) == cap_from(capturing(a.sent), ms),
{
    assert forall|c: u64| #[trigger]
        held(b, c) == if b.open {
            held_from(held(a, c), ms, c)
        } else {
            Set::empty()
        } by {
        lemma_from(a.sent, ms, c);
    }
    lemma_from(a.sent, ms, 0);
}

pub(super) proof fn lemma_two(
    s: Set<Source>,
    f: Seq<InputMessage>,
    m: Seq<InputMessage>,
    c: u64,
    k: bool,
)
    requires
        f.len() <= 1,
        m.len() <= 1,
    ensures
        held_from(s, f + m, c) == held_from(held_from(s, f, c), m, c),
        cap_from(k, f + m) == cap_from(cap_from(k, f), m),
{
    reveal_with_fuel(held_from, 2);
    reveal_with_fuel(cap_from, 2);
    if m.len() == 0 {
        assert(f + m =~= f);
    } else {
        assert((f + m).drop_last() =~= f);
        assert(m.drop_last() =~= Seq::empty());
        assert((f + m).last() == m.last());
    }
}

pub(super) proof fn lemma_one(s: Set<Source>, m: Seq<InputMessage>, c: u64, k: bool)
    requires
        m.len() <= 1,
    ensures
        m.len() == 0 ==> held_from(s, m, c) == s && cap_from(k, m) == k,
        m.len() == 1 ==> held_from(s, m, c) == (if of(m[0], c) {
            holds_next(s, m[0])
        } else {
            s
        }) && cap_from(k, m) == match m[0] {
            InputMessage::StartCapture => true,
            InputMessage::StopCapture => false,
            _ => k,
        },
{
    reveal_with_fuel(held_from, 2);
    reveal_with_fuel(cap_from, 2);
}

/// What is held and captured after `f` and `m`.
pub(super) proof fn lemma_step(a: DeskView, f: Seq<InputMessage>, m: Seq<InputMessage>, b: DeskView)
    requires
        queued(a, f + m, b),
        f.len() <= 1,
        m.len() <= 1,
    ensures
        forall|c: u64| #[trigger]
            held(b, c) == if !b.open {
                Set::empty()
            } else {
                let s = if f.len() == 1 && of(f[0], c) {
                    holds_next(held(a, c), f[0])
                } else {
                    held(a, c)
                };
                if m.len() == 1 && of(m[0], c) {
                    holds_next(s, m[0])
                } else {
                    s
                }
            },
        b.open ==> a.open && capturing(b.sent) == {
            let k = if f.len() == 1 {
                match f[0] {
                    InputMessage::StartCapture => true,
                    InputMessage::StopCapture => false,
                    _ => capturing(a.sent),
                }
            } else {
                capturing(a.sent)
            };
            if m.len() == 1 {
                match m[0] {
                    InputMessage::StartCapture => true,
                    InputMessage::StopCapture => false,
                    _ => k,
                }
            } else {
                k
            }
        },
{
    lemma_queued(a, f + m, b);
    assert forall|c: u64| #[trigger]
        held(b, c) == if !b.open {
            Set::empty()
        } else {
            let s = if f.len() == 1 && of(f[0], c) {
                holds_next(held(a, c), f[0])
            } else {
                held(a, c)
            };
            if m.len() == 1 && of(m[0], c) {
                holds_next(s, m[0])
            } else {
                s
            }
        } by {
        lemma_two(held(a, c), f, m, c, true);
        lemma_one(held(a, c), f, c, true);
        lemma_one(held_from(held(a, c), f, c), m, c, true);
    }
    let k = capturing(a.sent);
    lemma_two(Set::empty(), f, m, 0, k);
    lemma_one(Set::empty(), f, 0, k);
    lemma_one(Set::empty(), m, 0, cap_from(k, f));
}

pub(super) proof fn lemma_operate(
    a: DeskView,
    c: u64,
    now: Millis,
    m: Seq<InputMessage>,
    b: DeskView,
)
    requires
        desk_ok(a),
        may_operate(a, c, now),
        m.len() <= 1,
        m.len() == 1 ==> of(m[0], c),
        b.members == a.members,
        b.operator == operated(a, c, now),
        queued(a, take_away(a, loser(a, c)) + m, b),
    ensures
        b.open ==> (capturing(b.sent) <==> b.members.dom() != Set::<u64>::empty()),
        forall|d: u64| #[trigger]
            held(b, d) != Set::<Source>::empty() ==> b.members.dom().contains(d)
                && !b.members[d].view_only && (b.members[d].policy is First ==> is_first(b, d)) && (
            b.members[d].policy is Exclusive ==> b.operator.dom().contains(b.members[d].listener)
                && b.operator[b.members[d].listener].0 == d),
        forall|l: usize| #[trigger]
            b.operator.dom().contains(l) ==> b.members.dom().contains(b.operator[l].0)
                && b.members[b.operator[l].0].listener == l,
        forall|x: u64, d: u64| #[trigger] same_listener(b, x, d) ==> b.members[x] == b.members[d],
{
    let f = take_away(a, loser(a, c));
    lemma_step(a, f, m, b);
    assert forall|x: u64, d: u64| #[trigger] same_listener(b, x, d) implies b.members[x]
        == b.members[d] by {
        assert(same_listener(a, x, d));
    }
    assert forall|d: u64| #[trigger]
        held(b, d) != Set::<Source>::empty() implies b.members.dom().contains(d)
        && !b.members[d].view_only && (b.members[d].policy is First ==> is_first(b, d)) && (
    b.members[d].policy is Exclusive ==> b.operator.dom().contains(b.members[d].listener)
        && b.operator[b.members[d].listener].0 == d) by {
        if d != c {
            assert(held(a, d) != Set::<Source>::empty());
            if a.members[d].policy is Exclusive && a.members[d].listener == a.members[c].listener {
                assert(same_listener(a, c, d));
                assert(loser(a, c) == Some(d));
                assert(f[0] == InputMessage::ConnectionClosed { connection: d });
            }
        }
        if b.members[d].policy is First {
            assert(is_first(a, d));
            assert forall|x: u64| #[trigger] same_listener(b, d, x) implies d <= x by {
                assert(same_listener(a, d, x));
            }
        }
    }
}

pub(super) proof fn promise_key(
    a: DeskView,
    c: u64,
    key: KeyCode,
    down: bool,
    now: Millis,
    b: DeskView,
    r: Asked,
)
    requires
        desk_ok(a),
        after_key(a, c, key, down, now, b, r),
    ensures
        desk_ok(b),
{
    if may_operate(a, c, now) {
        let f = take_away(a, loser(a, c));
        let mid = DeskView { sent: a.sent + f, ..a };
        let (m, used, w) = key_plan(mid, c, key, down);
        lemma_operate(a, c, now, m, b);
        lemma_step(a, f, m, b);
        if a.open {
            assert(f + Seq::<InputMessage>::empty() =~= f);
            lemma_step(a, f, Seq::empty(), mid);
        }
        assert forall|d: u64, k: KeyCode| #[trigger]
            b.used.contains((d, k)) implies b.members.dom().contains(d) && !held(b, d).contains(
            Source::Key(k),
        ) by {
            if (d, k) != (c, key) {
                assert(a.used.contains((d, k)));
            }
        }
    } else {
        assert forall|d: u64| held(b, d) == held(a, d) by {}
        assert forall|x: u64, d: u64| #[trigger] same_listener(b, x, d) implies b.members[x]
            == b.members[d] by {
            assert(same_listener(a, x, d));
        }
        assert forall|d: u64| #[trigger]
            held(b, d) != Set::<Source>::empty() implies b.members.dom().contains(d) && (
        b.members[d].policy is First ==> is_first(b, d)) by {
            assert(held(a, d) != Set::<Source>::empty());
            if b.members[d].policy is First {
                assert(is_first(a, d));
                assert forall|x: u64| #[trigger] same_listener(b, d, x) implies d <= x by {
                    assert(same_listener(a, d, x));
                }
            }
        }
        assert forall|d: u64, k: KeyCode| #[trigger]
            b.used.contains((d, k)) implies b.members.dom().contains(d) && !held(b, d).contains(
            Source::Key(k),
        ) by {
            assert(a.used.contains((d, k)));
        }
    }
}

pub(super) proof fn promise_pointer(
    a: DeskView,
    c: u64,
    x: u16,
    y: u16,
    buttons: u8,
    now: Millis,
    b: DeskView,
)
    requires
        desk_ok(a),
        after_pointer(a, c, x, y, buttons, now, b),
    ensures
        desk_ok(b),
{
    if may_operate(a, c, now) {
        let f = take_away(a, loser(a, c));
        let m = seq![InputMessage::Pointer { connection: c, x, y, buttons }];
        assert(f.push(m[0]) =~= f + m);
        lemma_operate(a, c, now, m, b);
        lemma_step(a, f, m, b);
        assert forall|d: u64, k: KeyCode| #[trigger]
            b.used.contains((d, k)) implies b.members.dom().contains(d) && !held(b, d).contains(
            Source::Key(k),
        ) by {
            assert(a.used.contains((d, k)));
        }
    }
}

pub(super) proof fn promise_release(a: DeskView, c: u64, leaves: bool, b: DeskView)
    requires
        desk_ok(a),
        after_release(a, c, leaves, b),
    ensures
        desk_ok(b),
        held(b, c) == Set::<Source>::empty(),
        leaves ==> !b.members.dom().contains(c),
{
    let f = take_away(a, Some(c));
    let m = if leaves && a.members.dom().contains(c) && b.members.dom() == Set::<u64>::empty() {
        seq![InputMessage::StopCapture]
    } else {
        seq![]
    };
    lemma_step(a, f, m, b);
    if !a.members.dom().contains(c) {
        assert(a.members.remove(c) =~= a.members);
    } else {
        assert(a.members.dom().contains(c));
        assert(a.members.dom() != Set::<u64>::empty());
    }
    assert forall|x: u64, d: u64| #[trigger] same_listener(b, x, d) implies b.members[x]
        == b.members[d] by {
        assert(same_listener(a, x, d));
    }
    assert forall|d: u64| #[trigger]
        held(b, d) != Set::<Source>::empty() implies b.members.dom().contains(d)
        && !b.members[d].view_only && (b.members[d].policy is First ==> is_first(b, d)) && (
    b.members[d].policy is Exclusive ==> b.operator.dom().contains(b.members[d].listener)
        && b.operator[b.members[d].listener].0 == d) by {
        assert(d != c && held(a, d) != Set::<Source>::empty());
        if b.members[d].policy is First {
            assert(is_first(a, d));
            assert forall|x: u64| #[trigger] same_listener(b, d, x) implies d <= x by {
                assert(same_listener(a, d, x));
            }
        }
    }
    assert forall|d: u64, k: KeyCode| #[trigger]
        b.used.contains((d, k)) implies b.members.dom().contains(d) && !held(b, d).contains(
        Source::Key(k),
    ) by {
        assert(a.used.contains((d, k)));
    }
}

pub(super) proof fn promise_opened(a: DeskView, c: u64, n: Member, b: DeskView)
    requires
        desk_ok(a),
        !a.members.dom().contains(c),
        after_opened(a, c, n, b),
        forall|d: u64| #[trigger]
            a.members.dom().contains(d) && a.members[d].listener == n.listener ==> a.members[d]
                == n,
    ensures
        desk_ok(b),
{
    let o = overtaken(a, c, n);
    let f = take_away(a, o);
    let m = if a.members.dom() == Set::<u64>::empty() {
        seq![InputMessage::StartCapture]
    } else {
        seq![]
    };
    lemma_step(a, f, m, b);
    assert(b.members.dom().contains(c));
    assert forall|x: u64, d: u64| #[trigger] same_listener(b, x, d) implies b.members[x]
        == b.members[d] by {
        if x != c && d != c {
            assert(same_listener(a, x, d));
        }
    }
    assert forall|d: u64| #[trigger]
        held(b, d) != Set::<Source>::empty() implies b.members.dom().contains(d)
        && !b.members[d].view_only && (b.members[d].policy is First ==> is_first(b, d)) && (
    b.members[d].policy is Exclusive ==> b.operator.dom().contains(b.members[d].listener)
        && b.operator[b.members[d].listener].0 == d) by {
        assert(held(a, d) != Set::<Source>::empty());
        if b.members[d].policy is First {
            assert(is_first(a, d));
            if n.listener == a.members[d].listener && c < d {
                assert(a.members[d] == n);
                assert(o is Some);
                let e = o->0;
                assert(is_first(a, e) && a.members[e].listener == n.listener);
                assert(same_listener(a, d, e) && same_listener(a, e, d));
                assert(e == d);
                assert(f[0] == InputMessage::ConnectionClosed { connection: d });
            }
            assert forall|x: u64| #[trigger] same_listener(b, d, x) implies d <= x by {
                if x != c {
                    assert(same_listener(a, d, x));
                }
            }
        }
    }
    assert forall|d: u64, k: KeyCode| #[trigger]
        b.used.contains((d, k)) implies b.members.dom().contains(d) && !held(b, d).contains(
        Source::Key(k),
    ) by {
        assert(a.used.contains((d, k)));
    }
}

pub(super) proof fn promise_attach(a: DeskView, open: bool, b: DeskView)
    requires
        desk_ok(a),
        b.members == a.members,
        b.operator == a.operator,
        b.used == a.used,
        queued(
            DeskView { sent: Seq::empty(), open, ..a },
            if a.members.dom() == Set::<u64>::empty() {
                seq![]
            } else {
                seq![InputMessage::StartCapture]
            },
            b,
        ),
    ensures
        desk_ok(b),
        forall|c: u64| #[trigger] held(b, c) == Set::<Source>::empty(),
{
    let z = DeskView { sent: Seq::empty(), open, ..a };
    let m = if a.members.dom() == Set::<u64>::empty() {
        seq![]
    } else {
        seq![InputMessage::StartCapture]
    };
    assert(Seq::<InputMessage>::empty() + m =~= m);
    lemma_step(z, Seq::empty(), m, b);
    assert forall|x: u64, d: u64| #[trigger] same_listener(b, x, d) implies b.members[x]
        == b.members[d] by {
        assert(same_listener(a, x, d));
    }
    assert forall|d: u64, k: KeyCode| #[trigger]
        b.used.contains((d, k)) implies b.members.dom().contains(d) by {
        assert(a.used.contains((d, k)));
    }
}

pub(super) proof fn promise_detach(a: DeskView, b: DeskView)
    requires
        desk_ok(a),
        b == (DeskView { sent: Seq::empty(), open: false, ..a }),
    ensures
        desk_ok(b),
{
    promise_attach(a, false, b);
}

pub(super) proof fn lemma_nobody(v: DeskView)
    requires
        v.sent.len() == 0,
    ensures
        forall|c: u64| #[trigger] held(v, c) == Set::<Source>::empty(),
{
}

/// One message after others.
pub(super) proof fn lemma_then(
    a: DeskView,
    f: Seq<InputMessage>,
    b: DeskView,
    m: Seq<InputMessage>,
    c: DeskView,
)
    requires
        queued(a, f, b),
        queued(b, m, c),
    ensures
        queued(a, f + m, c),
{
    if a.open {
        if b.open {
            assert((a.sent + f) + m =~= a.sent + (f + m));
            if !c.open {
                let n = choose|n: int| 0 <= n < m.len() && c.sent == b.sent + #[trigger] m.take(n);
                assert((f + m).take(f.len() + n) =~= f + m.take(n));
                assert(c.sent =~= a.sent + (f + m).take(f.len() + n));
            }
        } else {
            let n = choose|n: int| 0 <= n < f.len() && b.sent == a.sent + #[trigger] f.take(n);
            assert((f + m).take(n) =~= f.take(n));
        }
    }
}

/// There is only one that [`overtaken`] can choose. `oldest`: the first one of
/// the listener.
pub(super) proof fn lemma_overtaken(a: DeskView, c: u64, m: Member, oldest: Option<u64>)
    requires
        match oldest {
            Some(d) => is_first(a, d) && a.members[d].listener == m.listener,
            None => forall|d: u64| #[trigger]
                a.members.dom().contains(d) ==> a.members[d].listener != m.listener,
        },
    ensures
        overtaken(a, c, m) == if m.policy is First && oldest is Some && c < oldest->0 {
            oldest
        } else {
            None
        },
{
    assert forall|e: u64| #[trigger]
        is_first(a, e) && a.members[e].listener == m.listener implies oldest == Some(e) by {
        assert(a.members.dom().contains(e));
        let d = oldest->0;
        assert(same_listener(a, d, e) && same_listener(a, e, d));
    }
}

/// Ctrl and Alt are held, not counting what `but` holds.
pub(super) open spec fn ctrl_alt_without(v: DeskView, but: Option<u64>) -> bool {
    &&& exists|c: u64, k: KeyCode|
        but != Some(c) && #[trigger] held(v, c).contains(Source::Key(k)) && is_ctrl(k)
    &&& exists|c: u64, k: KeyCode|
        but != Some(c) && #[trigger] held(v, c).contains(Source::Key(k)) && is_alt(k)
}

/// What is held once `loses` has let go.
pub(super) proof fn lemma_mid(a: DeskView, loses: Option<u64>)
    ensures
        ({
            let mid = DeskView { sent: a.sent + take_away(a, loses), ..a };
            &&& forall|d: u64| #[trigger]
                held(mid, d) == if loses == Some(d) {
                    Set::empty()
                } else {
                    held(a, d)
                }
            &&& ctrl_alt(mid) == ctrl_alt_without(a, loses)
        }),
{
    let f = take_away(a, loses);
    let mid = DeskView { sent: a.sent + f, ..a };
    if a.open {
        assert(f + Seq::<InputMessage>::empty() =~= f);
        lemma_step(a, f, Seq::empty(), mid);
    }
    assert forall|d: u64| #[trigger]
        held(mid, d) == if loses == Some(d) {
            Set::empty()
        } else {
            held(a, d)
        } by {}
    if ctrl_alt(mid) {
        let (c, k) = choose|c: u64, k: KeyCode| #[trigger]
            held(mid, c).contains(Source::Key(k)) && is_ctrl(k);
        let (d, l) = choose|c: u64, k: KeyCode| #[trigger]
            held(mid, c).contains(Source::Key(k)) && is_alt(k);
        assert(held(a, c).contains(Source::Key(k)) && held(a, d).contains(Source::Key(l)));
    }
    if ctrl_alt_without(a, loses) {
        let (c, k) = choose|c: u64, k: KeyCode|
            loses != Some(c) && #[trigger] held(a, c).contains(Source::Key(k)) && is_ctrl(k);
        let (d, l) = choose|c: u64, k: KeyCode|
            loses != Some(c) && #[trigger] held(a, c).contains(Source::Key(k)) && is_alt(k);
        assert(held(mid, c).contains(Source::Key(k)) && held(mid, d).contains(Source::Key(l)));
    }
}

/// [`after_release`], said element by element.
pub(super) proof fn lemma_released(
    a: DeskView,
    c: u64,
    leaves: bool,
    b: DeskView,
    m: Seq<InputMessage>,
)
    requires
        forall|k: (u64, KeyCode)| #[trigger] b.used.contains(k) <==> a.used.contains(k) && k.0 != c,
        b.members == if leaves {
            a.members.remove(c)
        } else {
            a.members
        },
        leaves ==> forall|l: usize| #[trigger]
            b.operator.dom().contains(l) <==> a.operator.dom().contains(l) && a.operator[l].0 != c,
        leaves ==> forall|l: usize| #[trigger]
            b.operator.dom().contains(l) ==> b.operator[l] == a.operator[l],
        !leaves ==> b.operator == a.operator,
        m == if leaves && a.members.dom().contains(c) && a.members.remove(c).dom() == Set::<
            u64,
        >::empty() {
            seq![InputMessage::StopCapture]
        } else {
            seq![]
        },
        queued(a, take_away(a, Some(c)) + m, b),
    ensures
        after_release(a, c, leaves, b),
{
    // For whatever closure says it: Verus takes that of `after_release` for
    // another one than one that is written here.
    assert forall|p: spec_fn((u64, KeyCode)) -> bool|
        (forall|k: (u64, KeyCode)| #[trigger] p(k) <==> k.0 != c) implies #[trigger] a.used.filter(
        p,
    ) == b.used by {
        assert(b.used =~= a.used.filter(p));
    }
    if leaves {
        assert forall|p: spec_fn(usize) -> bool|
            (forall|l: usize| #[trigger]
                p(l) <==> a.operator[l].0 != c) implies a.operator.restrict(
            #[trigger] a.operator.dom().filter(p),
        ) == b.operator by {
            assert(b.operator =~= a.operator.restrict(a.operator.dom().filter(p)));
        }
    }
}

} // verus!
