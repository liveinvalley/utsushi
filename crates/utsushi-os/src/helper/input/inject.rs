//! The bodies and proofs of [`Injector`].
//!
//! While a message is carried out, the connection it is about is taken out of
//! the list. What is down is then in one of four places ([`place`]): with the
//! other connections, left by the last helper, with this connection, or in the
//! list of refused releases. Nothing is both in that list and in another place
//! ([`fine`]).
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

// ---- Refused releases ---------------------------------------------------------
/// What is always true of the list of refused releases. The layout is read
/// before the first virtual key is pressed.
pub(super) open spec fn list_ok(refused: Seq<Item>, layouts: Seq<Layout>) -> bool {
    &&& refused.no_duplicates()
    &&& all_sendable(refused)
    &&& layouts.len() == 0 ==> forall|item: Item| #[trigger]
        refused.contains(item) ==> !(item is Virtual)
}

/// H-1 while a message is carried out: [`good`], and nothing holds an item
/// whose release is to be tried again.
pub(super) open spec fn fine(
    h: Seq<Happened>,
    taken: Seq<Input>,
    cs: Seq<Holder>,
    left: Seq<Item>,
    cur: Holder,
    refused: Seq<Item>,
    layouts: Seq<Layout>,
) -> bool {
    &&& good(h, taken, cs, left, cur, refused)
    &&& list_ok(refused, layouts)
    &&& forall|item: Item| #[trigger]
        refused.contains(item) ==> !place(cs, left, cur, Seq::empty(), item)
}

/// [`fine`], but that `items`, which are down, are about to be released.
pub(super) open spec fn letting_go(
    h: Seq<Happened>,
    taken: Seq<Input>,
    cs: Seq<Holder>,
    left: Seq<Item>,
    cur: Holder,
    refused: Seq<Item>,
    layouts: Seq<Layout>,
    items: Seq<Item>,
) -> bool {
    &&& releases_ok(h)
    &&& taken_in(h) == taken
    &&& forall|item: Item| #[trigger]
        down_after(h).contains(item) <==> place(cs, left, cur, refused, item) || items.contains(
            item,
        )
    &&& list_ok(refused, layouts)
    &&& forall|item: Item| #[trigger]
        refused.contains(item) ==> !place(cs, left, cur, Seq::empty(), item) && !items.contains(
            item,
        )
    &&& list_ok(items, layouts)
}

pub(super) open spec fn within(a: Seq<Item>, b: Seq<Item>) -> bool {
    forall|item: Item| #[trigger] a.contains(item) ==> b.contains(item)
}

proof fn lemma_joined(a: Seq<Item>, b: Seq<Item>)
    ensures
        forall|item: Item| #[trigger]
            (a + b).contains(item) <==> a.contains(item) || b.contains(item),
        a.no_duplicates() && b.no_duplicates() && (forall|item: Item| #[trigger]
            b.contains(item) ==> !a.contains(item)) ==> (a + b).no_duplicates(),
        all_sendable(a) && all_sendable(b) ==> all_sendable(a + b),
{
    let c = a + b;
    assert forall|item: Item| #[trigger]
        c.contains(item) <==> a.contains(item) || b.contains(item) by {
        if a.contains(item) {
            let i = choose|i: int| 0 <= i < a.len() && a[i] == item;
            assert(c[i] == item);
        }
        if b.contains(item) {
            let i = choose|i: int| 0 <= i < b.len() && b[i] == item;
            assert(c[a.len() + i] == item);
        }
        if c.contains(item) {
            let i = choose|i: int| 0 <= i < c.len() && c[i] == item;
            if i < a.len() {
                assert(a[i] == item);
            } else {
                assert(b[i - a.len()] == item);
            }
        }
    }
    if a.no_duplicates() && b.no_duplicates() && (forall|item: Item| #[trigger]
        b.contains(item) ==> !a.contains(item)) {
        assert forall|i: int, j: int| 0 <= i < c.len() && 0 <= j < c.len() && i != j implies c[i]
            != c[j] by {
            if i < a.len() && j >= a.len() {
                assert(a.contains(a[i]) && b.contains(b[j - a.len()]));
            }
            if j < a.len() && i >= a.len() {
                assert(a.contains(a[j]) && b.contains(b[i - a.len()]));
            }
        }
    }
}

/// Adds the items from `n` on.
fn append(refused: &mut Vec<Item>, items: &Vec<Item>, n: usize)
    requires
        n <= items@.len(),
    ensures
        final(refused)@ == old(refused)@ + items@.skip(n as int),
{
    let ghost before = refused@;
    let mut i = n;
    while i < items.len()
        invariant
            n <= i <= items@.len(),
            refused@ =~= before + items@.subrange(n as int, i as int),
        decreases items.len() - i,
    {
        refused.push(items[i]);
        i += 1;
    }
    assert(refused@ =~= before + items@.skip(n as int));
}

/// These items are held again: there is no release of them to try.
pub(super) fn forget(refused: &mut Vec<Item>, items: &Vec<Item>)
    ensures
        forall|item: Item| #[trigger]
            final(refused)@.contains(item) <==> old(refused)@.contains(item) && !items@.contains(
                item,
            ),
        forall|layouts: Seq<Layout>| #[trigger]
            list_ok(old(refused)@, layouts) ==> list_ok(final(refused)@, layouts),
{
    let ghost before = refused@;
    let mut kept: Vec<Item> = Vec::new();
    let mut i: usize = 0;
    while i < refused.len()
        invariant
            refused@ == before,
            i <= before.len(),
            forall|k: int|
                0 <= k < kept@.len() ==> before.take(i as int).contains(#[trigger] kept@[k])
                    && !items@.contains(kept@[k]),
            forall|k: int|
                0 <= k < i ==> kept@.contains(#[trigger] before[k]) || items@.contains(before[k]),
            before.no_duplicates() ==> kept@.no_duplicates(),
        decreases refused.len() - i,
    {
        let item = refused[i];
        let ghost was = kept@;
        proof {
            let (a, b) = (before.take(i as int), before.take(i + 1));
            assert(b[i as int] == item);
            assert forall|x: Item| #[trigger] a.contains(x) implies b.contains(x) && (
            before.no_duplicates() ==> x != item) by {
                let k = choose|k: int| 0 <= k < a.len() && a[k] == x;
                assert(b[k] == x);
                assert(before[k] == x);
            }
        }
        if !contains(items, item) {
            kept.push(item);
            proof {
                assert(kept@[was.len() as int] == item);
                assert forall|x: Item| #[trigger] was.contains(x) implies kept@.contains(x) by {
                    let k = choose|k: int| 0 <= k < was.len() && was[k] == x;
                    assert(kept@[k] == x);
                }
            }
        }
        i += 1;
    }
    proof {
        assert(before.take(i as int) =~= before);
        assert forall|item: Item| #[trigger]
            kept@.contains(item) <==> before.contains(item) && !items@.contains(item) by {
            if before.contains(item) {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == item;
                assert(kept@.contains(before[k]) || items@.contains(before[k]));
            }
        }
        if all_sendable(before) {
            assert forall|k: int| 0 <= k < kept@.len() implies sendable(#[trigger] kept@[k]) by {
                assert(before.contains(kept@[k]));
            }
        }
    }
    *refused = kept;
}

// ---- Releasing ----------------------------------------------------------------
/// Releases those of `items` that nothing holds, in this order. Those that
/// Windows refused to release go to `refused`.
pub(super) fn release<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &Holder,
    refused: &mut Vec<Item>,
    items: &Vec<Item>,
)
    requires
        letting_go(
            old(happened)@,
            old(os).taken(),
            cs@,
            left@,
            *cur,
            old(refused)@,
            old(os).layouts(),
            items@,
        ),
    ensures
        fine(
            final(happened)@,
            final(os).taken(),
            cs@,
            left@,
            *cur,
            final(refused)@,
            final(os).layouts(),
        ),
        forall|item: Item| #[trigger]
            final(refused)@.contains(item) ==> old(refused)@.contains(item) || items@.contains(
                item,
            ),
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> final(refused)@ == old(refused)@,
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost (h, waiting) = (happened@, refused@);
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
        assert forall|item: Item| #[trigger]
            todo@.contains(item) <==> items@.contains(item) && !place(
                cs@,
                left@,
                *cur,
                Seq::empty(),
                item,
            ) by {
            if todo@.contains(item) {
                let k = choose|k: int| 0 <= k < todo@.len() && todo@[k] == item;
                assert(items@.contains(todo@[k]));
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
        assert forall|k: int| 0 <= k < todo@.len() implies down_after(h).contains(
            #[trigger] todo@[k],
        ) && (os.layouts().len() == 0 ==> !(todo@[k] is Virtual)) by {
            assert(todo@.contains(todo@[k]));
        }
    }
    let n = send(os, happened, Vec::new(), &todo, false);
    append(refused, &todo, n);
    proof {
        let rest = todo@.skip(n as int);
        lemma_split(todo@, n as int);
        assert forall|item: Item| #[trigger] rest.contains(item) implies !waiting.contains(
            item,
        ) by {
            assert(todo@.contains(item));
        }
        lemma_joined(waiting, rest);
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(cs@, left@, *cur, refused@, item) by {
            assert(down_after(h).contains(item) <==> place(cs@, left@, *cur, waiting, item)
                || items@.contains(item));
            assert(todo@.contains(item) <==> items@.contains(item) && !place(
                cs@,
                left@,
                *cur,
                Seq::empty(),
                item,
            ));
        }
        assert forall|item: Item| #[trigger] refused@.contains(item) implies !place(
            cs@,
            left@,
            *cur,
            Seq::empty(),
            item,
        ) && (waiting.contains(item) || items@.contains(item)) && (os.layouts().len() == 0 ==> !(
        item is Virtual)) by {
            if !waiting.contains(item) {
                assert(todo@.contains(item));
            }
        }
        if n == todo@.len() {
            assert(refused@ =~= waiting);
        }
    }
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
    clean: bool,
    layouts: Seq<Layout>,
) -> bool {
    &&& distinct(cs)
    &&& forall|i: int|
        0 <= i < cs.len() ==> one_ok(
            #[trigger] cs[i],
            held_by(held, cs[i].connection),
            clean,
            layouts,
        )
    &&& forall|c: u64|
        !#[trigger] recorded(cs, c) ==> held_by(held, c).keys.len() == 0 && held_by(held, c).buttons
            == 0
        // The layout is read before the first key is pressed.
    &&& layouts.len() == 0 ==> forall|c: u64| (#[trigger] held_by(held, c)).keys.len() == 0
}

pub(super) open spec fn one_ok(h: Holder, held: Held, clean: bool, layouts: Seq<Layout>) -> bool {
    &&& holder_ok(h)
    &&& h.mask & HELD_BUTTONS == held.buttons
    &&& layouts.len() == 0 ==> h.keys@.len() == 0
    &&& clean && one(layouts) ==> exact(h, held, usable(layouts.last()))
}

/// Reading the layout once more keeps the facts.
pub(super) proof fn lemma_read(
    cs: Seq<Holder>,
    held: Map<u64, Held>,
    clean: bool,
    before: Seq<Layout>,
    after: Seq<Layout>,
)
    requires
        holders_ok(cs, held, clean, before),
        after.len() == before.len() + 1,
        after.drop_last() == before,
    ensures
        holders_ok(cs, held, clean, after),
{
    assert forall|i: int| 0 <= i < cs.len() implies one_ok(
        #[trigger] cs[i],
        held_by(held, cs[i].connection),
        clean,
        after,
    ) by {
        let (h, k) = (cs[i], held_by(held, cs[i].connection));
        assert(one_ok(h, k, clean, before));
        if clean && one(after) {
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
    clean: bool,
    layouts: Seq<Layout>,
)
    requires
        holders_ok(before, held, clean, layouts),
        before.contains(h) || {
            &&& !recorded(before, h.connection)
            &&& h.keys@ == Seq::<(HeldKey, Vec<Item>)>::empty()
            &&& h.buttons == 0
            &&& h.mask == 0
        },
    ensures
        one_ok(h, held_by(held, h.connection), clean, layouts),
{
    if before.contains(h) {
        let i = choose|i: int| 0 <= i < before.len() && before[i] == h;
        assert(one_ok(before[i], held_by(held, before[i].connection), clean, layouts));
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
    was_clean: bool,
    clean: bool,
    layouts: Seq<Layout>,
)
    requires
        holders_ok(before, held, was_clean, layouts),
        clean ==> was_clean,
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
                clean,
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
            clean,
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
        clean,
        layouts,
    ) by {
        assert(recorded(rest, rest[i].connection));
        let k = choose|k: int| 0 <= k < before.len() && before[k] == rest[i];
        assert(one_ok(before[k], held_by(held, before[k].connection), was_clean, layouts));
    }
    assert forall|i: int| 0 <= i < cs.len() implies one_ok(
        #[trigger] cs[i],
        held_by(after, cs[i].connection),
        clean,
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
    refused: &mut Vec<Item>,
    keysym: u32,
    scancode: Option<u32>,
    down: bool,
    held: Ghost<Held>,
)
    requires
        fine(
            old(happened)@,
            old(os).taken(),
            cs@,
            left@,
            *old(cur),
            old(refused)@,
            old(os).layouts(),
        ),
        one_ok(*old(cur), held@, old(os).refusals() == 0, old(os).layouts()),
        old(os).layouts().len() > 0,
    ensures
        fine(
            final(happened)@,
            final(os).taken(),
            cs@,
            left@,
            *final(cur),
            final(refused)@,
            final(os).layouts(),
        ),
        final(cur).connection == old(cur).connection,
        one_ok(
            *final(cur),
            Held { keys: key_event(held@.keys, keysym, scancode, down), ..held@ },
            final(os).refusals() == 0,
            final(os).layouts(),
        ),
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> within(final(refused)@, old(refused)@),
        forall|item: Item| #[trigger]
            final(refused)@.contains(item) ==> old(refused)@.contains(item) || owns(
                *old(cur),
                item,
            ),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    if down {
        press(os, happened, cs, left, cur, refused, keysym, scancode, held);
    } else {
        let_go(os, happened, cs, left, cur, refused, keysym, scancode, held);
    }
}

pub(super) fn press<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
    refused: &mut Vec<Item>,
    keysym: u32,
    scancode: Option<u32>,
    held: Ghost<Held>,
)
    requires
        fine(
            old(happened)@,
            old(os).taken(),
            cs@,
            left@,
            *old(cur),
            old(refused)@,
            old(os).layouts(),
        ),
        one_ok(*old(cur), held@, old(os).refusals() == 0, old(os).layouts()),
        old(os).layouts().len() > 0,
    ensures
        fine(
            final(happened)@,
            final(os).taken(),
            cs@,
            left@,
            *final(cur),
            final(refused)@,
            final(os).layouts(),
        ),
        final(cur).connection == old(cur).connection,
        one_ok(
            *final(cur),
            Held { keys: key_event(held@.keys, keysym, scancode, true), ..held@ },
            final(os).refusals() == 0,
            final(os).layouts(),
        ),
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        within(final(refused)@, old(refused)@),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost (h, before, waiting) = (happened@, *cur, refused@);
    let ghost clean = os.refusals() == 0 && one(os.layouts());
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
                    refused@,
                    item,
                ) by {
                assert(down_after(h).contains(item) <==> place(cs@, left@, *cur, refused@, item));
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
    forget(refused, &taken);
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
        assert(list_ok(waiting, os.layouts()));
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(cs@, left@, *cur, refused@, item) by {
            assert(down_after(h).contains(item) <==> place(cs@, left@, before, waiting, item));
        }
        assert forall|item: Item| #[trigger] refused@.contains(item) implies !place(
            cs@,
            left@,
            *cur,
            Seq::empty(),
            item,
        ) by {
            assert(!place(cs@, left@, before, Seq::empty(), item));
        }
        if clean && os.refusals() == 0 {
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
    refused: &mut Vec<Item>,
    keysym: u32,
    scancode: Option<u32>,
    held: Ghost<Held>,
)
    requires
        fine(
            old(happened)@,
            old(os).taken(),
            cs@,
            left@,
            *old(cur),
            old(refused)@,
            old(os).layouts(),
        ),
        one_ok(*old(cur), held@, old(os).refusals() == 0, old(os).layouts()),
        old(os).layouts().len() > 0,
    ensures
        fine(
            final(happened)@,
            final(os).taken(),
            cs@,
            left@,
            *final(cur),
            final(refused)@,
            final(os).layouts(),
        ),
        final(cur).connection == old(cur).connection,
        one_ok(
            *final(cur),
            Held { keys: key_event(held@.keys, keysym, scancode, false), ..held@ },
            final(os).refusals() == 0,
            final(os).layouts(),
        ),
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> final(refused)@ == old(refused)@,
        forall|item: Item| #[trigger]
            final(refused)@.contains(item) ==> old(refused)@.contains(item) || owns(
                *old(cur),
                item,
            ),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost before = *cur;
    let Some(k) = find(cur, keysym, scancode) else {
        // Its press was dropped or refused, or there was none.
        proof {
            assert(happened@.take(happened@.len() as int) =~= happened@);
            if os.refusals() == 0 && one(os.layouts()) {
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
    drop_key(os, happened, cs, left, cur, refused, k);
    proof {
        if os.refusals() == 0 && one(os.layouts()) {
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

/// Releases key `k` of the record, which forgets it.
pub(super) fn drop_key<O: InputOs>(
    os: &mut O,
    happened: &mut Ghost<Seq<Happened>>,
    cs: &Vec<Holder>,
    left: &Vec<Item>,
    cur: &mut Holder,
    refused: &mut Vec<Item>,
    k: usize,
)
    requires
        fine(
            old(happened)@,
            old(os).taken(),
            cs@,
            left@,
            *old(cur),
            old(refused)@,
            old(os).layouts(),
        ),
        holder_ok(*old(cur)),
        old(os).layouts().len() > 0,
        k < old(cur).keys@.len(),
    ensures
        fine(
            final(happened)@,
            final(os).taken(),
            cs@,
            left@,
            *final(cur),
            final(refused)@,
            final(os).layouts(),
        ),
        holder_ok(*final(cur)),
        final(cur).connection == old(cur).connection,
        final(cur).buttons == old(cur).buttons,
        final(cur).mask == old(cur).mask,
        final(cur).keys@ == old(cur).keys@.remove(k as int),
        forall|item: Item| #[trigger] owns(*final(cur), item) ==> owns(*old(cur), item),
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> final(refused)@ == old(refused)@,
        forall|item: Item| #[trigger]
            final(refused)@.contains(item) ==> old(refused)@.contains(item) || owns(
                *old(cur),
                item,
            ),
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
            owns(before, item) <==> owns(*cur, item) || todo@.contains(item) by {}
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(cs@, left@, *cur, refused@, item)
                || todo@.contains(item) by {
            assert(place(cs@, left@, before, refused@, item) <==> owns(before, item) || place(
                cs@,
                left@,
                *cur,
                refused@,
                item,
            ));
        }
        assert forall|item: Item| #[trigger] refused@.contains(item) implies !place(
            cs@,
            left@,
            *cur,
            Seq::empty(),
            item,
        ) && !todo@.contains(item) by {
            assert(!place(cs@, left@, before, Seq::empty(), item));
            assert(!owns(before, item));
        }
        assert forall|j: int| 0 <= j < rest.len() implies #[trigger] rest[j] == before.keys@[if j
            < k {
            j
        } else {
            j + 1
        }] by {}
        assert(holder_ok(*cur));
    }
    release(os, happened, cs, left, cur, refused, &todo);
    proof {
        assert forall|item: Item| #[trigger] refused@.contains(item) implies old(refused)@.contains(
            item,
        ) || owns(before, item) by {}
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
    refused: &mut Vec<Item>,
    keep: u8,
)
    requires
        fine(
            old(happened)@,
            old(os).taken(),
            cs@,
            left@,
            *old(cur),
            old(refused)@,
            old(os).layouts(),
        ),
        old(cur).buttons & HELD_BUTTONS == old(cur).buttons,
    ensures
        fine(
            final(happened)@,
            final(os).taken(),
            cs@,
            left@,
            *final(cur),
            final(refused)@,
            final(os).layouts(),
        ),
        final(cur).buttons & HELD_BUTTONS == final(cur).buttons,
        *final(cur) == (Holder { buttons: old(cur).buttons & keep, ..*old(cur) }),
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> final(refused)@ == old(refused)@,
        forall|item: Item| #[trigger]
            final(refused)@.contains(item) ==> old(refused)@.contains(item) || in_mask(
                old(cur).buttons & !keep,
                item,
            ),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost before = *cur;
    let all = cur.buttons;
    let todo = button_items(all & !keep);
    cur.buttons = all & keep;
    proof {
        lemma_masks(all, keep);
        assert((all & keep) & 0b111 == (all & keep)) by (bit_vector)
            requires
                all & 0b111 == all,
        ;
        assert forall|item: Item| #[trigger]
            owns(before, item) <==> owns(*cur, item) || todo@.contains(item) by {
            assert(in_mask(all & !keep, item) <==> todo@.contains(item));
        }
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(cs@, left@, *cur, refused@, item)
                || todo@.contains(item) by {
            assert(place(cs@, left@, before, refused@, item) <==> owns(before, item) || place(
                cs@,
                left@,
                *cur,
                refused@,
                item,
            ));
        }
        assert forall|item: Item| #[trigger] refused@.contains(item) implies !place(
            cs@,
            left@,
            *cur,
            Seq::empty(),
            item,
        ) && !todo@.contains(item) by {
            assert(!place(cs@, left@, before, Seq::empty(), item));
            assert(!owns(before, item));
        }
    }
    release(os, happened, cs, left, cur, refused, &todo);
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
    refused: &mut Vec<Item>,
    x: u16,
    y: u16,
    mask: u8,
    held: Ghost<Held>,
)
    requires
        fine(
            old(happened)@,
            old(os).taken(),
            cs@,
            left@,
            *old(cur),
            old(refused)@,
            old(os).layouts(),
        ),
        one_ok(*old(cur), held@, old(os).refusals() == 0, old(os).layouts()),
    ensures
        fine(
            final(happened)@,
            final(os).taken(),
            cs@,
            left@,
            *final(cur),
            final(refused)@,
            final(os).layouts(),
        ),
        final(cur).connection == old(cur).connection,
        one_ok(
            *final(cur),
            Held { buttons: mask & HELD_BUTTONS, ..held@ },
            final(os).refusals() == 0,
            final(os).layouts(),
        ),
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> within(final(refused)@, old(refused)@),
        forall|item: Item| #[trigger]
            final(refused)@.contains(item) ==> old(refused)@.contains(item) || owns(
                *old(cur),
                item,
            ),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost (h, before, waiting) = (happened@, *cur, refused@);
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
    forget(refused, &taken);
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
        assert(list_ok(waiting, os.layouts()));
        assert forall|item: Item| #[trigger]
            owns(*cur, item) <==> owns(before, item) || taken@.contains(item) by {
            assert(in_mask(more, item) <==> item is Button && taken@.contains(item));
            if taken@.contains(item) {
                assert(pressed@.contains(item));
            }
        }
        assert forall|item: Item| #[trigger]
            down_after(happened@).contains(item) <==> place(cs@, left@, *cur, refused@, item) by {
            assert(down_after(h).contains(item) <==> place(cs@, left@, before, waiting, item));
            assert(owns(*cur, item) <==> owns(before, item) || taken@.contains(item));
        }
        assert forall|item: Item| #[trigger] refused@.contains(item) implies !place(
            cs@,
            left@,
            *cur,
            Seq::empty(),
            item,
        ) by {
            assert(!place(cs@, left@, before, Seq::empty(), item));
            assert(owns(*cur, item) <==> owns(before, item) || taken@.contains(item));
        }
    }
    let ghost mid = happened@;
    drop_buttons(os, happened, cs, left, cur, refused, mask);
    proof {
        lemma_grown(h, mid, happened@, ISet::empty());
        assert forall|item: Item| #[trigger] refused@.contains(item) implies waiting.contains(item)
            || owns(before, item) by {
            lemma_masks(was | more, mask);
            lemma_masks(mask, before.mask);
            if in_mask((was | more) & !mask, item) && !in_mask(was, item) {
                assert(in_mask(more, item));
                assert(taken@.contains(item));
                assert(pressed@.contains(item));
                assert(in_mask(new, item));
            }
        }
        if os.refusals() == 0 && one(os.layouts()) {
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
    refused: &mut Vec<Item>,
)
    requires
        fine(
            old(happened)@,
            old(os).taken(),
            cs@,
            left@,
            *old(cur),
            old(refused)@,
            old(os).layouts(),
        ),
        holder_ok(*old(cur)),
        old(os).layouts().len() == 0 ==> old(cur).keys@.len() == 0,
    ensures
        fine(
            final(happened)@,
            final(os).taken(),
            cs@,
            left@,
            *final(cur),
            final(refused)@,
            final(os).layouts(),
        ),
        final(cur).connection == old(cur).connection,
        final(cur).keys@.len() == 0,
        final(cur).buttons == 0,
        final(os).layouts() == old(os).layouts(),
        final(os).refusals() >= old(os).refusals(),
        final(os).refusals() == old(os).refusals() ==> final(refused)@ == old(refused)@,
        forall|item: Item| #[trigger]
            final(refused)@.contains(item) ==> old(refused)@.contains(item) || owns(
                *old(cur),
                item,
            ),
        grown(old(happened)@, final(happened)@, ISet::empty()),
{
    let ghost (h, was, waiting) = (happened@, *cur, refused@);
    let mut n = cur.keys.len();
    proof {
        assert(h.take(h.len() as int) =~= h);
    }
    while n > 0
        invariant
            fine(happened@, os.taken(), cs@, left@, *cur, refused@, os.layouts()),
            holder_ok(*cur),
            cur.connection == was.connection,
            cur.buttons == was.buttons,
            os.layouts() == old(os).layouts(),
            os.layouts().len() == 0 ==> cur.keys@.len() == 0,
            n == cur.keys@.len(),
            os.refusals() >= old(os).refusals(),
            os.refusals() == old(os).refusals() ==> refused@ == waiting,
            forall|item: Item| #[trigger] owns(*cur, item) ==> owns(was, item),
            forall|item: Item| #[trigger]
                refused@.contains(item) ==> waiting.contains(item) || owns(was, item),
            grown(h, happened@, ISet::empty()),
        decreases n,
    {
        n -= 1;
        let ghost before = happened@;
        drop_key(os, happened, cs, left, cur, refused, n);
        proof {
            lemma_grown(h, before, happened@, ISet::empty());
        }
    }
    let ghost (before, held) = (happened@, *cur);
    drop_buttons(os, happened, cs, left, cur, refused, 0);
    proof {
        lemma_grown(h, before, happened@, ISet::empty());
        lemma_masks(held.buttons, 0);
        assert(held.buttons & 0 == 0) by (bit_vector);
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
            self.ok(os) ==> self.fine_with(os, cur),
            self.fine_with(os, cur) && self.wf() && self.layouts@ == os.layouts() && self.refusals@
                == os.refusals() && (os.refusals() == 0 ==> self.refused@.len() == 0) ==> self.ok(
                os,
            ),
            self.ok(os) && os.refusals() == 0 ==> self.refused@.len() == 0,
    {
        lemma_nothing(cur);
        let cs = self.connections@;
        assert forall|c: u64, item: Item| #[trigger]
            self.holds(c).contains(item) <==> exists|i: int|
                0 <= i < cs.len() && (#[trigger] cs[i]).connection == c && owns(cs[i], item) by {
            self.lemma_holds(c, item);
        }
        assert forall|item: Item| #[trigger]
            self.held(item) <==> place(cs, self.left@, cur, Seq::empty(), item) by {
            if any_has(cs, item) {
                let i = choose|i: int| 0 <= i < cs.len() && owns(#[trigger] cs[i], item);
                assert(self.holds(cs[i].connection).contains(item));
            }
            if exists|c: u64| #[trigger] self.holds(c).contains(item) {
                let c = choose|c: u64| #[trigger] self.holds(c).contains(item);
                assert(any_has(cs, item));
            }
        }
        if self.ok(os) {
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    cs,
                    self.left@,
                    cur,
                    self.refused@,
                    item,
                ) by {
                assert(down_after(self.happened()).contains(item) <==> self.held(item)
                    || self.refused().contains(item));
            }
            assert forall|item: Item| #[trigger] self.refused@.contains(item) implies !place(
                cs,
                self.left@,
                cur,
                Seq::empty(),
                item,
            ) by {
                assert(self.refused().contains(item));
                assert(!self.held(item));
            }
            if os.refusals() == 0 && self.refused@.len() > 0 {
                assert(self.refused().contains(self.refused@[0]));
            }
        }
        if self.fine_with(os, cur) && self.wf() && self.layouts@ == os.layouts() && self.refusals@
            == os.refusals() && (os.refusals() == 0 ==> self.refused@.len() == 0) {
            assert forall|item: Item| #[trigger]
                down_after(self.happened()).contains(item) <==> self.held(item)
                    || self.refused().contains(item) by {
                assert(place(cs, self.left@, cur, self.refused@, item) <==> place(
                    cs,
                    self.left@,
                    cur,
                    Seq::empty(),
                    item,
                ) || self.refused@.contains(item));
            }
            assert forall|item: Item| #[trigger] self.refused().contains(item) implies !self.held(
                item,
            ) by {
                assert(self.refused@.contains(item));
            }
            if os.refusals() == 0 {
                assert(self.refused() =~= ISet::empty());
            }
            if os.refusals() == 0 && one_layout(os) {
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

    pub(super) open spec fn fine_with<O: InputOs>(&self, os: &O, cur: Holder) -> bool {
        fine(
            self.happened@,
            os.taken(),
            self.connections@,
            self.left@,
            cur,
            self.refused@,
            os.layouts(),
        )
    }

    /// What a message did, from its two parts: the retries, up to `mid`, and
    /// the rest.
    pub(super) proof fn lemma_after(
        &self,
        mid: Self,
        after: Self,
        nothing_refused: bool,
        all: ISet<Item>,
    )
        requires
            grown(self.happened@, mid.happened@, ISet::empty()),
            only_releases(
                mid.happened@,
                self.happened@.len() as int,
                mid.happened@.len() as int,
                self.refused(),
            ),
            nothing_refused ==> forall|item: Item| #[trigger]
                self.refused().contains(item) ==> !down_after(mid.happened@).contains(item),
            nothing_refused ==> after.refused@.len() == 0,
            grown(mid.happened@, after.happened@, all),
        ensures
            grown(self.happened@, after.happened@, all),
            retried_first(self.happened(), after.happened(), self.refused(), nothing_refused),
            nothing_refused ==> after.refused() == ISet::<Item>::empty(),
    {
        let (a, b, c) = (self.happened@, mid.happened@, after.happened@);
        assert(grown(a, b, all)) by {
            assert forall|i: int| a.len() <= i < b.len() implies match #[trigger] b[i] {
                Happened::Left(item) => all.contains(item),
                Happened::Took(_) => true,
            } by {}
        }
        lemma_grown(a, b, c, all);
        assert(c.take(b.len() as int) == b);
        assert(only_releases(c, a.len() as int, b.len() as int, self.refused())) by {
            assert forall|i: int| a.len() <= i < b.len() implies (
            #[trigger] c[i] matches Happened::Took(input) && change(input) matches Some(
                (item, false),
            ) && self.refused().contains(item)) by {
                assert(c.take(b.len() as int)[i] == b[i]);
            }
        }
        if nothing_refused {
            assert(after.refused() =~= ISet::empty());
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
            self.refusals@ == 0,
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
    pub(super) fn leave(
        &mut self,
        item: Item,
        cur: Ghost<Holder>,
        all: Ghost<ISet<Item>>,
        layouts: Ghost<Seq<Layout>>,
    )
        requires
            old(self).leaving(cur@, layouts@),
            sendable(item),
            all@.contains(item),
        ensures
            final(self).leaving(cur@, layouts@),
            taken_in(final(self).happened@) == taken_in(old(self).happened@),
            within(final(self).refused@, old(self).refused@),
            left_from(final(self).left@, old(self).left@, all@),
            *final(self) == (Injector {
                left: final(self).left,
                refused: final(self).refused,
                happened: final(self).happened,
                ..*old(self)
            }),
            grown(old(self).happened@, final(self).happened@, all@),
    {
        let ghost (h, left, waiting) = (self.happened@, self.left@, self.refused@);
        proof {
            assert(h.take(h.len() as int) =~= h);
        }
        if contains(&self.left, item) {
            return;
        }
        let mut one: Vec<Item> = Vec::new();
        one.push(item);
        assert forall|x: Item| #[trigger] one@.contains(x) <==> x == item by {
            assert(one@[0] == item);
        }
        forget(&mut self.refused, &one);
        self.left.push(item);
        self.happened = Ghost(h.push(Happened::Left(item)));
        proof {
            assert(list_ok(waiting, layouts@));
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
                    self.refused@,
                    x,
                ) by {
                assert(down_after(h).contains(x) <==> place(
                    self.connections@,
                    left,
                    cur@,
                    waiting,
                    x,
                ));
            }
            assert forall|x: Item| #[trigger] self.refused@.contains(x) implies !place(
                self.connections@,
                self.left@,
                cur@,
                Seq::empty(),
                x,
            ) by {
                assert(!place(self.connections@, left, cur@, Seq::empty(), x));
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

    /// [`fine`] while `ReleaseAll` says what the last helper left.
    pub(super) open spec fn leaving(&self, cur: Holder, layouts: Seq<Layout>) -> bool {
        &&& fine(
            self.happened@,
            taken_in(self.happened@),
            self.connections@,
            self.left@,
            cur,
            self.refused@,
            layouts,
        )
        &&& self.left@.no_duplicates()
        &&& all_sendable(self.left@)
    }

    /// Says so of each of these items, in this order.
    pub(super) fn leave_all(
        &mut self,
        items: &Vec<Item>,
        cur: Ghost<Holder>,
        all: Ghost<ISet<Item>>,
        layouts: Ghost<Seq<Layout>>,
    )
        requires
            old(self).leaving(cur@, layouts@),
            all_sendable(items@),
            forall|i: int| 0 <= i < items@.len() ==> all@.contains(#[trigger] items@[i]),
        ensures
            final(self).leaving(cur@, layouts@),
            taken_in(final(self).happened@) == taken_in(old(self).happened@),
            within(final(self).refused@, old(self).refused@),
            left_from(final(self).left@, old(self).left@, all@),
            *final(self) == (Injector {
                left: final(self).left,
                refused: final(self).refused,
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
                self.leaving(cur@, layouts@),
                taken_in(self.happened@) == taken_in(h),
                within(self.refused@, old(self).refused@),
                left_from(self.left@, old(self).left@, all@),
                all_sendable(items@),
                forall|i: int| 0 <= i < items@.len() ==> all@.contains(#[trigger] items@[i]),
                *self == (Injector {
                    left: self.left,
                    refused: self.refused,
                    happened: self.happened,
                    ..*old(self)
                }),
                grown(h, self.happened@, all@),
            decreases items.len() - i,
        {
            let ghost before = self.happened@;
            self.leave(items[i], cur, all, layouts);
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
            old(self).fine_with(old(os), *cur),
            old(self).left@.no_duplicates(),
            all_sendable(old(self).left@),
            old(os).layouts().len() == 0 ==> old(self).left@.len() == 0,
        ensures
            final(self).fine_with(final(os), *cur),
            final(self).left@.len() == 0,
            *final(self) == (Injector {
                left: final(self).left,
                refused: final(self).refused,
                happened: final(self).happened,
                ..*old(self)
            }),
            final(os).layouts() == old(os).layouts(),
            final(os).refusals() >= old(os).refusals(),
            final(os).refusals() == old(os).refusals() ==> final(self).refused@ == old(
                self,
            ).refused@,
            forall|item: Item| #[trigger]
                final(self).refused@.contains(item) ==> old(self).refused@.contains(item) || old(
                    self,
                ).left@.contains(item),
            grown(old(self).happened@, final(self).happened@, ISet::empty()),
    {
        let mut items: Vec<Item> = Vec::new();
        core::mem::swap(&mut items, &mut self.left);
        proof {
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    self.connections@,
                    self.left@,
                    *cur,
                    self.refused@,
                    item,
                ) || items@.contains(item) by {
                assert(place(self.connections@, items@, *cur, self.refused@, item) <==> place(
                    self.connections@,
                    self.left@,
                    *cur,
                    self.refused@,
                    item,
                ) || items@.contains(item));
            }
            assert forall|item: Item| #[trigger] self.refused@.contains(item) implies !place(
                self.connections@,
                self.left@,
                *cur,
                Seq::empty(),
                item,
            ) && !items@.contains(item) by {
                assert(!place(self.connections@, items@, *cur, Seq::empty(), item));
            }
        }
        release(
            os,
            &mut self.happened,
            &self.connections,
            &self.left,
            cur,
            &mut self.refused,
            &items,
        );
    }

    /// Reads the keyboard layout.
    pub(super) fn read<O: InputOs>(&mut self, os: &mut O)
        requires
            old(self).ok(old(os)),
        ensures
            final(self).ok(final(os)),
            final(os).layouts().len() > 0,
            final(os).refusals() == old(os).refusals(),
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
                self.refusals@ == 0,
                before,
                os.layouts(),
            );
            self.lemma_ok(os, none);
        }
    }

    /// Tries the refused releases again.
    pub(super) fn again<O: InputOs>(&mut self, os: &mut O)
        requires
            old(self).ok(old(os)),
        ensures
            final(self).ok(final(os)),
            *final(self) == (Injector {
                refused: final(self).refused,
                happened: final(self).happened,
                refusals: final(self).refusals,
                ..*old(self)
            }),
            grown(old(self).happened@, final(self).happened@, ISet::empty()),
            only_releases(
                final(self).happened@,
                old(self).happened@.len() as int,
                final(self).happened@.len() as int,
                old(self).refused(),
            ),
            within(final(self).refused@, old(self).refused@),
            final(os).layouts() == old(os).layouts(),
            final(os).refusals() >= old(os).refusals(),
            final(os).refusals() == old(os).refusals() ==> final(self).refused@.len() == 0
                && forall|item: Item| #[trigger]
                old(self).refused().contains(item) ==> !down_after(final(self).happened@).contains(
                    item,
                ),
    {
        let ghost (before, h, was_clean) = (*self, self.happened@, os.refusals() == 0);
        let none = nobody(0);
        let mut items: Vec<Item> = Vec::new();
        proof {
            self.lemma_ok(os, none);
            lemma_nothing(none);
            assert forall|i: int| 0 <= i < self.refused@.len() implies down_after(h).contains(
                #[trigger] self.refused@[i],
            ) && (os.layouts().len() == 0 ==> !(self.refused@[i] is Virtual)) by {
                assert(self.refused@.contains(self.refused@[i]));
                assert(place(self.connections@, self.left@, none, self.refused@, self.refused@[i]));
            }
        }
        core::mem::swap(&mut items, &mut self.refused);
        let n = send(os, &mut self.happened, Vec::new(), &items, false);
        append(&mut self.refused, &items, n);
        self.refusals = Ghost(os.refusals());
        proof {
            let rest = items@.skip(n as int);
            lemma_split(items@, n as int);
            assert(self.refused@ =~= rest);
            assert(ISet::new(|item: Item| items@.contains(item)) =~= before.refused());
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    self.connections@,
                    self.left@,
                    none,
                    self.refused@,
                    item,
                ) by {
                assert(down_after(h).contains(item) <==> place(
                    self.connections@,
                    self.left@,
                    none,
                    items@,
                    item,
                ));
                if items@.contains(item) {
                    assert(!place(self.connections@, self.left@, none, Seq::empty(), item));
                }
                assert(items@.contains(item) <==> items@.take(n as int).contains(item)
                    || rest.contains(item));
            }
            assert forall|item: Item| #[trigger] self.refused@.contains(item) implies !place(
                self.connections@,
                self.left@,
                none,
                Seq::empty(),
                item,
            ) && items@.contains(item) by {}
            lemma_less(
                self.connections@,
                held_after(self.given@),
                was_clean,
                os.refusals() == 0,
                os.layouts(),
            );
            self.lemma_ok(os, none);
            if os.refusals() == old(os).refusals() {
                assert(items@.take(n as int) =~= items@);
            }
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
            message is ConnectionClosed ==> final(self).holds(connection) == ISet::<Item>::empty(),
            final(os).refusals() >= old(os).refusals(),
            final(os).refusals() == old(os).refusals() && old(self).refused@.len() == 0
                ==> final(self).refused@.len() == 0,
            forall|item: Item| #[trigger]
                final(self).refused@.contains(item) ==> old(self).refused@.contains(item) || old(
                    self,
                ).holds(connection).contains(item),
    {
        let ghost (before, was_clean, layouts) = (*self, os.refusals() == 0, os.layouts());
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
        let ghost (rest, taken) = (self.connections@, cur);
        proof {
            lemma_taken(before.connections@, cur, held, was_clean, layouts);
            assert forall|item: Item, e: Seq<Item>| #[trigger]
                place(before.connections@, self.left@, none, e, item) <==> place(
                    rest,
                    self.left@,
                    cur,
                    e,
                    item,
                ) by {}
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    rest,
                    self.left@,
                    cur,
                    self.refused@,
                    item,
                ) by {
                assert(place(before.connections@, self.left@, none, self.refused@, item) <==> place(
                    rest,
                    self.left@,
                    cur,
                    self.refused@,
                    item,
                ));
            }
            assert forall|item: Item| #[trigger] self.refused@.contains(item) implies !place(
                rest,
                self.left@,
                cur,
                Seq::empty(),
                item,
            ) by {
                assert(!place(before.connections@, self.left@, none, Seq::empty(), item));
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
                    &mut self.refused,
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
                    &mut self.refused,
                    *x,
                    *y,
                    *buttons,
                    Ghost(mine),
                );
            },
            _ => {
                close(
                    os,
                    &mut self.happened,
                    &self.connections,
                    &self.left,
                    &mut cur,
                    &mut self.refused,
                );
                keep = false;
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
                was_clean,
                os.refusals() == 0,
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
        self.refusals = Ghost(os.refusals());
        proof {
            assert forall|item: Item| #[trigger]
                down_after(self.happened@).contains(item) <==> place(
                    self.connections@,
                    self.left@,
                    none,
                    self.refused@,
                    item,
                ) by {
                assert(place(rest, self.left@, last, self.refused@, item) <==> place(
                    self.connections@,
                    self.left@,
                    none,
                    self.refused@,
                    item,
                ));
            }
            assert forall|item: Item| #[trigger] self.refused@.contains(item) implies !place(
                self.connections@,
                self.left@,
                none,
                Seq::empty(),
                item,
            ) by {
                assert(!place(rest, self.left@, last, Seq::empty(), item));
            }
            if self.refused@.len() > 0 {
                assert(self.refused@.contains(self.refused@[0]));
            }
            self.lemma_ok(os, none);
            self.lemma_others(before, rest, connection, kept);
            assert forall|item: Item| #[trigger] owns(taken, item) implies before.holds(
                connection,
            ).contains(item) by {
                before.lemma_holds(connection, item);
                if before.connections@.contains(taken) {
                    let i = choose|i: int|
                        0 <= i < before.connections@.len() && before.connections@[i] == taken;
                    assert(before.connections@[i].connection == connection);
                } else {
                    lemma_nothing(taken);
                }
            }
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
            final(self).left@.len() == 0,
            final(os).refusals() >= old(os).refusals(),
            final(os).refusals() == old(os).refusals() && old(self).refused@.len() == 0
                ==> final(self).refused@.len() == 0,
            ({
                let all = items_held(
                    usable(final(os).layouts().last()),
                    Held { keys: keys@, buttons: buttons & HELD_BUTTONS },
                );
                &&& grown(old(self).happened@, final(self).happened@, all)
                &&& forall|item: Item| #[trigger]
                    final(self).refused@.contains(item) ==> old(self).refused@.contains(item)
                        || old(self).left@.contains(item) || all.contains(item)
            }),
    {
        let ghost before = *self;
        let ghost layout = usable(os.layouts().last());
        let ghost all = items_held(layout, Held { keys: keys@, buttons: buttons & HELD_BUTTONS });
        let ghost h = self.happened@;
        let ghost was_clean = os.refusals() == 0;
        let ghost layouts = os.layouts();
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
                layouts == os.layouts(),
                os.layouts().len() > 0,
                layout == usable(os.layouts().last()),
                all == items_held(layout, Held { keys: keys@, buttons: buttons & HELD_BUTTONS }),
                self.leaving(none, layouts),
                taken_in(self.happened@) == taken_in(h),
                within(self.refused@, before.refused@),
                *self == (Injector {
                    left: self.left,
                    refused: self.refused,
                    happened: self.happened,
                    ..before
                }),
                grown(h, self.happened@, all),
                left_from(self.left@, before.left@, all),
            decreases keys.len() - i,
        {
            let items = items_of(os, keys[i]);
            let ghost now = *self;
            proof {
                assert forall|j: int| 0 <= j < items@.len() implies all.contains(
                    #[trigger] items@[j],
                ) by {
                    assert(key_items(layout, keys@[i as int]).contains(items@[j]));
                }
            }
            self.leave_all(&items, Ghost(none), Ghost(all), Ghost(layouts));
            proof {
                lemma_grown(h, now.happened@, self.happened@, all);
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
        self.leave_all(&items, Ghost(none), Ghost(all), Ghost(layouts));
        let ghost (next, listed) = (self.happened@, *self);
        proof {
            lemma_grown(h, now, next, all);
        }
        self.release_left(os, &none);
        self.given = Ghost(self.given@.push(*message));
        self.refusals = Ghost(os.refusals());
        proof {
            lemma_grown(h, next, self.happened@, all);
            lemma_held(before.given@, *message);
            lemma_less(
                self.connections@,
                held_after(before.given@),
                was_clean,
                os.refusals() == 0,
                os.layouts(),
            );
            if listed.refused@.len() > 0 {
                assert(listed.refused@.contains(listed.refused@[0]));
            }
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
            final(os).refusals() == old(os).refusals() ==> down_after(final(self).happened@)
                == ISet::<Item>::empty(),
            grown(old(self).happened@, final(self).happened@, ISet::empty()),
    {
        let ghost h = self.happened@;
        let none = nobody(0);
        self.again(os);
        let ghost tried = self.happened@;
        proof {
            self.lemma_ok(os, none);
            lemma_nothing(none);
        }
        self.release_left(os, &none);
        let ghost held = held_after(self.given@);
        proof {
            lemma_grown(h, tried, self.happened@, ISet::empty());
            assert forall|i: int| 0 <= i < self.connections@.len() implies closable(
                #[trigger] self.connections@[i],
                os.layouts(),
            ) by {
                assert(one_ok(
                    self.connections@[i],
                    held_by(held, self.connections@[i].connection),
                    self.refusals@ == 0,
                    os.layouts(),
                ));
            }
        }
        while !self.connections.is_empty()
            invariant
                self.fine_with(os, none),
                forall|item: Item| !#[trigger] owns(none, item),
                self.left@.len() == 0,
                forall|i: int|
                    0 <= i < self.connections@.len() ==> closable(
                        #[trigger] self.connections@[i],
                        os.layouts(),
                    ),
                os.refusals() >= old(os).refusals(),
                os.refusals() == old(os).refusals() ==> self.refused@.len() == 0,
                grown(h, self.happened@, ISet::empty()),
            decreases self.connections@.len(),
        {
            let n = self.connections.len() - 1;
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
                        self.refused@,
                        item,
                    ) by {
                    assert(place(all, self.left@, none, self.refused@, item) <==> place(
                        rest,
                        self.left@,
                        cur,
                        self.refused@,
                        item,
                    ));
                }
                assert forall|item: Item| #[trigger] self.refused@.contains(item) implies !place(
                    rest,
                    self.left@,
                    cur,
                    Seq::empty(),
                    item,
                ) by {
                    assert(!place(all, self.left@, none, Seq::empty(), item));
                }
            }
            close(
                os,
                &mut self.happened,
                &self.connections,
                &self.left,
                &mut cur,
                &mut self.refused,
            );
            proof {
                lemma_grown(h, now, self.happened@, ISet::empty());
                lemma_nothing(cur);
                assert forall|item: Item, e: Seq<Item>| #[trigger]
                    place(rest, self.left@, none, e, item) <==> place(
                        rest,
                        self.left@,
                        cur,
                        e,
                        item,
                    ) by {}
                assert forall|item: Item| #[trigger]
                    down_after(self.happened@).contains(item) <==> place(
                        rest,
                        self.left@,
                        none,
                        self.refused@,
                        item,
                    ) by {
                    assert(place(rest, self.left@, none, self.refused@, item) <==> place(
                        rest,
                        self.left@,
                        cur,
                        self.refused@,
                        item,
                    ));
                }
                assert forall|item: Item| #[trigger] self.refused@.contains(item) implies !place(
                    rest,
                    self.left@,
                    none,
                    Seq::empty(),
                    item,
                ) by {
                    assert(!place(rest, self.left@, cur, Seq::empty(), item));
                }
                assert forall|i: int| 0 <= i < rest.len() implies closable(
                    #[trigger] rest[i],
                    os.layouts(),
                ) by {
                    assert(rest[i] == all[i]);
                }
            }
        }
        proof {
            if os.refusals() == old(os).refusals() {
                assert forall|item: Item| !#[trigger] down_after(self.happened@).contains(item) by {
                    assert(!place(self.connections@, self.left@, none, self.refused@, item));
                }
                assert(down_after(self.happened@) =~= ISet::empty());
            }
        }
    }
}

/// `after` has only items of `before` and of `all`.
pub(super) open spec fn left_from(after: Seq<Item>, before: Seq<Item>, all: ISet<Item>) -> bool {
    forall|item: Item| #[trigger]
        after.contains(item) ==> before.contains(item) || all.contains(item)
}

pub(super) open spec fn closable(h: Holder, layouts: Seq<Layout>) -> bool {
    holder_ok(h) && (layouts.len() == 0 ==> h.keys@.len() == 0)
}

/// The facts still hold when Windows has refused an input.
pub(super) proof fn lemma_less(
    cs: Seq<Holder>,
    held: Map<u64, Held>,
    was_clean: bool,
    clean: bool,
    layouts: Seq<Layout>,
)
    requires
        holders_ok(cs, held, was_clean, layouts),
        clean ==> was_clean,
    ensures
        holders_ok(cs, held, clean, layouts),
{
    assert forall|i: int| 0 <= i < cs.len() implies one_ok(
        #[trigger] cs[i],
        held_by(held, cs[i].connection),
        clean,
        layouts,
    ) by {
        assert(one_ok(cs[i], held_by(held, cs[i].connection), was_clean, layouts));
    }
}

} // verus!
