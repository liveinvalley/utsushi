//! M-2 (P3 specifications §9.5): which section is shown, and by which places it
//! is cut.

use super::section::NotCollected;
use utsushi_fb::rect::*;
use utsushi_ipc::reader::{CollectedDamage, Collection};
use vstd::prelude::*;

verus! {

/// A section of one helper, with the service's own frame of it.
pub trait ArrangedSection {
    /// The number and the size that the `Section` message for it names. Its
    /// frame changes only by [`Self::collect`], from this section.
    spec fn made_for(&self) -> (u32, FrameSize);

    /// Collects under the mutex (L-10).
    fn collect(&mut self) -> (r: Result<Collection, NotCollected>)
        ensures
            final(self).made_for() == old(self).made_for(),
    ;

    /// Lets go of the section. The frame stays.
    fn detach(&mut self)
        ensures
            final(self).made_for() == old(self).made_for(),
    ;
}

/// Makes the sections of one helper.
pub trait MakeSection {
    type Section: ArrangedSection;

    /// Creates a section and names it to the helper. `None`: that failed, and
    /// the helper is being ended.
    fn make(&mut self, arrangement: u32, size: FrameSize) -> (r: Option<Self::Section>)
        ensures
            r matches Some(s) ==> s.made_for() == (arrangement, size),
    ;
}

} // verus!

/// A section with the places of the `Arranged` it was made for.
#[verus_verify]
struct Kept<S> {
    #[allow(dead_code)] // Only the proofs read it.
    arrangement: u32,
    size: FrameSize,
    places: Vec<Rect>,
    section: S,
    /// The helper may still publish into it.
    attached: bool,
}

/// The section that is shown, and the one that will be.
#[verus_verify]
pub struct Sections<S> {
    /// `None`: there was no picture yet.
    shown: Option<Kept<S>>,
    /// Named to the helper, and without a publish so far.
    next: Option<Kept<S>>,
}

/// What a frame signal brought.
#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    Nothing,
    /// Another section is shown now. `moved`: the size or the places are not
    /// those shown before.
    Next {
        moved: bool,
    },
    /// Every pixel of the shown frame may have changed.
    Full,
    /// These have.
    Rects(Vec<Rect>),
    /// The section could not be collected from, for this reason (L-10).
    Lost(NotCollected),
}

verus! {

pub struct KeptView {
    pub arrangement: u32,
    pub size: FrameSize,
    pub places: Seq<Rect>,
    /// See [`ArrangedSection::made_for`].
    pub made_for: (u32, FrameSize),
    pub attached: bool,
}

pub struct SectionsView {
    pub shown: Option<KeptView>,
    pub next: Option<KeptView>,
}

impl<S: ArrangedSection> View for Kept<S> {
    type V = KeptView;

    closed spec fn view(&self) -> KeptView {
        KeptView {
            arrangement: self.arrangement,
            size: self.size,
            places: self.places@,
            made_for: self.section.made_for(),
            attached: self.attached,
        }
    }
}

impl<S: ArrangedSection> View for Sections<S> {
    type V = SectionsView;

    closed spec fn view(&self) -> SectionsView {
        SectionsView {
            shown: match self.shown {
                Some(k) => Some(k@),
                None => None,
            },
            next: match self.next {
                Some(k) => Some(k@),
                None => None,
            },
        }
    }
}

/// M-2: the places are those of the `Arranged` that the section was made for.
pub open spec fn kept_ok(k: KeptView) -> bool {
    k.made_for == (k.arrangement, k.size)
}

pub open spec fn sections_ok(s: SectionsView) -> bool {
    &&& s.shown matches Some(k) ==> kept_ok(k)
    &&& s.next matches Some(k) ==> kept_ok(k) && k.attached
}

pub open spec fn detached(k: Option<KeptView>) -> Option<KeptView> {
    match k {
        Some(k) => Some(KeptView { attached: false, ..k }),
        None => None,
    }
}

} // verus!

#[verus_verify]
impl<S: ArrangedSection> Kept<S> {
    #[verus_spec(
        ensures
            Some(final(self)@) == detached(Some(old(self)@)),
    )]
    fn detach(&mut self) {
        self.attached = false;
        self.section.detach();
    }

    /// See [`Signal::Next`].
    #[verus_spec(r =>
        ensures
            r == (self@.size == other@.size && self@.places =~= other@.places),
    )]
    fn is_like(&self, other: &Self) -> bool {
        self.size.width == other.size.width
            && self.size.height == other.size.height
            && same_places(&self.places, &other.places)
    }
}

verus! {

fn same_places(a: &Vec<Rect>, b: &Vec<Rect>) -> (r: bool)
    ensures
        r == (a@ =~= b@),
{
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len()
        invariant
            a.len() == b.len(),
            i <= a.len(),
            forall|j: int| 0 <= j < i ==> a@[j] == b@[j],
        decreases a.len() - i,
    {
        let (p, q) = (a[i], b[i]);
        if p.x != q.x || p.y != q.y || p.w != q.w || p.h != q.h {
            return false;
        }
        i += 1;
    }
    true
}

} // verus!

#[verus_verify]
impl<S: ArrangedSection> Sections<S> {
    #[verus_spec(r =>
        ensures
            sections_ok(r@),
            r@.shown is None,
            r@.next is None,
    )]
    pub fn new() -> Self {
        Self {
            shown: None,
            next: None,
        }
    }

    /// `Arranged` came: a section is made for it. The frame before stays shown.
    /// `false`: none could be made.
    #[verus_spec(r =>
        requires
            sections_ok(old(self)@),
        ensures
            sections_ok(final(self)@),
            !r ==> final(self)@ == old(self)@,
            r ==> {
                &&& final(self)@.shown == detached(old(self)@.shown)
                &&& final(self)@.next matches Some(k) && k.arrangement == arrangement && k.size
                    == size && k.places == places@
            },
    )]
    pub fn arranged<M: MakeSection<Section = S>>(
        &mut self,
        arrangement: u32,
        size: FrameSize,
        places: Vec<Rect>,
        maker: &mut M,
    ) -> bool {
        let Some(section) = maker.make(arrangement, size) else {
            return false;
        };
        // The older section is no longer published into.
        if let Some(shown) = &mut self.shown {
            shown.detach();
        }
        self.next = Some(Kept {
            arrangement,
            size,
            places,
            section,
            attached: true,
        });
        true
    }

    /// The helper has signalled a publish. A section named to it but without a
    /// publish so far comes first: it publishes only into the newest one.
    #[verus_spec(r =>
        requires
            sections_ok(old(self)@),
        ensures
            sections_ok(final(self)@),
            ({
                let (before, after) = (old(self)@, final(self)@);
                match r {
                    // The frame and the places change together.
                    Signal::Next { moved } => {
                        &&& before.next is Some
                        &&& after.shown == before.next
                        &&& after.next is None
                        &&& moved <==> !(before.shown matches Some(k) && k.size
                            == before.next->0.size && k.places =~= before.next->0.places)
                    },
                    Signal::Nothing => after == before,
                    // Of the section that is shown: there is no newer one.
                    Signal::Full | Signal::Rects(_) => after == before && before.next is None
                        && before.shown is Some,
                    Signal::Lost(_) => after.next is None && after.shown == detached(before.shown),
                }
            }),
    )]
    pub fn signal(&mut self) -> Signal {
        if let Some(mut next) = self.next.take() {
            let collection = match next.section.collect() {
                Ok(c) => c,
                Err(why) => {
                    self.ended();
                    return Signal::Lost(why);
                }
            };
            // The service never writes the sequence number, and the section
            // starts at 0; the helper's publishes advance it. 0 means that the
            // signal was left over from the previous section.
            if collection.sequence == 0 {
                self.next = Some(next);
                return Signal::Nothing;
            }
            let moved = match &self.shown {
                Some(shown) => !shown.is_like(&next),
                None => true,
            };
            self.shown = Some(next);
            return Signal::Next { moved };
        }
        let collection = match &mut self.shown {
            Some(shown) => {
                if !shown.attached {
                    return Signal::Nothing;
                }
                shown.section.collect()
            }
            None => return Signal::Nothing,
        };
        match collection {
            Err(why) => {
                self.ended();
                Signal::Lost(why)
            }
            Ok(c) => match c.damage {
                CollectedDamage::Full => Signal::Full,
                CollectedDamage::Rects(rects) => {
                    if rects.len() == 0 {
                        Signal::Nothing
                    } else {
                        Signal::Rects(rects)
                    }
                }
            },
        }
    }

    /// The helper has ended. The frame stays shown.
    #[verus_spec(
        ensures
            final(self)@.next is None,
            final(self)@.shown == detached(old(self)@.shown),
    )]
    pub fn ended(&mut self) {
        self.next = None;
        if let Some(shown) = &mut self.shown {
            shown.detach();
        }
    }

    /// The section that is shown, with the places it is cut by.
    #[verus_spec(r =>
        ensures
            r is Some <==> self@.shown is Some,
            r matches Some((section, size, places)) ==> {
                &&& section.made_for() == self@.shown->0.made_for
                &&& size == self@.shown->0.size
                &&& places@ == self@.shown->0.places
            },
    )]
    pub fn shown(&self) -> Option<(&S, FrameSize, &[Rect])> {
        match &self.shown {
            Some(k) => Some((&k.section, k.size, k.places.as_slice())),
            None => None,
        }
    }
}
