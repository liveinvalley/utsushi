//! What the connections hold, as a list, and what it says of the ghost map.

use super::*;

verus! {

pub(super) open spec fn at(h: Seq<Entry>, i: int, c: u64, s: Source) -> bool {
    0 <= i < h.len() && h[i].c == c && h[i].s == s
}

/// The list says what the map says.
pub(super) open spec fn listed(h: Seq<Entry>, p: IMap<u64, Map<Source, Seq<Item>>>) -> bool {
    &&& forall|c: u64| #[trigger] p.dom().contains(c)
    &&& forall|i: int|
        0 <= i < h.len() ==> p[(#[trigger] h[i]).c].dom().contains(h[i].s) && p[h[i].c][h[i].s]
            == h[i].items@
    &&& forall|c: u64, s: Source| #[trigger]
        p[c].dom().contains(s) ==> exists|i: int| #[trigger] at(h, i, c, s)
    &&& forall|i: int, j: int|
        0 <= i < j < h.len() ==> !((#[trigger] h[i]).c == (#[trigger] h[j]).c && h[i].s == h[j].s)
    &&& forall|i: int, k: int|
        #![trigger h[i].items@[k]]
        0 <= i < h.len() && 0 <= k < h[i].items@.len() ==> sendable(h[i].items@[k])
}

pub(super) fn same_source(a: Source, b: Source) -> (r: bool)
    ensures
        r <==> a == b,
{
    match (a, b) {
        (Source::Button(a), Source::Button(b)) => a == b,
        (
            Source::Key(KeyCode::Scan { code: a, extended: e }),
            Source::Key(KeyCode::Scan { code: b, extended: f }),
        ) => a == b && e == f,
        (Source::Key(KeyCode::Virtual(a)), Source::Key(KeyCode::Virtual(b))) => a == b,
        (Source::Key(KeyCode::Character(a)), Source::Key(KeyCode::Character(b))) => a == b,
        _ => false,
    }
}

pub(super) open spec fn one(item: Item) -> ISet<Item> {
    ISet::empty().insert(item)
}

pub(super) open spec fn set_of(s: Seq<Item>) -> ISet<Item> {
    ISet::new(|x: Item| s.contains(x))
}

pub(super) proof fn lemma_push_item(s: Seq<Item>, x: Item)
    ensures
        forall|y: Item| #[trigger] s.push(x).contains(y) <==> s.contains(y) || y == x,
{
    let n = s.push(x);
    assert forall|y: Item| #[trigger] n.contains(y) <==> s.contains(y) || y == x by {
        assert(n[s.len() as int] == x);
        if s.contains(y) {
            let i = choose|i: int| 0 <= i < s.len() && s[i] == y;
            assert(n[i] == y);
        }
        if n.contains(y) && y != x {
            let i = choose|i: int| 0 <= i < n.len() && n[i] == y;
            assert(s[i] == y);
        }
    }
}

pub(super) proof fn lemma_take_item(s: Seq<Item>, i: int)
    requires
        0 <= i < s.len(),
    ensures
        s.take(i + 1) == s.take(i).push(s[i]),
{
    assert(s.take(i + 1) =~= s.take(i).push(s[i]));
}

/// The items that the list holds.
pub(super) open spec fn in_list(h: Seq<Entry>, x: Item) -> bool {
    exists|i: int| 0 <= i < h.len() && (#[trigger] h[i]).items@.contains(x)
}

pub(super) proof fn lemma_in_list(h: Seq<Entry>, v: NotedView, x: Item)
    requires
        listed(h, v.pressed),
    ensures
        in_list(h, x) <==> somebody_holds(v, x),
{
    if in_list(h, x) {
        let i = choose|i: int| 0 <= i < h.len() && (#[trigger] h[i]).items@.contains(x);
        assert(v.pressed[h[i].c].dom().contains(h[i].s));
        assert(holds(v, h[i].c).contains(x));
    }
    if somebody_holds(v, x) {
        let c = choose|c: u64| #[trigger] holds(v, c).contains(x);
        let s = choose|s: Source| #[trigger]
            v.pressed[c].dom().contains(s) && v.pressed[c][s].contains(x);
        let i = choose|i: int| #[trigger] at(h, i, c, s);
        assert(h[i].items@.contains(x));
    }
}

pub(super) fn anyone(h: &[Entry], x: Item) -> (r: bool)
    ensures
        r <==> in_list(h@, x),
{
    let mut i: usize = 0;
    while i < h.len()
        invariant
            i <= h@.len(),
            forall|k: int| 0 <= k < i ==> !(#[trigger] h@[k]).items@.contains(x),
        decreases h.len() - i,
    {
        if contains(&h[i].items, x) {
            assert(h@[i as int].items@.contains(x));
            return true;
        }
        i += 1;
    }
    false
}

/// Everything in `owed` can be sent, and is there once.
pub(super) open spec fn owed_ok(o: Seq<Item>) -> bool {
    o.no_duplicates() && forall|i: int| 0 <= i < o.len() ==> sendable(#[trigger] o[i])
}

pub(super) fn find(l: &[Entry], c: u64, s: Source) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => at(l@, i as int, c, s),
            None => forall|i: int| !#[trigger] at(l@, i, c, s),
        },
{
    let mut i: usize = 0;
    while i < l.len()
        invariant
            i <= l@.len(),
            forall|k: int| 0 <= k < i ==> !#[trigger] at(l@, k, c, s),
        decreases l.len() - i,
    {
        if l[i].c == c && same_source(l[i].s, s) {
            assert(at(l@, i as int, c, s));
            return Some(i);
        }
        i += 1;
    }
    None
}

} // verus!
