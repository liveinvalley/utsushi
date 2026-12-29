//! Single presses, releases and moves, and what stays true between them.

use super::list::*;
use super::*;

verus! {

/// From `a` to `b` only presses of `p`, releases of `r`, moves.
pub(super) open spec fn between(
    a: Seq<Happened>,
    b: Seq<Happened>,
    p: ISet<Item>,
    r: ISet<Item>,
) -> bool {
    &&& a.len() <= b.len() && b.take(a.len() as int) == a
    &&& forall|i: int|
        a.len() <= i < b.len() ==> (#[trigger] b[i] matches Happened::Took(input) && match change(
            input,
        ) {
            Some((item, true)) => p.contains(item),
            Some((item, false)) => r.contains(item),
            None => true,
        })
}

pub(super) proof fn lemma_between(
    a: Seq<Happened>,
    b: Seq<Happened>,
    c: Seq<Happened>,
    p: ISet<Item>,
    r: ISet<Item>,
    p2: ISet<Item>,
    r2: ISet<Item>,
    q: ISet<Item>,
    t: ISet<Item>,
)
    requires
        between(a, b, p, r),
        between(b, c, p2, r2),
        p.subset_of(q),
        p2.subset_of(q),
        r.subset_of(t),
        r2.subset_of(t),
    ensures
        between(a, c, q, t),
{
    assert(c.take(a.len() as int) =~= b.take(a.len() as int));
    assert forall|i: int| a.len() <= i < c.len() implies (#[trigger] c[i] matches Happened::Took(
        input,
    ) && match change(input) {
        Some((item, true)) => q.contains(item),
        Some((item, false)) => t.contains(item),
        None => true,
    }) by {
        if i < b.len() {
            assert(c.take(b.len() as int)[i] == b[i]);
        }
    }
}

/// The sequences agree and the notes name what is down.
pub(super) open spec fn core<O: NotedOs>(h: Seq<Happened>, os: &O) -> bool {
    &&& releases_ok(h)
    &&& taken_in(h) == os.taken()
    &&& down_after(h) == down_in(os.found(), os.taken())
    &&& os.noted() == down_after(h)
}

pub(super) proof fn lemma_push(h: Seq<Happened>, i: Input)
    requires
        releases_ok(h),
        change(i) matches Some((item, false)) ==> down_after(h).contains(item),
    ensures
        releases_ok(h.push(Happened::Took(i))),
        taken_in(h.push(Happened::Took(i))) == taken_in(h).push(i),
{
    let n = h.push(Happened::Took(i));
    assert(n.drop_last() =~= h);
    assert forall|k: int| 0 <= k < n.len() implies match #[trigger] n[k] {
        Happened::Took(input) => change(input) matches Some((item, false)) ==> down_after(
            n.take(k),
        ).contains(item),
        Happened::Left(_) => true,
    } by {
        if k < h.len() {
            assert(n[k] == h[k]);
            assert(n.take(k) =~= h.take(k));
        } else {
            assert(n.take(k) =~= h);
        }
    }
}

pub(super) fn press<O: NotedOs>(
    os: &mut O,
    h: &mut Ghost<Seq<Happened>>,
    item: Item,
    already: bool,
) -> (r: bool)
    requires
        core(old(h)@, old(os)),
        sendable(item),
        already <==> down_after(old(h)@).contains(item),
    ensures
        core(final(h)@, final(os)),
        between(old(h)@, final(h)@, one(item), ISet::empty()),
        down_after(final(h)@) == if r {
            down_after(old(h)@).insert(item)
        } else {
            down_after(old(h)@)
        },
        !r ==> final(h)@ == old(h)@,
        final(os).refusals() == old(os).refusals() + if r {
            0nat
        } else {
            1nat
        },
        final(os).readings() == old(os).readings(),
        final(os).found() == old(os).found(),
{
    let ghost a = h@;
    proof {
        assert(a.take(a.len() as int) =~= a);
    }
    if !os.note(item) {
        return false;
    }
    let i = input_for(os, item, true);
    let v = vec![i];
    let ghost t = os.taken();
    let n = os.send(v.as_slice());
    if n == 1 {
        proof {
            lemma_push(a, i);
            assert(v@.take(1) =~= seq![i]);
            assert(t + v@.take(1) =~= t.push(i));
            assert(t.push(i).drop_last() =~= t);
            assert(a.push(Happened::Took(i)).drop_last() =~= a);
            assert(a.push(Happened::Took(i)).take(a.len() as int) =~= a);
        }
        *h = Ghost(a.push(Happened::Took(i)));
        proof {
            assert(os.noted() =~= down_after(h@));
        }
        true
    } else {
        proof {
            assert(t + v@.take(0) =~= t);
        }
        if !already {
            os.unnote(item);
        }
        proof {
            assert(os.noted() =~= down_after(h@));
        }
        false
    }
}

pub(super) fn unpress<O: NotedOs>(os: &mut O, h: &mut Ghost<Seq<Happened>>, item: Item) -> (r: bool)
    requires
        core(old(h)@, old(os)),
        sendable(item),
        down_after(old(h)@).contains(item),
    ensures
        core(final(h)@, final(os)),
        between(old(h)@, final(h)@, ISet::empty(), one(item)),
        only_releases(final(h)@, old(h)@.len() as int, final(h)@.len() as int, one(item)),
        down_after(final(h)@) == if r {
            down_after(old(h)@).remove(item)
        } else {
            down_after(old(h)@)
        },
        final(os).refusals() == old(os).refusals() + if r {
            0nat
        } else {
            1nat
        },
        final(os).readings() == old(os).readings(),
        final(os).found() == old(os).found(),
{
    let ghost a = h@;
    proof {
        assert(a.take(a.len() as int) =~= a);
    }
    let i = input_for(os, item, false);
    let v = vec![i];
    let ghost t = os.taken();
    let n = os.send(v.as_slice());
    if n == 1 {
        proof {
            lemma_push(a, i);
            assert(v@.take(1) =~= seq![i]);
            assert(t + v@.take(1) =~= t.push(i));
            assert(t.push(i).drop_last() =~= t);
            assert(a.push(Happened::Took(i)).drop_last() =~= a);
            assert(a.push(Happened::Took(i)).take(a.len() as int) =~= a);
        }
        *h = Ghost(a.push(Happened::Took(i)));
        os.unnote(item);
        proof {
            assert(os.noted() =~= down_after(h@));
        }
        true
    } else {
        proof {
            assert(t + v@.take(0) =~= t);
        }
        false
    }
}

/// Down is what the list holds and what is owed.
pub(super) open spec fn split<O: NotedOs>(
    h: Seq<Happened>,
    os: &O,
    l: Seq<Entry>,
    o: Seq<Item>,
    more: ISet<Item>,
) -> bool {
    &&& core(h, os)
    &&& owed_ok(o)
    &&& forall|x: Item| #[trigger]
        down_after(h).contains(x) <==> in_list(l, x) || o.contains(x) || more.contains(x)
    &&& forall|x: Item| #[trigger] o.contains(x) ==> !in_list(l, x) && !more.contains(x)
}

/// Releases `items`, which are down and no longer in the list on their account.
pub(super) fn let_go<O: NotedOs>(
    os: &mut O,
    h: &mut Ghost<Seq<Happened>>,
    l: &[Entry],
    owed: &mut Vec<Item>,
    items: &Vec<Item>,
)
    requires
        split(old(h)@, old(os), l@, old(owed)@, set_of(items@)),
        forall|i: int| 0 <= i < items@.len() ==> sendable(#[trigger] items@[i]),
    ensures
        split(final(h)@, final(os), l@, final(owed)@, ISet::empty()),
        between(old(h)@, final(h)@, ISet::empty(), set_of(items@)),
        only_releases(final(h)@, old(h)@.len() as int, final(h)@.len() as int, set_of(items@)),
        forall|x: Item| #[trigger]
            final(owed)@.contains(x) ==> old(owed)@.contains(x) || items@.contains(x),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> final(owed)@ == old(owed)@,
        final(os).readings() == old(os).readings(),
        final(os).found() == old(os).found(),
{
    let ghost h0 = h@;
    let ghost o0 = owed@;
    let ghost f0 = os.refusals();
    let ghost r0 = os.readings();
    let ghost d0 = os.found();
    proof {
        assert(h0.take(h0.len() as int) =~= h0);
        assert(items@.skip(0) =~= items@);
    }
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items@.len(),
            split(h@, os, l@, owed@, set_of(items@.skip(i as int))),
            forall|i: int| 0 <= i < items@.len() ==> sendable(#[trigger] items@[i]),
            between(h0, h@, ISet::empty(), set_of(items@)),
            only_releases(h@, h0.len() as int, h@.len() as int, set_of(items@)),
            forall|x: Item| #[trigger] owed@.contains(x) ==> o0.contains(x) || items@.contains(x),
            os.refusals() >= f0,
            os.refusals() == f0 ==> owed@ == o0,
            os.readings() == r0,
            os.found() == d0,
        decreases items.len() - i,
    {
        let x = items[i];
        let ghost (rest, next) = (items@.skip(i as int), items@.skip(i + 1));
        proof {
            assert(rest[0] == x);
            assert(rest.contains(x));
            assert forall|y: Item| #[trigger] rest.contains(y) <==> next.contains(y) || y == x by {
                if rest.contains(y) && y != x {
                    let k = choose|k: int| 0 <= k < rest.len() && rest[k] == y;
                    assert(next[k - 1] == y);
                }
                if next.contains(y) {
                    let k = choose|k: int| 0 <= k < next.len() && next[k] == y;
                    assert(rest[k + 1] == y);
                }
            }
            assert(items@.contains(x));
            assert(set_of(rest).contains(x));
            assert(down_after(h@).contains(x));
        }
        // Later in the list too: the last one releases it.
        let mut later = false;
        let mut j = i + 1;
        while j < items.len()
            invariant
                i + 1 <= j <= items@.len(),
                next == items@.skip(i + 1),
                later <==> exists|k: int| i + 1 <= k < j && items@[k] == x,
            decreases items.len() - j,
        {
            if same_item(items[j], x) {
                later = true;
            }
            j += 1;
        }
        proof {
            if later {
                let k = choose|k: int| i + 1 <= k < items@.len() && items@[k] == x;
                assert(next[k - i - 1] == x);
            }
            if next.contains(x) {
                let k = choose|k: int| 0 <= k < next.len() && next[k] == x;
                assert(items@[k + i + 1] == x);
            }
        }
        let ghost h1 = h@;
        let ghost o1 = owed@;
        if !later && !anyone(l, x) {
            if !unpress(os, h, x) {
                owed.push(x);
                proof {
                    lemma_push_item(o1, x);
                    assert forall|a: int, b: int| 0 <= a < b < owed@.len() implies owed@[a]
                        != owed@[b] by {
                        if b == o1.len() {
                            assert(o1.contains(o1[a]));
                        }
                    }
                }
            }
            proof {
                lemma_between(
                    h0,
                    h1,
                    h@,
                    ISet::empty(),
                    set_of(items@),
                    ISet::empty(),
                    one(x),
                    ISet::empty(),
                    set_of(items@),
                );
                assert forall|k: int| h0.len() <= k < h@.len() implies (
                #[trigger] h@[k] matches Happened::Took(input) && change(input) matches Some(
                    (item, false),
                ) && set_of(items@).contains(item)) by {
                    if k < h1.len() {
                        assert(h@.take(h1.len() as int)[k] == h1[k]);
                    }
                }
            }
        }
        proof {
            assert forall|y: Item| #[trigger]
                down_after(h@).contains(y) <==> in_list(l@, y) || owed@.contains(y) || set_of(
                    next,
                ).contains(y) by {
                assert(down_after(h1).contains(y) <==> in_list(l@, y) || o1.contains(y) || set_of(
                    rest,
                ).contains(y));
                assert(rest.contains(y) <==> next.contains(y) || y == x);
            }
            assert forall|y: Item| #[trigger] owed@.contains(y) implies !in_list(l@, y) && !set_of(
                next,
            ).contains(y) by {
                assert(rest.contains(y) <==> next.contains(y) || y == x);
                if o1.contains(y) {
                    assert(!set_of(rest).contains(y));
                }
            }
        }
        i += 1;
    }
    proof {
        assert(items@.skip(i as int).len() == 0);
        assert(set_of(items@.skip(i as int)) =~= ISet::empty());
    }
}

/// The owed releases.
pub(super) fn again<O: NotedOs>(
    os: &mut O,
    h: &mut Ghost<Seq<Happened>>,
    l: &[Entry],
    owed: &mut Vec<Item>,
)
    requires
        split(old(h)@, old(os), l@, old(owed)@, ISet::empty()),
    ensures
        split(final(h)@, final(os), l@, final(owed)@, ISet::empty()),
        between(old(h)@, final(h)@, ISet::empty(), set_of(old(owed)@)),
        only_releases(final(h)@, old(h)@.len() as int, final(h)@.len() as int, set_of(old(owed)@)),
        forall|x: Item| #[trigger] final(owed)@.contains(x) ==> old(owed)@.contains(x),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> final(owed)@.len() == 0,
        final(os).readings() == old(os).readings(),
        final(os).found() == old(os).found(),
{
    let mut todo: Vec<Item> = Vec::new();
    core::mem::swap(owed, &mut todo);
    proof {
        assert(owed@.len() == 0);
        assert forall|x: Item| #[trigger]
            down_after(h@).contains(x) <==> in_list(l@, x) || owed@.contains(x) || set_of(
                todo@,
            ).contains(x) by {}
    }
    let_go(os, h, l, owed, &todo);
}

/// Sends what holds nothing down: a move, steps of a wheel.
pub(super) fn pass<O: NotedOs>(os: &mut O, h: &mut Ghost<Seq<Happened>>, inputs: &Vec<Input>)
    requires
        core(old(h)@, old(os)),
        holds_nothing(inputs@),
    ensures
        core(final(h)@, final(os)),
        between(old(h)@, final(h)@, ISet::empty(), ISet::empty()),
        down_after(final(h)@) == down_after(old(h)@),
        final(os).refusals() >= old(os).refusals(),
        final(os).readings() == old(os).readings(),
        final(os).found() == old(os).found(),
{
    let ghost a = h@;
    let ghost t = os.taken();
    let n = os.send(inputs.as_slice());
    let ghost took = inputs@.take(n as int);
    *h = Ghost(a + took_all(took));
    proof {
        lemma_pass(a, t, os.found(), took);
    }
}

pub(super) open spec fn took_all(inputs: Seq<Input>) -> Seq<Happened> {
    inputs.map_values(|i: Input| Happened::Took(i))
}

pub(super) proof fn lemma_pass(
    a: Seq<Happened>,
    t: Seq<Input>,
    found: ISet<Item>,
    inputs: Seq<Input>,
)
    requires
        releases_ok(a),
        taken_in(a) == t,
        down_after(a) == down_in(found, t),
        holds_nothing(inputs),
    ensures
        ({
            let h = a + took_all(inputs);
            &&& releases_ok(h) && taken_in(h) == t + inputs && down_after(h) == down_after(a)
            &&& down_after(h) == down_in(found, t + inputs)
            &&& between(a, h, ISet::empty(), ISet::empty())
        }),
    decreases inputs.len(),
{
    let h = a + took_all(inputs);
    if inputs.len() == 0 {
        assert(h =~= a);
        assert(t + inputs =~= t);
        assert(a.take(a.len() as int) =~= a);
    } else {
        let less = inputs.drop_last();
        let i = inputs.last();
        assert(i == inputs[inputs.len() - 1]);
        assert forall|k: int| 0 <= k < less.len() implies input_ok(#[trigger] less[k]) && change(
            less[k],
        ) is None by {
            assert(less[k] == inputs[k]);
        }
        lemma_pass(a, t, found, less);
        let g = a + took_all(less);
        assert(h =~= g.push(Happened::Took(i)));
        lemma_push(g, i);
        assert(h.drop_last() =~= g);
        assert((t + inputs).drop_last() =~= t + less);
        assert((t + inputs) =~= (t + less).push(i));
        assert(h.take(a.len() as int) =~= a);
        assert forall|k: int| a.len() <= k < h.len() implies (
        #[trigger] h[k] matches Happened::Took(input) && change(input) is None) by {
            assert(h[k] == Happened::Took(inputs[k - a.len()]));
        }
    }
}

} // verus!
