//! Starting one helper: L-1 to L-6 on every path.

use super::os::*;
use vstd::prelude::*;

/// A helper that runs, with its own job.
#[verus_verify]
pub struct Helper<O: ServiceOs> {
    pub process: O::Process,
    pub job: O::Job,
}

verus! {

/// `w` with helper `id` running in `session`, in the new job `job`.
pub open spec fn helper_added(before: World, after: World, id: u64, session: u32, job: int) -> bool {
    &&& !before.jobs.dom().contains(job)
    &&& after.jobs == before.jobs.insert(job, JobModel { process: Some(id) })
    &&& after.processes == before.processes.insert(
        id,
        ProcessModel {
            session,
            job: Some(job),
            resumed: true,
            terminated: false,
            exited: false,
        },
    )
}

/// A failed start leaves no job, and no process but one that was terminated
/// and never resumed (L-2).
pub open spec fn start_undone(before: World, after: World, id: u64) -> bool {
    &&& after.jobs == before.jobs
    &&& after.processes == before.processes || {
        &&& after.processes == before.processes.insert(id, after.processes[id])
        &&& after.processes[id].terminated
        &&& !after.processes[id].resumed
    }
}

} // verus!

/// Starts helper `id` in `session`: create suspended, clear the inheritance,
/// assign to a new job, start the helper's threads, resume. A step that fails
/// undoes the ones before.
///
/// The rules L-1 to L-6 are the `requires` of the calls it makes; that they
/// hold at each call is what the proof of this function shows.
#[verus_spec(r =>
    requires
        !old(os).world().processes.dom().contains(id),
        !old(os).world().stopping,
        l3_nothing_inheritable(old(os).world()),
        l4_l8_session_just_read(old(os).world(), session),
        l5_no_helper(old(os).world()),
    ensures
        // L-3, on every path.
        l3_nothing_inheritable(final(os).world()),
        match r {
            // L-4: in the session asked for.
            Ok(helper) => {
                &&& O::process_id(&helper.process) == id
                &&& helper_added(
                    old(os).world(),
                    final(os).world(),
                    id,
                    session,
                    O::job_id(&helper.job),
                )
            },
            // L-2, L-5: nothing runs.
            Err(_) => {
                &&& start_undone(old(os).world(), final(os).world(), id)
                &&& l5_no_helper(final(os).world())
            },
        },
        // Nothing else changes but the handles.
        final(os).world() == (World {
            processes: final(os).world().processes,
            jobs: final(os).world().jobs,
            handles: final(os).world().handles,
            ..old(os).world()
        }),
)]
pub fn spawn<O: ServiceOs>(os: &mut O, id: u64, session: u32) -> Result<Helper<O>, OsError> {
    let _ = (os, id, session);
    unimplemented!()
}
