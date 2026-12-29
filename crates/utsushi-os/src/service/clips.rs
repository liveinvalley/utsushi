//! T-2: whom the text of a session's clipboard goes to, and whose text the
//! session takes. One [`Clips`] for each desk.

// The bodies come with the proofs.
#![allow(unused_variables, dead_code)]

use std::sync::Arc;
#[cfg(verus_only)]
use utsushi_ipc::input::MAX_CLIPBOARD_TEXT;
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
    readers: Vec<(u64, u64)>,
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
            readers: super::desk::map_of(self.readers@),
        }
    }
}

impl Clips {
    pub closed spec fn wf(&self) -> bool {
        &&& clips_ok(self@)
        &&& self.readers@.map_values(|r: (u64, u64)| r.0).no_duplicates()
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
        unimplemented!()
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
        unimplemented!()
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
        unimplemented!()
    }

    /// The clipboard of the session has changed. `text`: `None` if it has no
    /// text now, one that is too long, or one that is not to be monitored.
    /// `from`: the helper says that it is the text of this connection.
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
        unimplemented!()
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
        unimplemented!()
    }
}
