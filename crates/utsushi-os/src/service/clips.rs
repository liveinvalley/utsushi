//! T-2: whom the text of a session's clipboard goes to, and whose text the
//! session takes. One [`Clips`] for each desk.

use std::sync::Arc;
#[cfg(verus_only)]
use utsushi_ipc::input::MAX_CLIPBOARD_TEXT;
use utsushi_ipc::pairs::Pairs;
#[cfg(verus_only)]
use utsushi_ipc::pairs::{keyed, lemma_map_of, map_of, once};
use vstd::prelude::*;

verus! {

/// A text of the session.
pub struct TextView {
    /// Counts the texts of this session, from 1.
    pub serial: u64,
    /// UTF-8 with LF.
    pub text: Seq<u8>,
    /// The connection that it came from, if utsushi put it there.
    pub from: Option<u64>,
}

pub struct ClipsView {
    /// The newest text. `None`: none yet, or the newest is not to be sent.
    pub newest: Option<TextView>,
    /// The serial of the last text, sent or not.
    pub last: u64,
    /// The connections that get texts, each with the last serial when it was
    /// bound here. One of a `view_only` listener is not among them.
    pub readers: Map<u64, u64>,
}

/// T-2: this text may go to `c`, now. A client that has just moved here gets
/// only what is copied from then on, and nobody gets their own text back.
pub open spec fn t2_may_get(v: ClipsView, c: u64, t: TextView) -> bool {
    &&& v.readers.dom().contains(c)
    &&& t.serial > v.readers[c]
    &&& t.from != Some(c)
    &&& v.newest == Some(t)
}

pub open spec fn clips_ok(v: ClipsView) -> bool {
    &&& v.newest matches Some(t) ==> t.serial == v.last && t.text.len() <= MAX_CLIPBOARD_TEXT
    &&& forall|c: u64| #[trigger] v.readers.dom().contains(c) ==> v.readers[c] <= v.last
}

} // verus!

#[verus_verify]
struct Text {
    serial: u64,
    text: Arc<Vec<u8>>,
    from: Option<u64>,
}

#[verus_verify]
pub struct Clips {
    newest: Option<Text>,
    last: u64,
    /// Each connection once.
    readers: Pairs<u64, u64>,
}

verus! {

impl View for Clips {
    type V = ClipsView;

    closed spec fn view(&self) -> ClipsView {
        ClipsView {
            newest: match self.newest {
                Some(t) => Some(TextView { serial: t.serial, text: t.text@, from: t.from }),
                None => None,
            },
            last: self.last,
            readers: self.readers.map(),
        }
    }
}

impl Clips {
    pub closed spec fn wf(&self) -> bool {
        clips_ok(self@)
    }
}

} // verus!

verus! {

/// What the list of the readers says of `c`.
proof fn lemma_places(tracked readers: &Pairs<u64, u64>, c: u64)
    ensures
        readers.map().dom().contains(c) <==> keyed(readers.list(), c),
{
    readers.lemma_once();
    lemma_map_of(readers.list());
}

proof fn lemma_place(tracked readers: &Pairs<u64, u64>, i: int)
    requires
        0 <= i < readers.list().len(),
    ensures
        readers.map().dom().contains(readers.list()[i].0),
        readers.map()[readers.list()[i].0] == readers.list()[i].1,
{
    readers.lemma_once();
    lemma_map_of(readers.list());
    assert(keyed(readers.list(), readers.list()[i].0));
}

impl Clips {
    /// The place of `c` among the readers.
    fn reader(&self, c: u64) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self.readers.list().len() && self.readers.list()[i as int].0 == c,
                None => !keyed(self.readers.list(), c),
            },
    {
        let list = self.readers.as_list();
        let n = list.len();
        let mut i = 0;
        while i < n
            invariant
                n == list@.len(),
                list@ == self.readers.list(),
                i <= n,
                forall|j: int| 0 <= j < i ==> (#[trigger] list@[j]).0 != c,
            decreases n - i,
        {
            if list[i].0 == c {
                return Some(i);
            }
            i += 1;
        }
        None
    }
}

} // verus!

#[verus_verify]
impl Clips {
    #[verus_spec(r =>
        ensures
            r.wf(),
            r@ == (ClipsView { newest: None, last: 0, readers: Map::empty() }),
    )]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Clips {
            newest: None,
            last: 0,
            readers: Pairs::new(),
        }
    }

    /// Connection `c` is bound to the session.
    #[verus_spec(
        requires
            old(self).wf(),
            !old(self)@.readers.dom().contains(c),
        ensures
            final(self).wf(),
            final(self)@ == (ClipsView {
                readers: if view_only {
                    old(self)@.readers
                } else {
                    old(self)@.readers.insert(c, old(self)@.last)
                },
                ..old(self)@
            }),
    )]
    pub fn opened(&mut self, c: u64, view_only: bool) {
        if view_only {
            return;
        }
        proof! {
            lemma_places(&self.readers, c);
        }
        self.readers.insert(None, c, self.last);
    }

    /// It is no longer.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self)@ == (ClipsView { readers: old(self)@.readers.remove(c), ..old(self)@ }),
    )]
    pub fn closed(&mut self, c: u64) {
        let Some(i) = self.reader(c) else {
            proof! {
                lemma_places(&self.readers, c);
                assert(self@.readers.remove(c) =~= self@.readers);
            }
            return;
        };
        self.readers.remove(i);
    }

    /// The clipboard of the session has changed. `text`: `None` if it has no
    /// text now, one that is too long, or one that is not to be monitored.
    /// `from`: the connection whose client sent it. `None`: another program has
    /// put it on the clipboard.
    #[verus_spec(
        requires
            old(self).wf(),
            old(self)@.last < u64::MAX,
            text matches Some(t) ==> t@.len() <= MAX_CLIPBOARD_TEXT,
        ensures
            final(self).wf(),
            final(self)@.last == old(self)@.last + 1,
            final(self)@.readers == old(self)@.readers,
            match (text, final(self)@.newest) {
                (Some(t), Some(n)) => n.text == t@ && n.from == from,
                (None, None) => true,
                _ => false,
            },
    )]
    pub fn changed(&mut self, text: Option<Vec<u8>>, from: Option<u64>) {
        self.last += 1;
        self.newest = match text {
            Some(text) => Some(Text {
                serial: self.last,
                text: Arc::new(text),
                from,
            }),
            None => None,
        };
        proof! {
            let (a, b) = (old(self)@, self@);
            assert(b.readers == a.readers);
            assert forall|c: u64| #[trigger] b.readers.dom().contains(c) implies b.readers[c] <= b.last by {
                assert(a.readers.dom().contains(c) && a.readers[c] <= a.last);
            }
        }
    }

    /// The text for `c`, at the moment it is sent. Asked before a *notify* too.
    /// `serial`: the one that the client was told of, if it asks for it.
    #[verus_spec(r =>
        requires
            self.wf(),
        ensures
            match r {
                Some((s, text)) => {
                    &&& self@.newest matches Some(t) && t.serial == s && t.text == text@
                    &&& t2_may_get(self@, c, self@.newest->0)
                    &&& serial matches Some(asked) ==> asked == s
                },
                None => !(self@.newest matches Some(t) && t2_may_get(self@, c, t) && (serial matches Some(
                    asked,
                ) ==> asked == t.serial)),
            },
    )]
    pub fn text_for(&self, c: u64, serial: Option<u64>) -> Option<(u64, Arc<Vec<u8>>)> {
        proof! {
            lemma_places(&self.readers, c);
        }
        let Some(i) = self.reader(c) else {
            return None;
        };
        let since = self.readers.as_list()[i].1;
        proof! {
            lemma_place(&self.readers, i as int);
        }
        let Some(t) = &self.newest else {
            return None;
        };
        let its_own = match t.from {
            Some(from) => from == c,
            None => false,
        };
        let asked = match serial {
            Some(asked) => asked == t.serial,
            None => true,
        };
        if t.serial > since && !its_own && asked {
            Some((t.serial, Arc::clone(&t.text)))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(c: &Clips, connection: u64, serial: Option<u64>) -> Option<(u64, Vec<u8>)> {
        let (serial, text) = c.text_for(connection, serial)?;
        Some((serial, text.to_vec()))
    }

    #[test]
    fn who_gets_a_text() {
        let mut c = Clips::new();
        c.opened(1, false);
        c.opened(2, true);
        c.opened(3, false);
        c.changed(Some(b"one".to_vec()), Some(3));
        assert_eq!(text(&c, 1, None), Some((1, b"one".to_vec())));
        assert_eq!(text(&c, 2, None), None, "view only");
        assert_eq!(text(&c, 3, None), None, "its own");
        // One that comes later does not get what was copied before.
        c.opened(4, false);
        assert_eq!(text(&c, 4, None), None);
        c.changed(Some(b"two".to_vec()), None);
        assert_eq!(text(&c, 4, Some(2)), Some((2, b"two".to_vec())));
        assert_eq!(text(&c, 1, Some(1)), None, "asked for an older one");
        c.closed(1);
        assert_eq!(text(&c, 1, Some(2)), None, "it has left");
        // The newest is one that is not to be sent.
        c.changed(None, None);
        assert_eq!(text(&c, 4, Some(2)), None);
    }
}
