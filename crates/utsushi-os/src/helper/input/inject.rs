//! The bodies and proofs of [`Injector`].
//!
//! While a message is carried out, the connection it is about is taken out of
//! the list. What is down is then in one of four places ([`place`]): with the
//! other connections, left by the last helper, with this connection, or in a
//! list of items that are about to be released.

use super::items::*;
use super::send::*;
use super::*;
use utsushi_ipc::control::HeldKey;

verus! {

// ---- Where an item is held ----------------------------------------------------

pub(super) open spec fn key_has(keys: Seq<(HeldKey, Vec<Item>)>, item: Item) -> bool {
    exists|k: int| #![trigger keys[k]] 0 <= k < keys.len() && keys[k].1@.contains(item)
}

pub(super) open spec fn owns(h: Holder, item: Item) -> bool {
    key_has(h.keys@, item) || in_mask(h.buttons, item)
}

pub(super) open spec fn any_has(cs: Seq<Holder>, item: Item) -> bool {
    exists|i: int| 0 <= i < cs.len() && owns(#[trigger] cs[i], item)
}

/// One of the four places holds the item.
pub(super) open spec fn place(
    cs: Seq<Holder>,
    left: Seq<Item>,
    cur: Holder,
    extra: Seq<Item>,
    item: Item,
) -> bool {
    any_has(cs, item) || left.contains(item) || owns(cur, item) || extra.contains(item)
}

/// H-1 while a message is carried out: an item is down exactly while one of
/// the places holds it.
pub(super) open spec fn good(
    h: Seq<Happened>,
    taken: Seq<Input>,
    cs: Seq<Holder>,
    left: Seq<Item>,
    cur: Holder,
    extra: Seq<Item>,
) -> bool {
    &&& releases_ok(h)
    &&& taken_in(h) == taken
    &&& forall|item: Item| #[trigger]
        down_after(h).contains(item) <==> place(cs, left, cur, extra, item)
}

pub(super) proof fn lemma_push_holder(rest: Seq<Holder>, h: Holder)
    ensures
        forall|item: Item| #[trigger]
            any_has(rest.push(h), item) <==> any_has(rest, item) || owns(h, item),
{
    let cs = rest.push(h);
    assert forall|item: Item| #[trigger]
        any_has(cs, item) <==> any_has(rest, item) || owns(h, item) by {
        if any_has(rest, item) {
            let i = choose|i: int| 0 <= i < rest.len() && owns(#[trigger] rest[i], item);
            assert(owns(cs[i], item));
        }
        if owns(h, item) {
            assert(owns(cs[rest.len() as int], item));
        }
        if any_has(cs, item) {
            let i = choose|i: int| 0 <= i < cs.len() && owns(#[trigger] cs[i], item);
            if i < rest.len() {
                assert(owns(rest[i], item));
            }
        }
    }
}

pub(super) proof fn lemma_insert_holder(rest: Seq<Holder>, n: int, h: Holder)
    requires
        0 <= n <= rest.len(),
    ensures
        forall|item: Item| #[trigger]
            any_has(rest.insert(n, h), item) <==> any_has(rest, item) || owns(h, item),
{
    let cs = rest.insert(n, h);
    assert forall|item: Item| #[trigger]
        any_has(cs, item) <==> any_has(rest, item) || owns(h, item) by {
        if any_has(rest, item) {
            let i = choose|i: int| 0 <= i < rest.len() && owns(#[trigger] rest[i], item);
            assert(owns(
                cs[if i < n {
                    i
                } else {
                    i + 1
                }],
                item,
            ));
        }
        if owns(h, item) {
            assert(owns(cs[n], item));
        }
        if any_has(cs, item) {
            let i = choose|i: int| 0 <= i < cs.len() && owns(#[trigger] cs[i], item);
            if i != n {
                assert(owns(
                    rest[if i < n {
                        i
                    } else {
                        i - 1
                    }],
                    item,
                ));
            }
        }
    }
}

pub(super) proof fn lemma_insert_key(
    rest: Seq<(HeldKey, Vec<Item>)>,
    n: int,
    e: (HeldKey, Vec<Item>),
)
    requires
        0 <= n <= rest.len(),
    ensures
        forall|item: Item| #[trigger]
            key_has(rest.insert(n, e), item) <==> key_has(rest, item) || e.1@.contains(item),
{
    let keys = rest.insert(n, e);
    assert forall|item: Item| #[trigger]
        key_has(keys, item) <==> key_has(rest, item) || e.1@.contains(item) by {
        if key_has(rest, item) {
            let k = choose|k: int|
                #![trigger rest[k]]
                0 <= k < rest.len() && rest[k].1@.contains(item);
            assert(keys[if k < n {
                k
            } else {
                k + 1
            }].1@.contains(item));
        }
        if e.1@.contains(item) {
            assert(keys[n].1@.contains(item));
        }
        if key_has(keys, item) {
            let k = choose|k: int|
                #![trigger keys[k]]
                0 <= k < keys.len() && keys[k].1@.contains(item);
            if k != n {
                assert(rest[if k < n {
                    k
                } else {
                    k - 1
                }].1@.contains(item));
            }
        }
    }
}

pub(super) fn holder_has(h: &Holder, item: Item) -> (r: bool)
    ensures
        r <==> owns(*h, item),
{
    if let Item::Button(b) = item {
        if (b == 1 || b == 2 || b == 4) && h.buttons & b != 0 {
            return true;
        }
    }
    let mut k: usize = 0;
    while k < h.keys.len()
        invariant
            k <= h.keys@.len(),
            forall|j: int| 0 <= j < k ==> !(#[trigger] h.keys@[j]).1@.contains(item),
        decreases h.keys.len() - k,
    {
        if contains(&h.keys[k].1, item) {
            assert(h.keys@[k as int].1@.contains(item));
            return true;
        }
        k += 1;
    }
    false
}

/// Another holder than the one that lets go has the item.
pub(super) fn elsewhere(cs: &Vec<Holder>, left: &Vec<Item>, cur: &Holder, item: Item) -> (r: bool)
    ensures
        r <==> place(cs@, left@, *cur, Seq::empty(), item),
{
    if contains(left, item) || holder_has(cur, item) {
        return true;
    }
    let mut i: usize = 0;
    while i < cs.len()
        invariant
            i <= cs@.len(),
            forall|j: int| 0 <= j < i ==> !owns(#[trigger] cs@[j], item),
        decreases cs.len() - i,
    {
        if holder_has(&cs[i], item) {
            assert(owns(cs@[i as int], item));
            return true;
        }
        i += 1;
    }
    false
}

/// A holder that holds nothing.
pub(super) fn nobody(connection: u64) -> (r: Holder)
    ensures
        r.connection == connection,
        r.keys@ == Seq::<(HeldKey, Vec<Item>)>::empty(),
        r.buttons == 0,
        r.mask == 0,
        forall|item: Item| !#[trigger] owns(r, item),
{
    let keys: Vec<(HeldKey, Vec<Item>)> = Vec::new();
    let r = Holder { connection, keys, buttons: 0, mask: 0 };
    proof {
        assert(r.keys@ =~= Seq::empty());
        lemma_masks(0, 0);
    }
    r
}

// ---- Releasing ----------------------------------------------------------------

/// Releases those of `items` that nothing else holds, in this order. Returns
/// those that Windows refused to release.
pub(super) fn release<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &Holder,
    items: &Vec<Item>,
) -> (r: Vec<Item>)
    requires
        good(old(happened)@, old(os).taken(), cs@, left@, *cur, items@),
        items@.no_duplicates(),
        all_sendable(items@),
        old(os).layouts().len() > 0 || forall|i: int|
            0 <= i < items@.len() ==> !(#[trigger] items@[i] is Virtual),
    ensures
        good(final(happened)@, final(os).taken(), cs@, left@, *cur, r@),
        r@.no_duplicates(),
        all_sendable(r@),
        forall|item: Item| #[trigger] r@.contains(item) ==> items@.contains(item),
        final(os).layouts() == old(os).layouts(),
        final(os).all_taken() ==> old(os).all_taken() && r@.len() == 0,
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost h = happened@;
    let mut todo: Vec<Item> = Vec::new();
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items@.len(),
            items@.no_duplicates(),
            all_sendable(items@),
            all_sendable(todo@),
            todo@.no_duplicates(),
            forall|k: int|
                0 <= k < todo@.len() ==> items@.take(i as int).contains(#[trigger] todo@[k])
                    && !place(cs@, left@, *cur, Seq::empty(), todo@[k]),
            forall|k: int|
                0 <= k < i ==> todo@.contains(#[trigger] items@[k]) || place(
                    cs@,
                    left@,
                    *cur,
                    Seq::empty(),
                    items@[k],
                ),
        decreases items.len() - i,
    {
        let ghost (was, before) = (todo@, items@.take(i as int));
        let item = items[i];
        proof {
            let now = items@.take(i + 1);
            assert(now[i as int] == item);
            assert forall|x: Item| before.contains(x) implies now.contains(x) && x != item by {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == x;
                assert(now[k] == x);
                assert(items@[k] != items@[i as int]);
            }
        }
        if !elsewhere(cs, left, cur, item) {
            todo.push(item);
            proof {
                assert(todo@[was.len() as int] == item);
                assert forall|x: Item| #[trigger] was.contains(x) implies todo@.contains(x) by {
                    let k = choose|k: int| 0 <= k < was.len() && was[k] == x;
                    assert(todo@[k] == x);
                }
            }
        }
        i += 1;
    }
    proof {
        assert(items@.take(i as int) =~= items@);
        assert forall|k: int| 0 <= k < todo@.len() implies down_after(h).contains(
            #[trigger] todo@[k],
        ) by {
            assert(items@.contains(todo@[k]));
            assert(place(cs@, left@, *cur, items@, todo@[k]));
        }
        if os.layouts().len() == 0 {
            assert forall|k: int| 0 <= k < todo@.len() implies !(
            #[trigger] todo@[k] is Virtual) by {
                assert(items@.contains(todo@[k]));
            }
        }
    }
    let n = send(os, happened, Vec::new(), &todo, false);
    let r = tail(&todo, n);
    proof {
        let gone = todo@.take(n as int);
        lemma_split(todo@, n as int);
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(cs@, left@, *cur, r@, item) by {
            assert(down_after(h).contains(item) <==> place(cs@, left@, *cur, items@, item));
            if todo@.contains(item) {
                let k = choose|k: int| 0 <= k < todo@.len() && todo@[k] == item;
                assert(items@.contains(todo@[k]));
                assert(!place(cs@, left@, *cur, Seq::empty(), todo@[k]));
            }
            if items@.contains(item) {
                let k = choose|k: int| 0 <= k < items@.len() && items@[k] == item;
                assert(todo@.contains(items@[k]) || place(
                    cs@,
                    left@,
                    *cur,
                    Seq::empty(),
                    items@[k],
                ));
            }
        }
        assert forall|item: Item| #[trigger] r@.contains(item) implies items@.contains(item) by {
            assert(todo@.contains(item));
            let k = choose|k: int| 0 <= k < todo@.len() && todo@[k] == item;
            assert(items@.contains(todo@[k]));
        }
    }
    r
}

pub(super) fn tail(items: &Vec<Item>, n: usize) -> (r: Vec<Item>)
    requires
        n <= items@.len(),
    ensures
        r@ == items@.skip(n as int),
{
    let mut r: Vec<Item> = Vec::new();
    let mut i = n;
    while i < items.len()
        invariant
            n <= i <= items@.len(),
            r@ =~= items@.subrange(n as int, i as int),
        decreases items.len() - i,
    {
        r.push(items[i]);
        i += 1;
    }
    assert(r@ =~= items@.skip(n as int));
    r
}

pub(super) fn head(items: &Vec<Item>, n: usize) -> (r: Vec<Item>)
    requires
        n <= items@.len(),
    ensures
        r@ == items@.take(n as int),
{
    let mut r: Vec<Item> = Vec::new();
    let mut i: usize = 0;
    while i < n
        invariant
            i <= n <= items@.len(),
            r@ =~= items@.take(i as int),
        decreases n - i,
    {
        r.push(items[i]);
        i += 1;
    }
    r
}

/// The two parts of a list without repetitions.
pub(super) proof fn lemma_split(items: Seq<Item>, n: int)
    requires
        0 <= n <= items.len(),
        items.no_duplicates(),
    ensures
        forall|x: Item|
            #![trigger items.contains(x)]
            #![trigger items.take(n).contains(x)]
            #![trigger items.skip(n).contains(x)]
            {
                &&& items.contains(x) <==> items.take(n).contains(x) || items.skip(n).contains(x)
                &&& !(items.take(n).contains(x) && items.skip(n).contains(x))
            },
        items.take(n).no_duplicates(),
        items.skip(n).no_duplicates(),
        all_sendable(items) ==> all_sendable(items.take(n)) && all_sendable(items.skip(n)),
{
    let (a, b) = (items.take(n), items.skip(n));
    assert forall|x: Item|
        #![trigger items.contains(x)]
        #![trigger a.contains(x)]
        #![trigger b.contains(x)]
        {
            &&& items.contains(x) <==> a.contains(x) || b.contains(x)
            &&& !(a.contains(x) && b.contains(x))
        } by {
        if items.contains(x) {
            let i = choose|i: int| 0 <= i < items.len() && items[i] == x;
            if i < n {
                assert(a[i] == x);
            } else {
                assert(b[i - n] == x);
            }
        }
        if a.contains(x) {
            let i = choose|i: int| 0 <= i < a.len() && a[i] == x;
            assert(items[i] == x);
            if b.contains(x) {
                let j = choose|j: int| 0 <= j < b.len() && b[j] == x;
                assert(items[j + n] == x);
            }
        }
        if b.contains(x) {
            let j = choose|j: int| 0 <= j < b.len() && b[j] == x;
            assert(items[j + n] == x);
        }
    }
}

// ---- The record ---------------------------------------------------------------

pub(super) open spec fn distinct(cs: Seq<Holder>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < cs.len() ==> (#[trigger] cs[i]).connection != (#[trigger] cs[j]).connection
}

pub(super) open spec fn recorded(cs: Seq<Holder>, connection: u64) -> bool {
    exists|i: int| 0 <= i < cs.len() && (#[trigger] cs[i]).connection == connection
}

/// What is always true of one connection's record.
pub(super) open spec fn holder_ok(h: Holder) -> bool {
    &&& h.buttons & HELD_BUTTONS == h.buttons
    &&& forall|k: int|
        0 <= k < h.keys@.len() ==> (#[trigger] h.keys@[k]).1@.no_duplicates() && all_sendable(
            h.keys@[k].1@,
        )
    &&& forall|j: int, k: int|
        0 <= j < k < h.keys@.len() ==> !same((#[trigger] h.keys@[j]).0, (#[trigger] h.keys@[k]).0)
}

pub(super) open spec fn same(a: HeldKey, b: HeldKey) -> bool {
    is_key(a, b.keysym, b.scancode)
}

/// The record is exactly what the service's record of the same messages says.
pub(super) open spec fn exact(h: Holder, held: Held, layout: Layout) -> bool {
    &&& h.buttons == held.buttons
    &&& h.keys@.len() == held.keys.len()
    &&& forall|k: int|
        0 <= k < h.keys@.len() ==> (#[trigger] h.keys@[k]).0 == held.keys[k] && h.keys@[k].1@
            == key_items(layout, held.keys[k])
}

pub(super) open spec fn one(layouts: Seq<Layout>) -> bool {
    forall|i: int| 0 <= i < layouts.len() ==> #[trigger] layouts[i] == layouts.last()
}

/// The facts for the proofs: [`Injector::wf`].
pub(super) open spec fn holders_ok(
    cs: Seq<Holder>,
    held: Map<u64, Held>,
    all_taken: bool,
    layouts: Seq<Layout>,
) -> bool {
    &&& distinct(cs)
    &&& forall|i: int|
        0 <= i < cs.len() ==> one_ok(
            #[trigger] cs[i],
            held_by(held, cs[i].connection),
            all_taken,
            layouts,
        )
    &&& forall|c: u64|
        !#[trigger] recorded(cs, c) ==> held_by(held, c).keys.len() == 0 && held_by(held, c).buttons
            == 0
        // The layout is read before the first key is pressed.
    &&& layouts.len() == 0 ==> forall|c: u64| (#[trigger] held_by(held, c)).keys.len() == 0
}

pub(super) open spec fn one_ok(
    h: Holder,
    held: Held,
    all_taken: bool,
    layouts: Seq<Layout>,
) -> bool {
    &&& holder_ok(h)
    &&& h.mask & HELD_BUTTONS == held.buttons
    &&& layouts.len() == 0 ==> h.keys@.len() == 0
    &&& all_taken && one(layouts) ==> exact(h, held, usable(layouts.last()))
}

/// Reading the layout once more keeps the facts.
pub(super) proof fn lemma_read(
    cs: Seq<Holder>,
    held: Map<u64, Held>,
    all_taken: bool,
    before: Seq<Layout>,
    after: Seq<Layout>,
)
    requires
        holders_ok(cs, held, all_taken, before),
        after.len() == before.len() + 1,
        after.drop_last() == before,
    ensures
        holders_ok(cs, held, all_taken, after),
{
    assert forall|i: int| 0 <= i < cs.len() implies one_ok(
        #[trigger] cs[i],
        held_by(held, cs[i].connection),
        all_taken,
        after,
    ) by {
        let (h, k) = (cs[i], held_by(held, cs[i].connection));
        assert(one_ok(h, k, all_taken, before));
        if all_taken && one(after) {
            assert forall|j: int| 0 <= j < before.len() implies #[trigger] before[j]
                == before.last() by {
                assert(after[j] == before[j]);
                assert(after[before.len() - 1] == before.last());
            }
            if before.len() > 0 {
                assert(after[before.len() - 1] == before.last());
            }
        }
    }
}

/// Takes the record of `connection` out; an empty one if there is none.
pub(super) fn take(cs: &mut Vec<Holder>, connection: u64) -> (r: Holder)
    requires
        distinct(old(cs)@),
    ensures
        r.connection == connection,
        distinct(final(cs)@),
        !recorded(final(cs)@, connection),
        forall|j: int| 0 <= j < final(cs)@.len() ==> old(cs)@.contains(#[trigger] final(cs)@[j]),
        forall|c: u64|
            c != connection ==> (#[trigger] recorded(final(cs)@, c) <==> recorded(old(cs)@, c)),
        old(cs)@.contains(r) || {
            &&& !recorded(old(cs)@, connection)
            &&& r.keys@ == Seq::<(HeldKey, Vec<Item>)>::empty()
            &&& r.buttons == 0
            &&& r.mask == 0
        },
        forall|item: Item| #[trigger]
            any_has(old(cs)@, item) <==> any_has(final(cs)@, item) || owns(r, item),
{
    let ghost before = cs@;
    let mut i: usize = 0;
    while i < cs.len()
        invariant
            cs@ == before,
            distinct(before),
            old(cs)@ == before,
            i <= before.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] before[k]).connection != connection,
        decreases cs.len() - i,
    {
        if cs[i].connection == connection {
            let r = cs.remove(i);
            proof {
                let after = cs@;
                assert forall|j: int| 0 <= j < after.len() implies before.contains(
                    #[trigger] after[j],
                ) && after[j].connection != connection by {
                    assert(after[j] == before[if j < i {
                        j
                    } else {
                        j + 1
                    }]);
                }
                assert forall|c: u64| c != connection implies (#[trigger] recorded(after, c)
                    <==> recorded(before, c)) by {
                    if recorded(before, c) {
                        let j = choose|j: int|
                            0 <= j < before.len() && (#[trigger] before[j]).connection == c;
                        assert(after[if j < i {
                            j
                        } else {
                            j - 1
                        }] == before[j]);
                    }
                }
                assert(after.insert(i as int, r) =~= before);
                lemma_insert_holder(after, i as int, r);
            }
            return r;
        }
        i += 1;
    }
    proof {
        assert(forall|j: int| 0 <= j < before.len() ==> before.contains(#[trigger] before[j]));
    }
    nobody(connection)
}

/// What [`take`] gives.
pub(super) proof fn lemma_taken(
    before: Seq<Holder>,
    h: Holder,
    held: Map<u64, Held>,
    all_taken: bool,
    layouts: Seq<Layout>,
)
    requires
        holders_ok(before, held, all_taken, layouts),
        before.contains(h) || {
            &&& !recorded(before, h.connection)
            &&& h.keys@ == Seq::<(HeldKey, Vec<Item>)>::empty()
            &&& h.buttons == 0
            &&& h.mask == 0
        },
    ensures
        one_ok(h, held_by(held, h.connection), all_taken, layouts),
{
    if before.contains(h) {
        let i = choose|i: int| 0 <= i < before.len() && before[i] == h;
        assert(one_ok(before[i], held_by(held, before[i].connection), all_taken, layouts));
    } else {
        assert(0u8 & HELD_BUTTONS == 0) by (compute);
    }
}

/// The facts after the message: `rest` is what [`take`] left, `h` the
/// connection's record now, if it is kept.
pub(super) proof fn lemma_put(
    before: Seq<Holder>,
    rest: Seq<Holder>,
    connection: u64,
    h: Option<Holder>,
    held: Map<u64, Held>,
    after: Map<u64, Held>,
    was_taken: bool,
    all_taken: bool,
    layouts: Seq<Layout>,
)
    requires
        holders_ok(before, held, was_taken, layouts),
        all_taken ==> was_taken,
        distinct(rest),
        !recorded(rest, connection),
        forall|j: int| 0 <= j < rest.len() ==> before.contains(#[trigger] rest[j]),
        forall|c: u64| c != connection ==> (#[trigger] recorded(rest, c) <==> recorded(before, c)),
        forall|c: u64| c != connection ==> #[trigger] held_by(after, c) == held_by(held, c),
        layouts.len() == 0 ==> held_by(after, connection).keys.len() == 0,
        match h {
            Some(h) => h.connection == connection && one_ok(
                h,
                held_by(after, connection),
                all_taken,
                layouts,
            ),
            None => held_by(after, connection).keys.len() == 0 && held_by(after, connection).buttons
                == 0,
        },
    ensures
        holders_ok(
            match h {
                Some(h) => rest.push(h),
                None => rest,
            },
            after,
            all_taken,
            layouts,
        ),
{
    let cs = match h {
        Some(h) => rest.push(h),
        None => rest,
    };
    assert forall|i: int| 0 <= i < rest.len() implies one_ok(
        #[trigger] rest[i],
        held_by(after, rest[i].connection),
        all_taken,
        layouts,
    ) by {
        assert(recorded(rest, rest[i].connection));
        let k = choose|k: int| 0 <= k < before.len() && before[k] == rest[i];
        assert(one_ok(before[k], held_by(held, before[k].connection), was_taken, layouts));
    }
    assert forall|i: int| 0 <= i < cs.len() implies one_ok(
        #[trigger] cs[i],
        held_by(after, cs[i].connection),
        all_taken,
        layouts,
    ) by {
        if i < rest.len() {
            assert(cs[i] == rest[i]);
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < cs.len() implies (#[trigger] cs[i]).connection != (
    #[trigger] cs[j]).connection by {
        assert(cs[i] == rest[i]);
        assert(recorded(rest, rest[i].connection));
        if j < rest.len() {
            assert(cs[j] == rest[j]);
        }
    }
    assert forall|c: u64| !#[trigger] recorded(cs, c) implies held_by(after, c).keys.len() == 0
        && held_by(after, c).buttons == 0 by {
        if recorded(rest, c) {
            let k = choose|k: int| 0 <= k < rest.len() && (#[trigger] rest[k]).connection == c;
            assert(cs[k].connection == c);
        }
        if h is Some && c == connection {
            assert(cs[rest.len() as int].connection == c);
        }
        if c != connection {
            assert(!recorded(before, c));
        }
    }
    if layouts.len() == 0 {
        assert forall|c: u64| (#[trigger] held_by(after, c)).keys.len() == 0 by {
            assert(held_by(held, c).keys.len() == 0);
        }
    }
}

// ---- One key ------------------------------------------------------------------

pub(super) fn find(h: &Holder, keysym: u32, scancode: Option<u32>) -> (r: Option<usize>)
    ensures
        match r {
            Some(k) => k < h.keys@.len() && is_key(h.keys@[k as int].0, keysym, scancode),
            None => forall|k: int|
                0 <= k < h.keys@.len() ==> !is_key((#[trigger] h.keys@[k]).0, keysym, scancode),
        },
{
    let mut k: usize = 0;
    while k < h.keys.len()
        invariant
            k <= h.keys@.len(),
            forall|j: int| 0 <= j < k ==> !is_key((#[trigger] h.keys@[j]).0, keysym, scancode),
        decreases h.keys.len() - k,
    {
        if same_key(h.keys[k].0, keysym, scancode) {
            return Some(k);
        }
        k += 1;
    }
    None
}

pub(super) fn shortcut(h: &Holder) -> (r: bool)
    ensures
        r <==> exists|k: int|
            0 <= k < h.keys@.len() && (#[trigger] h.keys@[k]).0.scancode is None
                && is_shortcut_modifier(h.keys@[k].0.keysym),
{
    let mut k: usize = 0;
    while k < h.keys.len()
        invariant
            k <= h.keys@.len(),
            forall|j: int|
                0 <= j < k ==> !((#[trigger] h.keys@[j]).0.scancode is None && is_shortcut_modifier(
                    h.keys@[j].0.keysym,
                )),
        decreases h.keys.len() - k,
    {
        if h.keys[k].0.scancode.is_none() && shortcut_modifier(h.keys[k].0.keysym) {
            return true;
        }
        k += 1;
    }
    false
}

/// A key event of the connection `cur`.
pub(super) fn key<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
    keysym: u32,
    scancode: Option<u32>,
    down: bool,
    held: Ghost<Held>,
)
    requires
        good(old(happened)@, old(os).taken(), cs@, left@, *old(cur), Seq::empty()),
        one_ok(*old(cur), held@, old(os).all_taken(), old(os).layouts()),
        old(os).layouts().len() > 0,
    ensures
        good(final(happened)@, final(os).taken(), cs@, left@, *final(cur), Seq::empty()),
        final(cur).connection == old(cur).connection,
        one_ok(
            *final(cur),
            Held { keys: key_event(held@.keys, keysym, scancode, down), ..held@ },
            final(os).all_taken(),
            final(os).layouts(),
        ),
        final(os).layouts() == old(os).layouts(),
        final(os).all_taken() ==> old(os).all_taken(),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    if down {
        press(os, happened, cs, left, cur, keysym, scancode, held);
    } else {
        let_go(os, happened, cs, left, cur, keysym, scancode, held);
    }
}

pub(super) fn press<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
    keysym: u32,
    scancode: Option<u32>,
    held: Ghost<Held>,
)
    requires
        good(old(happened)@, old(os).taken(), cs@, left@, *old(cur), Seq::empty()),
        one_ok(*old(cur), held@, old(os).all_taken(), old(os).layouts()),
        old(os).layouts().len() > 0,
    ensures
        good(final(happened)@, final(os).taken(), cs@, left@, *final(cur), Seq::empty()),
        final(cur).connection == old(cur).connection,
        one_ok(
            *final(cur),
            Held { keys: key_event(held@.keys, keysym, scancode, true), ..held@ },
            final(os).all_taken(),
            final(os).layouts(),
        ),
        final(os).layouts() == old(os).layouts(),
        final(os).all_taken() ==> old(os).all_taken(),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost (h, before) = (happened@, *cur);
    let ghost clean = os.all_taken() && one(os.layouts());
    if let Some(k) = find(cur, keysym, scancode) {
        // Auto-repeat: presses the same items again.
        let n = send(os, happened, Vec::new(), &cur.keys[k].1, true);
        proof {
            let items = cur.keys@[k as int].1@;
            lemma_split(items, n as int);
            assert forall|item: Item| #[trigger]
                down_after(happened@).contains(item) <==> place(
                    cs@,
                    left@,
                    *cur,
                    Seq::empty(),
                    item,
                ) by {
                assert(down_after(h).contains(item) <==> place(
                    cs@,
                    left@,
                    *cur,
                    Seq::empty(),
                    item,
                ));
                if items.take(n as int).contains(item) {
                    assert(items.contains(item));
                    assert(key_has(cur.keys@, item));
                }
            }
            if clean {
                assert(is_key(held@.keys[k as int], keysym, scancode));
                assert(key_event(held@.keys, keysym, scancode, true) == held@.keys);
            }
        }
        return;
    }
    let key = HeldKey { keysym, scancode, shortcut: shortcut(cur) };
    let items = items_of(os, key);
    if items.is_empty() {
        os.unmapped();
    }
    let n = send(os, happened, Vec::new(), &items, true);
    let taken = head(&items, n);
    proof {
        lemma_split(items@, n as int);
    }
    if n == items.len() || n > 0 {
        cur.keys.push((key, taken));
        proof {
            let was = before.keys@;
            let e = (key, taken);
            assert(cur.keys@ =~= was.insert(was.len() as int, e));
            lemma_insert_key(was, was.len() as int, e);
        }
    }
    proof {
        if clean && os.all_taken() {
            assert(taken@ =~= items@);
            assert(cur.keys@.drop_last() =~= before.keys@);
            lemma_pressed(before, held@, usable(os.layouts().last()), *cur, key);
        }
    }
}

/// The record stays exact when a new key is pressed and Windows takes it.
pub(super) proof fn lemma_pressed(
    before: Holder,
    held: Held,
    layout: Layout,
    after: Holder,
    key: HeldKey,
)
    requires
        exact(before, held, layout),
        forall|k: int|
            0 <= k < before.keys@.len() ==> !is_key(
                (#[trigger] before.keys@[k]).0,
                key.keysym,
                key.scancode,
            ),
        key.shortcut <==> exists|k: int|
            0 <= k < before.keys@.len() && (#[trigger] before.keys@[k]).0.scancode is None
                && is_shortcut_modifier(before.keys@[k].0.keysym),
        after.buttons == before.buttons,
        after.keys@.len() == before.keys@.len() + 1,
        after.keys@.drop_last() == before.keys@,
        after.keys@.last().0 == key,
        after.keys@.last().1@ == key_items(layout, key),
    ensures
        exact(
            after,
            Held { keys: key_event(held.keys, key.keysym, key.scancode, true), ..held },
            layout,
        ),
{
    let keys = held.keys;
    assert forall|k: int| 0 <= k < keys.len() implies !is_key(
        #[trigger] keys[k],
        key.keysym,
        key.scancode,
    ) by {
        assert(before.keys@[k].0 == keys[k]);
    }
    assert(shortcut_held(keys) == key.shortcut) by {
        if shortcut_held(keys) {
            let k = choose|k: int|
                0 <= k < keys.len() && (#[trigger] keys[k]).scancode is None
                    && is_shortcut_modifier(keys[k].keysym);
            assert(before.keys@[k].0 == keys[k]);
        }
        if key.shortcut {
            let k = choose|k: int|
                0 <= k < before.keys@.len() && (#[trigger] before.keys@[k]).0.scancode is None
                    && is_shortcut_modifier(before.keys@[k].0.keysym);
            assert(before.keys@[k].0 == keys[k]);
        }
    }
    let new = key_event(keys, key.keysym, key.scancode, true);
    assert(new =~= keys.push(key));
    assert forall|k: int| 0 <= k < after.keys@.len() implies (#[trigger] after.keys@[k]).0 == new[k]
        && after.keys@[k].1@ == key_items(layout, new[k]) by {
        if k < before.keys@.len() {
            assert(after.keys@.drop_last()[k] == before.keys@[k]);
        }
    }
}

pub(super) fn let_go<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
    keysym: u32,
    scancode: Option<u32>,
    held: Ghost<Held>,
)
    requires
        good(old(happened)@, old(os).taken(), cs@, left@, *old(cur), Seq::empty()),
        one_ok(*old(cur), held@, old(os).all_taken(), old(os).layouts()),
        old(os).layouts().len() > 0,
    ensures
        good(final(happened)@, final(os).taken(), cs@, left@, *final(cur), Seq::empty()),
        final(cur).connection == old(cur).connection,
        one_ok(
            *final(cur),
            Held { keys: key_event(held@.keys, keysym, scancode, false), ..held@ },
            final(os).all_taken(),
            final(os).layouts(),
        ),
        final(os).layouts() == old(os).layouts(),
        final(os).all_taken() ==> old(os).all_taken(),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost before = *cur;
    let Some(k) = find(cur, keysym, scancode) else {
        // Its press was dropped or refused, or there was none.
        proof {
            assert(happened@.take(happened@.len() as int) =~= happened@);
            if os.all_taken() && one(os.layouts()) {
                assert forall|j: int| 0 <= j < held@.keys.len() implies !is_key(
                    #[trigger] held@.keys[j],
                    keysym,
                    scancode,
                ) by {
                    assert(cur.keys@[j].0 == held@.keys[j]);
                }
                lemma_filter_none(held@.keys, keysym, scancode);
            }
        }
        return;
    };
    let ghost sure = os.all_taken();
    drop_key(os, happened, cs, left, cur, k);
    proof {
        if os.all_taken() && one(os.layouts()) {
            let keys = held@.keys;
            assert forall|i: int, j: int| 0 <= i < j < keys.len() implies !same(
                #[trigger] keys[i],
                #[trigger] keys[j],
            ) by {
                assert(before.keys@[i].0 == keys[i] && before.keys@[j].0 == keys[j]);
            }
            assert(before.keys@[k as int].0 == keys[k as int]);
            lemma_filter_one(keys, k as int, keysym, scancode);
            let new = keys.remove(k as int);
            assert forall|j: int| 0 <= j < cur.keys@.len() implies (#[trigger] cur.keys@[j]).0
                == new[j] && cur.keys@[j].1@ == key_items(usable(os.layouts().last()), new[j]) by {
                let i = if j < k {
                    j
                } else {
                    j + 1
                };
                assert(cur.keys@[j] == before.keys@[i]);
            }
        }
    }
}

pub(super) proof fn lemma_filter_none(keys: Seq<HeldKey>, keysym: u32, scancode: Option<u32>)
    requires
        forall|j: int| 0 <= j < keys.len() ==> !is_key(#[trigger] keys[j], keysym, scancode),
    ensures
        keys.filter(|k: HeldKey| !is_key(k, keysym, scancode)) == keys,
    decreases keys.len(),
{
    reveal(Seq::filter);
    let keep = |k: HeldKey| !is_key(k, keysym, scancode);
    if keys.len() > 0 {
        let t = keys.drop_last();
        assert forall|j: int| 0 <= j < t.len() implies !is_key(
            #[trigger] t[j],
            keysym,
            scancode,
        ) by {
            assert(t[j] == keys[j]);
        }
        lemma_filter_none(t, keysym, scancode);
        assert(!is_key(keys[keys.len() - 1], keysym, scancode));
        assert(keys =~= t.push(keys.last()));
    } else {
        assert(keys.filter(keep) =~= keys);
    }
}

pub(super) proof fn lemma_filter_one(keys: Seq<HeldKey>, k: int, keysym: u32, scancode: Option<u32>)
    requires
        0 <= k < keys.len(),
        is_key(keys[k], keysym, scancode),
        forall|i: int, j: int|
            0 <= i < j < keys.len() ==> !same(#[trigger] keys[i], #[trigger] keys[j]),
    ensures
        keys.filter(|k: HeldKey| !is_key(k, keysym, scancode)) == keys.remove(k),
    decreases keys.len(),
{
    reveal(Seq::filter);
    let keep = |k: HeldKey| !is_key(k, keysym, scancode);
    let t = keys.drop_last();
    if k == keys.len() - 1 {
        assert forall|j: int| 0 <= j < t.len() implies !is_key(
            #[trigger] t[j],
            keysym,
            scancode,
        ) by {
            assert(t[j] == keys[j]);
            assert(!same(keys[j], keys[k]));
        }
        lemma_filter_none(t, keysym, scancode);
        assert(keys.remove(k) =~= t);
    } else {
        assert forall|i: int, j: int| 0 <= i < j < t.len() implies !same(
            #[trigger] t[i],
            #[trigger] t[j],
        ) by {
            assert(t[i] == keys[i] && t[j] == keys[j]);
        }
        lemma_filter_one(t, k, keysym, scancode);
        assert(!same(keys[k], keys[keys.len() - 1]));
        assert(keep(keys.last()));
        assert(keys.remove(k) =~= t.remove(k).push(keys.last()));
    }
}

/// Releases key `k` of the record. It stays recorded with what Windows refused
/// to release.
pub(super) fn drop_key<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
    k: usize,
)
    requires
        good(old(happened)@, old(os).taken(), cs@, left@, *old(cur), Seq::empty()),
        holder_ok(*old(cur)),
        old(os).layouts().len() > 0,
        k < old(cur).keys@.len(),
    ensures
        good(final(happened)@, final(os).taken(), cs@, left@, *final(cur), Seq::empty()),
        holder_ok(*final(cur)),
        final(cur).connection == old(cur).connection,
        final(cur).buttons == old(cur).buttons,
        final(cur).mask == old(cur).mask,
        final(cur).keys@.len() <= old(cur).keys@.len() <= final(cur).keys@.len() + 1,
        final(os).all_taken() ==> old(os).all_taken() && final(cur).keys@ == old(cur).keys@.remove(
            k as int,
        ),
        final(os).layouts() == old(os).layouts(),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost before = *cur;
    let (key, items) = cur.keys.remove(k);
    let ghost rest = cur.keys@;
    let todo = reversed(&items);
    proof {
        assert(before.keys@[k as int] == (key, items));
        assert(rest.insert(k as int, (key, items)) =~= before.keys@);
        lemma_insert_key(rest, k as int, (key, items));
        lemma_reverse(items@);
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(cs@, left@, *cur, todo@, item) by {
            assert(place(cs@, left@, before, Seq::empty(), item) <==> place(
                cs@,
                left@,
                *cur,
                todo@,
                item,
            ));
        }
        assert forall|j: int| 0 <= j < rest.len() implies #[trigger] rest[j] == before.keys@[if j
            < k {
            j
        } else {
            j + 1
        }] by {}
        assert(holder_ok(*cur));
    }
    let refused = release(os, happened, cs, left, cur, &todo);
    if !refused.is_empty() {
        let back = reversed(&refused);
        proof {
            lemma_reverse(refused@);
        }
        let ghost now = *cur;
        cur.keys.insert(k, (key, back));
        proof {
            lemma_insert_key(rest, k as int, (key, back));
            assert forall|item: Item| #[trigger]
                down_after(happened@).contains(item) <==> place(
                    cs@,
                    left@,
                    *cur,
                    Seq::empty(),
                    item,
                ) by {
                assert(place(cs@, left@, now, refused@, item) <==> place(
                    cs@,
                    left@,
                    *cur,
                    Seq::empty(),
                    item,
                ));
            }
            assert forall|j: int| 0 <= j < cur.keys@.len() implies (#[trigger] cur.keys@[j]).0
                == before.keys@[j].0 by {}
        }
    } else {
        proof {
            assert(refused@ =~= Seq::empty());
        }
    }
}

// ---- The pointer --------------------------------------------------------------

/// Masks of the buttons that stay down are equal if they are bit by bit.
pub(super) proof fn lemma_same_mask(a: u8, b: u8)
    requires
        a & HELD_BUTTONS == a,
        b & HELD_BUTTONS == b,
        forall|item: Item| #[trigger] in_mask(a, item) <==> in_mask(b, item),
    ensures
        a == b,
{
    assert(in_mask(a, Item::Button(1)) <==> in_mask(b, Item::Button(1)));
    assert(in_mask(a, Item::Button(2)) <==> in_mask(b, Item::Button(2)));
    assert(in_mask(a, Item::Button(4)) <==> in_mask(b, Item::Button(4)));
    assert(a == b) by (bit_vector)
        requires
            a & 0b111 == a,
            b & 0b111 == b,
            a & 1 != 0 <==> b & 1 != 0,
            a & 2 != 0 <==> b & 2 != 0,
            a & 4 != 0 <==> b & 4 != 0,
    ;
}

/// Releases those of `cur`'s buttons that are not in `keep`.
pub(super) fn drop_buttons<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
    keep: u8,
)
    requires
        good(old(happened)@, old(os).taken(), cs@, left@, *old(cur), Seq::empty()),
        old(cur).buttons & HELD_BUTTONS == old(cur).buttons,
    ensures
        good(final(happened)@, final(os).taken(), cs@, left@, *final(cur), Seq::empty()),
        final(cur).buttons & HELD_BUTTONS == final(cur).buttons,
        *final(cur) == (Holder { buttons: final(cur).buttons, ..*old(cur) }),
        final(os).all_taken() ==> old(os).all_taken() && final(cur).buttons == old(cur).buttons
            & keep,
        final(os).layouts() == old(os).layouts(),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost before = *cur;
    let all = cur.buttons;
    let todo = button_items(all & !keep);
    cur.buttons = all & keep;
    proof {
        lemma_masks(all, keep);
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(cs@, left@, *cur, todo@, item) by {
            assert(in_mask(all & !keep, item) <==> todo@.contains(item));
            assert(place(cs@, left@, before, Seq::empty(), item) <==> place(
                cs@,
                left@,
                *cur,
                todo@,
                item,
            ));
        }
        assert forall|i: int| 0 <= i < todo@.len() implies !(#[trigger] todo@[i] is Virtual) by {
            assert(todo@.contains(todo@[i]));
            assert(in_mask(all & !keep, todo@[i]));
        }
    }
    let refused = release(os, happened, cs, left, cur, &todo);
    let ghost now = *cur;
    let back = mask_of(&refused);
    cur.buttons |= back;
    proof {
        lemma_masks(all & keep, back);
        assert forall|item: Item| #[trigger] refused@.contains(item) implies item is Button by {
            assert(todo@.contains(item));
            assert(in_mask(all & !keep, item));
        }
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(
                cs@,
                left@,
                *cur,
                Seq::empty(),
                item,
            ) by {
            assert(down_after(happened@).contains(item) <==> place(
                cs@,
                left@,
                now,
                refused@,
                item,
            ));
            assert(in_mask(back, item) <==> refused@.contains(item));
        }
        assert((all & keep | back) & 0b111 == (all & keep | back)) by (bit_vector)
            requires
                all & 0b111 == all,
                back & 0b111 == back,
        ;
        if refused@.len() == 0 {
            assert forall|item: Item| !#[trigger] in_mask(back, item) by {}
            assert(all & keep & 0b111 == all & keep) by (bit_vector)
                requires
                    all & 0b111 == all,
            ;
            lemma_same_mask(all & keep | back, all & keep);
        }
    }
}

/// A pointer event of the connection `cur`: the move, then the buttons and
/// wheel steps that the mask changed since that connection's last event.
///
/// A refused press is not tried again while the client holds the button, since
/// by then the pointer is elsewhere; a refused release is.
pub(super) fn pointer<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
    x: u16,
    y: u16,
    mask: u8,
    held: Ghost<Held>,
)
    requires
        good(old(happened)@, old(os).taken(), cs@, left@, *old(cur), Seq::empty()),
        one_ok(*old(cur), held@, old(os).all_taken(), old(os).layouts()),
    ensures
        good(final(happened)@, final(os).taken(), cs@, left@, *final(cur), Seq::empty()),
        final(cur).connection == old(cur).connection,
        one_ok(
            *final(cur),
            Held { buttons: mask & HELD_BUTTONS, ..held@ },
            final(os).all_taken(),
            final(os).layouts(),
        ),
        final(os).layouts() == old(os).layouts(),
        final(os).all_taken() ==> old(os).all_taken(),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost (h, before) = (happened@, *cur);
    let new = mask & !cur.mask;
    let mut first: Vec<Input> = Vec::new();
    if let Some(input) = move_to(os, x, y) {
        first.push(input);
    }
    wheels(new, &mut first);
    let pressed = button_items(new);
    proof {
        assert forall|i: int| 0 <= i < pressed@.len() implies !(
        #[trigger] pressed@[i] is Virtual) by {
            assert(pressed@.contains(pressed@[i]));
        }
    }
    let n = send(os, happened, first, &pressed, true);
    let taken = head(&pressed, n);
    proof {
        lemma_split(pressed@, n as int);
    }
    let more = mask_of(&taken);
    let was = cur.buttons;
    cur.buttons = was | more;
    cur.mask = mask;
    proof {
        lemma_masks(was, more);
        assert((was | more) & 0b111 == (was | more)) by (bit_vector)
            requires
                was & 0b111 == was,
                more & 0b111 == more,
        ;
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(
                cs@,
                left@,
                *cur,
                Seq::empty(),
                item,
            ) by {
            assert(down_after(h).contains(item) <==> place(cs@, left@, before, Seq::empty(), item));
            assert(in_mask(more, item) <==> item is Button && taken@.contains(item));
            if taken@.contains(item) {
                assert(pressed@.contains(item));
            }
        }
    }
    let ghost (mid, all) = (happened@, os.all_taken());
    drop_buttons(os, happened, cs, left, cur, mask);
    proof {
        lemma_grown(h, mid, happened@, ISet::empty());
        if os.all_taken() && one(os.layouts()) {
            let b = (was | more) & mask;
            assert(taken@ =~= pressed@);
            assert forall|item: Item| #[trigger]
                in_mask(b, item) <==> in_mask(mask & HELD_BUTTONS, item) by {
                lemma_masks(was | more, mask);
                lemma_masks(was, more);
                lemma_masks(mask, before.mask);
                lemma_masks(before.mask, 0);
                assert(was == before.mask & HELD_BUTTONS);
                assert(in_mask(more, item) <==> item is Button && taken@.contains(item));
                assert(pressed@.contains(item) <==> in_mask(new, item));
            }
            assert(b & 0b111 == b && (mask & 0b111) & 0b111 == mask & 0b111) by (bit_vector)
                requires
                    b == (was | more) & mask,
                    was & 0b111 == was,
                    more & 0b111 == more,
            ;
            lemma_same_mask(b, mask & HELD_BUTTONS);
        }
    }
}

/// Releases everything `cur` holds, the last pressed first.
pub(super) fn close<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
)
    requires
        good(old(happened)@, old(os).taken(), cs@, left@, *old(cur), Seq::empty()),
        holder_ok(*old(cur)),
        old(os).layouts().len() == 0 ==> old(cur).keys@.len() == 0,
    ensures
        good(final(happened)@, final(os).taken(), cs@, left@, *final(cur), Seq::empty()),
        holder_ok(*final(cur)),
        final(cur).connection == old(cur).connection,
        final(cur).mask == 0,
        old(os).layouts().len() == 0 ==> final(cur).keys@.len() == 0,
        final(os).all_taken() ==> old(os).all_taken() && final(cur).keys@.len() == 0
            && final(cur).buttons == 0,
        final(os).layouts() == old(os).layouts(),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost h = happened@;
    let mut n = cur.keys.len();
    proof {
        assert(h.take(h.len() as int) =~= h);
    }
    while n > 0
        invariant
            good(happened@, os.taken(), cs@, left@, *cur, Seq::empty()),
            holder_ok(*cur),
            cur.connection == old(cur).connection,
            os.layouts() == old(os).layouts(),
            os.layouts().len() == 0 ==> cur.keys@.len() == 0,
            n <= cur.keys@.len(),
            os.all_taken() ==> old(os).all_taken() && cur.keys@.len() == n,
            grown(h, happened@, ISet::empty()),
        decreases n,
    {
        n -= 1;
        let ghost before = happened@;
        drop_key(os, happened, cs, left, cur, n);
        proof {
            lemma_grown(h, before, happened@, ISet::empty());
        }
    }
    let ghost (before, held) = (happened@, *cur);
    drop_buttons(os, happened, cs, left, cur, 0);
    cur.mask = 0;
    proof {
        lemma_grown(h, before, happened@, ISet::empty());
        assert(held.buttons & 0 == 0) by (bit_vector);
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(
                cs@,
                left@,
                *cur,
                Seq::empty(),
                item,
            ) by {}
    }
}

/// A record that holds nothing.
pub(super) proof fn lemma_nothing(h: Holder)
    requires
        h.keys@.len() == 0,
        h.buttons == 0,
    ensures
        forall|item: Item| !#[trigger] owns(h, item),
{
    lemma_masks(0, 0);
}

// ---- The messages -------------------------------------------------------------

/// What the message leaves `connection` with.
pub(super) proof fn lemma_held(sent: Seq<ServiceMessage>, message: ServiceMessage)
    ensures
        held_after(sent.push(message)) == match message {
            ServiceMessage::Key { connection, keysym, scancode, down } => {
                let h = held_by(held_after(sent), connection);
                held_after(sent).insert(
                    connection,
                    Held { keys: key_event(h.keys, keysym, scancode, down), ..h },
                )
            },
            ServiceMessage::Pointer { connection, buttons, .. } => held_after(sent).insert(
                connection,
                Held { buttons: buttons & HELD_BUTTONS, ..held_by(held_after(sent), connection) },
            ),
            ServiceMessage::ConnectionClosed { connection } => held_after(sent).remove(connection),
            _ => held_after(sent),
        },
{
    assert(sent.push(message).drop_last() =~= sent);
}

impl Injector {
    /// [`Injector::ok`] in the terms of this module.
    pub(super) proof fn lemma_ok<O: InputOs>(&self, os: &O, cur: Holder)
        requires
            cur.keys@.len() == 0,
            cur.buttons == 0,
        ensures
            self.ok(os) ==> good(
                self.happened@,
                os.taken(),
                self.connections@,
                self.left@,
                cur,
                Seq::empty(),
            ),
            good(self.happened@, os.taken(), self.connections@, self.left@, cur, Seq::empty())
                && self.wf() && self.layouts@ == os.layouts() && self.all_taken@ == os.all_taken()
                ==> self.ok(os),
    {
        lemma_nothing(cur);
        let cs = self.connections@;
        assert forall|c: u64, item: Item| #[trigger]
            self.holds(c).contains(item) <==> exists|i: int|
                0 <= i < cs.len() && (#[trigger] cs[i]).connection == c && owns(cs[i], item) by {
            self.lemma_holds(c, item);
        }
        assert forall|item: Item|
            (exists|c: u64| #[trigger] self.holds(c).contains(item)) <==> #[trigger] any_has(
                cs,
                item,
            ) by {
            if any_has(cs, item) {
                let i = choose|i: int| 0 <= i < cs.len() && owns(#[trigger] cs[i], item);
                assert(self.holds(cs[i].connection).contains(item));
            }
        }
        if self.ok(os) {
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    cs,
                    self.left@,
                    cur,
                    Seq::empty(),
                    item,
                ) by {
                assert(down_after(self.happened()).contains(item) <==> self.left().contains(item)
                    || exists|c: u64| #[trigger] self.holds(c).contains(item));
            }
        }
        if good(self.happened@, os.taken(), cs, self.left@, cur, Seq::empty()) && self.wf()
            && self.layouts@ == os.layouts() && self.all_taken@ == os.all_taken() {
            assert forall|item: Item| #[trigger]
                down_after(self.happened()).contains(item) <==> self.left().contains(item)
                    || exists|c: u64| #[trigger] self.holds(c).contains(item) by {
                assert(place(cs, self.left@, cur, Seq::empty(), item) <==> self.left@.contains(item)
                    || any_has(cs, item));
            }
            if os.all_taken() && one_layout(os) {
                assert(one(os.layouts()));
                assert forall|c: u64| #[trigger]
                    self.holds(c) == items_held(
                        usable(os.layouts().last()),
                        held_by(held_after(self.given()), c),
                    ) by {
                    self.lemma_exact(c);
                }
            }
        }
    }

    pub(super) proof fn lemma_holds(&self, c: u64, item: Item)
        ensures
            self.holds(c).contains(item) <==> exists|i: int|
                0 <= i < self.connections@.len() && (#[trigger] self.connections@[i]).connection
                    == c && owns(self.connections@[i], item),
    {
        let cs = self.connections@;
        if exists|i: int|
            0 <= i < cs.len() && (#[trigger] cs[i]).connection == c && owns(cs[i], item) {
            let i = choose|i: int|
                0 <= i < cs.len() && (#[trigger] cs[i]).connection == c && owns(cs[i], item);
            if key_has(cs[i].keys@, item) {
                let k = choose|k: int|
                    #![trigger cs[i].keys@[k]]
                    0 <= k < cs[i].keys@.len() && cs[i].keys@[k].1@.contains(item);
                assert(self.connections@[i].keys@[k].1@.contains(item));
            }
        }
        if self.holds(c).contains(item) {
            if exists|i: int, k: int|
                #![trigger self.connections@[i].keys@[k]]
                0 <= i < cs.len() && cs[i].connection == c && 0 <= k < cs[i].keys@.len()
                    && self.connections@[i].keys@[k].1@.contains(item) {
                let (i, k) = choose|i: int, k: int|
                    #![trigger self.connections@[i].keys@[k]]
                    0 <= i < cs.len() && cs[i].connection == c && 0 <= k < cs[i].keys@.len()
                        && self.connections@[i].keys@[k].1@.contains(item);
                assert(key_has(cs[i].keys@, item));
                assert(owns(cs[i], item));
            } else {
                let i = choose|i: int|
                    0 <= i < cs.len() && (#[trigger] cs[i]).connection == c && in_mask(
                        cs[i].buttons,
                        item,
                    );
                assert(owns(cs[i], item));
            }
        }
    }

    /// What a connection holds depends on the list only.
    pub(super) proof fn lemma_same_holds(&self, other: &Self)
        requires
            self.connections@ == other.connections@,
        ensures
            forall|c: u64| #[trigger] other.holds(c) == self.holds(c),
    {
        assert forall|c: u64| #[trigger] other.holds(c) == self.holds(c) by {
            assert forall|item: Item|
                other.holds(c).contains(item) <==> #[trigger] self.holds(c).contains(item) by {
                self.lemma_holds(c, item);
                other.lemma_holds(c, item);
            }
            assert(other.holds(c) =~= self.holds(c));
        }
    }

    /// If Windows took everything and the layout stayed the same, a connection
    /// holds what the service's record says.
    pub(super) proof fn lemma_exact(&self, c: u64)
        requires
            self.wf(),
            self.all_taken@,
            one(self.layouts@),
        ensures
            self.holds(c) == items_held(
                usable(self.layouts@.last()),
                held_by(held_after(self.given@), c),
            ),
    {
        let layout = usable(self.layouts@.last());
        let held = held_by(held_after(self.given@), c);
        let cs = self.connections@;
        assert forall|item: Item|
            self.holds(c).contains(item) <==> #[trigger] items_held(layout, held).contains(
                item,
            ) by {
            self.lemma_holds(c, item);
            if recorded(cs, c) {
                let i = choose|i: int| 0 <= i < cs.len() && (#[trigger] cs[i]).connection == c;
                assert(one_ok(cs[i], held, true, self.layouts@));
                assert(owns(cs[i], item) <==> items_held(layout, held).contains(item)) by {
                    if key_has(cs[i].keys@, item) {
                        let k = choose|k: int|
                            #![trigger cs[i].keys@[k]]
                            0 <= k < cs[i].keys@.len() && cs[i].keys@[k].1@.contains(item);
                        assert(key_items(layout, held.keys[k]).contains(item));
                    }
                    if exists|k: int|
                        0 <= k < held.keys.len() && key_items(
                            layout,
                            #[trigger] held.keys[k],
                        ).contains(item) {
                        let k = choose|k: int|
                            0 <= k < held.keys.len() && key_items(
                                layout,
                                #[trigger] held.keys[k],
                            ).contains(item);
                        assert(cs[i].keys@[k].1@.contains(item));
                    }
                }
                assert forall|j: int|
                    0 <= j < cs.len() && (#[trigger] cs[j]).connection == c implies j == i by {}
            } else {
                assert(0u8 & HELD_BUTTONS == 0) by (compute);
                lemma_masks(0, 0);
                assert(!in_mask(0, item));
            }
        }
        assert(self.holds(c) =~= items_held(layout, held));
    }

    /// Another connection's record is the same before and after.
    pub(super) proof fn lemma_others(
        &self,
        before: Self,
        rest: Seq<Holder>,
        connection: u64,
        h: Option<Holder>,
    )
        requires
            self.connections@ == match h {
                Some(h) => rest.push(h),
                None => rest,
            },
            h matches Some(h) ==> h.connection == connection,
            distinct(before.connections@),
            forall|j: int| 0 <= j < rest.len() ==> before.connections@.contains(#[trigger] rest[j]),
            !recorded(rest, connection),
            forall|c: u64|
                c != connection ==> (#[trigger] recorded(rest, c) <==> recorded(
                    before.connections@,
                    c,
                )),
        ensures
            forall|c: u64| c != connection ==> #[trigger] self.holds(c) == before.holds(c),
    {
        let (a, b) = (before.connections@, self.connections@);
        assert forall|c: u64| c != connection implies #[trigger] self.holds(c) == before.holds(
            c,
        ) by {
            assert forall|item: Item|
                self.holds(c).contains(item) <==> #[trigger] before.holds(c).contains(item) by {
                self.lemma_holds(c, item);
                before.lemma_holds(c, item);
                if self.holds(c).contains(item) {
                    let i = choose|i: int|
                        0 <= i < b.len() && (#[trigger] b[i]).connection == c && owns(b[i], item);
                    assert(b[i] == rest[i]);
                    let j = choose|j: int| 0 <= j < a.len() && a[j] == rest[i];
                    assert(a[j].connection == c && owns(a[j], item));
                }
                if before.holds(c).contains(item) {
                    let j = choose|j: int|
                        0 <= j < a.len() && (#[trigger] a[j]).connection == c && owns(a[j], item);
                    assert(recorded(a, c));
                    assert(recorded(rest, c));
                    let i = choose|i: int|
                        0 <= i < rest.len() && (#[trigger] rest[i]).connection == c;
                    let m = choose|m: int| 0 <= m < a.len() && a[m] == rest[i];
                    assert(a[m].connection == a[j].connection);
                    assert(m == j);
                    assert(b[i] == rest[i]);
                }
            }
            assert(self.holds(c) =~= before.holds(c));
        }
    }

    /// Says that the last helper left the item down.
    pub(super) fn leave(&mut self, item: Item, cur: Ghost<Holder>, all: Ghost<ISet<Item>>)
        requires
            good(
                old(self).happened@,
                taken_in(old(self).happened@),
                old(self).connections@,
                old(self).left@,
                cur@,
                Seq::empty(),
            ),
            old(self).left@.no_duplicates(),
            all_sendable(old(self).left@),
            sendable(item),
            all@.contains(item),
        ensures
            good(
                final(self).happened@,
                taken_in(old(self).happened@),
                final(self).connections@,
                final(self).left@,
                cur@,
                Seq::empty(),
            ),
            final(self).left@.no_duplicates(),
            all_sendable(final(self).left@),
            *final(self) == (Injector {
                left: final(self).left,
                happened: final(self).happened,
                ..*old(self)
            }),
            grown(old(self).happened@, final(self).happened@, all@),
    {
        let ghost (h, left) = (self.happened@, self.left@);
        proof {
            assert(h.take(h.len() as int) =~= h);
        }
        if contains(&self.left, item) {
            return;
        }
        self.left.push(item);
        self.happened = Ghost(h.push(Happened::Left(item)));
        proof {
            let after = self.happened@;
            assert(after.drop_last() =~= h);
            assert(after.take(h.len() as int) =~= h);
            assert(self.left@[left.len() as int] == item);
            assert forall|x: Item| #[trigger]
                self.left@.contains(x) <==> left.contains(x) || x == item by {
                if left.contains(x) {
                    let i = choose|i: int| 0 <= i < left.len() && left[i] == x;
                    assert(self.left@[i] == x);
                }
            }
            assert forall|x: Item| #[trigger]
                down_after(after).contains(x) <==> place(
                    self.connections@,
                    self.left@,
                    cur@,
                    Seq::empty(),
                    x,
                ) by {
                assert(down_after(h).contains(x) <==> place(
                    self.connections@,
                    left,
                    cur@,
                    Seq::empty(),
                    x,
                ));
            }
            assert forall|i: int| 0 <= i < after.len() implies match #[trigger] after[i] {
                Happened::Took(input) => change(input) matches Some((item, false)) ==> down_after(
                    after.take(i),
                ).contains(item),
                Happened::Left(_) => true,
            } by {
                if i < h.len() {
                    assert(after[i] == h[i]);
                    assert(after.take(i) =~= h.take(i));
                }
            }
        }
    }

    /// Says so of each of these items, in this order.
    pub(super) fn leave_all(
        &mut self,
        items: &Vec<Item>,
        cur: Ghost<Holder>,
        all: Ghost<ISet<Item>>,
    )
        requires
            good(
                old(self).happened@,
                taken_in(old(self).happened@),
                old(self).connections@,
                old(self).left@,
                cur@,
                Seq::empty(),
            ),
            old(self).left@.no_duplicates(),
            all_sendable(old(self).left@),
            all_sendable(items@),
            forall|i: int| 0 <= i < items@.len() ==> all@.contains(#[trigger] items@[i]),
        ensures
            good(
                final(self).happened@,
                taken_in(old(self).happened@),
                final(self).connections@,
                final(self).left@,
                cur@,
                Seq::empty(),
            ),
            final(self).left@.no_duplicates(),
            all_sendable(final(self).left@),
            *final(self) == (Injector {
                left: final(self).left,
                happened: final(self).happened,
                ..*old(self)
            }),
            grown(old(self).happened@, final(self).happened@, all@),
    {
        let ghost h = self.happened@;
        proof {
            assert(h.take(h.len() as int) =~= h);
        }
        let mut i: usize = 0;
        while i < items.len()
            invariant
                i <= items@.len(),
                h == old(self).happened@,
                good(
                    self.happened@,
                    taken_in(h),
                    self.connections@,
                    self.left@,
                    cur@,
                    Seq::empty(),
                ),
                self.left@.no_duplicates(),
                all_sendable(self.left@),
                all_sendable(items@),
                forall|i: int| 0 <= i < items@.len() ==> all@.contains(#[trigger] items@[i]),
                *self == (Injector { left: self.left, happened: self.happened, ..*old(self) }),
                grown(h, self.happened@, all@),
            decreases items.len() - i,
        {
            let ghost before = self.happened@;
            self.leave(items[i], cur, all);
            proof {
                lemma_grown(h, before, self.happened@, all@);
            }
            i += 1;
        }
    }

    /// Releases what the last helper left, but for what a connection holds
    /// now.
    pub(super) fn release_left<O: InputOs>(&mut self, os: &mut O, cur: &Holder)
        requires
            good(
                old(self).happened@,
                old(os).taken(),
                old(self).connections@,
                old(self).left@,
                *cur,
                Seq::empty(),
            ),
            old(self).left@.no_duplicates(),
            all_sendable(old(self).left@),
            old(os).layouts().len() == 0 ==> old(self).left@.len() == 0,
        ensures
            good(
                final(self).happened@,
                final(os).taken(),
                final(self).connections@,
                final(self).left@,
                *cur,
                Seq::empty(),
            ),
            final(self).left@.no_duplicates(),
            all_sendable(final(self).left@),
            *final(self) == (Injector {
                left: final(self).left,
                happened: final(self).happened,
                ..*old(self)
            }),
            final(os).layouts() == old(os).layouts(),
            final(os).all_taken() ==> old(os).all_taken() && final(self).left@.len() == 0,
            grown(old(self).happened@, final(self).happened@, ISet::empty()),
    {
        let none: Vec<Item> = Vec::new();
        let mut items: Vec<Item> = Vec::new();
        core::mem::swap(&mut items, &mut self.left);
        proof {
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    self.connections@,
                    none@,
                    *cur,
                    items@,
                    item,
                ) by {
                assert(place(self.connections@, items@, *cur, Seq::empty(), item) <==> place(
                    self.connections@,
                    none@,
                    *cur,
                    items@,
                    item,
                ));
            }
        }
        let refused = release(os, &mut self.happened, &self.connections, &none, cur, &items);
        self.left = refused;
        proof {
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    self.connections@,
                    self.left@,
                    *cur,
                    Seq::empty(),
                    item,
                ) by {
                assert(place(self.connections@, none@, *cur, refused@, item) <==> place(
                    self.connections@,
                    refused@,
                    *cur,
                    Seq::empty(),
                    item,
                ));
            }
        }
    }

    /// Reads the keyboard layout.
    pub(super) fn read<O: InputOs>(&mut self, os: &mut O)
        requires
            old(self).ok(old(os)),
        ensures
            final(self).ok(final(os)),
            final(os).layouts().len() > 0,
            final(os).all_taken() == old(os).all_taken(),
            *final(self) == (Injector { layouts: final(self).layouts, ..*old(self) }),
    {
        let none = nobody(0);
        proof {
            self.lemma_ok(os, none);
        }
        let ghost before = os.layouts();
        os.read_layout();
        self.layouts = Ghost(os.layouts());
        proof {
            lemma_read(
                self.connections@,
                held_after(self.given@),
                self.all_taken@,
                before,
                os.layouts(),
            );
            self.lemma_ok(os, none);
        }
    }

    /// `Key`, `Pointer` or `ConnectionClosed`, once a layout is read for a key.
    pub(super) fn event<O: InputOs>(
        &mut self,
        os: &mut O,
        message: &ServiceMessage,
        connection: u64,
    )
        requires
            old(self).ok(old(os)),
            concerns(*message, connection),
            message is Key ==> old(os).layouts().len() > 0,
        ensures
            final(self).ok(final(os)),
            final(self).given@ == old(self).given@.push(*message),
            final(self).left@ == old(self).left@,
            final(os).layouts() == old(os).layouts(),
            grown(old(self).happened@, final(self).happened@, ISet::empty()),
            forall|c: u64|
                c != connection ==> #[trigger] final(self).holds(c) == old(self).holds(c),
            final(os).all_taken() && message is ConnectionClosed ==> final(self).holds(connection)
                == ISet::<Item>::empty(),
    {
        let ghost (before, was_taken, layouts) = (*self, os.all_taken(), os.layouts());
        let ghost held = held_after(self.given@);
        let ghost sent = self.given@.push(*message);
        let ghost mine = held_by(held, connection);
        let none = nobody(0);
        proof {
            self.lemma_ok(os, none);
            lemma_nothing(none);
            lemma_held(self.given@, *message);
        }
        let mut cur = take(&mut self.connections, connection);
        let ghost rest = self.connections@;
        proof {
            lemma_taken(before.connections@, cur, held, was_taken, layouts);
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    rest,
                    self.left@,
                    cur,
                    Seq::empty(),
                    item,
                ) by {
                assert(place(before.connections@, self.left@, none, Seq::empty(), item) <==> place(
                    rest,
                    self.left@,
                    cur,
                    Seq::empty(),
                    item,
                ));
            }
        }
        let mut keep = true;
        match message {
            ServiceMessage::Key { keysym, scancode, down, .. } => {
                key(
                    os,
                    &mut self.happened,
                    &self.connections,
                    &self.left,
                    &mut cur,
                    *keysym,
                    *scancode,
                    *down,
                    Ghost(mine),
                );
            },
            ServiceMessage::Pointer { x, y, buttons, .. } => {
                pointer(
                    os,
                    &mut self.happened,
                    &self.connections,
                    &self.left,
                    &mut cur,
                    *x,
                    *y,
                    *buttons,
                    Ghost(mine),
                );
            },
            _ => {
                close(os, &mut self.happened, &self.connections, &self.left, &mut cur);
                keep = !cur.keys.is_empty() || cur.buttons != 0;
                proof {
                    assert(0u8 & HELD_BUTTONS == 0) by (compute);
                }
            },
        }
        let ghost after = held_after(sent);
        let ghost kept = if keep {
            Some(cur)
        } else {
            None
        };
        proof {
            lemma_put(
                before.connections@,
                rest,
                connection,
                kept,
                held,
                after,
                was_taken,
                os.all_taken(),
                layouts,
            );
            if keep {
                lemma_push_holder(rest, cur);
            } else {
                lemma_nothing(cur);
            }
        }
        let ghost last = cur;
        if keep {
            self.connections.push(cur);
        }
        self.given = Ghost(sent);
        self.all_taken = Ghost(os.all_taken());
        proof {
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    self.connections@,
                    self.left@,
                    none,
                    Seq::empty(),
                    item,
                ) by {
                assert(place(rest, self.left@, last, Seq::empty(), item) <==> place(
                    self.connections@,
                    self.left@,
                    none,
                    Seq::empty(),
                    item,
                ));
            }
            self.lemma_ok(os, none);
            self.lemma_others(before, rest, connection, kept);
            if !keep {
                assert forall|item: Item| !#[trigger] self.holds(connection).contains(item) by {
                    self.lemma_holds(connection, item);
                }
                assert(self.holds(connection) =~= ISet::empty());
            }
        }
    }

    /// `ReleaseAll`, once a layout is read.
    pub(super) fn release_all<O: InputOs>(
        &mut self,
        os: &mut O,
        message: &ServiceMessage,
        keys: &Vec<HeldKey>,
        buttons: u8,
    )
        requires
            old(self).ok(old(os)),
            old(os).layouts().len() > 0,
            *message matches ServiceMessage::ReleaseAll { keys: k, buttons: b } && k == *keys && b
                == buttons,
        ensures
            final(self).ok(final(os)),
            final(self).given@ == old(self).given@.push(*message),
            final(self).connections@ == old(self).connections@,
            final(os).layouts() == old(os).layouts(),
            final(os).all_taken() ==> final(self).left@.len() == 0,
            grown(
                old(self).happened@,
                final(self).happened@,
                items_held(
                    usable(final(os).layouts().last()),
                    Held { keys: keys@, buttons: buttons & HELD_BUTTONS },
                ),
            ),
    {
        let ghost before = *self;
        let ghost layout = usable(os.layouts().last());
        let ghost all = items_held(layout, Held { keys: keys@, buttons: buttons & HELD_BUTTONS });
        let ghost h = self.happened@;
        let ghost was_taken = os.all_taken();
        let none = nobody(0);
        proof {
            self.lemma_ok(os, none);
            assert(h.take(h.len() as int) =~= h);
        }
        let mut i: usize = 0;
        while i < keys.len()
            invariant
                i <= keys@.len(),
                h == before.happened@,
                os.taken() == taken_in(h),
                os.layouts().len() > 0,
                layout == usable(os.layouts().last()),
                all == items_held(layout, Held { keys: keys@, buttons: buttons & HELD_BUTTONS }),
                good(
                    self.happened@,
                    taken_in(h),
                    self.connections@,
                    self.left@,
                    none,
                    Seq::empty(),
                ),
                self.left@.no_duplicates(),
                all_sendable(self.left@),
                *self == (Injector { left: self.left, happened: self.happened, ..before }),
                grown(h, self.happened@, all),
            decreases keys.len() - i,
        {
            let items = items_of(os, keys[i]);
            let ghost now = self.happened@;
            proof {
                assert forall|j: int| 0 <= j < items@.len() implies all.contains(
                    #[trigger] items@[j],
                ) by {
                    assert(key_items(layout, keys@[i as int]).contains(items@[j]));
                }
            }
            self.leave_all(&items, Ghost(none), Ghost(all));
            proof {
                lemma_grown(h, now, self.happened@, all);
            }
            i += 1;
        }
        let items = button_items(buttons);
        let ghost now = self.happened@;
        proof {
            lemma_masks(buttons, 0);
            assert forall|j: int| 0 <= j < items@.len() implies all.contains(
                #[trigger] items@[j],
            ) by {
                assert(items@.contains(items@[j]));
                assert(in_mask(buttons & HELD_BUTTONS, items@[j]));
            }
        }
        self.leave_all(&items, Ghost(none), Ghost(all));
        let ghost next = self.happened@;
        proof {
            lemma_grown(h, now, next, all);
        }
        self.release_left(os, &none);
        self.given = Ghost(self.given@.push(*message));
        self.all_taken = Ghost(os.all_taken());
        proof {
            lemma_grown(h, next, self.happened@, all);
            lemma_held(before.given@, *message);
            lemma_less(
                self.connections@,
                held_after(before.given@),
                was_taken,
                os.all_taken(),
                os.layouts(),
            );
            self.lemma_ok(os, none);
        }
    }

    /// Releases everything.
    pub(super) fn release_everything<O: InputOs>(&mut self, os: &mut O)
        requires
            old(self).ok(old(os)),
        ensures
            releases_ok(final(self).happened@),
            taken_in(final(self).happened@) == final(os).taken(),
            final(os).all_taken() ==> down_after(final(self).happened@) == ISet::<Item>::empty(),
            grown(old(self).happened@, final(self).happened@, ISet::empty()),
    {
        let ghost h = self.happened@;
        let none = nobody(0);
        proof {
            self.lemma_ok(os, none);
            lemma_nothing(none);
        }
        self.release_left(os, &none);
        let mut n = self.connections.len();
        let ghost held = held_after(self.given@);
        let ghost sure = self.all_taken@;
        proof {
            assert forall|i: int| 0 <= i < self.connections@.len() implies closable(
                #[trigger] self.connections@[i],
                os.layouts(),
            ) by {
                assert(one_ok(
                    self.connections@[i],
                    held_by(held, self.connections@[i].connection),
                    sure,
                    os.layouts(),
                ));
            }
        }
        while n > 0
            invariant
                n <= self.connections@.len(),
                good(self.happened@, os.taken(), self.connections@, self.left@, none, Seq::empty()),
                forall|item: Item| !#[trigger] owns(none, item),
                forall|i: int|
                    0 <= i < n ==> closable(#[trigger] self.connections@[i], os.layouts()),
                os.all_taken() ==> self.left@.len() == 0 && self.connections@.len() == n,
                grown(h, self.happened@, ISet::empty()),
            decreases n,
        {
            n -= 1;
            let ghost (all, now) = (self.connections@, self.happened@);
            let mut cur = self.connections.remove(n);
            let ghost rest = self.connections@;
            proof {
                assert(closable(all[n as int], os.layouts()));
                assert(rest.insert(n as int, cur) =~= all);
                lemma_insert_holder(rest, n as int, cur);
                assert forall|item: Item| #[trigger]
                    down_after(self.happened@).contains(item) <==> place(
                        rest,
                        self.left@,
                        cur,
                        Seq::empty(),
                        item,
                    ) by {
                    assert(place(all, self.left@, none, Seq::empty(), item) <==> place(
                        rest,
                        self.left@,
                        cur,
                        Seq::empty(),
                        item,
                    ));
                }
            }
            close(os, &mut self.happened, &self.connections, &self.left, &mut cur);
            let ghost last = cur;
            let keep = !cur.keys.is_empty() || cur.buttons != 0;
            proof {
                lemma_grown(h, now, self.happened@, ISet::empty());
                if keep {
                    lemma_push_holder(rest, cur);
                } else {
                    lemma_nothing(cur);
                }
            }
            if keep {
                self.connections.push(cur);
            }
            proof {
                assert forall|item: Item| #[trigger]
                    down_after(self.happened@).contains(item) <==> place(
                        self.connections@,
                        self.left@,
                        none,
                        Seq::empty(),
                        item,
                    ) by {
                    assert(place(rest, self.left@, last, Seq::empty(), item) <==> place(
                        self.connections@,
                        self.left@,
                        none,
                        Seq::empty(),
                        item,
                    ));
                }
                assert forall|i: int| 0 <= i < n implies closable(
                    #[trigger] self.connections@[i],
                    os.layouts(),
                ) by {
                    assert(self.connections@[i] == all[i]);
                }
            }
        }
        proof {
            if os.all_taken() {
                assert forall|item: Item| !#[trigger] down_after(self.happened@).contains(item) by {
                    assert(!place(self.connections@, self.left@, none, Seq::empty(), item));
                }
                assert(down_after(self.happened@) =~= ISet::empty());
            }
        }
    }
}

pub(super) open spec fn closable(h: Holder, layouts: Seq<Layout>) -> bool {
    holder_ok(h) && (layouts.len() == 0 ==> h.keys@.len() == 0)
}

/// The facts still hold when Windows has refused an input.
pub(super) proof fn lemma_less(
    cs: Seq<Holder>,
    held: Map<u64, Held>,
    was_taken: bool,
    all_taken: bool,
    layouts: Seq<Layout>,
)
    requires
        holders_ok(cs, held, was_taken, layouts),
        all_taken ==> was_taken,
    ensures
        holders_ok(cs, held, all_taken, layouts),
{
    assert forall|i: int| 0 <= i < cs.len() implies one_ok(
        #[trigger] cs[i],
        held_by(held, cs[i].connection),
        all_taken,
        layouts,
    ) by {
        assert(one_ok(cs[i], held_by(held, cs[i].connection), was_taken, layouts));
    }
}

} // verus!
