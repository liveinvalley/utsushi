//! The restated L-4, L-5 and L-8 against P2's: with one session in the list,
//! the console's, each says at least what P2's text said. Proved here, by P2's
//! own predicates. Removed in P3 stage 3 together with them.
//!
//! What P2's text said and these do not: `docs/p3/specifications.md` §5.

use super::os::*;
use super::supervisor::*;
use crate::service::follower::*;
use crate::service::os::{self as p2os, JobModel, Millis, gone};
use crate::service::supervisor as p2;
use utsushi_session::reading::*;
use vstd::prelude::*;

verus! {

/// The list has no more than one interactive session.
pub open spec fn at_most_one(list: Seq<Listed>) -> bool {
    forall|a: u32, b: u32| #[trigger] interactive(list, a) && #[trigger] interactive(list, b) ==> a == b
}

/// That session, as P2's console reading.
pub open spec fn as_console(list: Seq<Listed>) -> Option<u32> {
    if exists|s: u32| interactive(list, s) {
        Some(choose|s: u32| interactive(list, s))
    } else {
        None
    }
}

pub open spec fn as_p2_world(w: World) -> p2os::World {
    p2os::World {
        processes: w.processes,
        jobs: w.jobs,
        handles: w.handles,
        now: w.now,
        reading: match w.reading {
            Some(list) => Some(as_console(list)),
            None => None,
        },
        last_reading: w.last_reading,
        console: as_console(w.sessions),
        waited_until: w.waited_until,
        stopping: w.stopping,
    }
}

/// With no slot, P2's follower that was told of no console.
pub open spec fn as_p2(s: SupervisorView) -> p2::SupervisorView {
    if s.slots.len() == 0 {
        p2::SupervisorView {
            follower: FollowerView {
                state: State::Idle,
                console: None,
                delay: FIRST_DELAY,
                provisional: Seq::empty(),
                ending: None,
            },
            current: None,
            next_id: s.next_id,
            read_at: s.read_at,
            wake: None,
            stop_at: s.stop_at,
        }
    } else {
        p2::SupervisorView {
            follower: s.slots[0].follower,
            current: match s.slots[0].current {
                Some((id, job)) => Some((id, s.slots[0].session, job)),
                None => None,
            },
            next_id: s.next_id,
            read_at: s.read_at,
            wake: s.slots[0].wake,
            stop_at: s.stop_at,
        }
    }
}

/// L-4, and the reading of L-8 that a start needs.
pub proof fn l4_says_what_p2_said(w: World, session: u32)
    requires
        l4_l8_session_just_read(w, session),
        at_most_one(w.reading->0),
    ensures
        p2os::l4_l8_session_just_read(as_p2_world(w), session),
{
}

/// L-5 at a start, if no helper is left of another session.
pub proof fn l5_says_what_p2_said(w: World, session: u32)
    requires
        l5_no_helper_in(w, session),
        forall|id: u64| #[trigger]
            w.processes.dom().contains(id) && !gone(w.processes[id]) ==> w.processes[id].session
                == session,
    ensures
        p2os::l5_no_helper(as_p2_world(w)),
{
}

/// L-5 after stop.
pub proof fn l5_after_stop_says_what_p2_said(w: World)
    requires
        all_ended(w),
    ensures
        p2::all_ended(as_p2_world(w)),
{
}

/// L-8 at a wait.
pub proof fn l8_at_a_wait_says_what_p2_said(w: World, until: Millis)
    requires
        l8_may_wait(w, until),
    ensures
        p2os::l8_may_wait(as_p2_world(w), until),
{
}

/// L-5 and L-8 between two steps.
pub proof fn l8_says_what_p2_said(s: SupervisorView, w: World)
    requires
        following(s, w),
        at_most_one(w.sessions),
        s.slots.len() <= 1,
    ensures
        p2::following(as_p2(s), as_p2_world(w)),
{
    let (a, v) = (as_p2(s), as_p2_world(w));
    if exists|c: u32| interactive(w.sessions, c) {
        let c = as_console(w.sessions)->0;
        assert(interactive(w.sessions, c));
        assert(has_slot(s, c));
    }
    if s.slots.len() == 1 {
        assert(slot_ok(s.slots[0], w));
    }
    match a.current {
        Some((id, _, job)) => {
            assert(s.slots[0].current == Some((id, job)));
            assert forall|j: int| #[trigger] w.jobs.dom().contains(j) implies j == job by {
                assert(kept(s, w.jobs[j].process->0, j));
            }
            assert(w.jobs[job] == (JobModel { process: Some(id) }));
            assert(v.jobs =~= Map::<int, JobModel>::empty().insert(
                job,
                JobModel { process: Some(id) },
            ));
        },
        None => {
            assert forall|j: int| !#[trigger] w.jobs.dom().contains(j) by {
                if w.jobs.dom().contains(j) {
                    assert(kept(s, w.jobs[j].process->0, j));
                }
            }
            assert(v.jobs =~= Map::<int, JobModel>::empty());
        },
    }
}

} // verus!
