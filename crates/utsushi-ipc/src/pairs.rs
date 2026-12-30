//! A small map as a list of pairs, each key once. For what a connection or a
//! session holds: a few entries, looked through one after another.

use vstd::prelude::*;

#[verus_verify]
pub struct Pairs<K, V> {
    list: Vec<(K, V)>,
}

verus! {

/// A list of pairs as a map; the last pair of a key counts.
pub open spec fn map_of<K, V>(pairs: Seq<(K, V)>) -> Map<K, V>
    decreases pairs.len(),
{
    if pairs.len() == 0 {
        Map::empty()
    } else {
        map_of(pairs.drop_last()).insert(pairs.last().0, pairs.last().1)
    }
}

pub open spec fn once<K, V>(list: Seq<(K, V)>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < list.len() ==> (#[trigger] list[i]).0 != (#[trigger] list[j]).0
}

pub open spec fn keyed<K, V>(list: Seq<(K, V)>, k: K) -> bool {
    exists|i: int| 0 <= i < list.len() && (#[trigger] list[i]).0 == k
}

/// [`map_of`] says what the list says.
pub proof fn lemma_map_of<K, V>(list: Seq<(K, V)>)
    requires
        once(list),
    ensures
        map_of(list).dom().len() == list.len(),
        forall|k: K| #[trigger] map_of(list).dom().contains(k) <==> keyed(list, k),
        forall|i: int|
            0 <= i < list.len() ==> map_of(list)[(#[trigger] list[i]).0] == list[i].1,
    decreases list.len(),
{
    if list.len() > 0 {
        let front = list.drop_last();
        let last = list.last();
        assert forall|i: int, j: int| 0 <= i < j < front.len() implies (#[trigger] front[i]).0 != (
        #[trigger] front[j]).0 by {
            assert(list[i].0 != list[j].0);
        }
        lemma_map_of(front);
        assert(!keyed(front, last.0)) by {
            if keyed(front, last.0) {
                let i = choose|i: int| 0 <= i < front.len() && (#[trigger] front[i]).0 == last.0;
                assert(list[i].0 != list[list.len() - 1].0);
            }
        }
        assert forall|k: K| #[trigger] map_of(list).dom().contains(k) <==> keyed(list, k) by {
            if keyed(front, k) {
                let i = choose|i: int| 0 <= i < front.len() && (#[trigger] front[i]).0 == k;
                assert(list[i].0 == k);
            }
            if keyed(list, k) {
                let i = choose|i: int| 0 <= i < list.len() && (#[trigger] list[i]).0 == k;
                if i < front.len() {
                    assert(front[i].0 == k);
                }
            }
            assert(list[list.len() - 1] == last);
        }
        assert forall|i: int| 0 <= i < list.len() implies map_of(list)[(#[trigger] list[i]).0]
            == list[i].1 by {
            if i < front.len() {
                assert(front[i] == list[i]);
                assert(list[i].0 != list[list.len() - 1].0);
                assert(keyed(front, list[i].0));
            }
        }
    }
}

impl<K, V> Pairs<K, V> {
    #[verifier::type_invariant]
    closed spec fn inv(self) -> bool {
        once(self.list@)
    }

    pub closed spec fn list(self) -> Seq<(K, V)> {
        self.list@
    }

    pub open spec fn map(self) -> Map<K, V> {
        map_of(self.list())
    }

    pub proof fn lemma_once(tracked &self)
        ensures
            once(self.list()),
    {
        use_type_invariant(self);
    }
}

} // verus!

#[verus_verify]
impl<K, V> Pairs<K, V> {
    #[verus_spec(r =>
        ensures
            r.list() == Seq::<(K, V)>::empty(),
    )]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Pairs { list: Vec::new() }
    }

    #[verus_spec(r =>
        ensures
            r@ == self.list(),
            once(r@),
    )]
    pub fn as_list(&self) -> &[(K, V)] {
        proof! {
            use_type_invariant(self);
        }
        self.list.as_slice()
    }

    /// Gives `k` the value `v`. `at` is the place of `k`, if it has one.
    #[verus_spec(
        requires
            match at {
                Some(i) => i < old(self).list().len() && old(self).list()[i as int].0 == k,
                None => !keyed(old(self).list(), k),
            },
        ensures
            final(self).map() == old(self).map().insert(k, v),
            final(self).list().len() == old(self).list().len() + if at is None { 1int } else { 0int },
    )]
    pub fn insert(&mut self, at: Option<usize>, k: K, v: V) {
        proof! {
            use_type_invariant(&*self);
        }
        let mut taken = Pairs { list: Vec::new() };
        core::mem::swap(self, &mut taken);
        let mut list = taken.list;
        proof_decl! {
            let ghost before = list@;
        }
        match at {
            Some(i) => {
                list.set(i, (k, v));
                proof! {
                    lemma_update(before, i as int, k, v);
                }
            }
            None => {
                list.push((k, v));
                proof! {
                    assert(list@.drop_last() =~= before);
                    assert forall|i: int, j: int| 0 <= i < j < list@.len() implies
                        (#[trigger] list@[i]).0 != (#[trigger] list@[j]).0 by {
                        assert(before[i] == list@[i]);
                        if j < before.len() {
                            assert(before[j] == list@[j]);
                        }
                    }
                }
            }
        }
        let mut new = Pairs { list };
        core::mem::swap(self, &mut new);
    }

    #[verus_spec(
        requires
            i < old(self).list().len(),
        ensures
            final(self).map() == old(self).map().remove(old(self).list()[i as int].0),
    )]
    pub fn remove(&mut self, i: usize) {
        proof! {
            use_type_invariant(&*self);
        }
        let mut taken = Pairs { list: Vec::new() };
        core::mem::swap(self, &mut taken);
        let mut list = taken.list;
        proof! {
            lemma_remove(list@, i as int);
        }
        list.remove(i);
        let mut new = Pairs { list };
        core::mem::swap(self, &mut new);
    }
}

verus! {

proof fn lemma_update<K, V>(list: Seq<(K, V)>, at: int, k: K, v: V)
    requires
        once(list),
        0 <= at < list.len(),
        list[at].0 == k,
    ensures
        once(list.update(at, (k, v))),
        map_of(list.update(at, (k, v))) == map_of(list).insert(k, v),
{
    let new = list.update(at, (k, v));
    assert forall|i: int, j: int| 0 <= i < j < new.len() implies (#[trigger] new[i]).0 != (
    #[trigger] new[j]).0 by {
        assert(list[i].0 != list[j].0);
        assert(new[i].0 == list[i].0 && new[j].0 == list[j].0);
    }
    lemma_map_of(list);
    lemma_map_of(new);
    let (a, b) = (map_of(new), map_of(list).insert(k, v));
    assert forall|x: K| #[trigger] a.dom().contains(x) <==> b.dom().contains(x) by {
        if keyed(list, x) {
            let i = choose|i: int| 0 <= i < list.len() && (#[trigger] list[i]).0 == x;
            assert(new[i].0 == x);
        }
        if keyed(new, x) {
            let i = choose|i: int| 0 <= i < new.len() && (#[trigger] new[i]).0 == x;
            assert(list[i].0 == x);
        }
        assert(new[at].0 == k);
    }
    assert forall|x: K| #[trigger] a.dom().contains(x) implies a[x] == b[x] by {
        let i = choose|i: int| 0 <= i < new.len() && (#[trigger] new[i]).0 == x;
        assert(a[new[i].0] == new[i].1);
        if i != at {
            assert(new[i] == list[i]);
            assert(x != k) by {
                if i < at {
                    assert(list[i].0 != list[at].0);
                } else {
                    assert(list[at].0 != list[i].0);
                }
            }
            assert(map_of(list)[list[i].0] == list[i].1);
        }
    }
    assert(a =~= b);
}

proof fn lemma_remove<K, V>(list: Seq<(K, V)>, at: int)
    requires
        once(list),
        0 <= at < list.len(),
    ensures
        once(list.remove(at)),
        map_of(list.remove(at)) == map_of(list).remove(list[at].0),
{
    let new = list.remove(at);
    let k = list[at].0;
    let old_place = |i: int| if i < at { i } else { i + 1 };
    assert forall|i: int, j: int| 0 <= i < j < new.len() implies (#[trigger] new[i]).0 != (
    #[trigger] new[j]).0 by {
        assert(new[i] == list[old_place(i)] && new[j] == list[old_place(j)]);
    }
    lemma_map_of(list);
    lemma_map_of(new);
    let (a, b) = (map_of(new), map_of(list).remove(k));
    assert forall|i: int| 0 <= i < new.len() implies (#[trigger] new[i]).0 != k && new[i]
        == list[old_place(i)] by {
        if i < at {
            assert(list[i].0 != list[at].0);
        } else {
            assert(list[at].0 != list[i + 1].0);
        }
    }
    assert forall|x: K| #[trigger] a.dom().contains(x) <==> b.dom().contains(x) by {
        if keyed(new, x) {
            let i = choose|i: int| 0 <= i < new.len() && (#[trigger] new[i]).0 == x;
            assert(list[old_place(i)].0 == x);
        }
        if keyed(list, x) && x != k {
            let i = choose|i: int| 0 <= i < list.len() && (#[trigger] list[i]).0 == x;
            let j = if i < at { i } else { i - 1 };
            assert(new[j].0 == x);
        }
    }
    assert forall|x: K| #[trigger] a.dom().contains(x) implies a[x] == b[x] by {
        let i = choose|i: int| 0 <= i < new.len() && (#[trigger] new[i]).0 == x;
        assert(a[new[i].0] == new[i].1);
        assert(map_of(list)[list[old_place(i)].0] == list[old_place(i)].1);
    }
    assert(a =~= b);
}

} // verus!
