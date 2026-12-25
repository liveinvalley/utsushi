//! Sending items, and what that does to the sequence of inputs.
use super::items::*;
use super::*;

verus! {

/// `after` is `before` and more. `Left` was added only for items of `left`.
pub(super) open spec fn grown(
    before: Seq<Happened>,
    after: Seq<Happened>,
    left: ISet<Item>,
) -> bool {
    &&& before.len() <= after.len()
    &&& after.take(before.len() as int) == before
    &&& forall|i: int|
        before.len() <= i < after.len() ==> match #[trigger] after[i] {
            Happened::Left(item) => left.contains(item),
            Happened::Took(_) => true,
        }
}

pub(super) proof fn lemma_grown(
    a: Seq<Happened>,
    b: Seq<Happened>,
    c: Seq<Happened>,
    left: ISet<Item>,
)
    requires
        grown(a, b, left),
        grown(b, c, left) || grown(b, c, ISet::empty()),
    ensures
        grown(a, c, left),
{
    assert(c.take(a.len() as int) =~= b.take(a.len() as int));
    assert forall|i: int| a.len() <= i < c.len() implies match #[trigger] c[i] {
        Happened::Left(item) => left.contains(item),
        Happened::Took(_) => true,
    } by {
        if i < b.len() {
            assert(c.take(b.len() as int)[i] == b[i]);
        }
    }
}

pub(super) open spec fn took(inputs: Seq<Input>) -> Seq<Happened> {
    Seq::new(inputs.len(), |i: int| Happened::Took(inputs[i]))
}

/// The inputs: `first`, which hold nothing, then a press or release of each
/// item.
spec fn batch(inputs: Seq<Input>, first: Seq<Input>, items: Seq<Item>, down: bool) -> bool {
    &&& inputs.len() == first.len() + items.len()
    &&& forall|i: int| 0 <= i < first.len() ==> change(#[trigger] inputs[i]) is None
    &&& forall|i: int|
        first.len() <= i < inputs.len() ==> change(#[trigger] inputs[i]) == Some(
            (items[i - first.len()], down),
        )
}

/// How many of the items Windows took.
spec fn items_taken(first: Seq<Input>, r: int) -> int {
    if r <= first.len() {
        0
    } else {
        r - first.len()
    }
}

/// What is down after Windows took these items.
pub(super) open spec fn changed(
    before: ISet<Item>,
    after: ISet<Item>,
    taken: Seq<Item>,
    down: bool,
) -> bool {
    forall|item: Item| #[trigger]
        after.contains(item) <==> if down {
            before.contains(item) || taken.contains(item)
        } else {
            before.contains(item) && !taken.contains(item)
        }
}

proof fn lemma_batch(
    h: Seq<Happened>,
    inputs: Seq<Input>,
    first: Seq<Input>,
    items: Seq<Item>,
    down: bool,
    r: int,
)
    requires
        releases_ok(h),
        batch(inputs, first, items, down),
        0 <= r <= inputs.len(),
        !down ==> items.no_duplicates() && forall|i: int|
            0 <= i < items.len() ==> down_after(h).contains(#[trigger] items[i]),
    ensures
        ({
            let after = h + took(inputs.take(r));
            &&& releases_ok(after)
            &&& taken_in(after) == taken_in(h) + inputs.take(r)
            &&& changed(down_after(h), down_after(after), items.take(items_taken(first, r)), down)
            &&& grown(h, after, ISet::empty())
        }),
    decreases r,
{
    let after = h + took(inputs.take(r));
    assert(after.take(h.len() as int) =~= h);
    if r == 0 {
        assert(after =~= h);
        assert(taken_in(h) + inputs.take(0) =~= taken_in(h));
    } else {
        lemma_batch(h, inputs, first, items, down, r - 1);
        let prev = h + took(inputs.take(r - 1));
        let last = inputs[r - 1];
        assert(after =~= prev.push(Happened::Took(last)));
        assert(after.drop_last() =~= prev);
        assert(inputs.take(r) =~= inputs.take(r - 1).push(last));
        assert(taken_in(after) =~= taken_in(h) + inputs.take(r));
        let (n, m) = (items_taken(first, r - 1), items_taken(first, r));
        let (was, now) = (items.take(n), items.take(m));
        if r > first.len() {
            let item = items[n];
            assert(change(last) == Some((item, down)));
            assert(now =~= was.push(item));
            assert forall|x: Item| #[trigger] now.contains(x) <==> was.contains(x) || x == item by {
                if was.contains(x) {
                    let i = choose|i: int| 0 <= i < was.len() && was[i] == x;
                    assert(now[i] == x);
                }
                assert(now[n] == item);
                if now.contains(x) && x != item {
                    let i = choose|i: int| 0 <= i < now.len() && now[i] == x;
                    assert(was[i] == x);
                }
            }
            if !down {
                assert(!was.contains(item)) by {
                    if was.contains(item) {
                        let i = choose|i: int| 0 <= i < was.len() && was[i] == item;
                        assert(items[i] == items[n]);
                    }
                }
                assert(down_after(prev).contains(item));
            }
        } else {
            assert(change(last) is None);
            assert(now =~= was);
        }
        assert forall|i: int| 0 <= i < after.len() implies match #[trigger] after[i] {
            Happened::Took(input) => change(input) matches Some((item, false)) ==> down_after(
                after.take(i),
            ).contains(item),
            Happened::Left(_) => true,
        } by {
            if i < prev.len() {
                assert(after[i] == prev[i]);
                assert(after.take(i) =~= prev.take(i));
            } else {
                assert(after.take(i) =~= prev);
            }
        }
    }
}

/// Sends `first`, then a press (`down`) or release of each item, in one call.
/// Returns how many of the items Windows took.
pub(super) fn send<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    first: Vec<Input>,
    items: &Vec<Item>,
    down: bool,
) -> (r: usize)
    requires
        releases_ok(old(happened)@),
        taken_in(old(happened)@) == old(os).taken(),
        holds_nothing(first@),
        all_sendable(items@),
        old(os).layouts().len() > 0 || forall|i: int|
            0 <= i < items@.len() ==> !(#[trigger] items@[i] is Virtual),
        !down ==> items@.no_duplicates() && forall|i: int|
            0 <= i < items@.len() ==> down_after(old(happened)@).contains(#[trigger] items@[i]),
    ensures
        r <= items@.len(),
        releases_ok(final(happened)@),
        taken_in(final(happened)@) == final(os).taken(),
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> r == items@.len(),
        changed(
            down_after(old(happened)@),
            down_after(final(happened)@),
            items@.take(r as int),
            down,
        ),
        grown(old(happened)@, final(happened)@, ISet::empty()),
        !down && first@.len() == 0 ==> only_releases(
            final(happened)@,
            old(happened)@.len() as int,
            final(happened)@.len() as int,
            ISet::new(|item: Item| items@.contains(item)),
        ),
{
    let ghost h = happened@;
    let ghost start = first@;
    let mut inputs = first;
    let before = inputs.len();
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items@.len(),
            before == start.len(),
            inputs@.len() == start.len() + i,
            holds_nothing(start),
            all_sendable(items@),
            os.layouts().len() > 0 || forall|i: int|
                0 <= i < items@.len() ==> !(#[trigger] items@[i] is Virtual),
            forall|k: int| 0 <= k < start.len() ==> #[trigger] inputs@[k] == start[k],
            forall|k: int| 0 <= k < inputs@.len() ==> input_ok(#[trigger] inputs@[k]),
            forall|k: int|
                start.len() <= k < inputs@.len() ==> change(#[trigger] inputs@[k]) == Some(
                    (items@[k - start.len()], down),
                ),
        decreases items.len() - i,
    {
        let input = input_for(os, items[i], down);
        inputs.push(input);
        i += 1;
    }
    if inputs.is_empty() {
        proof {
            assert(h.take(h.len() as int) =~= h);
        }
        return 0;
    }
    let r = os.send(inputs.as_slice());
    proof {
        assert(batch(inputs@, start, items@, down)) by {
            assert forall|i: int| 0 <= i < start.len() implies change(
                #[trigger] inputs@[i],
            ) is None by {
                assert(inputs@[i] == start[i]);
            }
        }
        lemma_batch(h, inputs@, start, items@, down, r as int);
    }
    *happened = Ghost(h + took(inputs@.take(r as int)));
    proof {
        if !down && start.len() == 0 {
            assert forall|i: int| h.len() <= i < happened@.len() implies (
            #[trigger] happened@[i] matches Happened::Took(input) && change(input) matches Some(
                (item, false),
            ) && items@.contains(item)) by {
                let k = i - h.len();
                assert(change(inputs@[k]) == Some((items@[k], down)));
            }
        }
    }
    if r > before {
        r - before
    } else {
        0
    }
}

} // verus!
