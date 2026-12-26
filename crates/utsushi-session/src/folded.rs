//! Folded names of users and domains.

use vstd::prelude::*;

/// A name in the form in which names are compared, without regard to case. Only
/// [`Folded::new`] makes one from a text (`fold.rs`), so the configuration and
/// the reading of the session list cannot fold differently, or not at all.
#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folded {
    pub(crate) chars: Vec<char>,
}

verus! {

impl View for Folded {
    type V = Seq<char>;

    closed spec fn view(&self) -> Seq<char> {
        self.chars@
    }
}

} // verus!

#[verus_verify]
impl Folded {
    #[verus_spec(r => ensures r@ == self@)]
    pub(crate) fn copy(&self) -> Self {
        let r = Self {
            chars: self.chars.clone(),
        };
        proof! { assert(r@ =~= self@); }
        r
    }

    #[verus_spec(r => ensures r@ == self@)]
    pub(crate) fn as_vec(&self) -> &Vec<char> {
        &self.chars
    }
}
