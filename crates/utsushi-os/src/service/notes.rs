//! The service's half of Z-1, and what way G changes in L-3: the section of notes
//! that a helper gets. The calls are `create_notes` and `create_suspended` of
//! [`ServiceOs`](super::os::ServiceOs); `World::given` is what they have done.

#[allow(unused_imports)]
use super::os::*;
use vstd::prelude::*;

verus! {

/// The section of one slot of the supervisor. It is made before the first helper
/// of the slot and closed with the slot, or when the session has signed out and
/// its helper has exited. So the next user of a session id finds no old notes.
pub struct SlotNotes {
    pub handle: int,
    /// The helpers of the slot have this id or a higher one.
    pub first: u64,
}

/// Z-1: every helper of the slot so far got this section, and no other helper
/// did.
pub open spec fn z1_same_notes(w: World, given: Map<u64, int>, session: u32, n: SlotNotes) -> bool {
    forall|id: u64| #[trigger]
        w.processes.dom().contains(id) && given.dom().contains(id) ==> (given[id] == n.handle <==> id
            >= n.first && w.processes[id].session == session)
}

} // verus!
