//! The service's half of Z-1, and what way G changes in L-3: the section of notes
//! that a helper gets.
//!
//! Stage 3 of P4 adds the handle to `ServiceOs::create_suspended`, `spawn` and
//! the slots of the supervisor. Their other text stays.

// The bodies come with the proofs.
#![allow(unused_variables, dead_code)]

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

pub trait NotesOs: ServiceOs {
    /// By helper, the section that it got.
    spec fn given(&self) -> Map<u64, int>;

    /// `CreateFileMappingW` on the paging file, unnamed, not inheritable.
    /// "The initial contents of the pages in a file mapping object backed by the
    /// operating system paging file are 0 (zero)": it names nothing.
    fn create_notes(&mut self) -> (r: Result<Self::Handle, OsError>)
        ensures
            final(self).given() == old(self).given(),
            match r {
                Ok(h) => {
                    &&& handle_created(old(self).world(), final(self).world(), Self::handle_id(&h))
                    &&& forall|id: u64| #[trigger]
                        old(self).given().dom().contains(id) ==> old(self).given()[id]
                            != Self::handle_id(&h)
                },
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `create_suspended` with a fifth handle. Its other rules are unchanged:
    /// L-4, L-5 and L-8.
    #[allow(clippy::too_many_arguments)]
    fn create_suspended_with_notes(
        &mut self,
        id: u64,
        token: &Self::Token,
        mutex: &Self::Handle,
        event: &Self::Handle,
        reads: &Self::Handle,
        writes: &Self::Handle,
        notes: &Self::Handle,
        slot: Ghost<SlotNotes>,
    ) -> (r: Result<Self::Process, OsError>)
        requires
            !old(self).world().processes.dom().contains(id),
            l3_handle_list(
                old(self).world(),
                seq![
                    Self::handle_id(mutex),
                    Self::handle_id(event),
                    Self::handle_id(reads),
                    Self::handle_id(writes),
                    Self::handle_id(notes),
                ],
            ),
            l4_l8_session_just_read(old(self).world(), Self::token_session(token)),
            // The last helper no longer writes into the notes.
            l5_no_helper_in(old(self).world(), Self::token_session(token)),
            slot@.handle == Self::handle_id(notes),
            slot@.first <= id,
            z1_same_notes(old(self).world(), old(self).given(), Self::token_session(token), slot@),
            !old(self).world().stopping,
        ensures
            match r {
                Ok(p) => {
                    &&& Self::process_id(&p) == id
                    &&& final(self).given() == old(self).given().insert(id, Self::handle_id(notes))
                    &&& final(self).world() == (World {
                        processes: old(self).world().processes.insert(
                            id,
                            ProcessModel {
                                session: Self::token_session(token),
                                job: None,
                                resumed: false,
                                terminated: false,
                                exited: false,
                            },
                        ),
                        ..old(self).world()
                    })
                },
                Err(_) => final(self).given() == old(self).given() && final(self).world() == refusal(
                    old(self).world(),
                ),
            },
    ;
}

} // verus!
