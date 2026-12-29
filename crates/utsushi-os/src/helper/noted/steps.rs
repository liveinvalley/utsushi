//! What a message does to the view, step by step.

use super::list::*;
use super::sends::*;
use super::*;

verus! {

/// `noted_ok` but for the messages.
pub(super) open spec fn base<O: NotedOs>(v: NotedView, os: &O) -> bool {
    &&& releases_ok(v.happened)
    &&& taken_in(v.happened) == os.taken()
    &&& down_after(v.happened) == down_in(os.found(), os.taken())
    &&& forall|item: Item| #[trigger]
        down_after(v.happened).contains(item) <==> somebody_holds(v, item) || v.owed.contains(item)
    &&& forall|item: Item| #[trigger] v.owed.contains(item) ==> !somebody_holds(v, item)
    &&& forall|item: Item| #[trigger]
        os.noted().contains(item) <==> down_after(v.happened).contains(item)
}

impl Noted {
    pub(super) open spec fn mid<O: NotedOs>(&self, os: &O) -> bool {
        listed(self.held@, self.pressed@) && split(
            self.happened@,
            os,
            self.held@,
            self.owed@,
            ISet::empty(),
        )
    }

    pub(super) proof fn lemma_mid<O: NotedOs>(&self, os: &O)
        requires
            self.mid(os) || (self.wf() && base(self@, os)),
        ensures
            self.mid(os),
            self.wf(),
            base(self@, os),
    {
        assert forall|x: Item| #[trigger] in_list(self.held@, x) <==> somebody_holds(self@, x) by {
            lemma_in_list(self.held@, self@, x);
        }
        if self.mid(os) {
            assert forall|x: Item| #[trigger]
                down_after(self@.happened).contains(x) <==> somebody_holds(self@, x)
                    || self@.owed.contains(x) by {
                lemma_in_list(self.held@, self@, x);
            }
            assert forall|x: Item| #[trigger] self@.owed.contains(x) implies !somebody_holds(
                self@,
                x,
            ) by {
                lemma_in_list(self.held@, self@, x);
                assert(self.owed@.contains(x));
            }
        } else {
            assert(os.noted() =~= down_after(self.happened@));
            assert forall|x: Item| #[trigger]
                down_after(self.happened@).contains(x) <==> in_list(self.held@, x)
                    || self.owed@.contains(x) || ISet::<Item>::empty().contains(x) by {
                lemma_in_list(self.held@, self@, x);
                assert(self@.owed.contains(x) <==> self.owed@.contains(x));
            }
            assert forall|x: Item| #[trigger] self.owed@.contains(x) implies !in_list(
                self.held@,
                x,
            ) by {
                lemma_in_list(self.held@, self@, x);
                assert(self@.owed.contains(x));
            }
        }
    }

    pub(super) proof fn lemma_ok<O: NotedOs>(&self, os: &O)
        requires
            self.mid(os),
            forall|c: u64| (#[trigger] self@.pressed[c]).dom() == held_after(self@.given, c),
        ensures
            self.ok(os),
    {
        self.lemma_mid(os);
        assert(forall|c: u64| #[trigger] self@.pressed.dom().contains(c));
    }

    /// The client lets go of entry `i`.
    pub(super) fn drop_entry<O: NotedOs>(&mut self, os: &mut O, i: usize)
        requires
            old(self).mid(old(os)),
            i < old(self).held@.len(),
        ensures
            final(self).mid(final(os)),
            final(self).given@ == old(self).given@,
            ({
                let e = old(self).held@[i as int];
                &&& final(self).pressed@ == old(self).pressed@.insert(
                    e.c,
                    old(self).pressed@[e.c].remove(e.s),
                )
                &&& between(
                    old(self).happened@,
                    final(self).happened@,
                    ISet::empty(),
                    set_of(e.items@),
                )
                &&& forall|x: Item| #[trigger]
                    final(self).owed@.contains(x) ==> old(self).owed@.contains(x)
                        || e.items@.contains(x)
            }),
            final(self).held@ == old(self).held@.remove(i as int),
            final(os).refusals() >= old(os).refusals(),
            final(os).refusals() == old(os).refusals() ==> final(self).owed@ == old(self).owed@,
            final(os).readings() == old(os).readings(),
            final(os).found() == old(os).found(),
    {
        let ghost l0 = self.held@;
        let ghost p0 = self.pressed@;
        let e = self.held.remove(i);
        let ghost p1 = p0.insert(e.c, p0[e.c].remove(e.s));
        self.pressed = Ghost(p1);
        proof {
            let l1 = self.held@;
            assert(l0[i as int] == e);
            assert forall|x: Item| #[trigger]
                in_list(l0, x) <==> in_list(l1, x) || e.items@.contains(x) by {
                if in_list(l0, x) && !e.items@.contains(x) {
                    let k = choose|k: int|
                        0 <= k < l0.len() && (#[trigger] l0[k]).items@.contains(x);
                    assert(l1[if k < i {
                        k
                    } else {
                        k - 1
                    }].items@.contains(x));
                }
                if in_list(l1, x) {
                    let k = choose|k: int|
                        0 <= k < l1.len() && (#[trigger] l1[k]).items@.contains(x);
                    assert(l0[if k < i {
                        k
                    } else {
                        k + 1
                    }].items@.contains(x));
                }
            }
            assert forall|x: Item| #[trigger]
                down_after(self.happened@).contains(x) <==> in_list(l1, x) || self.owed@.contains(x)
                    || set_of(e.items@).contains(x) by {
                assert(in_list(l0, x) <==> in_list(l1, x) || e.items@.contains(x));
            }
            assert forall|x: Item| #[trigger] self.owed@.contains(x) implies !in_list(l1, x)
                && !set_of(e.items@).contains(x) by {
                assert(in_list(l0, x) <==> in_list(l1, x) || e.items@.contains(x));
            }
            assert forall|k: int| 0 <= k < l1.len() implies p1[(#[trigger] l1[k]).c].dom().contains(
                l1[k].s,
            ) && p1[l1[k].c][l1[k].s] == l1[k].items@ by {
                let j = if k < i {
                    k
                } else {
                    k + 1
                };
                assert(l1[k] == l0[j]);
                assert(!(l0[j].c == e.c && l0[j].s == e.s)) by {
                    if j < i {
                        assert(l0[j].c != l0[i as int].c || l0[j].s != l0[i as int].s);
                    } else {
                        assert(l0[i as int].c != l0[j].c || l0[i as int].s != l0[j].s);
                    }
                }
            }
            assert forall|c: u64, s: Source| #[trigger] p1[c].dom().contains(s) implies exists|
                k: int,
            | #[trigger]
                at(l1, k, c, s) by {
                assert(p0[c].dom().contains(s));
                let k = choose|k: int| #[trigger] at(l0, k, c, s);
                assert(k != i);
                assert(at(
                    l1,
                    if k < i {
                        k
                    } else {
                        k - 1
                    },
                    c,
                    s,
                ));
            }
            assert forall|a: int, b: int| 0 <= a < b < l1.len() implies !((#[trigger] l1[a]).c == (
            #[trigger] l1[b]).c && l1[a].s == l1[b].s) by {
                assert(l1[a] == l0[if a < i {
                    a
                } else {
                    a + 1
                }] && l1[b] == l0[if b < i {
                    b
                } else {
                    b + 1
                }]);
            }
            assert forall|a: int, k: int|
                #![trigger l1[a].items@[k]]
                0 <= a < l1.len() && 0 <= k < l1[a].items@.len() implies sendable(
                l1[a].items@[k],
            ) by {
                let j = if a < i {
                    a
                } else {
                    a + 1
                };
                assert(l1[a] == l0[j]);
                assert(sendable(l0[j].items@[k]));
            }
            assert forall|k: int| 0 <= k < e.items@.len() implies sendable(
                #[trigger] e.items@[k],
            ) by {
                assert(sendable(l0[i as int].items@[k]));
            }
        }
        let_go(os, &mut self.happened, self.held.as_slice(), &mut self.owed, &e.items);
    }

    /// The client holds `s` from now on; Windows gets `items`.
    pub(super) fn add_entry<O: NotedOs>(&mut self, os: &mut O, c: u64, s: Source, items: &Vec<Item>)
        requires
            old(self).mid(old(os)),
            items_ok(items@),
            !old(self).pressed@[c].dom().contains(s),
        ensures
            final(self).mid(final(os)),
            final(self).given@ == old(self).given@,
            final(self).pressed@[c].dom().contains(s),
            final(self).pressed@ == old(self).pressed@.insert(
                c,
                old(self).pressed@[c].insert(s, final(self).pressed@[c][s]),
            ),
            final(self).pressed@[c][s].is_prefix_of(items@),
            final(os).refusals() == old(os).refusals() ==> final(self).pressed@[c][s] == items@,
            between(
                old(self).happened@,
                final(self).happened@,
                set_of(final(self).pressed@[c][s]),
                ISet::empty(),
            ),
            forall|x: Item| #[trigger]
                final(self).owed@.contains(x) ==> old(self).owed@.contains(x),
            final(os).refusals() >= old(os).refusals(),
            final(os).readings() == old(os).readings(),
            final(os).found() == old(os).found(),
    {
        let ghost (h0, o0, f0, r0, d0, p0) = (
            self.happened@,
            self.owed@,
            os.refusals(),
            os.readings(),
            os.found(),
            self.pressed@,
        );
        let mut got: Vec<Item> = Vec::new();
        let mut n: usize = 0;
        proof {
            assert(h0.take(h0.len() as int) =~= h0);
            assert(items@.take(0) =~= Seq::empty());
            assert(set_of(got@) =~= ISet::empty());
        }
        while n < items.len()
            invariant_except_break
                n <= items@.len(),
                got@ == items@.take(n as int),
                os.refusals() == f0,
            invariant
                items_ok(items@),
                self.held@ == old(self).held@,
                self.given@ == old(self).given@,
                self.pressed@ == p0,
                listed(self.held@, p0),
                split(self.happened@, os, self.held@, self.owed@, set_of(got@)),
                between(h0, self.happened@, set_of(got@), ISet::empty()),
                forall|x: Item| #[trigger] self.owed@.contains(x) ==> o0.contains(x),
                os.refusals() >= f0,
                os.readings() == r0,
                os.found() == d0,
            ensures
                got@.is_prefix_of(items@),
                os.refusals() == f0 ==> got@ == items@,
            decreases items.len() - n,
        {
            let x = items[n];
            let ghost (h1, o1, g1) = (self.happened@, self.owed@, got@);
            proof {
                let one = seq![x];
                assert(sendable(x)) by {
                    assert(one.no_duplicates());
                    assert(items@[n as int] == x);
                }
                lemma_take_item(items@, n as int);
                lemma_push_item(g1, x);
            }
            let owes = contains(&self.owed, x);
            let already = owes || anyone(self.held.as_slice(), x) || contains(&got, x);
            if !press(os, &mut self.happened, x, already) {
                proof {
                    assert(got@.is_prefix_of(items@));
                    lemma_between(
                        h0,
                        h1,
                        self.happened@,
                        set_of(g1),
                        ISet::empty(),
                        one(x),
                        ISet::empty(),
                        set_of(g1).insert(x),
                        ISet::empty(),
                    );
                    // Nothing was taken.
                    assert(down_after(self.happened@) == down_after(h1));
                }
                break;
            }
            if owes {
                let mut k: usize = 0;
                while !same_item(self.owed[k], x)
                    invariant
                        k < self.owed@.len(),
                        self.owed@ == o1,
                        forall|j: int| 0 <= j < k ==> o1[j] != x,
                        o1.contains(x),
                    decreases self.owed.len() - k,
                {
                    proof {
                        let j = choose|j: int| 0 <= j < o1.len() && o1[j] == x;
                        assert(j > k);
                    }
                    k += 1;
                }
                self.owed.remove(k);
                proof {
                    let o2 = self.owed@;
                    assert forall|y: Item| #[trigger]
                        o2.contains(y) <==> o1.contains(y) && y != x by {
                        if o2.contains(y) {
                            let j = choose|j: int| 0 <= j < o2.len() && o2[j] == y;
                            let m = if j < k {
                                j
                            } else {
                                j + 1
                            };
                            assert(o1[m] == y);
                            assert(o1[k as int] == x);
                        }
                        if o1.contains(y) && y != x {
                            let j = choose|j: int| 0 <= j < o1.len() && o1[j] == y;
                            assert(o2[if j < k {
                                j
                            } else {
                                j - 1
                            }] == y);
                        }
                    }
                }
            }
            got.push(x);
            proof {
                lemma_between(
                    h0,
                    h1,
                    self.happened@,
                    set_of(g1),
                    ISet::empty(),
                    one(x),
                    ISet::empty(),
                    set_of(got@),
                    ISet::empty(),
                );
                assert forall|y: Item| #[trigger]
                    down_after(self.happened@).contains(y) <==> in_list(self.held@, y)
                        || self.owed@.contains(y) || set_of(got@).contains(y) by {
                    assert(down_after(h1).contains(y) <==> in_list(self.held@, y) || o1.contains(y)
                        || set_of(g1).contains(y));
                    assert(got@.contains(y) <==> g1.contains(y) || y == x);
                }
                assert forall|y: Item| #[trigger] self.owed@.contains(y) implies !in_list(
                    self.held@,
                    y,
                ) && !set_of(got@).contains(y) by {
                    assert(o1.contains(y));
                    assert(!set_of(g1).contains(y));
                    assert(got@.contains(y) <==> g1.contains(y) || y == x);
                }
            }
            n += 1;
        }
        let ghost l0 = self.held@;
        let ghost g = got@;
        self.held.push(Entry { c, s, items: got });
        let ghost p1 = p0.insert(c, p0[c].insert(s, g));
        self.pressed = Ghost(p1);
        proof {
            let l1 = self.held@;
            let z = l0.len() as int;
            assert(l1[z].items@ == g && l1[z].c == c && l1[z].s == s);
            assert forall|x: Item| #[trigger]
                in_list(l1, x) <==> in_list(l0, x) || g.contains(x) by {
                if in_list(l0, x) {
                    let k = choose|k: int|
                        0 <= k < l0.len() && (#[trigger] l0[k]).items@.contains(x);
                    assert(l1[k].items@.contains(x));
                }
                if in_list(l1, x) {
                    let k = choose|k: int|
                        0 <= k < l1.len() && (#[trigger] l1[k]).items@.contains(x);
                    if k < z {
                        assert(l0[k].items@.contains(x));
                    }
                }
            }
            assert forall|x: Item| #[trigger]
                down_after(self.happened@).contains(x) <==> in_list(l1, x) || self.owed@.contains(x)
                    || ISet::<Item>::empty().contains(x) by {
                assert(down_after(self.happened@).contains(x) <==> in_list(l0, x)
                    || self.owed@.contains(x) || set_of(g).contains(x));
                assert(in_list(l1, x) <==> in_list(l0, x) || g.contains(x));
            }
            assert forall|x: Item| #[trigger] self.owed@.contains(x) implies !in_list(l1, x) by {
                assert(!in_list(l0, x) && !set_of(g).contains(x));
                assert(in_list(l1, x) <==> in_list(l0, x) || g.contains(x));
            }
            assert forall|k: int| 0 <= k < l0.len() implies !((#[trigger] l0[k]).c == c && l0[k].s
                == s) by {}
            assert forall|k: int| 0 <= k < l1.len() implies p1[(#[trigger] l1[k]).c].dom().contains(
                l1[k].s,
            ) && p1[l1[k].c][l1[k].s] == l1[k].items@ by {
                if k < z {
                    assert(l1[k] == l0[k]);
                }
            }
            assert forall|d: u64, t: Source| #[trigger] p1[d].dom().contains(t) implies exists|
                k: int,
            | #[trigger]
                at(l1, k, d, t) by {
                if d == c && t == s {
                    assert(at(l1, z, d, t));
                } else {
                    assert(p0[d].dom().contains(t));
                    let k = choose|k: int| #[trigger] at(l0, k, d, t);
                    assert(at(l1, k, d, t));
                }
            }
            assert forall|a: int, b: int| 0 <= a < b < l1.len() implies !((#[trigger] l1[a]).c == (
            #[trigger] l1[b]).c && l1[a].s == l1[b].s) by {
                assert(l1[a] == l0[a]);
                if b < z {
                    assert(l1[b] == l0[b]);
                }
            }
            assert forall|a: int, k: int|
                #![trigger l1[a].items@[k]]
                0 <= a < l1.len() && 0 <= k < l1[a].items@.len() implies sendable(
                l1[a].items@[k],
            ) by {
                if a < z {
                    assert(l1[a] == l0[a]);
                    assert(sendable(l0[a].items@[k]));
                } else {
                    assert(g[k] == items@[k]);
                    assert(seq![items@[k]].no_duplicates());
                }
            }
        }
    }
}

/// The items of what `c` holds in `z` but not in `b`.
pub(super) open spec fn fresh(b: NotedView, z: NotedView, c: u64) -> ISet<Item> {
    ISet::new(
        |x: Item|
            exists|t: Source| #[trigger]
                z.pressed[c].dom().contains(t) && !b.pressed[c].dom().contains(t)
                    && z.pressed[c][t].contains(x),
    )
}

/// From `b` to `z`: the message of `c` after the retry.
pub(super) open spec fn done(
    b: NotedView,
    z: NotedView,
    c: u64,
    readings: Seq<Reading>,
    quiet: bool,
) -> bool {
    pressing(b, z, c, readings, quiet, fresh(b, z, c))
}

/// As [`done`], with these items pressed.
pub(super) open spec fn pressing(
    b: NotedView,
    z: NotedView,
    c: u64,
    readings: Seq<Reading>,
    quiet: bool,
    p: ISet<Item>,
) -> bool {
    &&& forall|d: u64| d != c ==> #[trigger] z.pressed[d] == b.pressed[d]
    &&& forall|s: Source|
        #![trigger z.pressed[c][s]]
        z.pressed[c].dom().contains(s) && b.pressed[c].dom().contains(s) ==> z.pressed[c][s]
            == b.pressed[c][s]
    &&& forall|s: Source|
        #![trigger z.pressed[c][s]]
        z.pressed[c].dom().contains(s) && !b.pressed[c].dom().contains(s) ==> readings.len() > 0
            && z.pressed[c][s].is_prefix_of(source_items(readings.last(), s)) && (quiet
            ==> z.pressed[c][s] == source_items(readings.last(), s))
    &&& between(b.happened, z.happened, p, holds(b, c))
    &&& forall|x: Item| #[trigger]
        z.owed.contains(x) ==> b.owed.contains(x) || holds(b, c).contains(x)
    &&& quiet ==> z.owed.subset_of(b.owed)
}

pub(super) proof fn lemma_done(
    a: NotedView,
    b: NotedView,
    z: NotedView,
    m: InputMessage,
    c: u64,
    readings: Seq<Reading>,
    q1: bool,
    q2: bool,
    p: ISet<Item>,
)
    requires
        of(m, c),
        b.pressed == a.pressed,
        z.given == a.given.push(m),
        between(a.happened, b.happened, ISet::empty(), a.owed),
        only_releases(b.happened, a.happened.len() as int, b.happened.len() as int, a.owed),
        b.owed.subset_of(a.owed),
        q1 ==> b.owed == ISet::<Item>::empty(),
        forall|x: Item| #[trigger]
            down_after(b.happened).contains(x) <==> somebody_holds(b, x) || b.owed.contains(x),
        forall|x: Item| #[trigger] a.owed.contains(x) ==> !somebody_holds(a, x),
        pressing(b, z, c, readings, q2, p),
        p.subset_of(holds(z, c)),
        z.pressed[c].dom() == holds_next(a.pressed[c].dom(), m),
        z.pressed.dom().contains(c),
    ensures
        carried_out(a, m, z, readings, q1 && q2),
{
    assert forall|d: u64| of(m, d) implies d == c by {}
    lemma_between(
        a.happened,
        b.happened,
        z.happened,
        ISet::empty(),
        a.owed,
        p,
        holds(b, c),
        holds(z, c),
        a.owed.union(holds(b, c)),
    );
    assert(holds(b, c) =~= holds(a, c));
    assert(only_for(a, z, m)) by {
        assert forall|i: int| a.happened.len() <= i < z.happened.len() implies (
        #[trigger] z.happened[i] matches Happened::Took(input) && match change(input) {
            Some((item, true)) => exists|c: u64| #[trigger] of(m, c) && holds(z, c).contains(item),
            Some((item, false)) => a.owed.contains(item) || exists|c: u64| #[trigger]
                of(m, c) && holds(a, c).contains(item),
            None => true,
        }) by {
            assert(of(m, c));
        }
    }
    let n = b.happened.len() as int;
    assert(z.happened.take(n) == b.happened);
    assert(only_releases(z.happened, a.happened.len() as int, n, a.owed)) by {
        assert forall|i: int| a.happened.len() <= i < n implies (
        #[trigger] z.happened[i] matches Happened::Took(input) && change(input) matches Some(
            (item, false),
        ) && a.owed.contains(item)) by {
            assert(z.happened[i] == b.happened[i]);
        }
    }
    assert(retried_first(a.happened, z.happened, a.owed, q1 && q2)) by {
        if q1 {
            assert forall|x: Item| #[trigger] a.owed.contains(x) implies !down_after(
                z.happened.take(n),
            ).contains(x) by {
                if somebody_holds(b, x) {
                    let d = choose|d: u64| #[trigger] holds(b, d).contains(x);
                    assert(holds(a, d).contains(x));
                }
            }
        }
    }
    assert forall|d: u64, s: Source|
        #![trigger z.pressed[d][s]]
        new_press(a, m, d, s) implies readings.len() > 0 && z.pressed[d][s].is_prefix_of(
        source_items(readings.last(), s),
    ) && (q1 && q2 ==> z.pressed[d][s] == source_items(readings.last(), s)) by {
        assert(d == c);
        assert(a.pressed[c] == b.pressed[c]);
        assert(z.pressed[c].dom().contains(s));
        assert(!b.pressed[c].dom().contains(s));
        assert(z.pressed[c][s].is_prefix_of(source_items(readings.last(), s)));
    }
    if q1 && q2 {
        assert(z.owed =~= ISet::empty());
    }
    assert forall|d: u64, s: Source| #[trigger] new_press(a, m, d, s) implies readings.len()
        > 0 by {
        assert(d == c);
        assert(z.pressed[c].dom().contains(s));
        assert(!b.pressed[c].dom().contains(s));
        let _ = z.pressed[c][s];
    }
    assert(z.happened.take(a.happened.len() as int) == a.happened);
    assert forall|d: u64| #![trigger z.pressed[d]] !of(m, d) implies z.pressed[d]
        == a.pressed[d] by {
        assert(of(m, c));
        assert(d != c);
    }
    assert forall|d: u64, s: Source|
        #![trigger z.pressed[d][s]]
        a.pressed[d].dom().contains(s) && z.pressed[d].dom().contains(s) implies z.pressed[d][s]
        == a.pressed[d][s] by {
        if d != c {
            assert(z.pressed[d] == b.pressed[d]);
        }
    }
    assert forall|x: Item| #[trigger] z.owed.contains(x) implies a.owed.contains(x) || exists|
        d: u64,
    | #[trigger]
        of(m, d) && holds(a, d).contains(x) by {
        assert(of(m, c));
        if !a.owed.contains(x) {
            assert(holds(a, c).contains(x));
        }
    }
}

pub(super) proof fn lemma_given(g: Seq<InputMessage>, m: InputMessage)
    ensures
        forall|c: u64| #[trigger]
            held_after(g.push(m), c) == if of(m, c) {
                holds_next(held_after(g, c), m)
            } else {
                held_after(g, c)
            },
{
    assert(g.push(m).drop_last() =~= g);
}

pub(super) open spec fn lefts(o: Seq<Item>) -> Seq<Happened> {
    Seq::new(o.len(), |i: int| Happened::Left(o[i]))
}

pub(super) proof fn lemma_left(o: Seq<Item>, n: int)
    requires
        0 <= n <= o.len(),
    ensures
        forall|x: Item| #[trigger]
            down_after(lefts(o.take(n))).contains(x) <==> o.take(n).contains(x),
        taken_in(lefts(o.take(n))) == Seq::<Input>::empty(),
        releases_ok(lefts(o.take(n))),
    decreases n,
{
    if n > 0 {
        lemma_left(o, n - 1);
        lemma_take_item(o, n - 1);
        lemma_push_item(o.take(n - 1), o[n - 1]);
        assert(lefts(o.take(n)).drop_last() =~= lefts(o.take(n - 1)));
        let (g, h) = (o.take(n - 1), o.take(n));
        assert(lefts(h).last() == Happened::Left(o[n - 1]));
        assert(down_after(lefts(h)) == down_after(lefts(g)).insert(o[n - 1]));
        assert forall|x: Item| #[trigger] down_after(lefts(h)).contains(x) <==> h.contains(x) by {
            assert(g.push(o[n - 1]).contains(x) <==> g.contains(x) || x == o[n - 1]);
            assert(down_after(lefts(g)).contains(x) <==> g.contains(x));
        }
        assert forall|i: int| 0 <= i < lefts(h).len() implies #[trigger] lefts(h)[i] is Left by {}
    } else {
        assert(o.take(0) =~= Seq::empty());
        assert(lefts(o.take(0)) =~= Seq::empty());
    }
}

/// What is new is held.
pub(super) proof fn lemma_fresh(b: NotedView, z: NotedView, c: u64)
    requires
        z.pressed.dom().contains(c),
    ensures
        fresh(b, z, c).subset_of(holds(z, c)),
{
}

/// A move, then the rest.
pub(super) proof fn lemma_moved(
    b: NotedView,
    y: NotedView,
    z: NotedView,
    c: u64,
    r: Seq<Reading>,
    q1: bool,
    q2: bool,
)
    requires
        y.pressed == b.pressed,
        y.owed == b.owed,
        between(b.happened, y.happened, ISet::empty(), ISet::empty()),
        done(y, z, c, r, q2),
    ensures
        done(b, z, c, r, q1 && q2),
{
    assert(fresh(y, z, c) == fresh(b, z, c));
    assert(holds(y, c) =~= holds(b, c));
    lemma_between(
        b.happened,
        y.happened,
        z.happened,
        ISet::empty(),
        ISet::empty(),
        fresh(b, z, c),
        holds(b, c),
        fresh(b, z, c),
        holds(b, c),
    );
    assert forall|t: Source| #[trigger]
        z.pressed[c].dom().contains(t) && !b.pressed[c].dom().contains(t) implies r.len() > 0 by {
        let _ = z.pressed[c][t].len();
        assert(z.pressed[c][t].is_prefix_of(source_items(r.last(), t)));
    }
}

/// `done`, for the loops: `p` holds the presses so far.
pub(super) proof fn lemma_chain(
    b: NotedView,
    y: NotedView,
    z: NotedView,
    c: u64,
    s: Source,
    r: Seq<Reading>,
    q: bool,
    q2: bool,
)
    requires
        done(b, y, c, r, q),
        forall|d: u64| #[trigger] b.pressed.dom().contains(d),
        forall|d: u64| #[trigger] y.pressed.dom().contains(d),
        forall|d: u64| #[trigger] z.pressed.dom().contains(d),
        ({
            ||| {  // dropped
                &&& b.pressed[c].dom().contains(s) && y.pressed[c].dom().contains(s)
                &&& z.pressed == y.pressed.insert(c, y.pressed[c].remove(s))
                &&& between(y.happened, z.happened, ISet::empty(), set_of(y.pressed[c][s]))
                &&& forall|x: Item| #[trigger]
                    z.owed.contains(x) ==> y.owed.contains(x) || y.pressed[c][s].contains(x)
            }
            ||| {  // added
                &&& !b.pressed[c].dom().contains(s) && !y.pressed[c].dom().contains(s)
                    && z.pressed[c].dom().contains(s)
                &&& z.pressed == y.pressed.insert(c, y.pressed[c].insert(s, z.pressed[c][s]))
                &&& between(y.happened, z.happened, set_of(z.pressed[c][s]), ISet::empty())
                &&& r.len() > 0 && z.pressed[c][s].is_prefix_of(source_items(r.last(), s)) && (q2
                    ==> z.pressed[c][s] == source_items(r.last(), s))
                &&& z.owed.subset_of(y.owed)
            }
        }),
        q2 ==> z.owed.subset_of(y.owed),
        // Nothing pressed for this message is let go of by it.
        forall|t: Source| #[trigger]
            y.pressed[c].dom().contains(t) && !b.pressed[c].dom().contains(t) ==> t != s,
    ensures
        done(b, z, c, r, q && q2),
{
    if b.pressed[c].dom().contains(s) {
        assert(fresh(b, y, c).subset_of(fresh(b, z, c))) by {
            assert forall|x: Item| #[trigger] fresh(b, y, c).contains(x) implies fresh(
                b,
                z,
                c,
            ).contains(x) by {
                let t = choose|t: Source| #[trigger]
                    y.pressed[c].dom().contains(t) && !b.pressed[c].dom().contains(t)
                        && y.pressed[c][t].contains(x);
                assert(z.pressed[c].dom().contains(t) && z.pressed[c][t] == y.pressed[c][t]);
            }
        }
        assert(y.pressed[c][s] == b.pressed[c][s]);
        assert(set_of(y.pressed[c][s]).subset_of(holds(b, c)));
        lemma_between(
            b.happened,
            y.happened,
            z.happened,
            fresh(b, y, c),
            holds(b, c),
            ISet::empty(),
            set_of(y.pressed[c][s]),
            fresh(b, z, c),
            holds(b, c),
        );
    } else {
        assert(fresh(b, y, c).subset_of(fresh(b, z, c))) by {
            assert forall|x: Item| #[trigger] fresh(b, y, c).contains(x) implies fresh(
                b,
                z,
                c,
            ).contains(x) by {
                let t = choose|t: Source| #[trigger]
                    y.pressed[c].dom().contains(t) && !b.pressed[c].dom().contains(t)
                        && y.pressed[c][t].contains(x);
                assert(z.pressed[c].dom().contains(t) && z.pressed[c][t] == y.pressed[c][t]);
            }
        }
        assert(set_of(z.pressed[c][s]).subset_of(fresh(b, z, c)));
        lemma_between(
            b.happened,
            y.happened,
            z.happened,
            fresh(b, y, c),
            holds(b, c),
            set_of(z.pressed[c][s]),
            ISet::empty(),
            fresh(b, z, c),
            holds(b, c),
        );
    }
    assert forall|t: Source|
        #![trigger z.pressed[c][t]]
        z.pressed[c].dom().contains(t) && b.pressed[c].dom().contains(t) implies z.pressed[c][t]
        == b.pressed[c][t] by {
        assert(y.pressed[c].dom().contains(t) && z.pressed[c][t] == y.pressed[c][t]);
    }
    assert forall|t: Source|
        #![trigger z.pressed[c][t]]
        z.pressed[c].dom().contains(t) && !b.pressed[c].dom().contains(t) implies r.len() > 0
        && z.pressed[c][t].is_prefix_of(source_items(r.last(), t)) && (q && q2 ==> z.pressed[c][t]
        == source_items(r.last(), t)) by {
        if t != s {
            assert(z.pressed[c][t] == y.pressed[c][t]);
        }
    }
}

pub(super) proof fn lemma_start(b: NotedView, c: u64, r: Seq<Reading>)
    ensures
        done(b, b, c, r, true),
{
    assert(b.happened.take(b.happened.len() as int) =~= b.happened);
}

impl Noted {
    pub(super) fn keep(&mut self, m: &InputMessage)
        ensures
            final(self).given@ == old(self).given@.push(*m),
            final(self).held == old(self).held,
            final(self).owed == old(self).owed,
            final(self).happened == old(self).happened,
            final(self).pressed == old(self).pressed,
    {
        self.given = Ghost(self.given@.push(*m));
    }

    /// The state for the notes found.
    pub(super) fn start(owed: Vec<Item>) -> (r: Self)
        ensures
            r.held@.len() == 0,
            r.owed@ == owed@,
            r.happened@ == lefts(owed@),
            r.given@.len() == 0,
            r.pressed@ == IMap::new(|c: u64| true, |c: u64| Map::<Source, Seq<Item>>::empty()),
    {
        Noted {
            held: Vec::new(),
            owed,
            happened: Ghost(lefts(owed@)),
            given: Ghost(Seq::empty()),
            pressed: Ghost(IMap::new(|c: u64| true, |c: u64| Map::empty())),
            masks: Vec::new(),
        }
    }

    /// A new mask of `c`.
    pub(super) fn button<O: NotedOs>(&mut self, os: &mut O, c: u64, mask: u8)
        requires
            old(self).mid(old(os)),
            forall|x: u8| #[trigger]
                old(self).pressed@[c].dom().contains(Source::Button(x)) ==> x == 1 || x == 2 || x
                    == 4,
        ensures
            final(self).mid(final(os)),
            final(self).given@ == old(self).given@,
            done(
                old(self)@,
                final(self)@,
                c,
                final(os).readings(),
                final(os).refusals() == old(os).refusals(),
            ),
            final(self).pressed@[c].dom() =~= keys_in(old(self).pressed@[c].dom()) + buttons_of(
                mask,
            ),
            final(os).refusals() >= old(os).refusals(),
            final(os).found() == old(os).found(),
    {
        os.read();
        let ghost (b, r, f) = (self@, os.readings(), os.refusals());
        proof {
            lemma_start(b, c, r);
        }
        let swapped = os.swapped();
        let mut k: u8 = 1;
        let ghost dom = b.pressed[c].dom();
        while k <= 4
            invariant
                k == 1 || k == 2 || k == 4 || k == 8,
                self.mid(os),
                self.given@ == old(self).given@,
                os.readings() == r,
                r.len() > 0,
                r.last().swapped == swapped,
                os.found() == old(os).found(),
                os.refusals() >= f,
                f == old(os).refusals(),
                b == old(self)@,
                dom == b.pressed[c].dom(),
                forall|d: u64| #[trigger] b.pressed.dom().contains(d),
                done(b, self@, c, r, os.refusals() == f),
                forall|t: Source| #[trigger]
                    self.pressed@[c].dom().contains(t) <==> match t {
                        Source::Button(x) if (x == 1 || x == 2 || x == 4) && x < k => mask & x != 0,
                        _ => dom.contains(t),
                    },
            decreases 8 - k,
        {
            let s = Source::Button(k);
            let ghost y = self@;
            let ghost fy = os.refusals();
            let place = find(self.held.as_slice(), c, s);
            proof {
                if place is None {
                    if y.pressed[c].dom().contains(s) {
                        let i = choose|i: int| #[trigger] at(self.held@, i, c, s);
                        assert(false);
                    }
                }
            }
            let want = mask & k != 0;
            match place {
                Some(i) => if !want {
                    self.drop_entry(os, i);
                    proof {
                        lemma_chain(b, y, self@, c, s, r, fy == f, os.refusals() == fy);
                    }
                },
                None => if want {
                    let item = button_item_of(swapped, k);
                    let items = vec![item];
                    proof {
                        assert(items@ =~= source_items(r.last(), s));
                    }
                    self.add_entry(os, c, s, &items);
                    proof {
                        lemma_chain(b, y, self@, c, s, r, fy == f, os.refusals() == fy);
                    }
                },
            }
            k *= 2;
        }
        proof {
            let d = self.pressed@[c].dom();
            lemma_mask(mask);
            assert forall|t: Source| #[trigger]
                d.contains(t) <==> (keys_in(dom) + buttons_of(mask)).contains(t) by {
                if let Source::Button(x) = t {
                    if dom.contains(t) {
                        assert(old(self).pressed@[c].dom().contains(Source::Button(x)));
                    }
                }
            }
        }
    }

    /// `c` has closed. What was pressed last is released first.
    pub(super) fn all<O: NotedOs>(&mut self, os: &mut O, c: u64)
        requires
            old(self).mid(old(os)),
        ensures
            final(self).mid(final(os)),
            final(self).given@ == old(self).given@,
            done(
                old(self)@,
                final(self)@,
                c,
                final(os).readings(),
                final(os).refusals() == old(os).refusals(),
            ),
            final(self).pressed@[c].dom() =~= Set::empty(),
            final(os).refusals() >= old(os).refusals(),
            final(os).found() == old(os).found(),
    {
        let ghost (b, r, f) = (self@, os.readings(), os.refusals());
        proof {
            lemma_start(b, c, r);
        }
        let mut i: usize = self.held.len();
        while i > 0
            invariant
                i <= self.held@.len(),
                self.mid(os),
                self.given@ == old(self).given@,
                os.readings() == r,
                b == old(self)@,
                os.found() == old(os).found(),
                os.refusals() >= f,
                f == old(os).refusals(),
                forall|d: u64| #[trigger] b.pressed.dom().contains(d),
                done(b, self@, c, r, os.refusals() == f),
                self.pressed@[c].dom().subset_of(b.pressed[c].dom()),
                forall|k: int| i <= k < self.held@.len() ==> (#[trigger] self.held@[k]).c != c,
            decreases i,
        {
            i -= 1;
            if self.held[i].c == c {
                let ghost y = self@;
                let ghost fy = os.refusals();
                let ghost l0 = self.held@;
                let ghost e = l0[i as int];
                proof {
                    assert(y.pressed[c].dom().contains(e.s));
                }
                self.drop_entry(os, i);
                proof {
                    lemma_chain(b, y, self@, c, e.s, r, fy == f, os.refusals() == fy);
                    assert forall|k: int| i <= k < self.held@.len() implies (
                    #[trigger] self.held@[k]).c != c by {
                        assert(self.held@[k] == l0[k + 1]);
                    }
                }
            }
        }
        proof {
            assert forall|t: Source| !self.pressed@[c].dom().contains(t) by {
                if self.pressed@[c].dom().contains(t) {
                    let k = choose|k: int| #[trigger] at(self.held@, k, c, t);
                    assert(self.held@[k].c != c);
                }
            }
        }
    }

    /// A client repeats a key that it holds: what was pressed for it is pressed
    /// again.
    pub(super) fn repeat<O: NotedOs>(&mut self, os: &mut O, i: usize)
        requires
            old(self).mid(old(os)),
            i < old(self).held@.len(),
        ensures
            final(self).mid(final(os)),
            final(self).given@ == old(self).given@,
            final(self).pressed@ == old(self).pressed@,
            final(self)@.owed == old(self)@.owed,
            ({
                let c = old(self).held@[i as int].c;
                pressing(
                    old(self)@,
                    final(self)@,
                    c,
                    final(os).readings(),
                    final(os).refusals() == old(os).refusals(),
                    holds(old(self)@, c),
                )
            }),
            final(os).refusals() >= old(os).refusals(),
            final(os).readings() == old(os).readings(),
    {
        let ghost (b, l, c) = (self@, self.held@, self.held@[i as int].c);
        let ghost s = l[i as int].s;
        let ghost p = holds(b, c);
        let items = self.held[i].items.clone();
        let mut n: usize = 0;
        proof {
            assert(items@ =~= l[i as int].items@) by {
                assert forall|k: int| 0 <= k < items@.len() implies #[trigger] items@[k]
                    == l[i as int].items@[k] by {
                    assert(cloned(l[i as int].items@[k], items@[k]));
                }
            }
            assert(b.happened.take(b.happened.len() as int) =~= b.happened);
        }
        while n < items.len()
            invariant
                i < l.len(),
                items@ == l[i as int].items@,
                self.held@ == l,
                self.mid(os),
                self.given@ == old(self).given@,
                b == old(self)@,
                self.owed@ == old(self).owed@,
                self.pressed@ == b.pressed,
                self@.owed == b.owed,
                c == l[i as int].c,
                s == l[i as int].s,
                p == holds(b, c),
                between(b.happened, self.happened@, p, ISet::empty()),
                os.refusals() >= old(os).refusals(),
                os.readings() == old(os).readings(),
            decreases items.len() - n,
        {
            let x = items[n];
            let ghost h1 = self.happened@;
            proof {
                assert(l[i as int].items@[n as int] == x);
                assert(sendable(l[i as int].items@[n as int]));
                assert(l[i as int].items@.contains(x));
                assert(in_list(l, x));
                assert(b.pressed[c].dom().contains(s) && b.pressed[c][s] == items@);
                assert(p.contains(x));
            }
            let _ = press(os, &mut self.happened, x, true);
            proof {
                assert(down_after(self.happened@) =~= down_after(h1));
                lemma_between(
                    b.happened,
                    h1,
                    self.happened@,
                    p,
                    ISet::empty(),
                    one(x),
                    ISet::empty(),
                    p,
                    ISet::empty(),
                );
            }
            n += 1;
        }
        proof {
            assert(self.happened@.take(self.happened@.len() as int) =~= self.happened@);
            lemma_between(
                b.happened,
                self.happened@,
                self.happened@,
                p,
                ISet::empty(),
                ISet::empty(),
                ISet::empty(),
                p,
                holds(b, c),
            );
        }
    }

    /// The pointer goes to `(x, y)`, and each new bit of a wheel turns it by one
    /// step. This comes before the buttons.
    pub(super) fn moves<O: NotedOs>(&mut self, os: &mut O, c: u64, x: u16, y: u16, mask: u8)
        requires
            old(self).mid(old(os)),
        ensures
            final(self).mid(final(os)),
            final(self).given@ == old(self).given@,
            final(self).pressed@ == old(self).pressed@,
            final(self).owed@ == old(self).owed@,
            between(old(self).happened@, final(self).happened@, ISet::empty(), ISet::empty()),
            final(os).refusals() >= old(os).refusals(),
    {
        let before = self.turn(c, mask);
        let mut inputs: Vec<Input> = Vec::new();
        if let Some(i) = move_to(os, x, y) {
            inputs.push(i);
        }
        wheels(mask & !before, &mut inputs);
        pass(os, &mut self.happened, &inputs);
    }

    /// Keeps the mask of `c`, and gives the one before.
    pub(super) fn turn(&mut self, c: u64, mask: u8) -> (r: u8)
        ensures
            final(self).held == old(self).held,
            final(self).owed == old(self).owed,
            final(self).given == old(self).given,
            final(self).happened == old(self).happened,
            final(self).pressed == old(self).pressed,
    {
        let mut i: usize = 0;
        while i < self.masks.len()
            invariant
                self.held == old(self).held,
                self.owed == old(self).owed,
                self.given == old(self).given,
                self.happened == old(self).happened,
                self.pressed == old(self).pressed,
            decreases self.masks.len() - i,
        {
            if self.masks[i].0 == c {
                let before = self.masks[i].1;
                if mask == 0 {
                    self.masks.remove(i);
                } else {
                    self.masks[i] = (c, mask);
                }
                return before;
            }
            i += 1;
        }
        if mask != 0 {
            self.masks.push((c, mask));
        }
        0
    }

    /// Lets go of everything, for [`Self::end`].
    pub(super) fn empty<O: NotedOs>(&mut self, os: &mut O)
        requires
            old(self).mid(old(os)),
        ensures
            final(self).mid(final(os)),
            final(self).held@.len() == 0,
            final(os).refusals() >= old(os).refusals(),
            final(os).refusals() == old(os).refusals() ==> final(self).owed@ == old(self).owed@,
    {
        while self.held.len() > 0
            invariant
                self.mid(os),
                os.refusals() >= old(os).refusals(),
                os.refusals() == old(os).refusals() ==> self.owed@ == old(self).owed@,
            decreases self.held.len(),
        {
            self.drop_entry(os, self.held.len() - 1);
        }
    }
}

} // verus!
