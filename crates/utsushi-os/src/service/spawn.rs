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
        l5_no_helper_in(old(os).world(), session),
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
                &&& l5_no_helper_in(final(os).world(), session)
                // Not without a call that failed.
                &&& old(os).world().refused < final(os).world().refused
            },
        },
        // Nothing else changes but the handles.
        final(os).world() == (World {
            processes: final(os).world().processes,
            jobs: final(os).world().jobs,
            handles: final(os).world().handles,
            refused: final(os).world().refused,
            ..old(os).world()
        }),
        old(os).world().refused <= final(os).world().refused,
)]
pub fn spawn<O: ServiceOs>(os: &mut O, id: u64, session: u32) -> Result<Helper<O>, OsError> {
    let mutex = match os.create_mutex() {
        Ok(h) => h,
        Err(e) => return Err(e),
    };
    let event = match os.create_event() {
        Ok(h) => h,
        Err(e) => {
            os.close(mutex);
            return Err(e);
        }
    };
    let (reads, to_helper) = match os.create_pipe() {
        Ok(h) => h,
        Err(e) => {
            os.close(mutex);
            os.close(event);
            return Err(e);
        }
    };
    let (from_helper, writes) = match os.create_pipe() {
        Ok(h) => h,
        Err(e) => {
            os.close(mutex);
            os.close(event);
            os.close(reads);
            os.close(to_helper);
            return Err(e);
        }
    };
    let mut failed = None;
    if let Err(e) = os.set_inheritable(&mutex, true) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&event, true) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&reads, true) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&writes, true) {
        failed = Some(e);
    }
    if let Some(e) = failed {
        os.close(mutex);
        os.close(event);
        os.close(reads);
        os.close(writes);
        os.close(to_helper);
        os.close(from_helper);
        return Err(e);
    }
    let token = match os.session_token(session) {
        Ok(t) => t,
        Err(e) => {
            os.close(mutex);
            os.close(event);
            os.close(reads);
            os.close(writes);
            os.close(to_helper);
            os.close(from_helper);
            return Err(e);
        }
    };
    proof! {
        let l = seq![O::handle_id(&mutex), O::handle_id(&event), O::handle_id(&reads), O::handle_id(&writes)];
        assert(l[0] == O::handle_id(&mutex) && l[1] == O::handle_id(&event) && l[2] == O::handle_id(&reads) && l[3] == O::handle_id(&writes));
        assert(l3_handle_list(os.world(), l));
    }
    let process = match os.create_suspended(id, &token, &mutex, &event, &reads, &writes) {
        Ok(p) => p,
        Err(e) => {
            os.close(mutex);
            os.close(event);
            os.close(reads);
            os.close(writes);
            os.close(to_helper);
            os.close(from_helper);
            return Err(e);
        }
    };
    os.close(reads);
    os.close(writes);
    let mut failed = None;
    if let Err(e) = os.set_inheritable(&mutex, false) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&event, false) {
        failed = Some(e);
    }
    if let Some(e) = failed {
        os.terminate(&process);
        os.close(mutex);
        os.close(event);
        os.close(to_helper);
        os.close(from_helper);
        proof! { assert(os.world().processes =~= old(os).world().processes.insert(id, os.world().processes[id])); }
        return Err(e);
    }
    let job = match os.create_job() {
        Ok(j) => j,
        Err(e) => {
            os.terminate(&process);
            proof! { assert(os.world().processes =~= old(os).world().processes.insert(id, os.world().processes[id])); }
            return Err(e);
        }
    };
    if let Err(e) = os.assign(&job, &process) {
        os.terminate(&process);
        os.close_job(job);
        proof! { assert(os.world().jobs =~= old(os).world().jobs); assert(os.world().processes =~= old(os).world().processes.insert(id, os.world().processes[id])); }
        return Err(e);
    }
    let mut r = os.connect(&process, mutex, event, to_helper, from_helper);
    if r.is_ok() {
        r = os.resume(&process);
    }
    if let Err(e) = r {
        os.terminate(&process);
        os.close_job(job);
        proof! {
            assert(os.world().jobs =~= old(os).world().jobs);
            assert(os.world().processes =~= old(os).world().processes.insert(id, os.world().processes[id]));
        }
        return Err(e);
    }
    proof! {
        assert(os.world().processes =~= old(os).world().processes.insert(id, ProcessModel { session, job: Some(O::job_id(&job)), resumed: true, terminated: false, exited: false }));
        assert(os.world().jobs =~= old(os).world().jobs.insert(O::job_id(&job), JobModel { process: Some(id) }));
    }
    Ok(Helper { process, job })
}
